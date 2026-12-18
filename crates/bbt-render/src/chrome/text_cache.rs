// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Bounded coverage cache: glyphs and minimal overlapping components, never line
//! bitmaps. Shaped lines (glyph keys and origins, no pixels) are cached separately,
//! so an unchanged string never reaches CoreText again.
use super::{
    path_masks,
    text_glyphs::{self as glyphs, Key, Mask, Shape},
};
use crate::{
    Result,
    atlas::{AtlasRect, GlyphAtlas},
    fx::{FxHashMap, FxHashSet},
    text::Format,
};
use bbt_ui_model::draw::TextStyle;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub atlas_size: u32,
    pub atlas_mask_pixels: usize,
    pub color_entries: usize,
    pub color_atlas_size: u32,
    pub cached_mask_bytes: usize,
    pub glyph_entries: usize,
    pub overlap_entries: usize,
    pub atlas_entries: usize,
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub rebuilds: u64,
    pub component_requests: u64,
    pub overlap_requests: u64,
    pub max_component_glyphs: usize,
    pub shape_entries: usize,
    pub shape_hits: u64,
    pub shape_misses: u64,
    pub line_plan_hits: u64,
    pub line_plan_misses: u64,
    pub line_plan_bytes: usize,
    pub shadow_requests: u64,
    pub shadow_blurs: u64,
    pub shadow_quads: u64,
    pub shadow_mask_bytes: usize,
}
#[derive(Clone)]
pub(super) struct Part {
    pub id: u64,
    /// Device-pixel offset from the original line bitmap's top-left.
    pub offset: [i32; 2],
    pub size: [u32; 2],
    pub format: Format,
}
#[derive(Clone)]
pub(super) struct Line {
    pub width: u32,
    pub height: u32,
    pub baseline: f32,
    pub advance: f32,
    pub parts: Vec<Part>,
}
/// Everything shaping reads: the string, the resolved font inputs, tracking and case,
/// the ellipsis limit, device scale, x phase, and the font-set epoch.
#[derive(Clone, PartialEq, Eq, Hash)]
struct ShapeKey {
    value: String,
    pixels: u32,
    weight: u16,
    mono: bool,
    italic: bool,
    tracking: u32,
    uppercase: bool,
    max_width: Option<u32>,
    scale: u32,
    phase: u32,
    epoch: u64,
}
/// Distinct shaped lines kept. A visible working set above this re-shapes every
/// line on every frame, so it is sized well past a busy window's text.
pub const MASK_BYTE_BUDGET: usize = 128 * 1024 * 1024;
const SHAPE_BUDGET: usize = 32 * 1024;
/// Memoized line geometry. Over budget, the least recently used plans go;
/// clearing them all made every visible line rebuild on the next frame.
const LINE_PLAN_BUDGET: usize = 32 * 1024 * 1024;
struct ShapeEntry {
    shape: Arc<Shape>,
    last_use: u64,
    line: Option<LinePlan>,
}
struct LinePlan {
    line: Arc<Line>,
    ids: Box<[u64]>,
}
impl LinePlan {
    fn bytes(&self) -> usize {
        self.line.bytes()
            + self.ids.len() * std::mem::size_of::<u64>()
            + std::mem::size_of::<Self>()
    }
}
impl Line {
    fn bytes(&self) -> usize {
        std::mem::size_of::<Self>() + self.parts.capacity() * std::mem::size_of::<Part>()
    }
}
#[derive(Clone, PartialEq, Eq, Hash)]
enum MaskKey {
    Glyph(Key),
    Alpha(Key),
    Path(path_masks::Key),
}
impl From<Key> for MaskKey {
    fn from(key: Key) -> Self {
        Self::Glyph(key)
    }
}
impl From<path_masks::Key> for MaskKey {
    fn from(key: path_masks::Key) -> Self {
        Self::Path(key)
    }
}
impl MaskKey {
    fn blur_sigma(&self) -> u32 {
        match self {
            Self::Glyph(k) | Self::Alpha(k) => k.blur_sigma,
            Self::Path(k) => k.blur_sigma,
        }
    }
    fn set_blur_sigma(&mut self, sigma: u32) {
        match self {
            Self::Glyph(k) | Self::Alpha(k) => k.blur_sigma = sigma,
            Self::Path(k) => k.blur_sigma = sigma,
        }
    }
}
struct Entry {
    id: u64,
    mask: Arc<Mask>,
    last_use: u64,
    rect: Option<AtlasRect>,
}
pub(super) struct Cache {
    atlas: GlyphAtlas,
    color_atlas: GlyphAtlas,
    dirty: Vec<AtlasRect>,
    color_dirty: Vec<AtlasRect>,
    entries: FxHashMap<MaskKey, Entry>,
    ids: FxHashMap<u64, MaskKey>,
    /// Ids of cached masks without an atlas slot. A frame's pinned glyphs are
    /// checked against this small set instead of hashing every full mask key.
    unplaced: FxHashSet<u64>,
    bytes: usize,
    byte_budget: usize,
    entry_budget: usize,
    initial_size: u32,
    atlas_limit: u32,
    clock: u64,
    next_id: u64,
    totals: Stats,
    shapes: FxHashMap<ShapeKey, ShapeEntry>,
    shape_budget: usize,
    line_plan_bytes: usize,
    lookup_text: String,
    shape_scale: u32,
    epoch: u64,
}
impl Cache {
    pub fn new() -> Result<Self> {
        Self::with_limits(512, 8192, MASK_BYTE_BUDGET, 128 * 1024)
    }
    pub fn with_limits(
        initial_size: u32,
        atlas_limit: u32,
        byte_budget: usize,
        entry_budget: usize,
    ) -> Result<Self> {
        if byte_budget == 0 || entry_budget == 0 {
            return Err("invalid chrome text cache budget".into());
        }
        Ok(Self {
            atlas: GlyphAtlas::new(initial_size, atlas_limit)?,
            color_atlas: GlyphAtlas::new_color(initial_size, atlas_limit)?,
            dirty: vec![],
            color_dirty: vec![],
            entries: FxHashMap::default(),
            ids: FxHashMap::default(),
            unplaced: FxHashSet::default(),
            bytes: 0,
            byte_budget,
            entry_budget,
            initial_size,
            atlas_limit,
            clock: 0,
            next_id: 0,
            totals: Stats::default(),
            shapes: FxHashMap::default(),
            shape_budget: SHAPE_BUDGET,
            line_plan_bytes: 0,
            lookup_text: String::new(),
            shape_scale: 0,
            epoch: 0,
        })
    }
    fn get(&mut self, key: impl Into<MaskKey>) -> Result<(u64, Arc<Mask>)> {
        let key = key.into();
        self.clock += 1;
        if let Some(entry) = self.entries.get_mut(&key) {
            self.totals.hits += 1;
            entry.last_use = self.clock;
            return Ok((entry.id, entry.mask.clone()));
        }
        self.totals.misses += 1;
        let mask = if key.blur_sigma() == 0 {
            Arc::new(match &key {
                MaskKey::Glyph(key) => glyphs::rasterize(key)?,
                MaskKey::Alpha(key) => glyphs::rasterize(key)?.into_alpha(),
                MaskKey::Path(key) => path_masks::rasterize(key)?,
            })
        } else {
            let mut plain = key.clone();
            plain.set_blur_sigma(0);
            let (_, mask) = self.get(plain)?;
            self.totals.shadow_blurs += 1;
            Arc::new(glyphs::blur(&mask, f32::from_bits(key.blur_sigma()))?)
        };
        self.insert_mask(key, mask)
    }
    fn insert_mask(&mut self, key: MaskKey, mask: Arc<Mask>) -> Result<(u64, Arc<Mask>)> {
        self.next_id += 1;
        let id = self.next_id;
        self.bytes += mask.pixels.len();
        self.ids.insert(id, key.clone());
        self.unplaced.insert(id);
        self.entries.insert(
            key,
            Entry {
                id,
                mask: mask.clone(),
                last_use: self.clock,
                rect: None,
            },
        );
        Ok((id, mask))
    }
    pub fn prepared_path(&mut self, path: &path_masks::PreparedPath) -> Result<Option<Part>> {
        let key = MaskKey::Path(path.key.clone());
        self.clock += 1;
        let (id, mask) = if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_use = self.clock;
            self.totals.hits += 1;
            (entry.id, entry.mask.clone())
        } else {
            self.totals.misses += 1;
            self.insert_mask(key, path.mask.clone())?
        };
        Ok((!mask.empty()).then(|| Part {
            id,
            offset: [mask.bounds[0], -mask.bounds[3]],
            size: [mask.width(), mask.height()],
            format: mask.format,
        }))
    }
    pub fn line(
        &mut self,
        value: &str,
        style: TextStyle,
        max_width: Option<f32>,
        scale: f32,
        phase: f32,
    ) -> Result<Arc<Line>> {
        let (key, shape) = self.shape(value, style, max_width, scale, phase)?;
        // Plans contain stable mask IDs, never atlas coordinates. A mask eviction
        // invalidates the plan; a repack alone does not. Keep the live ink hot in LRU.
        // Origin/credit: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
        if let Some(plan) = self.shapes.get(&key).and_then(|entry| entry.line.as_ref())
            && plan.ids.iter().all(|id| self.ids.contains_key(id))
        {
            for id in &plan.ids {
                self.clock += 1;
                self.entries.get_mut(&self.ids[id]).unwrap().last_use = self.clock;
            }
            self.totals.hits += plan.ids.len() as u64;
            self.totals.line_plan_hits += 1;
            let line = plan.line.clone();
            self.recycle_key(key);
            return Ok(line);
        }
        self.totals.line_plan_misses += 1;
        let line = self.line_from_shape(&shape)?;
        self.remember_line(&key, line.clone());
        self.recycle_key(key);
        Ok(line)
    }

    /// Drops the least recently used eighth in one pass: a full cache costs one
    /// scan per budget/8 misses, never a scan per miss.
    pub fn face_line(&mut self, text: &super::text::FaceText<'_>) -> Result<Arc<Line>> {
        let shape = glyphs::shape_face(text)?;
        self.line_from_shape(&shape)
    }
    fn line_from_shape(&mut self, shape: &Shape) -> Result<Arc<Line>> {
        let mut atoms = Vec::with_capacity(shape.glyphs.len());
        let mut bounds = Vec::with_capacity(shape.glyphs.len());
        for placed in &shape.glyphs {
            let atom = self.get(placed.key.clone())?;
            let b = atom.1.merge_bounds;
            bounds.push(if atom.1.empty() {
                [0; 4]
            } else {
                [
                    b[0] + placed.origin[0],
                    b[1] + placed.origin[1],
                    b[2] + placed.origin[0],
                    b[3] + placed.origin[1],
                ]
            });
            atoms.push(atom);
        }
        let mut parts = Vec::new();
        // Native color ink and foreground-tinted coverage cannot share a
        // component: overlapping text must retain its own foreground color.
        let mut groups = Vec::new();
        for format in [Format::Mask, Format::Bgra] {
            let same_format: Vec<_> = bounds
                .iter()
                .zip(&atoms)
                .map(|(bounds, (_, mask))| {
                    if mask.format == format {
                        *bounds
                    } else {
                        [0; 4]
                    }
                })
                .collect();
            groups.extend(glyphs::connected(&same_format));
        }
        groups.sort_by_key(|group| group[0]);
        for group in groups {
            self.totals.component_requests += 1;
            self.totals.max_component_glyphs = self.totals.max_component_glyphs.max(group.len());
            let ((id, mask), origin) = if group.len() == 1 {
                (atoms[group[0]].clone(), shape.glyphs[group[0]].origin)
            } else {
                self.totals.overlap_requests += 1;
                let (key, origin) = glyphs::component(shape, &group);
                (self.get(key)?, origin)
            };
            if mask.empty() {
                continue;
            }
            parts.push(Part {
                id,
                offset: [
                    origin[0] + mask.bounds[0],
                    shape.height as i32 - origin[1] - mask.bounds[3],
                ],
                size: [mask.width(), mask.height()],
                format: mask.format,
            });
        }
        let line = Arc::new(Line {
            width: shape.width,
            height: shape.height,
            baseline: shape.baseline,
            advance: shape.advance,
            parts,
        });
        Ok(line)
    }

    fn evict_shapes(&mut self) {
        let mut uses: Vec<u64> = self.shapes.values().map(|entry| entry.last_use).collect();
        let count = (uses.len() / 8).max(1);
        let cutoff = *uses.select_nth_unstable(count - 1).1;
        let mut freed = 0;
        self.shapes.retain(|_, entry| {
            let keep = entry.last_use > cutoff;
            if !keep && let Some(line) = &entry.line {
                freed += line.bytes();
            }
            keep
        });
        self.line_plan_bytes -= freed;
    }

    fn recycle_key(&mut self, key: ShapeKey) {
        if key.value.capacity() <= 4096 {
            self.lookup_text = key.value;
        }
    }

    /// Drops least recently used plans until at most `target` bytes remain.
    fn shed_line_plans(&mut self, target: usize) {
        let mut planned: Vec<_> = self
            .shapes
            .iter()
            .filter(|(_, entry)| entry.line.is_some())
            .map(|(key, entry)| (entry.last_use, key.clone()))
            .collect();
        planned.sort_unstable_by_key(|(last_use, _)| *last_use);
        for (_, key) in planned {
            if self.line_plan_bytes <= target {
                break;
            }
            if let Some(plan) = self.shapes.get_mut(&key).and_then(|e| e.line.take()) {
                self.line_plan_bytes -= plan.bytes();
            }
        }
    }
    fn remember_line(&mut self, key: &ShapeKey, line: Arc<Line>) {
        if let Some(previous) = self.shapes.get_mut(key).unwrap().line.take() {
            self.line_plan_bytes -= previous.bytes();
        }
        let mut ids: Vec<_> = line.parts.iter().map(|part| part.id).collect();
        ids.sort_unstable();
        ids.dedup();
        let plan = LinePlan {
            line,
            ids: ids.into_boxed_slice(),
        };
        let bytes = plan.bytes();
        let limit = LINE_PLAN_BUDGET.min(self.byte_budget.saturating_sub(self.bytes));
        if bytes > limit {
            return;
        }
        if self.line_plan_bytes + bytes > limit {
            self.shed_line_plans(limit / 2);
        }
        self.line_plan_bytes += bytes;
        self.shapes.get_mut(key).unwrap().line = Some(plan);
    }

    pub fn shadow_line(
        &mut self,
        value: &str,
        style: TextStyle,
        max_width: Option<f32>,
        scale: f32,
        phase: f32,
        sigma: f32,
    ) -> Result<Line> {
        if !sigma.is_finite() || sigma < 0. {
            return Err("invalid chrome text shadow blur".into());
        }
        self.totals.shadow_requests += 1;
        let mut line = (*self.line(value, style, max_width, scale, phase)?).clone();
        for part in &mut line.parts {
            let mut key = self.ids[&part.id].clone();
            let original = self.entries[&key].mask.bounds;
            if part.format == Format::Bgra
                && let MaskKey::Glyph(glyph) = key
            {
                key = MaskKey::Alpha(glyph);
            }
            key.set_blur_sigma(sigma.to_bits());
            let (id, mask) = self.get(key)?;
            part.id = id;
            part.offset[0] += mask.bounds[0] - original[0];
            part.offset[1] += original[3] - mask.bounds[3];
            part.size = [mask.width(), mask.height()];
            part.format = mask.format;
        }
        Ok(line)
    }

    pub fn shadow_path(&mut self, key: path_masks::Key) -> Result<Option<Part>> {
        self.totals.shadow_requests += 1;
        let (id, mask) = self.get(key)?;
        Ok((!mask.empty()).then(|| Part {
            id,
            offset: [mask.bounds[0], -mask.bounds[3]],
            size: [mask.width(), mask.height()],
            format: mask.format,
        }))
    }

    pub fn record_shadow_quad(&mut self) {
        self.totals.shadow_quads += 1;
    }

    /// Fonts may have changed (installed, removed or reconfigured): reshape everything.
    pub fn invalidate_fonts(&mut self) {
        self.epoch += 1;
        self.shapes.clear();
        self.line_plan_bytes = 0;
    }
    fn shape(
        &mut self,
        value: &str,
        style: TextStyle,
        max_width: Option<f32>,
        scale: f32,
        phase: f32,
    ) -> Result<(ShapeKey, Arc<Shape>)> {
        if scale.to_bits() != self.shape_scale {
            self.shape_scale = scale.to_bits();
            self.invalidate_fonts();
        }
        let mut text = std::mem::take(&mut self.lookup_text);
        text.clear();
        text.push_str(value);
        let key = ShapeKey {
            value: text,
            pixels: style.pixels().to_bits(),
            weight: style.weight,
            mono: style.mono,
            italic: style.italic,
            tracking: style.tracking_em.to_bits(),
            uppercase: style.uppercase,
            max_width: max_width.map(f32::to_bits),
            scale: scale.to_bits(),
            phase: phase.to_bits(),
            epoch: self.epoch,
        };
        self.clock += 1;
        if let Some(entry) = self.shapes.get_mut(&key) {
            self.totals.shape_hits += 1;
            entry.last_use = self.clock;
            return Ok((key, entry.shape.clone()));
        }
        self.totals.shape_misses += 1;
        let shape = Arc::new(glyphs::shape(value, style, max_width, scale, phase)?);
        if self.shapes.len() >= self.shape_budget {
            self.evict_shapes();
        }
        self.shapes.insert(
            key.clone(),
            ShapeEntry {
                shape: shape.clone(),
                last_use: self.clock,
                line: None,
            },
        );
        Ok((key, shape))
    }

    fn oldest(&self, pinned: &FxHashSet<u64>, placed_only: bool) -> Option<u64> {
        self.entries
            .values()
            .filter(|e| !pinned.contains(&e.id) && (!placed_only || e.rect.is_some()))
            .min_by_key(|e| (e.last_use, e.id))
            .map(|e| e.id)
    }
    fn remove(&mut self, id: u64) -> bool {
        let key = self.ids.remove(&id).expect("cache id");
        let entry = self.entries.remove(&key).expect("cache entry");
        self.unplaced.remove(&id);
        self.bytes -= entry.mask.pixels.len();
        self.totals.evictions += 1;
        entry.rect.is_some()
    }
    /// Resolve all text resources before any instances are bound to atlas coordinates.
    /// A repack requires fresh GPU storage, preserving earlier encoded passes.
    pub fn finish(&mut self, ids: &[u64]) -> Result<bool> {
        // Memoized geometry shares the existing CPU cache byte budget. Discard it
        // before evicting ink or refusing an otherwise valid glyph working set.
        if self.bytes + self.line_plan_bytes > self.byte_budget {
            self.shed_line_plans(self.byte_budget.saturating_sub(self.bytes) / 2);
        }
        let pinned: FxHashSet<_> = ids.iter().copied().collect();
        let mut repack = false;
        if self.bytes > self.byte_budget || self.entries.len() > self.entry_budget {
            // Oldest first, as `oldest` picks them, but sorted once: picking each
            // victim by a full scan made a large overrun quadratic and held a
            // window at a full core (`Cache::oldest`, 2026-11-18 sample).
            let mut victims: Vec<_> = self
                .entries
                .values()
                .filter(|e| !pinned.contains(&e.id))
                .map(|e| (e.last_use, e.id))
                .collect();
            victims.sort_unstable();
            let mut victims = victims.into_iter();
            while self.bytes > self.byte_budget || self.entries.len() > self.entry_budget {
                let Some((_, id)) = victims.next() else {
                    return Err("chrome text working set exceeds cache budget".into());
                };
                repack |= self.remove(id);
            }
        }
        let mut ids: Vec<_> = pinned.iter().copied().collect();
        ids.sort_unstable();
        if !repack {
            for id in &ids {
                if !self.unplaced.contains(id) {
                    continue;
                }
                let key = self.ids.get(id).ok_or("missing pinned chrome glyph")?;
                let entry = self.entries.get_mut(key).unwrap();
                if entry.rect.is_some() {
                    continue;
                }
                let (atlas, dirty) = if entry.mask.format == Format::Bgra {
                    (&mut self.color_atlas, &mut self.color_dirty)
                } else {
                    (&mut self.atlas, &mut self.dirty)
                };
                match atlas.insert(entry.mask.width(), entry.mask.height(), &entry.mask.pixels) {
                    Ok(rect) => {
                        entry.rect = Some(rect);
                        dirty.push(rect);
                        self.unplaced.remove(id);
                    }
                    Err(_) => {
                        repack = true;
                        break;
                    }
                }
            }
        }
        if !repack {
            return Ok(false);
        }
        // Repack only the hot half: the least recently used placed masks lose their
        // slot (their pixels stay cached), so the next new glyphs fit without another
        // full repack. Keeping every placed mask made each new glyph repack it all.
        let mut placed: Vec<_> = self
            .entries
            .values()
            .filter(|e| e.rect.is_some() && !pinned.contains(&e.id))
            .map(|e| (e.last_use, e.id))
            .collect();
        placed.sort_unstable();
        for (_, id) in &placed[..placed.len() / 2] {
            let key = self.ids[id].clone();
            self.entries.get_mut(&key).unwrap().rect = None;
            self.unplaced.insert(*id);
        }
        loop {
            let mut retained: Vec<_> = self
                .entries
                .values()
                .filter(|e| e.rect.is_some() || pinned.contains(&e.id))
                .map(|e| (e.id, e.mask.clone()))
                .collect();
            retained.sort_by_key(|(id, m)| {
                (
                    std::cmp::Reverse(m.height()),
                    std::cmp::Reverse(m.width()),
                    *id,
                )
            });
            let mut atlas = GlyphAtlas::new(self.initial_size, self.atlas_limit)?;
            let mut color_atlas = GlyphAtlas::new_color(self.initial_size, self.atlas_limit)?;
            let mut rectangles = Vec::with_capacity(retained.len());
            let mut fits = true;
            for (id, mask) in retained {
                let target = if mask.format == Format::Bgra {
                    &mut color_atlas
                } else {
                    &mut atlas
                };
                match target.insert(mask.width(), mask.height(), &mask.pixels) {
                    Ok(rect) => rectangles.push((id, rect)),
                    Err(_) => {
                        fits = false;
                        break;
                    }
                }
            }
            if fits {
                for e in self.entries.values_mut() {
                    e.rect = None;
                }
                self.unplaced = self.ids.keys().copied().collect();
                for (id, rect) in rectangles {
                    let key = &self.ids[&id];
                    self.entries.get_mut(key).unwrap().rect = Some(rect);
                    self.unplaced.remove(&id);
                }
                self.atlas = atlas;
                self.color_atlas = color_atlas;
                self.dirty.clear();
                self.color_dirty.clear();
                self.totals.rebuilds += 1;
                return Ok(true);
            }
            let Some(victim) = self.oldest(&pinned, true) else {
                return Err("chrome glyph working set exceeds atlas capacity".into());
            };
            self.remove(victim);
        }
    }
    pub fn rect(&self, id: u64) -> Result<AtlasRect> {
        self.ids
            .get(&id)
            .and_then(|key| self.entries.get(key))
            .and_then(|e| e.rect)
            .ok_or_else(|| "unresolved chrome glyph".into())
    }
    pub fn upload(&mut self) -> (&GlyphAtlas, &mut Vec<AtlasRect>) {
        (&self.atlas, &mut self.dirty)
    }
    pub fn upload_color(&mut self) -> (&GlyphAtlas, &mut Vec<AtlasRect>) {
        (&self.color_atlas, &mut self.color_dirty)
    }
    /// The frame log's miss and shadow counters, without walking every mask.
    pub fn counters(&self) -> (u64, u64) {
        (self.totals.misses, self.totals.shadow_requests)
    }
    pub fn stats(&self) -> Stats {
        let mut stats = self.totals;
        stats.shape_entries = self.shapes.len();
        stats.line_plan_bytes = self.line_plan_bytes;
        stats.atlas_size = self.atlas.size();
        stats.color_atlas_size = self.color_atlas.size();
        stats.cached_mask_bytes = self.bytes;
        for (key, entry) in &self.entries {
            if entry.mask.format == Format::Bgra {
                stats.color_entries += 1;
            }
            if key.blur_sigma() != 0 {
                stats.shadow_mask_bytes += entry.mask.pixels.len();
            }
            if let MaskKey::Glyph(key) = key {
                if key.glyphs.len() == 1 {
                    stats.glyph_entries += 1;
                } else {
                    stats.overlap_entries += 1;
                }
            }
            if let Some(rect) = entry.rect {
                stats.atlas_entries += 1;
                stats.atlas_mask_pixels += usize::from(rect.width) * usize::from(rect.height);
            }
        }
        stats
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    // Budget eviction removes the least recently used unpinned masks first and
    // keeps exactly the newest ones, as picking each victim by a full scan did,
    // but sorts once: a large overrun no longer costs one scan per victim.
    #[test]
    fn budget_eviction_keeps_exactly_the_newest_masks() {
        let budget = 20;
        let mut cache = Cache::with_limits(512, 8192, 512 * 1024 * 1024, budget).unwrap();
        let style = TextStyle::default();
        for c in ('a'..='z')
            .chain('A'..='Z')
            .chain('0'..='9')
            .chain('à'..='ÿ')
        {
            cache.line(&c.to_string(), style, None, 1., 0.).unwrap();
        }
        assert!(
            cache.entries.len() > budget * 3,
            "{} masks",
            cache.entries.len()
        );
        let mut by_age: Vec<_> = cache.entries.values().map(|e| (e.last_use, e.id)).collect();
        by_age.sort_unstable();
        let newest: FxHashSet<u64> = by_age[by_age.len() - budget..]
            .iter()
            .map(|(_, id)| *id)
            .collect();
        cache.finish(&[]).unwrap();
        let kept: FxHashSet<u64> = cache.entries.values().map(|e| e.id).collect();
        assert_eq!(kept, newest);
    }
    #[test]
    fn line_plans_reuse_geometry_but_rebuild_after_mask_eviction() {
        let mut cache = Cache::new().unwrap();
        let style = TextStyle::default();
        let text = "Executor 🦊 界e\u{301}";
        let first = cache.line(text, style, None, 2., 0.25).unwrap();
        let again = cache.line(text, style, None, 2., 0.25).unwrap();
        assert!(Arc::ptr_eq(&first, &again));
        assert_eq!(cache.stats().line_plan_hits, 1);
        let ink: Vec<_> = first
            .parts
            .iter()
            .map(|p| {
                (
                    p.offset,
                    p.size,
                    p.format,
                    cache.entries[&cache.ids[&p.id]].mask.pixels.clone(),
                )
            })
            .collect();
        // This is the same retirement used by budget eviction, not a font/shape miss.
        let removed = first.parts[0].id;
        cache.remove(removed);
        let fresh = cache.line(text, style, None, 2., 0.25).unwrap();
        assert!(!Arc::ptr_eq(&first, &fresh));
        assert!(fresh.parts.iter().all(|p| p.id != removed));
        let rebuilt: Vec<_> = fresh
            .parts
            .iter()
            .map(|p| {
                (
                    p.offset,
                    p.size,
                    p.format,
                    cache.entries[&cache.ids[&p.id]].mask.pixels.clone(),
                )
            })
            .collect();
        assert_eq!(
            ink, rebuilt,
            "retired IDs must rebuild the identical native ink"
        );
        let pins: Vec<_> = fresh.parts.iter().map(|p| p.id).collect();
        cache.finish(&pins).unwrap();
        assert!(pins.iter().all(|id| cache.rect(*id).is_ok()));
        assert!(Arc::ptr_eq(
            &fresh,
            &cache.line(text, style, None, 2., 0.25).unwrap()
        ));
        cache.invalidate_fonts();
        let restored = cache.line(text, style, None, 2., 0.25).unwrap();
        assert!(
            !Arc::ptr_eq(&fresh, &restored),
            "font epoch A/B/A must retire old plans"
        );
    }

    #[test]
    fn line_plans_share_the_mask_budget_and_shadows_cannot_mutate_base_geometry() {
        let mut cache = Cache::with_limits(512, 8192, 128 * 1024, 4096).unwrap();
        let style = TextStyle::default();
        let base = cache.line("🦊 retained ink", style, None, 1., 0.).unwrap();
        let before: Vec<_> = base
            .parts
            .iter()
            .map(|p| (p.id, p.offset, p.size, p.format))
            .collect();
        cache
            .shadow_line("🦊 retained ink", style, None, 1., 0., 2.)
            .unwrap();
        assert_eq!(
            before,
            base.parts
                .iter()
                .map(|p| (p.id, p.offset, p.size, p.format))
                .collect::<Vec<_>>()
        );
        for i in 0..100 {
            let line = cache
                .line(&format!("work {i} ").repeat(20), style, None, 1., 0.)
                .unwrap();
            let pins: Vec<_> = line.parts.iter().map(|p| p.id).collect();
            cache.finish(&pins).unwrap();
            let stats = cache.stats();
            assert!(stats.line_plan_bytes <= LINE_PLAN_BUDGET);
            assert!(stats.line_plan_bytes + stats.cached_mask_bytes <= cache.byte_budget);
            assert_eq!(
                cache.line_plan_bytes,
                cache
                    .shapes
                    .values()
                    .filter_map(|entry| entry.line.as_ref())
                    .map(LinePlan::bytes)
                    .sum::<usize>()
            );
        }
        cache.invalidate_fonts();
        assert_eq!(cache.stats().line_plan_bytes, 0);
    }
    #[test]
    fn repeated_text_frame_cpu_profile() {
        let measured = std::env::var_os("BBOXY_RENDER_PROFILE").is_some();
        let iterations = if measured { 100 } else { 2 };
        let mut cache = Cache::new().unwrap();
        let style = TextStyle::default();
        for count in [16, 128] {
            let lines: Vec<_> = (0..count).map(|i| format!(
                "Executor Vesper {i}: render the same readable conversation, including 界e\u{301} and 🦊, without rebuilding unchanged glyph geometry."
            )).collect();
            for line in &lines {
                cache.line(line, style, None, 2., 0.).unwrap();
            }
            let mut samples = Vec::with_capacity(iterations);
            for _ in 0..iterations {
                let start = std::time::Instant::now();
                for line in &lines {
                    std::hint::black_box(cache.line(line, style, None, 2., 0.).unwrap());
                }
                samples.push(start.elapsed().as_micros());
            }
            samples.sort_unstable();
            if measured {
                println!(
                    "RENDER_TEXT_CPU {}",
                    serde_json::json!({
                        "lines": count, "samples": iterations,
                        "p50_us": samples[iterations / 2],
                        "p99_us": samples[(iterations * 99 / 100).min(iterations - 1)],
                        "boundary": "CPU cached chrome text preparation; no GPU/present/native input claim"
                    })
                );
            }
        }
    }
    // keeps: shared native color cache — independent atlas coordinates survive LRU repacks.
    #[test]
    fn color_and_mask_working_sets_repack_together_without_losing_native_pixels() {
        let mut cache = Cache::with_limits(32, 256, 16_384, 6).unwrap();
        for emoji in ["👩🏽‍💻", "👨‍👩‍👧‍👦", "🇺🇦", "❤️", "1️⃣", "🏳️‍🌈", "😀", "👍🏽"]
        {
            let line = cache
                .line(&format!("🦊 A {emoji}"), TextStyle::default(), None, 1., 0.)
                .unwrap();
            let pins: Vec<_> = line.parts.iter().map(|p| p.id).collect();
            cache.finish(&pins).unwrap();
            assert!(line.parts.iter().any(|part| part.format == Format::Bgra));
            assert!(line.parts.iter().any(|part| part.format == Format::Mask));
            for part in &line.parts {
                let rect = cache.rect(part.id).unwrap();
                let mask = &cache.entries[&cache.ids[&part.id]].mask;
                let atlas = if part.format == Format::Bgra {
                    &cache.color_atlas
                } else {
                    &cache.atlas
                };
                let channels = part.format.channels();
                for row in 0..usize::from(rect.height) {
                    let start = ((usize::from(rect.y) + row) * atlas.size() as usize
                        + usize::from(rect.x))
                        * channels;
                    let width = usize::from(rect.width) * channels;
                    assert_eq!(
                        &atlas.pixels()[start..start + width],
                        &mask.pixels[row * width..(row + 1) * width]
                    );
                }
            }
        }
        assert!(cache.stats().evictions > 0);
        assert!(cache.stats().rebuilds > 0);
        assert!(cache.entries.len() <= 6);
    }

    // keeps: spec renderer §1 — retained glyph working sets and changed-only atlas uploads
    #[test]
    fn path_and_text_masks_share_pins_eviction_and_repacked_uvs() {
        use bbt_ui_model::draw::{PathCommand, PathStroke};
        let mut cache = Cache::with_limits(32, 128, 4096, 16).unwrap();
        let key = path_masks::Key::new(
            &[PathCommand::Move([-4., -4.]), PathCommand::Line([4., 4.])],
            &PathStroke {
                width: 1.5,
                ..Default::default()
            },
            false,
            1.,
            1.,
            [0.25, 0.5],
            1.,
        )
        .unwrap();
        let path = cache.shadow_path(key.clone()).unwrap().unwrap();
        let misses = cache.stats().misses;
        assert_eq!(cache.shadow_path(key).unwrap().unwrap().id, path.id);
        assert_eq!(cache.stats().misses, misses);
        for value in [
            "ABC", "DEF", "GHI", "JKL", "MNO", "PQR", "STU", "VWX", "YZ1", "234", "567", "890",
        ] {
            let line = cache
                .line(value, TextStyle::default(), None, 1., 0.)
                .unwrap();
            let mut pins: Vec<_> = line.parts.iter().map(|p| p.id).collect();
            pins.push(path.id);
            cache.finish(&pins).unwrap();
            for id in pins {
                let rect = cache.rect(id).unwrap();
                let mask = &cache.entries[&cache.ids[&id]].mask;
                for row in 0..usize::from(rect.height) {
                    let at = (usize::from(rect.y) + row) * cache.atlas.size() as usize
                        + usize::from(rect.x);
                    assert_eq!(
                        &cache.atlas.pixels()[at..at + usize::from(rect.width)],
                        &mask.pixels
                            [row * usize::from(rect.width)..(row + 1) * usize::from(rect.width)]
                    );
                }
            }
        }
        assert!(cache.stats().evictions > 0);
        assert!(cache.stats().rebuilds > 0);
        assert!(cache.stats().cached_mask_bytes <= 4096);
        assert!(cache.entries.len() <= 16);
    }
    fn same(a: &Line, b: &Line) -> bool {
        (a.width, a.height, a.advance.to_bits(), a.parts.len())
            == (b.width, b.height, b.advance.to_bits(), b.parts.len())
            && a.parts
                .iter()
                .zip(&b.parts)
                .all(|(p, q)| (p.id, p.offset, p.size) == (q.id, q.offset, q.size))
    }
    // keeps: spec renderer §1 — retained glyph working sets and changed-only atlas uploads
    #[test]
    fn unchanged_lines_reuse_their_shape_and_every_input_is_in_the_key() {
        let mut cache = Cache::new().unwrap();
        let style = TextStyle::default();
        let first = cache
            .line("Vesper · 9.13 ms", style, None, 2., 0.25)
            .unwrap();
        let again = cache
            .line("Vesper · 9.13 ms", style, None, 2., 0.25)
            .unwrap();
        assert!(same(&first, &again));
        let stats = cache.stats();
        assert_eq!((stats.shape_misses, stats.shape_hits), (1, 1));
        let variants: [(&str, TextStyle, Option<f32>, f32); 8] = [
            ("Vesper · 9.14 ms", style, None, 0.25),
            (
                "Vesper · 9.13 ms",
                TextStyle {
                    weight: 600,
                    ..style
                },
                None,
                0.25,
            ),
            (
                "Vesper · 9.13 ms",
                TextStyle {
                    mono: true,
                    ..style
                },
                None,
                0.25,
            ),
            (
                "Vesper · 9.13 ms",
                TextStyle {
                    italic: true,
                    ..style
                },
                None,
                0.25,
            ),
            (
                "Vesper · 9.13 ms",
                TextStyle {
                    tracking_em: 0.1,
                    ..style
                },
                None,
                0.25,
            ),
            (
                "Vesper · 9.13 ms",
                TextStyle {
                    uppercase: true,
                    ..style
                },
                None,
                0.25,
            ),
            ("Vesper · 9.13 ms", style, Some(40.), 0.25),
            ("Vesper · 9.13 ms", style, None, 0.5),
        ];
        for (value, style, max_width, phase) in variants {
            cache.line(value, style, max_width, 2., phase).unwrap();
        }
        let stats = cache.stats();
        assert_eq!((stats.shape_misses, stats.shape_hits), (9, 1));
        assert_eq!(stats.shape_entries, 9);
    }
    // keeps: spec renderer §1 — retained glyph working sets and changed-only atlas uploads
    #[test]
    fn shapes_evict_least_recent_and_clear_on_scale_or_font_change() {
        const SHAPE_BUDGET: usize = 64;
        let mut cache = Cache::new().unwrap();
        cache.shape_budget = SHAPE_BUDGET;
        let style = TextStyle::default();
        for i in 0..=SHAPE_BUDGET {
            cache.line(&i.to_string(), style, None, 1., 0.).unwrap();
        }
        // One batch dropped the oldest eighth.
        assert_eq!(
            cache.stats().shape_entries,
            SHAPE_BUDGET - SHAPE_BUDGET / 8 + 1
        );
        let misses = cache.stats().shape_misses;
        cache.line("0", style, None, 1., 0.).unwrap();
        assert_eq!(
            cache.stats().shape_misses,
            misses + 1,
            "the oldest shape was evicted"
        );
        cache
            .line(&SHAPE_BUDGET.to_string(), style, None, 1., 0.)
            .unwrap();
        assert_eq!(
            cache.stats().shape_misses,
            misses + 1,
            "the newest shape stayed"
        );

        let at1 = cache.line("scale", style, None, 1., 0.).unwrap();
        cache.line("scale", style, None, 2., 0.).unwrap();
        assert_eq!(
            cache.stats().shape_entries,
            1,
            "a scale change clears shapes"
        );
        let back = cache.line("scale", style, None, 1., 0.).unwrap();
        assert!(same(&at1, &back));
        let misses = cache.stats().shape_misses;
        cache.invalidate_fonts();
        assert_eq!(cache.stats().shape_entries, 0);
        cache.line("scale", style, None, 1., 0.).unwrap();
        assert_eq!(cache.stats().shape_misses, misses + 1);
    }
    // keeps: spec renderer §1 — retained glyph working sets and changed-only atlas uploads
    #[test]
    fn reordered_text_reuses_cached_glyph_phases() {
        let mut cache = Cache::new().unwrap();
        for phase in [0., 0.25, 0.5, 0.75] {
            let a = cache
                .line("ABC", TextStyle::default(), None, 1., phase)
                .unwrap();
            cache
                .finish(&a.parts.iter().map(|p| p.id).collect::<Vec<_>>())
                .unwrap();
        }
        let first = cache.stats();
        let b = cache
            .line("CBA", TextStyle::default(), None, 1., 0.)
            .unwrap();
        cache
            .finish(&b.parts.iter().map(|p| p.id).collect::<Vec<_>>())
            .unwrap();
        let later = cache.stats();
        assert_eq!(first.glyph_entries, later.glyph_entries);
        assert_eq!(
            later.misses - first.misses,
            (later.overlap_entries - first.overlap_entries) as u64
        );
        assert!(later.hits > first.hits);
        assert_eq!(later.evictions, 0);
    }
    // keeps: spec renderer §1 — retained glyph working sets and changed-only atlas uploads
    #[test]
    fn native_font_cache_moves_from_initializing_worker_to_renderer_thread() {
        fn assert_send<T: Send>() {}
        assert_send::<super::super::ChromeRenderer>();
        let mut cache = Cache::new().unwrap();
        let value = "AV fi · 許可 👩‍💻";
        let first = cache
            .line(value, TextStyle::default(), None, 1., 0.25)
            .unwrap();
        cache
            .finish(&first.parts.iter().map(|p| p.id).collect::<Vec<_>>())
            .unwrap();
        let expected = cache.atlas.pixels().to_vec();
        let misses = cache.stats().misses;
        let cache = std::thread::spawn(move || {
            let same = cache
                .line(value, TextStyle::default(), None, 1., 0.25)
                .unwrap();
            assert!(
                !cache
                    .finish(&same.parts.iter().map(|p| p.id).collect::<Vec<_>>())
                    .unwrap()
            );
            cache
        })
        .join()
        .unwrap();
        assert_eq!(cache.stats().misses, misses);
        assert_eq!(cache.atlas.pixels(), expected);
    }
    // keeps: spec renderer §1 — retained glyph working sets and changed-only atlas uploads
    #[test]
    fn lru_evicts_unpinned_masks_and_repack_keeps_the_current_working_set() {
        let mut cache = Cache::with_limits(32, 128, 4096, 16).unwrap();
        let a = cache
            .line("ABC", TextStyle::default(), None, 1., 0.)
            .unwrap();
        let keep = a.parts[0].id;
        cache
            .finish(&a.parts.iter().map(|p| p.id).collect::<Vec<_>>())
            .unwrap();
        let old = cache.rect(keep).unwrap();
        for value in [
            "DEF", "GHI", "JKL", "MNO", "PQR", "STU", "VWX", "YZ1", "234", "567", "890",
        ] {
            let line = cache
                .line(value, TextStyle::default(), None, 1., 0.)
                .unwrap();
            let mut pins: Vec<_> = line.parts.iter().map(|p| p.id).collect();
            pins.push(keep);
            cache.finish(&pins).unwrap();
            let rect = cache.rect(keep).unwrap();
            let key = &cache.ids[&keep];
            let mask = &cache.entries[key].mask;
            for row in 0..u32::from(rect.height) {
                let at =
                    ((u32::from(rect.y) + row) * cache.atlas.size() + u32::from(rect.x)) as usize;
                assert_eq!(
                    &cache.atlas.pixels()[at..at + usize::from(rect.width)],
                    &mask.pixels[row as usize * usize::from(rect.width)
                        ..(row as usize + 1) * usize::from(rect.width)]
                );
            }
        }
        assert!(cache.stats().evictions > 0);
        assert!(cache.stats().rebuilds > 0);
        assert!(cache.stats().cached_mask_bytes <= 4096);
        assert!(cache.entries.len() <= 16);
        assert!(cache.rect(keep).is_ok());
        let _ = old;
    }
}
