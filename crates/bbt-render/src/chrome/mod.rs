// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! One ordered, instanced chrome pass on the caller's device; no window ownership.
mod arena;
mod atlas_gpu;
pub mod diff;
pub mod group;
pub mod icons;
pub mod images;
pub mod materials;
mod path_masks;
pub use path_masks::{PreparedPath, prepare_vector_path};
pub use text_cache::MASK_BYTE_BUDGET;
mod paths;
pub mod pipeline;
mod retained;
pub use retained::{ImagePlacement, ImageRegion, retained_picture};
pub mod text;
mod text_cache;
mod text_glyphs;
use crate::{RenderError, Result, device::DeviceContext};
use bbt_ui_model::{
    draw::{Color, DrawList, PathCommand, PathStroke, Prim, TextShadow},
    layout::Rect,
};
use pipeline::Instance;
use std::{collections::HashMap, sync::mpsc, time::Duration};

#[derive(Clone, Copy)]
pub struct ChromeTarget<'a> {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub view: &'a wgpu::TextureView,
    pub format: wgpu::TextureFormat,
}

pub use text_cache::Stats as GlyphCacheStats;
#[derive(Clone, Copy, Debug)]
pub struct TextCacheStats {
    pub mode: &'static str,
    pub whole_line_masks: usize,
    pub coverage: GlyphCacheStats,
}

pub struct ChromeRenderer {
    pub context: DeviceContext,
    text: text_cache::Cache,
    icons: icons::IconAtlas,
    icon_gpu: atlas_gpu::AtlasTexture,
    glyph_gpu: Option<atlas_gpu::AtlasTexture>,
    color_glyph_gpu: Option<atlas_gpu::AtlasTexture>,
    glyph_reset_pending: bool,
    image_sampler: wgpu::Sampler,
    /// Terminal pictures (Kitty graphics): per-image textures, freed when unused.
    images: images::Layer,
    pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    compositor: group::Compositor,
    group_depth: usize,
    /// Isolated group layers kept across frames, so a frame with nine groups
    /// does not allocate nine full-window textures. Keyed by size.
    group_layers: Vec<wgpu::Texture>,
    paths: paths::Renderer,
    /// Headless material renders reuse one Pass (bind layout and pipelines) per target
    /// format; see materials::render_layered_to_rgba.
    material_pass: Option<(wgpu::TextureFormat, materials::Pass)>,
}
impl ChromeRenderer {
    /// A submission boundary: per-draw buffer slices may be reused from here on. Call it
    /// before encoding each submitted command buffer, never while one is being encoded.
    /// Register a worker-decoded immutable bitmap; the next draw uploads its dirty atlas region.
    pub fn add_image(&mut self, image: &icons::Image) -> Result<()> {
        self.icons.add_bitmap(image)
    }
    /// Mask cache counters for the frame log.
    pub fn mask_stats(&self) -> (u64, u64) {
        self.text.counters()
    }
    pub fn begin_frame(&mut self) {
        self.icons.begin_frame();
        self.compositor.begin_frame();
    }
    /// Upload this frame's per-draw slices: call right before submitting the commands that use
    /// them (and before the next begin_frame, which debug-asserts that this happened).
    pub fn flush(&mut self) {
        self.compositor.flush(&self.context);
    }
    /// Read-only diagnostics for cache-capacity and long-lived-renderer gates.
    pub fn text_cache_stats(&self) -> TextCacheStats {
        TextCacheStats {
            mode: "glyph-components",
            whole_line_masks: 0,
            coverage: self.text.stats(),
        }
    }
    #[allow(
        clippy::disallowed_methods,
        reason = "headless/offline capture; the app UI thread uses with_context and bbt-rt capture"
    )]
    pub fn new(images: impl Into<icons::Assets>) -> Result<Self> {
        Self::with_context(pollster::block_on(DeviceContext::new())?, images)
    }
    pub fn with_context(context: DeviceContext, images: impl Into<icons::Assets>) -> Result<Self> {
        let mut icons = icons::IconAtlas::new(images)?;
        let icon_gpu = atlas_gpu::AtlasTexture::new(
            &context.device,
            &context.queue,
            icons.size,
            &icons.pixels,
            wgpu::TextureFormat::Rgba8Unorm,
            4,
            1,
        );
        let image_sampler = context.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear chrome image atlas"),
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        icons.dirty.clear();
        Ok(Self {
            context,
            text: text_cache::Cache::new()?,
            icons,
            icon_gpu,
            glyph_gpu: None,
            color_glyph_gpu: None,
            glyph_reset_pending: false,
            image_sampler,
            images: images::Layer::default(),
            pipelines: HashMap::new(),
            compositor: group::Compositor::default(),
            group_layers: Vec::new(),
            group_depth: 0,
            paths: paths::Renderer::default(),
            material_pass: None,
        })
    }
    pub fn draw(
        &mut self,
        list: &DrawList,
        target: ChromeTarget<'_>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<()> {
        self.draw_with_load(
            list,
            target,
            encoder,
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
        )
    }
    /// Paint an ordered foreground over a material pass on the same target/device.
    pub fn draw_overlay(
        &mut self,
        list: &DrawList,
        target: ChromeTarget<'_>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<()> {
        self.draw_with_load(list, target, encoder, wgpu::LoadOp::Load)
    }
    /// As draw_overlay onto an uncleared target: the first pass clears it to transparent
    /// (folded into that pass's load op when the list is flat), exactly what a separate clear
    /// pass followed by draw_overlay draws.
    pub fn draw_clearing(
        &mut self,
        list: &DrawList,
        target: ChromeTarget<'_>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<()> {
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        self.draw_with_load(list, target, encoder, clear)
    }
    /// A pooled full-window layer of exactly this size; other sizes are dropped
    /// so a resize does not retain stale textures.
    fn take_group_layer(&mut self, width: u32, height: u32) -> wgpu::Texture {
        self.group_layers
            .retain(|t| t.width() == width && t.height() == height);
        self.group_layers
            .pop()
            .unwrap_or_else(|| group::texture(&self.context.device, width, height))
    }
    fn draw_with_load(
        &mut self,
        list: &DrawList,
        target: ChromeTarget<'_>,
        encoder: &mut wgpu::CommandEncoder,
        load: wgpu::LoadOp<wgpu::Color>,
    ) -> Result<()> {
        #[cfg(test)]
        let probe_start = std::time::Instant::now();
        list.validate().map_err(RenderError::from)?;
        #[cfg(test)]
        probe(4, probe_start);
        #[cfg(test)]
        let probe_start = std::time::Instant::now();
        // A small path (an icon) is one or two flat instances sampling the
        // shared mask atlas, exactly like an unblurred path shadow: no render
        // pass of its own and no split of the surrounding flat batch. Only a
        // path too large for a mask keeps the analytic pass.
        let rewritten;
        let list = if list
            .primitives
            .iter()
            .any(|p| matches!(p, Prim::Path { .. }))
        {
            rewritten = DrawList {
                primitives: list
                    .primitives
                    .iter()
                    .flat_map(|p| atlas_path(p, target.scale))
                    .collect(),
                ..list.clone()
            };
            &rewritten
        } else {
            list
        };
        #[cfg(test)]
        probe(5, probe_start);
        #[cfg(test)]
        let _batch_loop = ProbeGuard(6, std::time::Instant::now());
        if !list.primitives.iter().any(|p| {
            matches!(p, Prim::Group { .. } | Prim::Path { .. })
                || matches!(p, Prim::Image { image, .. } if image.picture().is_some())
        }) {
            return self.draw_flat_with_load(list, target, encoder, load);
        }
        let ChromeTarget {
            width,
            height,
            scale,
            view,
            format,
        } = target;
        if width == 0 || height == 0 || !scale.is_finite() || !(0.5..=4.0).contains(&scale) {
            return Err("invalid chrome viewport".into());
        }
        if let wgpu::LoadOp::Clear(color) = load {
            clear(view, color, encoder);
        }
        let mut clips = Vec::new();
        let mut batch = DrawList::default();
        for primitive in &list.primitives {
            if let Prim::Group {
                primitives,
                opacity,
                saturation,
                mask,
            } = primitive
            {
                for _ in &clips {
                    batch.unclip();
                }
                self.draw_flat_with_load(
                    &batch,
                    ChromeTarget {
                        width,
                        height,
                        scale,
                        view,
                        format,
                    },
                    encoder,
                    wgpu::LoadOp::Load,
                )?;
                let mut children = DrawList {
                    primitives: clips.clone(),
                    ..Default::default()
                };
                children.primitives.extend(primitives.iter().cloned());
                for _ in &clips {
                    children.unclip();
                }
                #[cfg(test)]
                let probe_group = std::time::Instant::now();
                self.paint_group(
                    group::Filter {
                        opacity: *opacity,
                        saturation: *saturation,
                    },
                    *mask,
                    ChromeTarget {
                        width,
                        height,
                        scale,
                        view,
                        format,
                    },
                    encoder,
                    |renderer, target, encoder| renderer.draw_overlay(&children, target, encoder),
                )?;
                #[cfg(test)]
                probe(2, probe_group);
                batch = DrawList {
                    primitives: clips.clone(),
                    ..Default::default()
                };
            } else if matches!(primitive, Prim::Path { .. })
                || matches!(primitive, Prim::Image { image, .. } if image.picture().is_some())
            {
                for _ in &clips {
                    batch.unclip();
                }
                self.draw_flat_with_load(
                    &batch,
                    ChromeTarget {
                        width,
                        height,
                        scale,
                        view,
                        format,
                    },
                    encoder,
                    wgpu::LoadOp::Load,
                )?;
                let target = ChromeTarget {
                    width,
                    height,
                    scale,
                    view,
                    format,
                };
                if let Prim::Image { rect, image, .. } = primitive
                    && let Some((picture, opacity)) = image.picture()
                {
                    self.draw_retained(picture, *rect, opacity, &clips, target, encoder)?;
                } else {
                    self.paths.draw(
                        &self.context,
                        &mut self.compositor.arenas,
                        target,
                        encoder,
                        primitive,
                        &clips,
                    )?;
                }
                batch = DrawList {
                    primitives: clips.clone(),
                    ..Default::default()
                };
            } else {
                match primitive {
                    Prim::Clip { .. } => clips.push(primitive.clone()),
                    Prim::Unclip => {
                        clips.pop();
                    }
                    _ => {}
                }
                batch.push(primitive.clone());
            }
        }
        self.draw_flat_with_load(
            &batch,
            ChromeTarget {
                width,
                height,
                scale,
                view,
                format,
            },
            encoder,
            wgpu::LoadOp::Load,
        )
    }
    fn draw_flat_with_load(
        &mut self,
        list: &DrawList,
        target: ChromeTarget<'_>,
        encoder: &mut wgpu::CommandEncoder,
        load: wgpu::LoadOp<wgpu::Color>,
    ) -> Result<()> {
        let ChromeTarget {
            width,
            height,
            scale,
            view: target,
            format,
        } = target;
        #[cfg(test)]
        let probe_start = std::time::Instant::now();
        list.validate().map_err(RenderError::from)?;
        #[cfg(test)]
        probe(0, probe_start);
        if width == 0 || height == 0 || !scale.is_finite() || !(0.5..=4.0).contains(&scale) {
            return Err("invalid chrome viewport".into());
        }
        #[cfg(test)]
        let probe_start = std::time::Instant::now();
        let mut instances = Vec::new();
        // UVs are resolved only after every glyph in this flat pass is pinned.
        // LRU repacking cannot invalidate an instance built earlier in the pass.
        let mut glyph_instances = Vec::new();
        let mut clips = vec![(
            Rect::new(0.0, 0.0, width as f32 / scale, height as f32 / scale),
            [0.0; 4],
        )];
        let physical_rect = |r: Rect| {
            let x = (r.x * scale).round();
            let y = (r.y * scale).round();
            [
                x,
                y,
                ((r.x + r.w) * scale).round() - x,
                ((r.y + r.h) * scale).round() - y,
            ]
        };
        let make = |r: Rect, c: Color, kind: f32, clip: (Rect, [f32; 4])| Instance {
            rect: if kind == 0. || kind == 1. || kind == 4. {
                physical_rect(r)
            } else {
                [r.x * scale, r.y * scale, r.w * scale, r.h * scale]
            },
            fill: c.0,
            params: [kind, 0.0, 0.0, 0.0],
            clip: [
                clip.0.x * scale,
                clip.0.y * scale,
                clip.0.w * scale,
                clip.0.h * scale,
            ],
            clip_radii: clip.1.map(|v| v * scale),
            ..Default::default()
        };
        for prim in &list.primitives {
            let clip = *clips.last().unwrap();
            match prim {
                Prim::Group { .. } | Prim::Path { .. } => {
                    unreachable!("specialized primitives split before the instance pass")
                }
                Prim::Clip { rect, radii } => {
                    clips.push((retained::intersect_clip(clip.0, *rect), *radii));
                }
                Prim::Unclip => {
                    clips.pop();
                }
                Prim::Rect {
                    rect,
                    radii,
                    fill,
                    stroke,
                    inner_highlight,
                    shadow,
                } => {
                    if let Some((offset, blur, color)) = shadow {
                        let mut item = make(
                            Rect::new(rect.x, rect.y + offset, rect.w, rect.h),
                            *color,
                            4.0,
                            clip,
                        );
                        item.radii = radii.map(|v| v * scale);
                        // Prim shadow carries the CSS blur radius; the kernel takes sigma.
                        item.params[2] = blur * scale * 0.5;
                        item.uv = physical_rect(*rect);
                        item.stroke = radii.map(|v| v * scale);
                        instances.push(item);
                    }
                    let mut item = make(*rect, *fill, 0.0, clip);
                    item.radii = radii.map(|v| v * scale);
                    if let Some((width, color)) = stroke {
                        item.params[1] = width * scale;
                        item.stroke = color.0;
                    }
                    if let Some(c) = inner_highlight {
                        item.params[3] = c.0[3];
                    }
                    instances.push(item);
                }
                Prim::Gloss { rect, radii, color } => {
                    let mut item = make(*rect, *color, 1.0, clip);
                    item.radii = radii.map(|v| v * scale);
                    item.params[3] = 0.18;
                    instances.push(item);
                }
                Prim::Hairline {
                    from,
                    to,
                    width,
                    color,
                } => {
                    let pad = width * 0.5;
                    let r = Rect::new(
                        from[0].min(to[0]) - pad,
                        from[1].min(to[1]) - pad,
                        (from[0] - to[0]).abs() + width,
                        (from[1] - to[1]).abs() + width,
                    );
                    let mut item = make(r, *color, 5.0, clip);
                    item.params[1] = width * scale;
                    item.uv = [
                        from[0] * scale,
                        from[1] * scale,
                        to[0] * scale,
                        to[1] * scale,
                    ];
                    instances.push(item);
                }
                Prim::PathShadow {
                    origin,
                    scale: path_scale,
                    points,
                    stroke,
                    filled,
                    shadow,
                } => {
                    if shadow.color.0[3] <= 0. {
                        continue;
                    }
                    let physical = [
                        (origin[0] * scale).round() + shadow.offset[0] * scale,
                        (origin[1] * scale).round() + shadow.offset[1] * scale,
                    ];
                    let key = path_masks::Key::new(
                        points,
                        stroke,
                        *filled,
                        *path_scale,
                        scale,
                        physical.map(|v| v.rem_euclid(1.)),
                        shadow.blur_radius * 0.5 * scale,
                    )?;
                    if let Some(part) = self.text.shadow_path(key)? {
                        // Path bounds are relative to the physical origin, with no
                        // line box, font guard subtraction or baseline adjustment.
                        let [x, y] =
                            std::array::from_fn(|i| physical[i].floor() + part.offset[i] as f32);
                        let [w, h] = part.size.map(|v| v as f32);
                        if x >= clip.0.right() * scale
                            || y >= clip.0.bottom() * scale
                            || x + w <= clip.0.x * scale
                            || y + h <= clip.0.y * scale
                        {
                            continue;
                        }
                        let mut item = make(Rect::default(), shadow.color, 2., clip);
                        item.rect = [x, y, w, h];
                        glyph_instances.push((instances.len(), part.id, [0.; 2]));
                        instances.push(item);
                        self.text.record_shadow_quad();
                    }
                }
                Prim::TextShadow {
                    origin,
                    baseline,
                    text,
                    style,
                    max_width,
                    shadow,
                } => {
                    shadow.validate()?;
                    if text.is_empty() || shadow.color.0[3] <= 0. {
                        continue;
                    }
                    let (physical_x, phase) = quarter_phase((origin[0] + shadow.offset[0]) * scale);
                    let line = self.text.shadow_line(
                        text,
                        *style,
                        *max_width,
                        scale,
                        phase,
                        shadow.blur_radius * 0.5 * scale,
                    )?;
                    if line.advance <= 0. {
                        continue;
                    }
                    let left = physical_x.floor() - 2.;
                    let top = baseline.map_or_else(
                        || {
                            ((origin[1]
                                + shadow.offset[1]
                                + (style.pixels() * 1.4 - line.height as f32 / scale) * 0.5)
                                * scale)
                                .round()
                        },
                        |y| ((y + shadow.offset[1]) * scale).round() - line.baseline,
                    );
                    for part in &line.parts {
                        // A text shadow is ink overflow, not a larger line box.
                        // Only the inherited clip bounds its padded coverage.
                        let x = left + part.offset[0] as f32;
                        let y = top + part.offset[1] as f32;
                        let w = part.size[0] as f32;
                        let h = part.size[1] as f32;
                        if x >= clip.0.right() * scale
                            || y >= clip.0.bottom() * scale
                            || x + w <= clip.0.x * scale
                            || y + h <= clip.0.y * scale
                        {
                            continue;
                        }
                        let mut item = make(Rect::default(), shadow.color, 2.0, clip);
                        item.rect = [x, y, w, h];
                        glyph_instances.push((instances.len(), part.id, [0.; 2]));
                        instances.push(item);
                        self.text.record_shadow_quad();
                    }
                }
                Prim::Text {
                    origin,
                    baseline,
                    text,
                    style,
                    max_width,
                    color,
                } => {
                    if text.is_empty() {
                        continue;
                    }
                    // Quantize each glyph once, after adding the line origin, to
                    // a quarter device pixel: at most four masks per glyph, as
                    // gpui, WebRender and Skia do, instead of one per fraction.
                    let (physical_x, phase) = quarter_phase(origin[0] * scale);
                    let line = self.text.line(text, *style, *max_width, scale, phase)?;
                    if line.advance <= 0.0 {
                        continue;
                    }
                    let left = physical_x.floor() - 2.;
                    let top = baseline.map_or_else(
                        || {
                            ((origin[1]
                                + (style.pixels() * 1.4 - line.height as f32 / scale) * 0.5)
                                * scale)
                                .round()
                        },
                        |y| (y * scale).round() - line.baseline,
                    );
                    for part in &line.parts {
                        // Preserve the old line canvas' clipping of overhangs.
                        let x0 = part.offset[0].max(0);
                        let y0 = part.offset[1].max(0);
                        let x1 = (part.offset[0] + part.size[0] as i32).min(line.width as i32);
                        let y1 = (part.offset[1] + part.size[1] as i32).min(line.height as i32);
                        let x = left + x0 as f32;
                        let y = top + y0 as f32;
                        if x0 >= x1
                            || y0 >= y1
                            || x >= clip.0.right() * scale
                            || y >= clip.0.bottom() * scale
                            || x + (x1 - x0) as f32 <= clip.0.x * scale
                            || y + (y1 - y0) as f32 <= clip.0.y * scale
                        {
                            continue;
                        }
                        let mut item = if part.format == crate::text::Format::Bgra {
                            make(Rect::default(), Color([1., 1., 1., color.0[3]]), 6.0, clip)
                        } else {
                            make(Rect::default(), *color, 2.0, clip)
                        };
                        item.rect = [x, y, (x1 - x0) as f32, (y1 - y0) as f32];
                        glyph_instances.push((
                            instances.len(),
                            part.id,
                            [(x0 - part.offset[0]) as f32, (y0 - part.offset[1]) as f32],
                        ));
                        instances.push(item);
                    }
                }
                Prim::Icon { rect, icon, color } => {
                    if rect.w == 0. || rect.h == 0. {
                        continue;
                    }
                    let mut item = make(*rect, *color, 3.0, clip);
                    item.uv = match self.icons.raster(
                        icon.as_ref(),
                        [rect.w * scale, rect.h * scale],
                        scale,
                    ) {
                        Ok(uv) => uv,
                        // No room until the next repack: skip the icon, keep the frame.
                        Err(_) if self.icons.is_full() => continue,
                        Err(error) => return Err(error),
                    };
                    if self.icons.is_svg(icon.as_ref()) {
                        // The Chrome 1x/2x device-origin probe snaps SVG origins
                        // in CSS pixels, before the device transform. Place the
                        // target-size texels once, without fractional filtering.
                        item.rect[0] = (rect.x + 0.5).floor() * scale;
                        item.rect[1] = (rect.y + 0.5).floor() * scale;
                        item.rect[2..].copy_from_slice(&item.uv[2..]);
                    }
                    instances.push(item);
                }
                Prim::Image {
                    rect,
                    image,
                    radius,
                } => {
                    if self.icons.is_refused(image.as_ref()) {
                        continue;
                    }
                    let uv = self.icons.image(
                        image.as_ref(),
                        [rect.w * scale, rect.h * scale],
                        scale,
                    )?;
                    let mut item = make(*rect, Color::WHITE, 3.0, clip);
                    item.uv = uv;
                    item.radii = [radius * scale; 4];
                    instances.push(item);
                }
            }
        }
        #[cfg(test)]
        probe(1, probe_start);
        self.draw_instances(
            instances,
            glyph_instances,
            ChromeTarget {
                width,
                height,
                scale,
                view: target,
                format,
            },
            encoder,
            load,
        )
    }
    fn draw_instances(
        &mut self,
        mut instances: Vec<pipeline::Instance>,
        glyph_instances: Vec<(usize, u64, [f32; 2])>,
        target: ChromeTarget<'_>,
        encoder: &mut wgpu::CommandEncoder,
        load: wgpu::LoadOp<wgpu::Color>,
    ) -> Result<()> {
        let ChromeTarget {
            width,
            height,
            scale,
            view: target,
            format,
        } = target;
        self.glyph_reset_pending |= self.text.finish(
            &glyph_instances
                .iter()
                .map(|(_, id, _)| *id)
                .collect::<Vec<_>>(),
        )?;
        for (index, id, offset) in glyph_instances {
            let rect = self.text.rect(id)?;
            let item = &mut instances[index];
            item.uv = [
                f32::from(rect.x) + offset[0],
                f32::from(rect.y) + offset[1],
                item.rect[2],
                item.rect[3],
            ];
        }
        if instances.is_empty() {
            if let wgpu::LoadOp::Clear(color) = load {
                clear(target, color, encoder);
            }
            return Ok(());
        }
        if instances.len() > 65_536 {
            return Err("chrome instance budget exceeded".into());
        }
        #[cfg(test)]
        FLAT_BATCHES.with(|c| c.set(c.get() + 1));
        #[cfg(test)]
        let probe_sync = std::time::Instant::now();
        self.sync_glyph_atlases();
        #[cfg(test)]
        probe(0, probe_sync);
        for [x, y, width, height] in self.icons.dirty.drain(..) {
            let start = ((y * self.icons.size + x) * 4) as usize;
            let end = start + (((height - 1) * self.icons.size + width) * 4) as usize;
            self.context.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.icon_gpu.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &self.icons.pixels[start..end],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.icons.size * 4),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            self.icon_gpu.writes += 1;
            self.icon_gpu.bytes += u64::from(width) * u64::from(height) * 4;
        }
        let device = &self.context.device;
        let gamma_format = format.remove_srgb_suffix();
        self.pipelines
            .entry(gamma_format)
            .or_insert_with(|| pipeline::create(device, gamma_format));
        let gamma_view = target.texture().create_view(&wgpu::TextureViewDescriptor {
            format: Some(gamma_format),
            ..Default::default()
        });
        let uniform = self.compositor.arenas.uniform(
            &self.context,
            bytemuck::cast_slice(&[width as f32, height as f32, scale, 0.0]),
        );
        let items = self
            .compositor
            .arenas
            .storage(&self.context, bytemuck::cast_slice(&instances));
        let mask = &self
            .glyph_gpu
            .as_ref()
            .expect("synchronized glyph atlas")
            .view;
        let icons = &self.icon_gpu.view;
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("chrome bindings"),
            layout: &self.pipelines[&gamma_format].get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: items.binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(mask),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(icons),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(
                        &self
                            .color_glyph_gpu
                            .as_ref()
                            .expect("synchronized color glyph atlas")
                            .view,
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.image_sampler),
                },
            ],
        });
        // Chrome's grayscale CSS text, like its chrome fills, uses source-over
        // in sRGB. One UNORM pass also stores the right premultiplied values
        // inside an isolated group; no backdrop-dependent alpha remap is used.
        crate::passes::count(crate::passes::Kind::Flat);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("CSS gamma chrome and text"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &gamma_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipelines[&gamma_format]);
        pass.set_bind_group(0, &bindings, &[]);
        pass.draw(0..6, 0..instances.len() as u32);
        drop(pass);
        Ok(())
    }
    fn sync_glyph_atlases(&mut self) {
        let (atlas, dirty) = self.text.upload();
        atlas_gpu::sync_glyphs(
            &mut self.glyph_gpu,
            &self.context.device,
            &self.context.queue,
            atlas,
            dirty,
            self.glyph_reset_pending,
        );
        let (atlas, dirty) = self.text.upload_color();
        atlas_gpu::sync_glyphs(
            &mut self.color_glyph_gpu,
            &self.context.device,
            &self.context.queue,
            atlas,
            dirty,
            self.glyph_reset_pending,
        );
        self.glyph_reset_pending = false;
    }
    /// Upload/draw worker-prepared coverage using the shared cache and compositor.
    pub fn draw_prepared_path(
        &mut self,
        path: &PreparedPath,
        target: ChromeTarget<'_>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<()> {
        let Some(part) = self.text.prepared_path(path)? else {
            return Ok(());
        };
        let [x, y] = part.offset.map(|n| n as f32);
        let [w, h] = part.size.map(|n| n as f32);
        let item = pipeline::Instance {
            rect: [x, y, w, h],
            fill: [1.; 4],
            params: [6., 0., 0., 0.],
            clip: path.clip(),
            ..Default::default()
        };
        self.draw_instances(
            vec![item],
            vec![(0, part.id, [0.; 2])],
            target,
            encoder,
            wgpu::LoadOp::Load,
        )
    }
    /// Affine placement reuses native premultiplied sRGB image sampling and its
    /// integrated minification cache. Bitmap custody/decoding stays with workers.
    pub fn draw_image_affine(
        &mut self,
        key: &str,
        size: [u32; 2],
        transform: bbt_ui_model::draw::Affine,
        target: ChromeTarget<'_>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<()> {
        transform.validate()?;
        let [a, b, c, d, e, f] = transform.0.map(|n| n * target.scale);
        if a * d - b * c == 0. {
            return Ok(());
        }
        if self.icons.is_refused(key) {
            return Ok(());
        }
        let rect = [0., 0., size[0] as f32, size[1] as f32];
        let uv = self.icons.image(
            key,
            [
                (a * a + b * b).sqrt() * rect[2],
                (c * c + d * d).sqrt() * rect[3],
            ],
            1.,
        )?;
        let item = pipeline::Instance {
            rect,
            uv,
            fill: [1.; 4],
            params: [7., 0., 0., 0.],
            stroke: [a, b, c, d],
            radii: [e, f, 0., 0.],
            clip: [0., 0., target.width as f32, target.height as f32],
            ..Default::default()
        };
        self.draw_instances(vec![item], vec![], target, encoder, wgpu::LoadOp::Load)
    }
    /// Paint a verified face through the shared glyph cache and instance pass.
    pub fn draw_face_text(
        &mut self,
        text: &text::FaceText<'_>,
        target: ChromeTarget<'_>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<()> {
        if text.value.is_empty() {
            return Ok(());
        }
        let physical = text::FaceText {
            transform: bbt_ui_model::draw::Affine(text.transform.0.map(|n| n * target.scale)),
            ..*text
        };
        let line = self.text.face_line(&physical)?;
        let mut instances = Vec::new();
        let mut glyphs = Vec::new();
        for part in &line.parts {
            let [x, y] = part.offset.map(|n| n as f32);
            let [w, h] = part.size.map(|n| n as f32);
            if x >= target.width as f32 || y >= target.height as f32 || x + w <= 0. || y + h <= 0. {
                continue;
            }
            let (fill, kind) = if part.format == crate::text::Format::Bgra {
                ([1., 1., 1., text.color.0[3]], 6.)
            } else {
                (text.color.0, 2.)
            };
            glyphs.push((instances.len(), part.id, [0.; 2]));
            instances.push(pipeline::Instance {
                rect: [x, y, w, h],
                fill,
                params: [kind, 0., 0., 0.],
                clip: [0., 0., target.width as f32, target.height as f32],
                ..Default::default()
            });
        }
        self.draw_instances(instances, glyphs, target, encoder, wgpu::LoadOp::Load)
    }
    pub fn render_to_rgba(
        &mut self,
        list: &DrawList,
        width: u32,
        height: u32,
        scale: f32,
    ) -> Result<Vec<u8>> {
        self.render_to_rgba_with(width, height, scale, |renderer, target, encoder| {
            renderer.draw(list, target, encoder)
        })
    }
    /// Reuse the existing bounded offscreen target/submission/readback boundary
    /// for a retained consumer that paints more than a flat draw list.
    pub fn render_to_rgba_with(
        &mut self,
        width: u32,
        height: u32,
        scale: f32,
        paint: impl FnOnce(&mut Self, ChromeTarget<'_>, &mut wgpu::CommandEncoder) -> Result<()>,
    ) -> Result<Vec<u8>> {
        let format = wgpu::TextureFormat::Rgba8Unorm;
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            return Err("invalid chrome target size".into());
        }
        let texture = self
            .context
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("chrome headless"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[format.add_srgb_suffix()],
            });
        let view = texture.create_view(&Default::default());
        self.begin_frame();
        let mut encoder = self
            .context
            .device
            .create_command_encoder(&Default::default());
        let painted = paint(
            self,
            ChromeTarget {
                width,
                height,
                scale,
                view: &view,
                format,
            },
            &mut encoder,
        );
        self.flush();
        painted?;
        self.readback(&texture, encoder, width, height)
    }
    #[allow(
        clippy::disallowed_methods,
        reason = "headless/offline capture; the app UI thread uses with_context and bbt-rt capture"
    )]
    fn readback(
        &self,
        texture: &wgpu::Texture,
        mut encoder: wgpu::CommandEncoder,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>> {
        let stride = (width * 4).div_ceil(256) * 256;
        let buffer = self.context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("chrome readback"),
            size: u64::from(stride) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let index = self.context.queue.submit([encoder.finish()]);
        let (tx, rx) = mpsc::sync_channel(1);
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(index),
                timeout: Some(Duration::from_secs(20)),
            })
            .map_err(|e| RenderError(e.to_string()))?;
        rx.recv_timeout(Duration::from_secs(20))
            .map_err(|e| RenderError(e.to_string()))?
            .map_err(|e| RenderError(e.to_string()))?;
        let mapped = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|e| RenderError(e.to_string()))?;
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for row in mapped.chunks(stride as usize).take(height as usize) {
            rgba.extend_from_slice(&row[..(width * 4) as usize]);
        }
        drop(mapped);
        buffer.unmap();
        Ok(rgba)
    }
}

/// Largest device-pixel extent a path takes through the mask atlas: icon
/// sized. A larger path is rasterized on the CPU per distinct placement,
/// which is the analytic pass's job.
const ATLAS_PATH_MAX: f32 = 256.;

/// A path as flat atlas instances (fill, then stroke), or itself when it is
/// too large for a mask. An empty fill or a zero-width stroke emits nothing.
fn atlas_path(primitive: &Prim, device_scale: f32) -> Vec<Prim> {
    let Prim::Path {
        origin,
        scale,
        points,
        stroke,
        color,
        fill,
    } = primitive
    else {
        return vec![primitive.clone()];
    };
    let mut lo = [f32::INFINITY; 2];
    let mut hi = [f32::NEG_INFINITY; 2];
    let mut see = |p: [f32; 2]| {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    };
    for command in points.iter() {
        match *command {
            PathCommand::Move(p) | PathCommand::Line(p) => see(p),
            PathCommand::Cubic(ps) => ps.into_iter().for_each(&mut see),
            PathCommand::Close => {}
        }
    }
    let s = scale * device_scale;
    let pad = stroke.width * s * 2. + 2.;
    let extent = [
        (hi[0] - lo[0]) * s + pad * 2.,
        (hi[1] - lo[1]) * s + pad * 2.,
    ];
    if points.is_empty()
        || !s.is_finite()
        || s <= 0.
        || extent.iter().any(|v| !v.is_finite() || *v > ATLAS_PATH_MAX)
    {
        return vec![primitive.clone()];
    }
    let shadow = |color: Color, filled: bool| Prim::PathShadow {
        origin: *origin,
        scale: *scale,
        points: points.clone(),
        stroke: if filled {
            PathStroke {
                width: 0.,
                ..stroke.clone()
            }
        } else {
            stroke.clone()
        },
        filled,
        shadow: TextShadow {
            color,
            blur_radius: 0.,
            offset: [0.; 2],
        },
    };
    let mut out = Vec::with_capacity(2);
    if let Some(fill) = fill {
        out.push(shadow(*fill, true));
    }
    if stroke.width > 0. {
        out.push(shadow(*color, false));
    }
    out
}

/// A device-pixel x snapped to the nearest quarter pixel, as the integer-plus-
/// phase pair the glyph cache keys on. 0.875 and above rounds into the next
/// pixel with phase 0, so a line never carries a phase of 1.
fn quarter_phase(x: f32) -> (f32, f32) {
    let snapped = (x * 4.).round() / 4.;
    (snapped, snapped.rem_euclid(1.))
}

#[cfg(test)]
thread_local! {
    /// validate, instance build, glyph finish+resolve, upload+pass (seconds).
    static PROBES: std::cell::Cell<[f64; 7]> = const { std::cell::Cell::new([0.; 7]) };
}
#[cfg(test)]
fn probe(slot: usize, start: std::time::Instant) {
    PROBES.with(|p| {
        let mut v = p.get();
        v[slot] += start.elapsed().as_secs_f64();
        p.set(v);
    });
}
#[cfg(test)]
thread_local! {
    static FLAT_BATCHES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
struct ProbeGuard(usize, std::time::Instant);
#[cfg(test)]
impl Drop for ProbeGuard {
    fn drop(&mut self) {
        probe(self.0, self.1);
    }
}
#[cfg(test)]
fn take_probes() -> [f64; 7] {
    PROBES.with(|p| p.replace([0.; 7]))
}

fn clear(view: &wgpu::TextureView, color: wgpu::Color, encoder: &mut wgpu::CommandEncoder) {
    crate::passes::count(crate::passes::Kind::Clear);
    let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("chrome group clear"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(color),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    });
}
fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    size: u32,
    pixels: &[u8],
    format: wgpu::TextureFormat,
    bpp: u32,
) -> wgpu::Texture {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("chrome atlas"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size * bpp),
            rows_per_image: Some(size),
        },
        wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
    );
    texture
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn an_unflushed_frame_fails_at_the_next_begin_frame() {
        let mut renderer = ChromeRenderer::new(vec![]).unwrap();
        renderer.begin_frame();
        let _slice = renderer
            .compositor
            .arenas
            .uniform(&renderer.context, &[0; 16]);
        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            renderer.begin_frame();
        }));
        renderer.flush();
        assert!(failure.is_err());
    }
    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn an_unflushed_frame_fails_when_its_owner_drops() {
        let mut renderer = ChromeRenderer::new(vec![]).unwrap();
        renderer.begin_frame();
        let _slice = renderer
            .compositor
            .arenas
            .storage(&renderer.context, &[0; 16]);
        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(renderer)));
        assert!(failure.is_err());
    }
    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn arena_slices_match_per_draw_buffers_across_many_draws_and_mid_frame_growth() {
        use bbt_ui_model::draw::{PathCommand, PathStroke};
        let mut list = DrawList::default();
        for i in 0..400 {
            let (x, y) = ((i % 40) as f32 * 6., (i / 40) as f32 * 6.);
            let c = Color([
                (i % 7) as f32 / 7.,
                (i % 11) as f32 / 11.,
                (i % 13) as f32 / 13.,
                1.,
            ]);
            list.rect(Rect::new(x, y, 4., 4.), 1., c);
            // A group ends the flat batch, so every rect is its own draw: 800 draws, each
            // with its own uniform and instance (or clip) slice, in one submission.
            let mut inner = DrawList::default();
            inner.push(Prim::Path {
                origin: [x + 1., y + 1.],
                scale: 1.,
                points: std::sync::Arc::from([
                    PathCommand::Move([0., 0.]),
                    PathCommand::Line([3., 3.]),
                ]),
                stroke: PathStroke::default(),
                color: Color([c.0[2], c.0[0], c.0[1], 1.]),
                fill: None,
            });
            list.push(Prim::Group {
                primitives: inner.primitives,
                opacity: 1.,
                saturation: 1.,
                mask: None,
            });
        }
        let mut fallback = ChromeRenderer::new(vec![]).unwrap();
        fallback.compositor.arenas.fallback_only();
        let expected = fallback.render_to_rgba(&list, 240, 64, 1.).unwrap();
        assert_eq!(
            fallback.compositor.arenas.capacity(),
            [0, 0],
            "per-draw buffers only"
        );
        let mut arenas = ChromeRenderer::new(vec![]).unwrap();
        assert_eq!(arenas.render_to_rgba(&list, 240, 64, 1.).unwrap(), expected);
        let grown = arenas.compositor.arenas.capacity();
        assert!(
            grown.iter().all(|&c| c > 64 * 1024),
            "the frame outgrew both first arenas mid-frame: {grown:?}"
        );
        // Growth may settle over two frames (a group's composite uniform lands
        // after its layer); from then on each frame rewinds into the same
        // arenas and still matches.
        assert_eq!(arenas.render_to_rgba(&list, 240, 64, 1.).unwrap(), expected);
        let settled = arenas.compositor.arenas.capacity();
        assert!(settled.iter().zip(&grown).all(|(s, g)| s >= g));
        assert_eq!(arenas.render_to_rgba(&list, 240, 64, 1.).unwrap(), expected);
        assert_eq!(arenas.compositor.arenas.capacity(), settled);
    }
    // keeps: spec renderer §4.4 — a glyph has at most four horizontal masks
    #[test]
    fn text_within_a_quarter_pixel_shares_masks_and_the_next_quarter_adds_one_set() {
        assert_eq!(quarter_phase(10.0), (10.0, 0.0));
        assert_eq!(quarter_phase(10.1), (10.0, 0.0));
        assert_eq!(quarter_phase(10.13), (10.25, 0.25));
        assert_eq!(quarter_phase(10.9), (11.0, 0.0));
        let mut renderer = ChromeRenderer::new(vec![]).unwrap();
        let draw = |renderer: &mut ChromeRenderer, x: f32| {
            let mut list = DrawList::default();
            list.rect(Rect::new(0., 0., 96., 24.), 0., Color::WHITE);
            list.text(
                Rect::new(x, 4., 80., 16.),
                "quarter",
                bbt_ui_model::draw::TextStyle::default(),
                Color::BLACK,
            );
            renderer.render_to_rgba(&list, 96, 24, 1.).unwrap();
            renderer.text.stats().misses
        };
        let first = draw(&mut renderer, 10.0);
        assert!(first > 0);
        assert_eq!(
            draw(&mut renderer, 10.05),
            first,
            "same quarter: no new masks"
        );
        assert_eq!(draw(&mut renderer, 10.1), first);
        let second = draw(&mut renderer, 10.3);
        assert!(second > first, "next quarter: a new mask set");
        let per_phase = second - first;
        assert_eq!(draw(&mut renderer, 10.32), second);
        for x in [10.55, 10.8, 11.0, 11.25, 11.5, 11.75, 12.1] {
            draw(&mut renderer, x);
        }
        let total = renderer.text.stats().misses;
        assert!(
            total <= first * 4 && total >= first + per_phase * 2,
            "four phases cover every placement: {total} misses, {first} per full set"
        );
    }
    /// cargo nextest run -p bboxy450-render --lib -E 'test(bench_sidebar_frame)' --run-ignored all --no-capture
    #[test]
    #[ignore = "timing probe, prints per-frame cost of an overlay-sized draw list"]
    fn bench_sidebar_frame() {
        use std::time::Instant;
        let mut renderer = ChromeRenderer::new(vec![]).unwrap();
        let mut list = DrawList::default();
        list.rect(Rect::new(0., 0., 480., 1000.), 0., Color::WHITE);
        let words = [
            "the", "and", "a", "is", "in", "with", "to", "for", "it", "or", "render", "frame",
        ];
        let style = bbt_ui_model::draw::TextStyle::default();
        let tri = std::sync::Arc::<[PathCommand]>::from([
            PathCommand::Move([2., 2.]),
            PathCommand::Line([14., 2.]),
            PathCommand::Line([8., 14.]),
            PathCommand::Line([2., 2.]),
        ]);
        for line in 0..200 {
            let y = 4. + line as f32 * 18.;
            if line % 5 == 0 {
                list.push(Prim::Path {
                    origin: [2., y],
                    scale: 1.,
                    points: tri.clone(),
                    stroke: PathStroke::default(),
                    color: Color::BLACK,
                    fill: Some(Color([0., 0., 1., 1.])),
                });
            }
            let mut x = 24.;
            for w in 0..60 {
                let word = words[(line * 7 + w) % words.len()];
                list.text(Rect::new(x, y, 60., 16.), word, style, Color::BLACK);
                x += 7.;
            }
        }
        let mut t = Vec::new();
        let _ = take_probes();
        for _ in 0..10 {
            let at = Instant::now();
            renderer.render_to_rgba(&list, 480, 1000, 2.).unwrap();
            t.push(at.elapsed().as_secs_f64() * 1000.);
        }
        // The app's cost: encode into a retained target, no readback.
        let texture = renderer
            .context
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("bench target"),
                size: wgpu::Extent3d {
                    width: 960,
                    height: 2000,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[wgpu::TextureFormat::Rgba8UnormSrgb],
            });
        let view = texture.create_view(&Default::default());
        let _ = take_probes();
        let mut encode = Vec::new();
        for _ in 0..10 {
            let at = Instant::now();
            renderer.begin_frame();
            let mut encoder = renderer
                .context
                .device
                .create_command_encoder(&Default::default());
            let t_begin = at.elapsed().as_secs_f64() * 1000.;
            renderer
                .draw(
                    &list,
                    ChromeTarget {
                        width: 960,
                        height: 2000,
                        scale: 2.,
                        view: &view,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                    },
                    &mut encoder,
                )
                .unwrap();
            let t_draw = at.elapsed().as_secs_f64() * 1000. - t_begin;
            renderer.flush();
            let t_flush = at.elapsed().as_secs_f64() * 1000. - t_begin - t_draw;
            renderer.context.queue.submit([encoder.finish()]);
            let total = at.elapsed().as_secs_f64() * 1000.;
            encode.push([total, t_begin, t_draw, t_flush]);
        }
        let outer = take_probes().map(|v| (v * 100.).round() / 10.);
        eprintln!(
            "bench_sidebar_frame: encode-only per frame [total, begin, draw, flush] ms = {:?}; probes per frame ms: top-validate={} glyph-sync={} rewrite={} batch-loop={} flat-build={} groups={} upload+pass={}; flat batches/frame={}",
            encode
                .iter()
                .map(|v| v.map(|x| (x * 10.).round() / 10.))
                .collect::<Vec<_>>(),
            outer[4],
            outer[0],
            outer[5],
            outer[6],
            outer[1],
            outer[2],
            outer[3],
            FLAT_BATCHES.with(|c| c.replace(0)) / 10
        );
        eprintln!(
            "bench_sidebar_frame: encode-only frames ms = {:?}",
            encode
                .iter()
                .map(|v| (v[0] * 10.).round() / 10.)
                .collect::<Vec<_>>()
        );
        let probes = take_probes().map(|v| (v * 100.).round() / 10.);
        let s = renderer.text.stats();
        eprintln!(
            "bench_sidebar_frame: {} prims ({} B each); frames ms = {:?}; per-frame ms flat: validate={} build={} glyphs={} upload+pass={}; outer: validate={} rewrite={}; misses={} hits={} plan_hits={} plan_misses={}",
            list.primitives.len(),
            std::mem::size_of::<Prim>(),
            t.iter()
                .map(|v| (v * 10.).round() / 10.)
                .collect::<Vec<_>>(),
            probes[0],
            probes[1],
            probes[2],
            probes[3],
            probes[4],
            probes[5],
            s.misses,
            s.hits,
            s.line_plan_hits,
            s.line_plan_misses
        );
    }
    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn svg_origins_follow_measured_css_half_up_ties_at_both_device_scales() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="white"/></svg>"#;
        let mut renderer =
            ChromeRenderer::new(icons::Assets::with_svgs(vec![], &[("circle", svg)])).unwrap();
        for scale in [1., 2.] {
            for (origin, snapped) in [
                (-1.5, -1.),
                (-0.5, 0.),
                (-0.25, 0.),
                (0., 0.),
                (0.25, 0.),
                (0.5, 1.),
                (0.75, 1.),
            ] {
                let draw = |x| {
                    let mut list = DrawList::default();
                    list.push(Prim::Icon {
                        rect: Rect::new(x, 2., 16., 16.),
                        icon: "circle".into(),
                        color: Color::WHITE,
                    });
                    list
                };
                let extent = (24. * scale) as u32;
                let actual = renderer
                    .render_to_rgba(&draw(origin), extent, extent, scale)
                    .unwrap();
                let expected = renderer
                    .render_to_rgba(&draw(snapped), extent, extent, scale)
                    .unwrap();
                assert_eq!(
                    actual, expected,
                    "CSS origin {origin}, device scale {scale}"
                );
            }
        }
    }
    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn svg_device_rasters_upload_once_and_survive_isolated_passes_and_scale_changes() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="white"/></svg>"#;
        let mut renderer =
            ChromeRenderer::new(icons::Assets::with_svgs(vec![], &[("circle", svg)])).unwrap();
        let mut list = DrawList::default();
        list.push(Prim::Group {
            primitives: vec![Prim::Icon {
                rect: Rect::new(2., 2., 14., 14.),
                icon: "circle".into(),
                color: Color::WHITE,
            }],
            opacity: 0.7,
            saturation: 0.4,
            mask: None,
        });
        let first = renderer.render_to_rgba(&list, 20, 20, 1.).unwrap();
        let writes = renderer.icon_gpu.writes;
        let bytes = renderer.icon_gpu.bytes;
        assert_eq!(writes, 2, "one initial texture and one 14px raster upload");
        assert_eq!(bytes, 2048 * 2048 * 4 + 14 * 14 * 4);
        assert_eq!(first, renderer.render_to_rgba(&list, 20, 20, 1.).unwrap());
        assert_eq!(renderer.icon_gpu.writes, writes);
        assert_eq!(renderer.icon_gpu.bytes, bytes);
        renderer.render_to_rgba(&list, 40, 40, 2.).unwrap();
        assert_eq!(renderer.icon_gpu.writes, writes + 1);
        assert_eq!(renderer.icon_gpu.bytes, bytes + 28 * 28 * 4);
        assert_eq!(first, renderer.render_to_rgba(&list, 20, 20, 1.).unwrap());
        assert_eq!(renderer.icon_gpu.writes, writes + 1);
    }
    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn immutable_icons_and_warm_glyphs_are_shared_across_isolated_passes() {
        use bbt_ui_model::draw::{TextStyle, TypeScale};
        let image = || icons::Image {
            name: "test".into(),
            width: 2,
            height: 2,
            rgba: vec![
                255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 255, 255, 0, 255,
            ],
        };
        let mut cached = ChromeRenderer::new(vec![image()]).unwrap();
        let mut label = DrawList::default();
        label.text(
            Rect::new(4., 4., 140., 24.),
            "persistent atlas",
            TextStyle {
                scale: TypeScale::Custom(13.),
                ..Default::default()
            },
            Color::WHITE,
        );
        label.push(Prim::Image {
            rect: Rect::new(160., 4., 24., 24.),
            image: "test".into(),
            radius: 3.,
        });
        let mut list = DrawList::default();
        list.rect(
            Rect::new(0., 0., 220., 60.),
            0.,
            Color([0.1, 0.05, 0.2, 1.]),
        );
        list.push(Prim::Group {
            primitives: label.primitives,
            opacity: 0.7,
            saturation: 0.4,
            mask: None,
        });
        let first = cached.render_to_rgba(&list, 220, 60, 1.).unwrap();
        let writes = cached.glyph_gpu.as_ref().unwrap().writes;
        let bytes = cached.glyph_gpu.as_ref().unwrap().bytes;
        let second = cached.render_to_rgba(&list, 220, 60, 1.).unwrap();
        assert_eq!(first, second);
        assert_eq!(cached.icon_gpu.writes, 1);
        assert_eq!(cached.icon_gpu.bytes, 2048 * 2048 * 4);
        assert_eq!(cached.glyph_gpu.as_ref().unwrap().writes, writes);
        assert_eq!(cached.glyph_gpu.as_ref().unwrap().bytes, bytes);
        let mut fresh = ChromeRenderer::new(vec![image()]).unwrap();
        assert_eq!(second, fresh.render_to_rgba(&list, 220, 60, 1.).unwrap());
    }
    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn glyph_dirty_writes_and_growth_keep_earlier_texture_coordinates_correct() {
        use bbt_ui_model::draw::{TextStyle, TypeScale};
        let mut cached = ChromeRenderer::new(vec![]).unwrap();
        cached.text = text_cache::Cache::with_limits(32, 1024, 32 * 1024 * 1024, 32_768).unwrap();
        let style = TextStyle {
            scale: TypeScale::Custom(10.),
            ..Default::default()
        };
        let mut scene = DrawList::default();
        scene.rect(Rect::new(0., 0., 256., 80.), 0., Color::BLACK);
        scene.text(Rect::new(2., 2., 20., 20.), "A", style, Color::WHITE);
        let first = cached.render_to_rgba(&scene, 256, 80, 1.).unwrap();
        let generation = cached.glyph_gpu.as_ref().unwrap().generation;
        let bytes = cached.glyph_gpu.as_ref().unwrap().bytes;
        scene.text(Rect::new(26., 2., 20., 20.), "B", style, Color::WHITE);
        cached.render_to_rgba(&scene, 256, 80, 1.).unwrap();
        assert_eq!(cached.glyph_gpu.as_ref().unwrap().generation, generation);
        assert_eq!(cached.glyph_gpu.as_ref().unwrap().writes, 2);
        assert!(cached.glyph_gpu.as_ref().unwrap().bytes - bytes < 32 * 32);
        scene.text(
            Rect::new(2., 30., 250., 20.),
            "glyph coordinates survive a larger atlas",
            style,
            Color::WHITE,
        );
        let grown = cached.render_to_rgba(&scene, 256, 80, 1.).unwrap();
        assert_eq!(
            cached.glyph_gpu.as_ref().unwrap().generation,
            generation + 1
        );
        assert!(cached.text.upload().1.is_empty());
        for y in 0..22 {
            let at = y * 256 * 4;
            assert_eq!(&first[at..at + 22 * 4], &grown[at..at + 22 * 4]);
        }
        let mut fresh = ChromeRenderer::new(vec![]).unwrap();
        assert_eq!(grown, fresh.render_to_rgba(&scene, 256, 80, 1.).unwrap());
        let writes = cached.glyph_gpu.as_ref().unwrap().writes;
        assert_eq!(grown, cached.render_to_rgba(&scene, 256, 80, 1.).unwrap());
        assert_eq!(writes, cached.glyph_gpu.as_ref().unwrap().writes);
    }
    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn growth_in_a_later_group_preserves_the_earlier_encoded_texture() {
        use bbt_ui_model::draw::{TextStyle, TypeScale};
        let mut cached = ChromeRenderer::new(vec![]).unwrap();
        cached.text = text_cache::Cache::with_limits(32, 1024, 32 * 1024 * 1024, 32_768).unwrap();
        let style = TextStyle {
            scale: TypeScale::Custom(10.),
            ..Default::default()
        };
        let mut list = DrawList::default();
        list.rect(Rect::new(0., 0., 256., 80.), 0., Color::BLACK);
        list.text(Rect::new(2., 2., 20., 20.), "A", style, Color::WHITE);
        let mut later = DrawList::default();
        later.text(
            Rect::new(2., 30., 250., 20.),
            "later group grows the texture",
            style,
            Color::WHITE,
        );
        list.push(Prim::Group {
            primitives: later.primitives,
            opacity: 0.6,
            saturation: 1.,
            mask: None,
        });
        let pixels = cached.render_to_rgba(&list, 256, 80, 1.).unwrap();
        assert_eq!(cached.glyph_gpu.as_ref().unwrap().generation, 2);
        let mut fresh = ChromeRenderer::new(vec![]).unwrap();
        assert_eq!(pixels, fresh.render_to_rgba(&list, 256, 80, 1.).unwrap());
    }
    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn lru_repack_in_later_groups_preserves_prior_gpu_generations() {
        use bbt_ui_model::draw::{TextStyle, TypeScale};
        let mut cached = ChromeRenderer::new(vec![]).unwrap();
        cached.text = text_cache::Cache::with_limits(64, 64, 4096, 6).unwrap();
        let style = TextStyle {
            scale: TypeScale::Custom(10.),
            ..Default::default()
        };
        let mut list = DrawList::default();
        list.rect(Rect::new(0., 0., 128., 160.), 0., Color::BLACK);
        for (i, word) in ["ABCD", "EFGH", "IJKL", "MNOP", "QRST", "UVWX", "YZ01"]
            .iter()
            .enumerate()
        {
            let mut group = DrawList::default();
            group.text(
                Rect::new(2., 2. + i as f32 * 20., 120., 18.),
                *word,
                style,
                Color::WHITE,
            );
            list.push(Prim::Group {
                primitives: group.primitives,
                opacity: 0.6,
                saturation: 0.8,
                mask: None,
            });
        }
        let actual = cached.render_to_rgba(&list, 128, 160, 1.).unwrap();
        assert!(cached.text.stats().evictions > 0);
        assert!(cached.text.stats().rebuilds > 0);
        assert!(cached.glyph_gpu.as_ref().unwrap().generation > 1);
        let mut fresh = ChromeRenderer::new(vec![]).unwrap();
        assert_eq!(actual, fresh.render_to_rgba(&list, 128, 160, 1.).unwrap());
        assert_eq!(actual, cached.render_to_rgba(&list, 128, 160, 1.).unwrap());
    }
    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn empty_clipped_pass_retains_a_pending_gpu_reset_after_eviction() {
        use bbt_ui_model::draw::{TextStyle, TypeScale};
        let mut renderer = ChromeRenderer::new(vec![]).unwrap();
        renderer.text = text_cache::Cache::with_limits(64, 64, 4096, 6).unwrap();
        let style = TextStyle {
            scale: TypeScale::Custom(10.),
            ..Default::default()
        };
        let mut visible = DrawList::default();
        visible.text(Rect::new(2., 2., 60., 18.), "ABCD", style, Color::WHITE);
        let expected = renderer.render_to_rgba(&visible, 64, 24, 1.).unwrap();
        let generation = renderer.glyph_gpu.as_ref().unwrap().generation;
        let mut hidden = DrawList::default();
        hidden.text(
            Rect::new(2., 40., 250., 18.),
            "EFGHIJKLMNOPQRSTUVWXYZ",
            style,
            Color::WHITE,
        );
        assert!(
            renderer
                .render_to_rgba(&hidden, 64, 24, 1.)
                .unwrap()
                .iter()
                .all(|v| *v == 0)
        );
        assert!(renderer.glyph_reset_pending);
        assert_eq!(generation, renderer.glyph_gpu.as_ref().unwrap().generation);
        assert_eq!(
            expected,
            renderer.render_to_rgba(&visible, 64, 24, 1.).unwrap()
        );
        assert_eq!(
            generation + 1,
            renderer.glyph_gpu.as_ref().unwrap().generation
        );
        assert!(!renderer.glyph_reset_pending);
    }
    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn colored_text_uses_css_source_over_with_opaque_and_transparent_backdrops() {
        use bbt_ui_model::draw::{TextStyle, TypeScale};
        let mut renderer = ChromeRenderer::new(vec![]).unwrap();
        let style = TextStyle {
            scale: TypeScale::Custom(13.),
            ..Default::default()
        };
        for origin_x in [2.125f32, 2.25] {
            let mask = text::rasterize_at(
                "Hamburgefonts AV",
                style,
                None,
                1.,
                quarter_phase(origin_x).1,
            )
            .unwrap();
            let foreground = Color([0.18, 0.42, 0.93, 0.8]);
            for background in [
                Color::WHITE,
                Color([0.1, 0.06, 0.2, 0.4]),
                Color::TRANSPARENT,
            ] {
                for opacity in [1., 0.6] {
                    let mut glyphs = DrawList::default();
                    glyphs.text(
                        Rect::new(
                            origin_x,
                            2. - (style.pixels() * 1.4 - mask.height as f32) * 0.5,
                            200.,
                            30.,
                        ),
                        "Hamburgefonts AV",
                        style,
                        foreground,
                    );
                    let mut list = DrawList::default();
                    list.rect(Rect::new(0., 0., 256., 48.), 0., background);
                    if opacity == 1. {
                        // Exercise the ordinary opaque-backdrop path as well as
                        // the isolated group below. Empty-layer text alone cannot
                        // expose a backdrop-dependent luminance correction.
                        list.primitives.extend(glyphs.primitives);
                    } else {
                        list.push(Prim::Group {
                            primitives: glyphs.primitives,
                            opacity,
                            saturation: 1.,
                            mask: None,
                        });
                    }
                    let pixels = renderer.render_to_rgba(&list, 256, 48, 1.).unwrap();
                    for (i, coverage) in mask.mask.iter().enumerate() {
                        let x = i % mask.width as usize;
                        let y = i / mask.width as usize + 2;
                        let a = f32::from(*coverage) / 255. * foreground.0[3] * opacity;
                        let at = (y * 256 + x) * 4;
                        for channel in 0..4 {
                            let expected = if channel == 3 {
                                a + background.0[3] * (1. - a)
                            } else {
                                foreground.0[channel] * a
                                    + background.0[channel] * background.0[3] * (1. - a)
                            };
                            assert!(
                                (f32::from(pixels[at + channel]) - expected * 255.).abs() <= 2.,
                                "CSS source-over at {x},{y}, channel {channel}: {} vs {}",
                                pixels[at + channel],
                                expected * 255.
                            );
                        }
                    }
                }
            }
        }
    }
    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn minified_bitmap_uses_integrated_texels_in_gpu_readback() {
        let mut renderer = ChromeRenderer::new(vec![icons::Image {
            name: "bars".into(),
            width: 64,
            height: 64,
            rgba: (0..64 * 64)
                .flat_map(|i| {
                    let v = if i % 64 % 3 == 0 { 255 } else { 0 };
                    [v, v, v, 255]
                })
                .collect(),
        }])
        .unwrap();
        let mut list = DrawList::default();
        list.push(Prim::Image {
            rect: Rect::new(4., 4., 8., 8.),
            image: "bars".into(),
            radius: 0.,
        });
        let pixels = renderer.render_to_rgba(&list, 16, 16, 1.).unwrap();
        for y in 0..8 {
            for x in 0..8 {
                let at = (((y + 4) * 16 + x + 4) * 4) as usize;
                let v = if x % 3 == 2 { 64 } else { 96 };
                assert_eq!(&pixels[at..at + 4], &[v, v, v, 255]);
            }
        }
        assert_eq!(pixels, renderer.render_to_rgba(&list, 16, 16, 1.).unwrap());
    }

    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn resolved_text_baseline_places_actual_ink_and_shadow_at_both_device_scales() {
        use bbt_ui_model::draw::{TextShadow, TextStyle, TypeScale};
        let mut renderer = ChromeRenderer::new(vec![]).unwrap();
        for scale in [1_f32, 2.] {
            for size in [10_f32, 11., 12.5, 19.] {
                for mono in [false, true] {
                    let style = TextStyle {
                        scale: TypeScale::Custom(size),
                        mono,
                        ..Default::default()
                    };
                    let metrics = text::measure("Hg", style, None).unwrap();
                    for leading in [1_f32, 1.35, 1.4, 2.] {
                        let height = (size * leading * 64.).floor() / 64.;
                        let y = 20.3125;
                        let baseline = y
                            + metrics.ascent.round()
                            + ((height - metrics.ascent.round() - metrics.descent.round()) * 0.5)
                                .floor();
                        let origin = [6.25, y + (height - size * 1.4) * 0.5];
                        let mut list = DrawList::default();
                        list.push(Prim::Text {
                            origin,
                            baseline: Some(baseline),
                            text: "H".into(),
                            style,
                            max_width: None,
                            color: Color::WHITE,
                        });
                        let width = (64. * scale) as u32;
                        let height = (64. * scale) as u32;
                        let pixels = renderer
                            .render_to_rgba(&list, width, height, scale)
                            .unwrap();
                        // H has a flat baseline, no descender or optical overshoot.
                        // Read actual GPU coverage, independently of layout metadata.
                        let last_ink_row = pixels
                            .chunks_exact(width as usize * 4)
                            .rposition(|row| {
                                row.as_chunks::<4>().0.iter().any(|pixel| pixel[0] > 8)
                            })
                            .unwrap();
                        assert_eq!(
                            last_ink_row as i32,
                            (baseline * scale).round() as i32 - 1,
                            "size {size}, mono {mono}, leading {leading}, scale {scale}"
                        );
                        let warm = renderer.text_cache_stats().coverage;
                        list.primitives[0] = Prim::TextShadow {
                            origin,
                            baseline: Some(baseline),
                            text: "H".into(),
                            style,
                            max_width: None,
                            shadow: TextShadow {
                                color: Color::WHITE,
                                blur_radius: 0.,
                                offset: [0.; 2],
                            },
                        };
                        assert_eq!(
                            pixels,
                            renderer
                                .render_to_rgba(&list, width, height, scale)
                                .unwrap()
                        );
                        let shadow = renderer.text_cache_stats().coverage;
                        assert_eq!(warm.misses, shadow.misses);
                        assert_eq!(warm.shape_misses, shadow.shape_misses);
                    }
                }
            }
        }
    }

    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn text_shadow_uses_cached_glyph_coverage_beneath_translucent_text() {
        use bbt_ui_model::draw::{TextShadow, TextStyle, TypeScale};
        const W: usize = 64;
        const H: usize = 48;
        let mut renderer = ChromeRenderer::new(vec![]).unwrap();
        let style = TextStyle {
            scale: TypeScale::Custom(12.),
            weight: 700,
            mono: true,
            ..Default::default()
        };
        let origin = [20.25, 14.];
        let foreground = Color([0.8, 0.2, 0.5, 0.7]);
        let make = |background: Color, foreground: Color, shadow: Option<TextShadow>| {
            let mut list = DrawList::default();
            list.rect(Rect::new(0., 0., W as f32, H as f32), 0., background);
            if let Some(shadow) = shadow {
                list.push(Prim::TextShadow {
                    origin,
                    baseline: None,
                    text: "?".into(),
                    style,
                    max_width: None,
                    shadow,
                });
            }
            list.push(Prim::Text {
                origin,
                baseline: None,
                text: "?".into(),
                style,
                max_width: None,
                color: foreground,
            });
            list
        };
        let mask_image = renderer
            .render_to_rgba(
                &make(Color::BLACK, Color::WHITE, None),
                W as u32,
                H as u32,
                1.,
            )
            .unwrap();
        let mask: Vec<f64> = mask_image
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| f64::from(p[0]) / 255.)
            .collect();
        // Independent 2-D convolution of the GPU-readback glyph, rather than
        // the production cache's separable blur or a bounding rectangle.
        let blurred = |radius: f64| {
            if radius == 0. {
                return mask.clone();
            }
            let sigma = radius * 0.5;
            let support = (3. * sigma).ceil() as isize;
            let weight = |x: isize| (-0.5 * (x as f64 / sigma).powi(2)).exp();
            let total: f64 = (-support..=support).map(weight).sum();
            let mut out = vec![0.; W * H];
            for y in 0..H {
                for x in 0..W {
                    for dy in -support..=support {
                        for dx in -support..=support {
                            let sx = x as isize + dx;
                            let sy = y as isize + dy;
                            if (0..W as isize).contains(&sx) && (0..H as isize).contains(&sy) {
                                out[y * W + x] +=
                                    mask[sy as usize * W + sx as usize] * weight(dx) * weight(dy)
                                        / (total * total);
                            }
                        }
                    }
                }
            }
            out
        };
        let soft = blurred(6.);
        for background in [Color([0.08, 0.1, 0.15, 1.]), Color([0.95, 0.94, 0.99, 1.])] {
            for (blur_radius, offset) in [(0., [2., 1.]), (6., [0., 0.]), (6., [2., 1.])] {
                let shadow = TextShadow {
                    color: Color([0.9, 0.6, 0.1, 0.65]),
                    blur_radius,
                    offset,
                };
                let pixels = renderer
                    .render_to_rgba(
                        &make(background, foreground, Some(shadow)),
                        W as u32,
                        H as u32,
                        1.,
                    )
                    .unwrap();
                let coverage = if blur_radius == 0. { &mask } else { &soft };
                for y in 0..H {
                    for x in 0..W {
                        let sx = x as isize - offset[0] as isize;
                        let sy = y as isize - offset[1] as isize;
                        let a = if (0..W as isize).contains(&sx) && (0..H as isize).contains(&sy) {
                            coverage[sy as usize * W + sx as usize] * f64::from(shadow.color.0[3])
                        } else {
                            0.
                        };
                        let f = mask[y * W + x] * f64::from(foreground.0[3]);
                        for channel in 0..3 {
                            let under = f64::from(shadow.color.0[channel]) * a
                                + f64::from(background.0[channel]) * (1. - a);
                            let expected =
                                (f64::from(foreground.0[channel]) * f + under * (1. - f)) * 255.;
                            let actual = pixels[(y * W + x) * 4 + channel];
                            assert!(
                                (f64::from(actual) - expected).abs() <= 3.,
                                "shadow blur {blur_radius}, offset {offset:?}, pixel {x},{y}, channel {channel}: {actual} vs {expected}"
                            );
                        }
                        assert_eq!(pixels[(y * W + x) * 4 + 3], 255);
                    }
                }
            }
        }
        let changed = TextShadow {
            color: Color([0.2, 0.4, 0.9, 0.4]),
            blur_radius: 6.,
            offset: [-1., 2.],
        };
        let before = renderer.text_cache_stats().coverage;
        let image = renderer
            .render_to_rgba(
                &make(Color::BLACK, foreground, Some(changed)),
                W as u32,
                H as u32,
                1.,
            )
            .unwrap();
        let first = renderer.text_cache_stats().coverage;
        let repeated = renderer
            .render_to_rgba(
                &make(Color::BLACK, foreground, Some(changed)),
                W as u32,
                H as u32,
                1.,
            )
            .unwrap();
        let second = renderer.text_cache_stats().coverage;
        assert_eq!(image, repeated);
        assert_eq!(
            (before.misses, before.shadow_blurs, before.cached_mask_bytes),
            (first.misses, first.shadow_blurs, first.cached_mask_bytes),
            "color and integer offset reuse the mask"
        );
        assert_eq!(
            (first.misses, first.shadow_blurs, first.cached_mask_bytes),
            (second.misses, second.shadow_blurs, second.cached_mask_bytes)
        );
        assert_eq!(first.shadow_quads - before.shadow_quads, 1);
        assert_eq!(second.shadow_quads - first.shadow_quads, 1);
        let transparent = TextShadow {
            color: Color::TRANSPARENT,
            ..changed
        };
        let before_transparent = renderer.text_cache_stats().coverage;
        assert_eq!(
            renderer
                .render_to_rgba(
                    &make(Color::BLACK, foreground, Some(transparent)),
                    W as u32,
                    H as u32,
                    1.
                )
                .unwrap(),
            renderer
                .render_to_rgba(
                    &make(Color::BLACK, foreground, None),
                    W as u32,
                    H as u32,
                    1.
                )
                .unwrap()
        );
        let after = renderer.text_cache_stats().coverage;
        assert_eq!(
            (
                before_transparent.shadow_quads,
                before_transparent.shadow_blurs
            ),
            (after.shadow_quads, after.shadow_blurs)
        );
        eprintln!(
            "text-shadow probe: before={before:?}; after-color-offset={first:?}; repeated={second:?}; before-transparent={before_transparent:?}; transparent={after:?}"
        );
    }

    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn translucent_border_composites_over_fill_at_fractional_coverage() {
        let mut renderer = ChromeRenderer::new(vec![]).unwrap();
        let background = [0.1, 0.2, 0.3, 1.0];
        for (fill_alpha, border_alpha) in [(0., 0.5), (0.4, 0.5), (1., 0.5), (0.4, 0.), (0.4, 1.)] {
            let fill = [0.8, 0.2, 0.1, fill_alpha];
            let border = [0.1, 0.6, 0.9, border_alpha];
            let mut list = DrawList::default();
            list.rect(Rect::new(0., 0., 64., 64.), 0., Color(background));
            list.push(Prim::Rect {
                rect: Rect::new(8., 8., 32., 32.),
                radii: [8.; 4],
                fill: Color(fill),
                stroke: Some((1., Color(border))),
                inner_highlight: None,
                shadow: None,
            });
            let pixels = renderer.render_to_rgba(&list, 64, 64, 1.).unwrap();
            // Rounded-corner pixel centres give fractional outer and inner
            // coverage despite rectangle coordinates snapping to whole pixels.
            // The border paints over the fill; outer coverage applies once.
            for (x, y, coverage, border_coverage) in [
                (10, 10, 8.5 - 60.5_f32.sqrt(), 1.),
                (11, 10, 1., 50.5_f32.sqrt() - 6.5),
                (24, 8, 1., 1.),
                (24, 9, 1., 0.),
                (24, 24, 1., 0.),
            ] {
                let alpha = border_alpha * border_coverage;
                let fill_alpha = fill_alpha * (1. - alpha);
                let composite_alpha = (alpha + fill_alpha) * coverage;
                let at = (y * 64 + x) * 4;
                for channel in 0..3 {
                    let expected = (border[channel] * alpha + fill[channel] * fill_alpha)
                        * coverage
                        + background[channel] * (1. - composite_alpha);
                    assert!(
                        (f32::from(pixels[at + channel]) - expected * 255.).abs() <= 2.,
                        "border alpha {border_alpha}, fill alpha {}, pixel {x},{y}, channel {channel}: {} vs {}",
                        fill[3],
                        pixels[at + channel],
                        expected * 255.
                    );
                }
                assert_eq!(pixels[at + 3], 255);
            }
        }
    }

    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn inner_highlight_stays_inside_light_and_dark_borders() {
        let mut renderer = ChromeRenderer::new(vec![]).unwrap();
        for (fill, line) in [
            (Color::hex("#11132A"), Color::hex("#2A2F55")),
            (Color::hex("#F6F4FF"), Color::hex("#CDC9E2")),
        ] {
            for width in [0_u32, 1, 2] {
                let mut list = DrawList::default();
                list.push(Prim::Rect {
                    rect: Rect::new(4., 4., 24., 16.),
                    radii: [0.; 4],
                    fill,
                    stroke: (width > 0).then_some((width as f32, line)),
                    inner_highlight: Some(Color::WHITE.alpha(0.08)),
                    shadow: None,
                });
                let pixels = renderer.render_to_rgba(&list, 32, 24, 1.).unwrap();
                let pixel = |y: u32| &pixels[((y * 32 + 16) * 4) as usize..][..4];
                let rgba = |color: Color| color.0.map(|v| (v * 255.).round() as u8);
                for y in 4..4 + width {
                    assert_eq!(
                        pixel(y),
                        rgba(line),
                        "highlight must stay under {width}px border"
                    );
                }
                let highlighted = fill.0.map(|v| ((v + (1. - v) * 0.08) * 255.).round() as u8);
                for (actual, expected) in pixel(4 + width).iter().zip(highlighted) {
                    assert!(
                        actual.abs_diff(expected) <= 1,
                        "inset highlight: {actual} vs {expected}, border {width}px"
                    );
                }
                assert_eq!(
                    pixel(5 + width),
                    rgba(fill),
                    "one highlight row inside {width}px border"
                );
            }
        }
    }
    // keeps: spec renderer §1/§1a/§4.4a — retained uploads, submission lifetime and exact chrome compositing
    #[test]
    fn sdf_rounding_stroke_and_clip_survive_gpu_readback() {
        let mut renderer = ChromeRenderer::new(vec![]).unwrap();
        let mut list = DrawList::default();
        list.rect(Rect::new(0.0, 0.0, 64.0, 64.0), 0.0, Color::BLACK);
        list.push(Prim::Rect {
            rect: Rect::new(8.0, 8.0, 40.0, 40.0),
            radii: [10.0; 4],
            fill: Color::hex("#FF0000"),
            stroke: Some((2.0, Color::hex("#0000FF"))),
            inner_highlight: None,
            shadow: None,
        });
        list.clip(Rect::new(52.0, 0.0, 4.0, 64.0), [0.0; 4]);
        list.rect(Rect::new(48.0, 0.0, 16.0, 64.0), 0.0, Color::WHITE);
        list.unclip();
        let image = renderer.render_to_rgba(&list, 64, 64, 1.0).unwrap();
        let pixel = |x: usize, y: usize| &image[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
        assert_eq!(pixel(8, 8), [0, 0, 0, 255]);
        assert_eq!(pixel(25, 25), [255, 0, 0, 255]);
        assert_eq!(pixel(8, 26), [0, 0, 255, 255]);
        assert_eq!(pixel(53, 26), [255, 255, 255, 255]);
        assert_eq!(pixel(59, 26), [0, 0, 0, 255]);
    }
}
