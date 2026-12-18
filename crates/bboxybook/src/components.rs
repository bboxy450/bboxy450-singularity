// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! L6 host: converts captured public UI inputs into retained native components.
//! Child DOM rectangles are diagnostics only; native layout never consumes them.
use crate::{
    Result,
    gallery::{self, Case},
};
use bbt_render::chrome::{
    ChromeRenderer,
    materials::{self, Backdrop, Kind, Scene, Surface},
};
use bbt_ui::{self as ui, components as c};
use bbt_ui_model::{
    draw::{Color, DrawCtx, DrawList, TextStyle, TypeScale},
    layout::{Axis, Rect, TextMeasure, TextStyle as MeasureStyle},
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    path::Path,
};

pub struct Metrics;
fn font(style: &MeasureStyle) -> TextStyle {
    TextStyle {
        scale: TypeScale::Custom(style.size),
        weight: style.weight,
        mono: style.mono,
        italic: style.italic,
        tracking_em: style.tracking_em,
        ..Default::default()
    }
}
impl TextMeasure for Metrics {
    fn width(&self, text: &str, style: &MeasureStyle) -> f32 {
        bbt_render::chrome::text::measure(text, font(style), None)
            .expect("native component font")
            .advance
    }
}
impl c::Measure for Metrics {
    fn x_height(&self, style: &MeasureStyle) -> f32 {
        bbt_render::chrome::text::x_height(font(style)).expect("native chrome x-height")
    }

    fn font_metrics(&self, style: &MeasureStyle) -> [f32; 2] {
        let m = bbt_render::chrome::text::measure("Hg", font(style), None)
            .expect("native component font metrics");
        [m.ascent, m.descent]
    }
}

// Match the app's scene::Metrics key exactly. Paint and layout still receive
// the native host's original floats; a cache hit never recomputes a metric.
type FontKey = (u32, u16, bool, bool, u32);
type WidthKey = (String, FontKey);
fn font_key(s: &MeasureStyle) -> FontKey {
    (
        s.size.to_bits(),
        s.weight,
        s.mono,
        s.italic,
        s.tracking_em.to_bits(),
    )
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CacheStats {
    pub width_queries: usize,
    pub width_misses: usize,
    pub font_queries: usize,
    pub font_misses: usize,
    pub x_height_queries: usize,
    pub width_entries: usize,
    pub font_entries: usize,
}

/// Instance-owned measurement cache, with the same width/font semantics as the
/// app. Its owner chooses the lifetime: one gallery layout, or a retained scene
/// in the benchmark. No font objects, bitmaps or process-global entries remain.
pub struct CachedMetrics<M = Metrics> {
    inner: M,
    widths: RefCell<HashMap<WidthKey, f32>>,
    fonts: RefCell<HashMap<FontKey, [f32; 2]>>,
    stats: Cell<CacheStats>,
}
impl Default for CachedMetrics {
    fn default() -> Self {
        Self::new(Metrics)
    }
}
impl<M> CachedMetrics<M> {
    pub fn new(inner: M) -> Self {
        Self {
            inner,
            widths: RefCell::default(),
            fonts: RefCell::default(),
            stats: Cell::default(),
        }
    }
    pub fn stats(&self) -> CacheStats {
        CacheStats {
            width_entries: self.widths.borrow().len(),
            font_entries: self.fonts.borrow().len(),
            ..self.stats.get()
        }
    }
    /// Reset counters without evicting the warm scene's measurements.
    pub fn reset_stats(&self) {
        self.stats.set(CacheStats::default());
    }
    pub fn clear(&self) {
        self.widths.borrow_mut().clear();
        self.fonts.borrow_mut().clear();
        self.reset_stats();
    }
}
impl<M: TextMeasure> TextMeasure for CachedMetrics<M> {
    fn width(&self, text: &str, style: &MeasureStyle) -> f32 {
        let mut stats = self.stats.get();
        stats.width_queries += 1;
        self.stats.set(stats);
        let key = (text.to_owned(), font_key(style));
        if let Some(width) = self.widths.borrow().get(&key) {
            return *width;
        }
        let width = self.inner.width(text, style);
        let mut stats = self.stats.get();
        stats.width_misses += 1;
        self.stats.set(stats);
        self.widths.borrow_mut().insert(key, width);
        width
    }
}
impl<M: c::Measure> c::Measure for CachedMetrics<M> {
    fn font_metrics(&self, style: &MeasureStyle) -> [f32; 2] {
        let mut stats = self.stats.get();
        stats.font_queries += 1;
        self.stats.set(stats);
        let key = font_key(style);
        if let Some(metrics) = self.fonts.borrow().get(&key) {
            return *metrics;
        }
        let metrics = self.inner.font_metrics(style);
        let mut stats = self.stats.get();
        stats.font_misses += 1;
        self.stats.set(stats);
        self.fonts.borrow_mut().insert(key, metrics);
        metrics
    }
    // Preserve the existing host's x-height path. The app's two caches do not
    // include it, and inventing a third cache would change the comparison.
    fn x_height(&self, style: &MeasureStyle) -> f32 {
        let mut stats = self.stats.get();
        stats.x_height_queries += 1;
        self.stats.set(stats);
        self.inner.x_height(style)
    }
}

pub fn mask_cases() -> Vec<Case> {
    cases()
        .into_iter()
        .filter(|c| c.slug == "box")
        .map(|mut c| {
            c.state = "edge-fade".into();
            c.slug = "edge-fade".into();
            c
        })
        .collect()
}
pub fn cases() -> Vec<Case> {
    let mut out = vec![];
    for state in ["box", "text", "stack", "flow", "text-align"] {
        for density in gallery::DENSITIES {
            for theme in gallery::THEMES {
                out.push(Case {
                    component: "components".into(),
                    state: state.into(),
                    slug: state.into(),
                    density: gallery::density_name(density).into(),
                    theme: gallery::theme_name(theme).into(),
                    page: "components.html".into(),
                    selector: ".card > .body".into(),
                    width: 1246,
                    height: 600,
                    checker: false,
                    fixture: Some(json!({"layer":"components"})),
                });
            }
        }
    }
    out
}
pub fn context(case: &Case) -> ui::Context {
    ui::Context::new(gallery::theme(&case.theme), gallery::density(&case.density))
}
fn items(v: &Value, ctx: ui::Context) -> Result<Vec<c::Item>> {
    v.as_array()
        .ok_or("component children missing")?
        .iter()
        .map(|v| {
            let mut item: c::Item = element(v, ctx)?.into();
            if v["no_shrink"] == true {
                item.extent = c::Extent::Content {
                    grow: 0.,
                    shrink: 0.,
                    min: 0.,
                    max: None,
                    max_fraction: None,
                };
            }
            Ok(item)
        })
        .collect()
}
pub fn element(v: &Value, ctx: ui::Context) -> Result<c::Element> {
    if let Some(input) = v.get("startup") {
        return Ok(serde_json::from_value::<ui::modules::startup::Startup>(input.clone())?.element(ctx)?);
    }
    Ok(match v["kind"].as_str().ok_or("component kind missing")? {
        "text" => {
            let o = &v["options"];
            let mut s = ui::style::Text {
                step: serde_json::from_value(Value::String(
                    o["step"].as_str().unwrap_or("body").into(),
                ))?,
                weight: o["weight"].as_u64().unwrap_or(400) as u16,
                mono: o["mono"].as_bool().unwrap_or(false),
                italic: o["italic"].as_bool().unwrap_or(false),
                uppercase: o["caps"].as_bool().unwrap_or(false),
                ..Default::default()
            };
            if s.uppercase {
                s.tracking_em = o["track"].as_f64().unwrap_or(0.22) as f32;
            }
            s.paint = ui::Paint::solid(if o["dim"] == true {
                ui::Color::Muted
            } else {
                match o["color"].as_str() {
                    Some("var(--on-accent)") => ui::Color::OnAccent,
                    Some("var(--fg-dim)") => ui::Color::Muted,
                    Some("var(--accent)") => ui::Color::Accent,
                    None => ui::Color::Foreground,
                    Some(_) => return Err("unsupported component Text colour".into()),
                }
            });
            let mut text = c::Text::new(v["value"].as_str().ok_or("component text missing")?, s);
            text.align = match o["align"].as_str() {
                None | Some("start") => c::Alignment::Start,
                Some("center") => c::Alignment::Center,
                Some("end") => c::Alignment::End,
                _ => return Err("unsupported Text alignment".into()),
            };
            c::Element::Text(text)
        }
        "spacer" => c::Element::Spacer,
        "stack" => {
            let o = &v["options"];
            let direction = if o["dir"] == "row" {
                Axis::Row
            } else {
                Axis::Column
            };
            let gap = o["gap"].as_f64().unwrap_or(ctx.density.tokens().gap) as f32;
            let row_gap = ui::Length::Px(o["rowGap"].as_f64().unwrap_or(f64::from(gap)) as f32);
            let column_gap =
                ui::Length::Px(o["columnGap"].as_f64().unwrap_or(f64::from(gap)) as f32);
            let align = match o["align"].as_str() {
                None | Some("stretch") => c::Alignment::Stretch,
                Some("start") | Some("flex-start") => c::Alignment::Start,
                Some("end") | Some("flex-end") => c::Alignment::End,
                Some("center") => c::Alignment::Center,
                Some("baseline") => c::Alignment::Baseline,
                _ => return Err("unsupported component alignment".into()),
            };
            let justify = match o["justify"].as_str() {
                None | Some("start") => c::Justify::Start,
                Some("center") => c::Justify::Center,
                Some("space-between") => c::Justify::SpaceBetween,
                _ => return Err("unsupported Flow justification".into()),
            };
            let children = items(&v["children"], ctx)?;
            if direction == Axis::Row && (o["wrap"] == true || justify != c::Justify::Start) {
                c::Element::Flow(c::Flow {
                    children,
                    wrap: o["wrap"] == true,
                    justify,
                    align,
                    row_gap,
                    column_gap,
                })
            } else {
                if direction == Axis::Column && justify != c::Justify::Start {
                    return Err("column justification is outside the Flow row contract".into());
                }
                c::Element::Stack(c::Stack {
                    children,
                    direction,
                    gap: if direction == Axis::Row {
                        column_gap
                    } else {
                        row_gap
                    },
                    align,
                })
            }
        }
        "group" | "mask-backdrop" | "mask-content" => {
            let mut style = transparent_style();
            let size = if v["kind"] == "group" {
                &v["options"]["size"]
            } else {
                &v["size"]
            };
            if let Some(size) = size.as_array() {
                style.overrides.width = Some(ui::Length::Px(
                    size[0].as_f64().ok_or("invalid Group width")? as f32,
                ));
                style.overrides.height = Some(ui::Length::Px(
                    size[1].as_f64().ok_or("invalid Group height")? as f32,
                ));
            }
            if v["kind"] == "mask-content" {
                style.overrides.padding = Some([ui::Length::Px(8.); 4]);
            }
            let mut b = c::Box::new(style, items(&v["children"], ctx)?);
            b.direction = Axis::Column;
            b.align = c::Alignment::Stretch;
            b.gap = ui::Length::Px(if v["kind"] == "mask-content" { 6. } else { 0. });
            let m = &v["options"]["mask"];
            if !m.is_null() {
                let point = |name: &str| -> Result<[f32; 2]> {
                    Ok([
                        m[name][0].as_f64().ok_or("invalid mask point")? as f32,
                        m[name][1].as_f64().ok_or("invalid mask point")? as f32,
                    ])
                };
                b.mask = Some(c::LinearAlphaMask {
                    start: point("start")?,
                    end: point("end")?,
                    alpha0: num(m, "alpha0")?,
                    alpha1: num(m, "alpha1")?,
                });
                b.clip = true;
            }
            let element = c::Element::Box(b);
            if v["kind"] == "mask-backdrop" {
                let w = size[0].as_f64().ok_or("missing backdrop width")? as f32;
                let mut wrapper = c::Box::new(
                    transparent_style(),
                    vec![c::Item {
                        element,
                        extent: c::Extent::Fixed(w),
                    }],
                );
                wrapper.gap = ui::Length::Px(0.);
                wrapper.align = c::Alignment::Start;
                c::Element::Named {
                    name: "__mask_width".into(),
                    content: Box::new(c::Element::Box(wrapper)),
                }
            } else {
                element
            }
        }
        "box" => {
            let input = &v["style"];
            let style = if let Some(name) = input.as_str() {
                ui::Style::new(serde_json::from_value(Value::String(name.into()))?)
            } else if input["material"] == "gloss" {
                let mut s = ui::Style::new(ui::Preset::Band);
                if let Some(color) = input["swarm"].as_str() {
                    s.overrides.fill = Some(ui::Paint::solid(ui::Color::Rgba(Color::hex(color).0)));
                }
                if let Some(r) = input["radius"].as_f64() {
                    s.overrides.radii = Some([ui::Length::Px(r as f32); 4]);
                }
                if let Some(h) = input["height"].as_f64() {
                    s.overrides.height = Some(ui::Length::Px(h as f32));
                }
                s
            } else if input["material"] == "flat" && input["fill"] == "accent" {
                let mut s = transparent_style();
                s.overrides.fill = Some(ui::Paint::solid(ui::Color::Accent));
                s.overrides.radii = Some([ui::Length::Px(num(input, "radius")?); 4]);
                s.overrides.padding = Some([
                    ui::Length::Px(input["padding"][0].as_f64().ok_or("invalid padding")? as f32),
                    ui::Length::Px(input["padding"][1].as_f64().ok_or("invalid padding")? as f32),
                    ui::Length::Px(input["padding"][0].as_f64().unwrap() as f32),
                    ui::Length::Px(input["padding"][1].as_f64().unwrap() as f32),
                ]);
                s
            } else if input["fill"] == "transparent" {
                ui::Style::new(ui::Preset::Row)
            } else {
                return Err("unsupported custom Box input".into());
            };
            c::Element::Box(c::Box::new(style, items(&v["children"], ctx)?))
        }
        "overlay" | "modal" => return crate::overlays::element(v, ctx),
        _ => return crate::widgets::element(v, ctx),
    })
}
fn transparent_style() -> ui::Style {
    let mut s = ui::Style::new(ui::Preset::Card);
    s.overrides.fill = Some(ui::Paint::solid(ui::Color::Transparent));
    s.overrides.padding = Some([ui::Length::Px(0.); 4]);
    s.overrides.radii = Some([ui::Length::Px(0.); 4]);
    s.overrides.border = Some(ui::Border {
        width: ui::Length::Px(0.),
        paint: ui::Paint::solid(ui::Color::Transparent),
        outside: false,
    });
    s
}
fn num(v: &Value, k: &str) -> Result<f32> {
    v[k].as_f64()
        .filter(|x| x.is_finite())
        .map(|x| x as f32)
        .ok_or_else(|| format!("invalid component {k}").into())
}
pub fn layout_case(case: &Case) -> Result<c::Layout> {
    let fix = case.fixture.as_ref().ok_or("missing component fixture")?;
    let host = &fix["component"]["host"];
    let crop = &fix["backdrop"]["crop"];
    let root = element(&fix["component"]["tree"], context(case))?;
    let layout = root.layout(
        Rect::new(
            num(host, "x")? + num(crop, "x")?,
            num(host, "y")? + num(crop, "y")?,
            num(host, "w")?,
            0.,
        ),
        context(case),
        &Metrics,
    )?;
    validate_wrapping(&layout, &fix["component"]["tree"])?;
    Ok(layout)
}
fn gallery_node(layout: &c::Layout) -> &c::Layout {
    if matches!(&layout.kind,c::LayoutKind::Named(n)if n=="__mask_width") {
        &layout.children[0].children[0]
    } else if matches!(&layout.kind, c::LayoutKind::Named(_)) {
        gallery_node(&layout.children[0])
    } else {
        layout
    }
}
fn validate_wrapping(layout: &c::Layout, reference: &Value) -> Result<()> {
    let layout = gallery_node(layout);
    if reference["options"]["wrap"] == true
        && layout
            .children
            .iter()
            .any(|c| c.rect.right() > layout.rect.right() + 0.01)
    {
        return Err("overflowing wrapping row needs a flow-layout pass".into());
    }
    if let Some(children) = reference["children"].as_array() {
        for (n, r) in layout.children.iter().zip(children) {
            validate_wrapping(n, r)?;
        }
    }
    Ok(())
}
fn scene<'a>(
    pixels: &'a [u8],
    size: [u32; 2],
    items: &'a [Surface],
    ctx: ui::Context,
    time_ms: f32,
) -> Scene<'a> {
    Scene {
        backdrop: Backdrop::Rgba(pixels),
        items,
        width: size[0],
        height: size[1],
        scale: 1.,
        time_ms,
        theme: ctx.theme,
    }
}
pub fn execute(
    renderer: &mut ChromeRenderer,
    ops: Vec<c::Paint>,
    pixels: Vec<u8>,
    size: [u32; 2],
    ctx: ui::Context,
) -> Result<Vec<u8>> {
    execute_at(renderer, ops, pixels, size, ctx, 450.)
}
pub fn execute_at(
    renderer: &mut ChromeRenderer,
    ops: Vec<c::Paint>,
    mut pixels: Vec<u8>,
    size: [u32; 2],
    ctx: ui::Context,
    time_ms: f32,
) -> Result<Vec<u8>> {
    let mut underlay = DrawList::default();
    for op in ops {
        match op {
            c::Paint::Group {
                ops,
                opacity,
                saturation,
                mask,
            } => {
                if !underlay.primitives.is_empty() {
                    pixels = materials::render_composed_to_rgba(
                        renderer,
                        scene(&pixels, size, &[], ctx, time_ms),
                        &underlay,
                    )?;
                    underlay = DrawList::default();
                }
                let layer = renderer.with_group_layer(|renderer| {
                    execute_at(renderer, ops, vec![0; pixels.len()], size, ctx, time_ms)
                })?;
                pixels = renderer.composite_group_rgba_with_mask(
                    &layer,
                    &pixels,
                    size,
                    bbt_render::chrome::group::Filter {
                        opacity,
                        saturation,
                    },
                    mask,
                )?;
            }
            c::Paint::Underlay(list) => underlay.primitives.extend(list.primitives),
            c::Paint::Draw(list) => {
                let mut combined = std::mem::take(&mut underlay);
                combined.primitives.extend(list.primitives);
                pixels = materials::render_composed_to_rgba(
                    renderer,
                    scene(&pixels, size, &[], ctx, time_ms),
                    &combined,
                )?;
            }
            c::Paint::Material {
                rect,
                radii,
                kind,
                color,
                blur,
                rim: glow,
                clips,
            } => {
                let material = match kind {
                    ui::Material::Gloss => {
                        let materials::Material::Gloss(mut g) =
                            crate::materials::material(Kind::Gloss, ctx.theme)
                        else {
                            unreachable!()
                        };
                        g.color = color;
                        materials::Material::Gloss(g)
                    }
                    ui::Material::Frosted => {
                        let materials::Material::Frosted(mut f) =
                            crate::materials::material(Kind::Frosted, ctx.theme)
                        else {
                            unreachable!()
                        };
                        if let Some(b) = blur {
                            f.blur_radius = b.radius;
                            f.saturation = b.saturation;
                        }
                        materials::Material::Frosted(f)
                    }
                    ui::Material::Glow => {
                        let materials::Material::Glow(mut g) =
                            crate::materials::material(Kind::Glow, ctx.theme)
                        else {
                            unreachable!()
                        };
                        configure_glow(&mut g, ctx, glow);
                        materials::Material::Glow(g)
                    }
                    ui::Material::Flat => materials::Material::Flat(color),
                    ui::Material::Rim => materials::Material::Rim(rim(ctx, glow)),
                };
                let items = [Surface {
                    rect,
                    radii,
                    clips: clips
                        .into_iter()
                        .map(|c| materials::Clip {
                            rect: c.rect,
                            radii: c.radii,
                        })
                        .collect(),
                    material,
                }];
                pixels = materials::render_layered_to_rgba(
                    renderer,
                    scene(&pixels, size, &items, ctx, time_ms),
                    &underlay,
                    &DrawList::default(),
                )?;
                underlay = DrawList::default();
            }
        }
    }
    if !underlay.primitives.is_empty() {
        pixels = materials::render_composed_to_rgba(
            renderer,
            scene(&pixels, size, &[], ctx, time_ms),
            &underlay,
        )?;
    }
    Ok(pixels)
}

/// Preserve group boundaries when a flat gallery coalesces adjacent chrome.
pub(crate) fn append_draw(ops: Vec<c::Paint>, out: &mut DrawList) -> Result<()> {
    for op in ops {
        match op {
            c::Paint::Draw(list) | c::Paint::Underlay(list) => {
                out.primitives.extend(list.primitives)
            }
            c::Paint::Group {
                ops,
                opacity,
                saturation,
                mask,
            } => {
                let mut inner = DrawList::default();
                append_draw(ops, &mut inner)?;
                out.push(bbt_ui_model::draw::Prim::Group {
                    primitives: inner.primitives,
                    opacity,
                    saturation,
                    mask,
                });
            }
            // A flat draw list cannot carry the alive rim (a material pass); the galleries that
            // flatten (frozen v2 references, rows inside larger legacy scenes) have no rim to match.
            c::Paint::Material {
                kind: ui::Material::Rim,
                ..
            } => {}
            c::Paint::Material { .. } => {
                return Err("flat composition requires a material pass".into());
            }
        }
    }
    Ok(())
}

/// The pane's alive rim (rim-glow), in the seat colour, to the glow depth.
pub(crate) fn rim(ctx: ui::Context, state: Option<ui::Rim>) -> materials::Rim {
    use ui::GlowActivity as A;
    let state = state.unwrap_or_default();
    materials::Rim {
        color: state
            .tint
            .map(Color)
            .unwrap_or(Color(ctx.seat))
            .alpha(state.inferred_multiplier),
        waiting: Color::hex(bbt_ui_model::TOKENS.color.state.waiting),
        errored: Color::hex(bbt_ui_model::TOKENS.color.state.errored),
        activity: match state.activity {
            A::Idle => materials::Activity::Idle,
            A::Active => materials::Activity::Active,
            A::Waiting => materials::Activity::Waiting,
            A::Errored => materials::Activity::Errored,
        },
        focus: if state.focused || ctx.focused { 1. } else { 0. },
        depth: state
            .depth
            .unwrap_or(bbt_ui_model::TOKENS.glow.depth as f32),
        size: state.size.unwrap_or(bbt_ui_model::TOKENS.glow.rim as f32),
        phase_ms: (state.seed % 10_000) as f32,
        outer: state.outer.unwrap_or(f32::MAX).clamp(
            0.,
            state.size.unwrap_or(bbt_ui_model::TOKENS.glow.rim as f32) / 2.,
        ),
        alpha: state.rim_alpha.unwrap_or(1.),
        swell: state.swell.clamp(0., 1.),
        attention: state.attention,
    }
}
pub(crate) fn configure_glow(g: &mut materials::Glow, ctx: ui::Context, state: Option<ui::Rim>) {
    g.color = Color(ctx.seat);
    g.focus = if ctx.focused { 1. } else { 0. };
    if let Some(state) = state {
        use ui::GlowActivity as A;
        g.activity = match state.activity {
            A::Idle => materials::Activity::Idle,
            A::Active => materials::Activity::Active,
            A::Waiting => materials::Activity::Waiting,
            A::Errored => materials::Activity::Errored,
        };
        let idle = bbt_ui_model::TOKENS.glow.particles_idle as u32;
        g.particles = match state.activity {
            A::Active => bbt_ui_model::TOKENS.glow.particles_active as u32,
            A::Waiting => idle * 2,
            A::Idle | A::Errored => idle,
        };
        if let Some(alpha) = state.halo_alpha {
            g.halo_alpha = alpha;
        }
        if let Some(n) = state.particles {
            g.particles = n;
        }
        g.seed = state.seed as f32;
        for color in [&mut g.color, &mut g.waiting, &mut g.errored] {
            *color = color.alpha(state.inferred_multiplier);
        }
    }
}
pub fn render_case(renderer: &mut ChromeRenderer, case: &Case) -> Result<Vec<u8>> {
    let fix = case.fixture.as_ref().ok_or("component fixture missing")?;
    let bg = &fix["backdrop"];
    let (w, h, pixels) = crate::read_png(Path::new(
        bg["path"].as_str().ok_or("component backdrop missing")?,
    ))?;
    let image = execute(
        renderer,
        c::paint(&layout_case(case)?, context(case)),
        pixels,
        [w, h],
        context(case),
    )?;
    let x = num(&bg["crop"], "x")?.round() as u32;
    let y = num(&bg["crop"], "y")?.round() as u32;
    if x + case.width > w || y + case.height > h {
        return Err("component crop outside backdrop".into());
    }
    let mut crop = vec![];
    for row in y..y + case.height {
        let i = ((row * w + x) * 4) as usize;
        crop.extend_from_slice(&image[i..i + case.width as usize * 4]);
    }
    Ok(crop)
}
fn snapshot(
    layout: &c::Layout,
    reference: &Value,
    crop: [f32; 2],
    worst: &mut f32,
) -> Result<Value> {
    let layout = gallery_node(layout);
    let r = layout.rect;
    let native = [r.x - crop[0], r.y - crop[1], r.w, r.h];
    let web = [
        num(&reference["rect"], "x")?,
        num(&reference["rect"], "y")?,
        num(&reference["rect"], "w")?,
        num(&reference["rect"], "h")?,
    ];
    for (a, b) in native.into_iter().zip(web) {
        *worst = worst.max((a - b).abs());
    }
    if let Some(parts) = reference["editing"].as_array() {
        let mut names = std::collections::BTreeMap::new();
        crate::seat_rows::named(layout, &mut names);
        let children = parts.iter().map(|part| {
            let key = part["key"].as_str().ok_or("editing part key missing")?;
            let node = names.get(key).ok_or_else(|| format!("editing part missing: {key}"))?;
            let r = node.rect;
            let n = [r.x-crop[0],r.y-crop[1],r.w,r.h];
            let w = [num(&part["rect"],"x")?,num(&part["rect"],"y")?,num(&part["rect"],"w")?,num(&part["rect"],"h")?];
            for (a,b) in n.into_iter().zip(w) { *worst = worst.max((a-b).abs()); }
            let baseline = if part["kind"] == "text" {
                Some(json!({"native":crate::seat_rows::text_baseline(node).ok_or("editing text baseline missing")?-crop[1],"web":num(&part["font_diagnostics"],"baseline")?+w[1]}))
            } else {None};
                Ok(json!({"key":key,"kind":part["kind"],"native":n,"web":w,"baseline":baseline}))
        }).collect::<Result<Vec<_>>>()?;
        return Ok(json!({"kind":"input","native":native,"web":web,"children":children}));
    }
    let empty = vec![];
    let reference_children = reference["children"].as_array().unwrap_or(&empty);
    if reference_children.len() != layout.children.len() {
        return Err("native/reference component trees have different child counts".into());
    }
    let children = layout
        .children
        .iter()
        .zip(reference_children)
        .map(|(n, w)| snapshot(n, w, crop, worst))
        .collect::<Result<Vec<_>>>()?;
    let baseline = matches!(layout.kind, c::LayoutKind::Text { .. }).then(|| {
        json!({
            "native":layout.rect.y-crop[1]+layout.baseline,
            "web":reference["font_diagnostics"]["baseline"].as_f64().map(|b| b+f64::from(web[1]))
        })
    });
    Ok(
        json!({"kind":reference["kind"],"native":native,"web":web,"baseline":baseline,"children":children}),
    )
}
pub fn render(out: &Path) -> Result<()> {
    render_native_gallery(&out.join("gallery"))?;
    crate::materials::render_gallery(out, &cases())?;
    Ok(())
}
pub(crate) fn snapshots(cases: &[Case]) -> Result<Vec<Value>> {
    let mut records = vec![];
    for case in cases.iter().filter(|c| {
        c.fixture
            .as_ref()
            .is_some_and(|f| f["layer"] == "components")
    }) {
        let fix = case.fixture.as_ref().unwrap();
        let crop = &fix["backdrop"]["crop"];
        let mut worst = 0.;
        let tree = snapshot(
            &layout_case(case)?,
            &fix["component"]["tree"],
            [num(crop, "x")?, num(crop, "y")?],
            &mut worst,
        )?;
        records.push(json!({"key":case.relative(),"max_geometry_error":worst,"tree":tree}));
    }
    Ok(records)
}

fn label(value: impl Into<String>, step: ui::TypeStep) -> c::Element {
    c::Element::Text(c::Text::new(
        value,
        ui::Text {
            step,
            ..Default::default()
        },
    ))
}
fn column(children: Vec<c::Item>, gap: ui::Length) -> c::Element {
    c::Element::Stack(c::Stack {
        direction: Axis::Column,
        gap,
        align: c::Alignment::Stretch,
        children,
    })
}
pub fn preview(kind: &str, ctx: ui::Context) -> Result<c::Layout> {
    let root = if let Some(material) = kind.strip_prefix("box-") {
        let mut children = vec![];
        for radius in [0., 6., 12., 20.] {
            let preset = match material {
                "flat" => ui::Preset::Card,
                "gloss" => ui::Preset::Band,
                "frosted" => ui::Preset::Modal,
                "glow" => ui::Preset::PaneGlow,
                _ => return Err("unknown Box material".into()),
            };
            let mut style = ui::Style::new(preset);
            style.overrides.radii = Some([ui::Length::Px(radius); 4]);
            style.overrides.height = Some(ui::Length::Px(112.));
            style.overrides.padding = Some([ui::Length::Spacing(4); 4]);
            let mut b = c::Box::new(
                style,
                vec![label(format!("r {radius}"), ui::TypeStep::Body).into()],
            );
            b.direction = Axis::Column;
            b.align = c::Alignment::Center;
            children.push(c::Item {
                element: c::Element::Box(b),
                extent: c::Extent::Fill,
            });
        }
        c::Element::Stack(c::Stack {
            direction: Axis::Row,
            gap: ui::Length::Spacing(7),
            align: c::Alignment::Stretch,
            children,
        })
    } else if let Some(position) = kind.strip_prefix("scroll-") {
        let content = column(
            (0..12)
                .map(|i| {
                    let mut style = ui::Style::new(ui::Preset::Row);
                    if i % 2 == 0 {
                        style.overrides.fill = Some(ui::Paint::solid(ui::Color::Surface2));
                    }
                    c::Element::Box(c::Box::new(
                        style,
                        vec![
                            label(
                                format!("row {:02} · retained content", i + 1),
                                ui::TypeStep::Row,
                            )
                            .into(),
                        ],
                    ))
                    .into()
                })
                .collect(),
            ui::Length::Spacing(2),
        );
        let offset = match position {
            "top" => 0.,
            "middle" => ctx.density.tokens().row_h as f32 * 4.,
            "end" => 10_000.,
            _ => return Err("unknown ScrollView offset".into()),
        };
        c::Element::ScrollView(c::ScrollView {
            viewport: [592., 160.],
            offset: [0., offset],
            content_width: None,
            content: std::boxed::Box::new(content),
        })
    } else if kind == "text-wrap" {
        let mut mixed = c::Text::new("Selectable text with ", ui::Text::default());
        mixed.runs.push(c::TextRun {
            value: "mixed styles".into(),
            style: ui::Text {
                step: ui::TypeStep::Subtitle,
                weight: 600,
                paint: ui::Paint::solid(ui::Color::Accent),
                ..Default::default()
            },
        });
        mixed.runs.push(c::TextRun {
            value: " wraps at words inside its allocated width. No hidden clock or input state."
                .into(),
            style: ui::Text::default(),
        });
        let mut ellipsis = c::Text::new(
            "A deliberately long seat title that ends in an ellipsis when it reaches the available width",
            ui::Text::default(),
        );
        ellipsis.wrap = false;
        ellipsis.ellipsis = true;
        column(
            vec![
                c::Element::Text(mixed).into(),
                c::Element::Text(ellipsis).into(),
            ],
            ui::Length::Spacing(7),
        )
    } else {
        return Err("unknown component preview".into());
    };
    let width = if kind == "text-wrap" { 300. } else { 592. };
    Ok(root.layout(Rect::new(24., 64., width, 0.), ctx, &Metrics)?)
}
fn render_native_gallery(out: &Path) -> Result<()> {
    fs::create_dir_all(out)?;
    let mut renderer = ChromeRenderer::new(crate::images()?)?;
    let mut html = String::from(
        "<!doctype html><meta charset=utf-8><title>bboxybook L6 components</title><style>body{font:14px system-ui;background:#11131c;color:white;margin:24px}a{color:#9bc3ff}img{width:100%;max-width:640px}section{display:grid;grid-template-columns:repeat(auto-fit,minmax(420px,1fr));gap:12px}figure{margin:0}figcaption{padding:6px}</style><h1>L6 Box, Text, Stack, ScrollView</h1><p>Retained component trees; shared layout solver; Style-owned materials, fill, border and shadow. Four radii per Box image. ScrollView offsets top/middle/end. Mixed Text runs, word wrapping and ellipsis; selection is metadata until the input controller.</p><p><a href=../index.html>24 web/native comparisons</a> · <a href=../layouts.json>Child layout snapshots</a></p><section>",
    );
    for kind in [
        "box-flat",
        "box-gloss",
        "box-frosted",
        "box-glow",
        "scroll-top",
        "scroll-middle",
        "scroll-end",
        "text-wrap",
    ] {
        for density in gallery::DENSITIES {
            for theme in gallery::THEMES {
                let ctx = ui::Context::new(theme, density);
                let layout = preview(kind, ctx)?;
                let mut background = DrawList::default();
                background.rect(
                    Rect::new(0., 0., 640., 260.),
                    0.,
                    Color::hex(theme.palette().bg),
                );
                if kind == "box-frosted" {
                    use ui::atoms::Atom;
                    ui::atoms::Checkerboard.paint(
                        Rect::new(0., 48., 640., 160.),
                        &ui::atoms::AtomCtx {
                            draw: DrawCtx::new(theme, density),
                            measure: &Metrics,
                            scale: 1.,
                        },
                        &mut background,
                    );
                }
                background.text(
                    Rect::new(18., 12., 610., 24.),
                    format!(
                        "{kind} · {} · {}",
                        gallery::density_name(density),
                        gallery::theme_name(theme)
                    ),
                    TextStyle {
                        scale: TypeScale::Caption,
                        ..Default::default()
                    },
                    DrawCtx::new(theme, density).muted(),
                );
                let pixels = renderer.render_to_rgba(&background, 640, 260, 1.)?;
                let pixels = execute(
                    &mut renderer,
                    c::paint(&layout, ctx),
                    pixels,
                    [640, 260],
                    ctx,
                )?;
                let key = format!(
                    "{kind}-{}-{}.png",
                    gallery::density_name(density),
                    gallery::theme_name(theme)
                );
                bbt_render::write_png(out.join(&key), &pixels, 640, 260)?;
                html.push_str(&format!("<figure><figcaption>{key}</figcaption><a href='{key}'><img loading=lazy src='{key}'></a></figure>"));
            }
        }
    }
    html.push_str("</section>");
    fs::write(out.join("index.html"), html)?;
    println!(
        "native L6 gallery: 64 PNGs; {}",
        out.join("index.html").display()
    );
    Ok(())
}
