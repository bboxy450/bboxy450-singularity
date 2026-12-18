// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Bitmap images and SVGs share a premultiplied atlas. SVG rasters are retained
//! at their requested physical size; a warm draw does no rasterisation/upload.
use crate::Result;
use std::collections::{HashMap, HashSet};
#[derive(Debug, Clone)]
pub struct Image {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_bitmaps_keep_uvs_stable_and_refuse_invalid_geometry() {
        let mut atlas=IconAtlas::new(Vec::<Image>::new()).unwrap();
        let image=Image {name:"document/A".into(),width:2,height:1,rgba:[255,0,0,255].repeat(2)};
        atlas.add_bitmap(&image).unwrap();
        let original=atlas.rects["document/A"];
        let shelf=atlas.shelf;
        atlas.add_bitmap(&image).unwrap();
        assert_eq!(atlas.shelf,shelf,"an immutable repeated key cannot allocate twice");
        atlas.add_bitmap(&Image {name:"document/B".into(),..image.clone()}).unwrap();
        assert_eq!(atlas.rects["document/A"],original);
        assert!(atlas.add_bitmap(&Image {name:"invalid".into(),width:0,..image}).is_err());
        assert!(!atlas.rects.contains_key("invalid"));
    }

    #[test]
    fn a_full_atlas_degrades_instead_of_failing_the_frame() {
        let mut atlas=IconAtlas::new(Vec::<Image>::new()).unwrap();
        let big=|name:&str| Image {name:name.into(),width:1500,height:920,rgba:vec![255;1500*920*4]};
        atlas.add_bitmap(&big("a")).unwrap();
        atlas.add_bitmap(&big("b")).unwrap();
        // Two rows of 921 leave no room for a 700-row minified copy.
        assert_eq!(atlas.image("a",[1400.,700.],1.).unwrap(),atlas.rects["a"]);
        let shelf=atlas.shelf;
        atlas.add_bitmap(&big("c")).unwrap();
        assert!(atlas.is_refused("c") && !atlas.rects.contains_key("c"));
        atlas.add_bitmap(&big("c")).unwrap();
        assert_eq!(atlas.shelf,shelf);
        assert!(!atlas.is_refused("a"));
    }

    #[test]
    fn a_full_atlas_evicts_stale_bitmaps_at_the_next_submission_boundary() {
        let big=|name:&str| Image {name:name.into(),width:1500,height:920,rgba:vec![255;1500*920*4]};
        let pinned=Image {name:"pinned".into(),width:2,height:2,rgba:vec![255;16]};
        let mut atlas=IconAtlas::new(vec![pinned]).unwrap();
        atlas.add_bitmap(&big("old")).unwrap();
        atlas.add_bitmap(&big("kept")).unwrap();
        for _ in 0..=LIVE {
            atlas.begin_frame();
            atlas.add_bitmap(&big("kept")).unwrap();
        }
        assert!(atlas.rects.contains_key("old"),"nothing is evicted while there is room");
        atlas.dirty.clear();
        atlas.add_bitmap(&big("new")).unwrap();
        assert!(atlas.is_refused("new") && atlas.is_full());
        atlas.begin_frame();
        assert!(!atlas.is_full() && !atlas.is_refused("new"));
        assert!(!atlas.bitmaps.contains_key("old") && !atlas.rects.contains_key("old"));
        assert_eq!(atlas.dirty,[[0,0,atlas.size,atlas.size]]);
        atlas.add_bitmap(&big("new")).unwrap();
        for name in ["pinned","kept","new"] {
            let [x,y,w,h]=atlas.rects[name].map(|v| v as u32);
            let at=|x:u32,y:u32| atlas.pixels[((y*atlas.size+x)*4) as usize];
            assert_eq!([at(x,y),at(x+w-1,y+h-1),at(x+w,y)],[255,255,0],"{name}");
        }
        assert!(atlas.image("old",[8.,8.],1.).is_err());
        // An evicted bitmap its owner never registers again is skipped, not fatal.
        assert!(atlas.skips("old") && atlas.skips("never") && !atlas.skips("kept"));
    }

    #[test]
    fn a_frame_that_cannot_fit_does_not_repack_at_every_submission() {
        let big=|name:&str| Image {name:name.into(),width:1500,height:920,rgba:vec![255;1500*920*4]};
        let mut atlas=IconAtlas::new(Vec::<Image>::new()).unwrap();
        let mut repacks=0;
        for _ in 0..REPACK_EVERY*2 {
            for name in ["a","b","c"] { atlas.add_bitmap(&big(name)).unwrap(); }
            atlas.dirty.clear();
            atlas.begin_frame();
            repacks+=atlas.dirty.len();
        }
        assert!(repacks<=3,"{repacks}");
    }

    const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M3 3L21 21M3 21L21 3" fill="none" stroke="white" stroke-width="2.4" stroke-linecap="round"/></svg>"#;

    // keeps: spec renderer §1/§1a — immutable icon rasters, minification and bounded atlas reuse
    #[test]
    fn bitmap_minification_integrates_footprints_and_reuses_the_atlas_entry() {
        let image = Image {
            name: "bars".into(),
            width: 64,
            height: 64,
            rgba: (0..64 * 64)
                .flat_map(|i| {
                    let v = if i % 64 % 3 == 0 { 255 } else { 0 };
                    [v, v, v, 255]
                })
                .collect(),
        };
        let mut atlas = IconAtlas::new(vec![image]).unwrap();
        let rect = atlas.image("bars", [8., 8.], 1.).unwrap();
        assert_eq!(rect[2..], [8., 8.]);
        for y in 0..8 {
            for x in 0..8 {
                let at = (((rect[1] as u32 + y) * atlas.size + rect[0] as u32 + x) * 4) as usize;
                let v = if x % 3 == 2 { 64 } else { 96 };
                assert_eq!(&atlas.pixels[at..at + 4], &[v, v, v, 255]);
            }
        }
        let shelf = atlas.shelf;
        let dirty = atlas.dirty.len();
        assert_eq!(atlas.image("bars", [8., 8.], 1.).unwrap(), rect);
        assert_eq!(atlas.shelf, shelf);
        assert_eq!(atlas.dirty.len(), dirty);
        assert_eq!(
            atlas.image("bars", [128., 128.], 2.).unwrap(),
            atlas.rects["bars"]
        );
        assert!(atlas.image("bars", [f32::NAN, 8.], 1.).is_err());
        assert!(atlas.image("bars", [8., 8.], 0.).is_err());
    }

    // keeps: spec renderer §1/§1a — immutable icon rasters, minification and bounded atlas reuse
    #[test]
    fn transparent_bitmap_texels_contribute_no_hidden_rgb_to_minification() {
        let mut atlas = IconAtlas::new(vec![Image {
            name: "alpha".into(),
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 0, 0, 0, 255, 255],
        }])
        .unwrap();
        let rect = atlas.image("alpha", [1., 1.], 1.).unwrap();
        let at = ((rect[1] as u32 * atlas.size + rect[0] as u32) * 4) as usize;
        assert_eq!(&atlas.pixels[at..at + 4], &[0, 0, 128, 128]);
    }

    // keeps: spec renderer §1/§1a — immutable icon rasters, minification and bounded atlas reuse
    #[test]
    fn size_and_scale_cache_preserves_prior_rasters_and_rejects_unbounded_inputs() {
        let mut atlas = IconAtlas::new(Assets::with_svgs(vec![], &[("cross", SVG)])).unwrap();
        let small = atlas.raster("cross", [14., 14.], 1.).unwrap();
        let original = atlas.pixels.clone();
        let shelf = atlas.shelf;
        assert_eq!(atlas.raster("cross", [14., 14.], 1.).unwrap(), small);
        assert_eq!(atlas.shelf, shelf);
        assert_eq!(
            atlas.dirty.len(),
            1,
            "warm rasters do not need another upload"
        );
        assert_eq!(atlas.pixels, original);
        let large = atlas.raster("cross", [28., 28.], 2.).unwrap();
        assert_eq!(&large[2..], &[28., 28.]);
        assert_ne!(small[..2], large[..2]);
        let other_scale = atlas.raster("cross", [14., 14.], 2.).unwrap();
        assert_ne!(small[..2], other_scale[..2]);
        assert_eq!(atlas.rasters.len(), 3);
        assert!(atlas.raster("missing", [14., 14.], 1.).is_err());
        for size in [0., -1., f32::NAN, f32::INFINITY, 2048.] {
            assert!(atlas.raster("cross", [size, 14.], 1.).is_err());
        }
        assert!(atlas.raster("cross", [14., 14.], f32::NAN).is_err());
    }
}
#[derive(Default)]
pub struct Assets {
    pub bitmaps: Vec<Image>,
    pub svgs: Vec<(String, String)>,
}
impl Assets {
    pub fn with_svgs(bitmaps: Vec<Image>, svgs: &[(&str, &str)]) -> Self {
        Self {
            bitmaps,
            svgs: svgs
                .iter()
                .map(|(name, source)| ((*name).into(), (*source).into()))
                .collect(),
        }
    }
}
impl From<Vec<Image>> for Assets {
    fn from(bitmaps: Vec<Image>) -> Self {
        Self {
            bitmaps,
            ..Self::default()
        }
    }
}
const PINNED: u64 = u64::MAX;
const LIVE: u64 = 8;
const REPACK_EVERY: u64 = 600;
#[derive(Hash, PartialEq, Eq)]
struct RasterKey {
    name: String,
    physical_size: [u32; 2],
    scale: u32,
}
pub struct IconAtlas {
    pub size: u32,
    pub pixels: Vec<u8>,
    pub rects: HashMap<String, [f32; 4]>,
    bitmaps: HashMap<String, Image>,
    /// Valid bitmaps that arrived after the atlas filled. They draw nothing
    /// until the next repack; a full atlas must not end the frame, and so the app.
    refused: HashSet<String>,
    /// Unregistered keys already named on stderr.
    missing: HashSet<String>,
    /// The submission each bitmap was last registered or drawn in; startup
    /// assets hold `PINNED` and are never evicted.
    seen: HashMap<String, u64>,
    frame: u64,
    /// An insert failed since the last repack.
    full: bool,
    repacked_at: u64,
    trees: HashMap<String, resvg::usvg::Tree>,
    rasters: HashMap<RasterKey, [f32; 4]>,
    shelf: [u32; 3],
    pub(super) dirty: Vec<[u32; 4]>,
}
impl IconAtlas {
    pub fn new(assets: impl Into<Assets>) -> Result<Self> {
        let assets = assets.into();
        let size = 2048u32;
        let mut atlas = Self {
            size,
            pixels: vec![0; (size * size * 4) as usize],
            rects: HashMap::new(),
            bitmaps: HashMap::new(),
            refused: HashSet::new(),
            missing: HashSet::new(),
            seen: HashMap::new(),
            frame: 0,
            full: false,
            repacked_at: 0,
            trees: HashMap::new(),
            rasters: HashMap::new(),
            shelf: [0; 3],
            dirty: Vec::new(),
        };
        for image in assets.bitmaps { atlas.add_bitmap(&image)?; }
        if atlas.full { return Err("startup icons exceed the atlas".into()); }
        for seen in atlas.seen.values_mut() { *seen = PINNED; }
        for (name, source) in assets.svgs {
            if atlas.rects.contains_key(&name) || atlas.trees.contains_key(&name) {
                return Err(format!("duplicate icon asset: {name}").into());
            }
            let tree = resvg::usvg::Tree::from_str(&source, &Default::default())
                .map_err(|error| format!("invalid SVG {name}: {error}"))?;
            atlas.trees.insert(name, tree);
        }
        Ok(atlas)
    }
    /// Immutable host asset keys. Decoding and file IO belong to the caller's worker.
    pub fn add_bitmap(&mut self, image: &Image) -> Result<()> {
        if self.touch(&image.name) || self.refused.contains(&image.name) { return Ok(()); }
        self.validate_size(image.width,image.height,image.rgba.len())?;
        if self.trees.contains_key(&image.name) { return Err("duplicate SVG/image key".into()); }
        let mut image=image.clone();
        for pixel in image.rgba.as_chunks_mut::<4>().0 {
            let alpha=u32::from(pixel[3]);
            for channel in &mut pixel[..3] { *channel=((u32::from(*channel)*alpha+127)/255) as u8; }
        }
        // The size is valid, so the only failure left is a full atlas.
        let Ok(rect)=self.insert(image.width,image.height,&image.rgba) else {
            self.refused.insert(image.name);
            return Ok(());
        };
        self.seen.insert(image.name.clone(),self.frame);
        self.rects.insert(image.name.clone(),rect);
        self.bitmaps.insert(image.name.clone(),image);
        Ok(())
    }
    fn validate_size(&self, width: u32, height: u32, bytes: usize) -> Result<()> {
        if width == 0
            || height == 0
            || width >= self.size
            || height >= self.size
            || bytes != (width * height * 4) as usize
        {
            return Err("invalid icon image".into());
        }
        Ok(())
    }
    fn insert(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<[f32; 4]> {
        self.validate_size(width, height, rgba.len())?;
        let [mut x, mut y, mut row] = self.shelf;
        if x + width + 1 > self.size {
            x = 0;
            y += row;
            row = 0;
        }
        if y + height + 1 > self.size {
            self.full = true;
            return Err("icon atlas capacity exhausted".into());
        }
        for dy in 0..height {
            let offset = (((y + dy) * self.size + x) * 4) as usize;
            let src = (dy * width * 4) as usize;
            self.pixels[offset..offset + (width * 4) as usize]
                .copy_from_slice(&rgba[src..src + (width * 4) as usize]);
        }
        self.shelf = [x + width + 1, y, row.max(height + 1)];
        self.dirty.push([x, y, width, height]);
        Ok([x as f32, y as f32, width as f32, height as f32])
    }
    /// A bitmap the full atlas could not hold; the caller skips its draw.
    #[cfg(test)]
    pub(super) fn is_refused(&self, name: &str) -> bool {
        self.refused.contains(name)
    }
    /// A bitmap this frame cannot draw: refused by a full atlas, evicted by a
    /// repack and not registered again, or never registered. The caller skips
    /// the draw; one missing picture must not end the frame, and so the app.
    /// Each unregistered key is named once on stderr.
    pub(super) fn skips(&mut self, name: &str) -> bool {
        if self.bitmaps.contains_key(name) {
            return false;
        }
        if !self.refused.contains(name) && self.missing.insert(name.into()) {
            eprintln!("unregistered bitmap skipped: {name}");
        }
        true
    }
    /// An insert failed and no repack has made room yet.
    pub(super) fn is_full(&self) -> bool {
        self.full
    }
    fn touch(&mut self, name: &str) -> bool {
        let Some(seen) = self.seen.get_mut(name) else { return false };
        if *seen != PINNED { *seen = self.frame; }
        true
    }
    /// A submission boundary: no encoded draw still reads the atlas, so a full
    /// one may be repacked here. Bitmaps not registered or drawn within the
    /// last `LIVE` submissions are dropped, with every minified copy and SVG
    /// raster; those are rebuilt on their next draw. With nothing stale, the
    /// copies alone are reclaimed at most once per `REPACK_EVERY` submissions,
    /// so a frame that cannot fit does not re-upload the atlas each time.
    pub(super) fn begin_frame(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        let live = |seen: u64| seen == PINNED || seen + LIVE >= frame;
        if !self.full
            || (frame - self.repacked_at < REPACK_EVERY && self.seen.values().all(|s| live(*s)))
        {
            return;
        }
        self.seen.retain(|_, seen| live(*seen));
        self.bitmaps.retain(|name, _| self.seen.contains_key(name));
        self.pixels.fill(0);
        self.shelf = [0; 3];
        self.rects.clear();
        self.rasters.clear();
        self.refused.clear();
        self.full = false;
        self.repacked_at = frame;
        // Startup assets first, then tallest first: shelves waste least that way.
        let mut names: Vec<String> = self.bitmaps.keys().cloned().collect();
        names.sort_by_key(|name| {
            (self.seen[name] != PINNED, std::cmp::Reverse(self.bitmaps[name].height), name.clone())
        });
        for name in names {
            let image = self.bitmaps.remove(&name).unwrap();
            match self.insert(image.width, image.height, &image.rgba) {
                Ok(rect) => {
                    self.rects.insert(name.clone(), rect);
                    self.bitmaps.insert(name, image);
                }
                Err(_) => {
                    self.seen.remove(&name);
                    self.refused.insert(name);
                }
            }
        }
        self.dirty.clear();
        self.dirty.push([0, 0, self.size, self.size]);
    }
    pub(super) fn is_svg(&self, name: &str) -> bool {
        self.trees.contains_key(name)
    }
    /// Integrate source texels before minification; one level-zero bilinear
    /// sample cannot represent a footprint spanning many source pixels.
    pub(super) fn image(
        &mut self,
        name: &str,
        physical_size: [f32; 2],
        scale: f32,
    ) -> Result<[f32; 4]> {
        if !scale.is_finite()
            || scale <= 0.
            || physical_size.iter().any(|v| !v.is_finite() || *v <= 0.)
        {
            return Err("invalid bitmap size or scale".into());
        }
        self.touch(name);
        let image = self.bitmaps.get(name).ok_or("unregistered bitmap")?;
        let width = (physical_size[0].ceil().min(image.width as f32)) as u32;
        let height = (physical_size[1].ceil().min(image.height as f32)) as u32;
        if width == image.width && height == image.height {
            return Ok(self.rects[name]);
        }
        let key = RasterKey {
            name: name.into(),
            physical_size: physical_size.map(f32::to_bits),
            scale: scale.to_bits(),
        };
        if let Some(rect) = self.rasters.get(&key) {
            return Ok(*rect);
        }
        // Source RGB is already premultiplied, so transparent texels cannot
        // contribute hidden colour. Cache the integrated pixels in the same atlas.
        // A full atlas keeps the image on screen: the sampler minifies the
        // stored original instead, at lower quality.
        let rgba = downsample(image, width, height);
        let rect = self
            .insert(width, height, &rgba)
            .unwrap_or(self.rects[name]);
        self.rasters.insert(key, rect);
        Ok(rect)
    }
    pub fn raster(&mut self, name: &str, physical_size: [f32; 2], scale: f32) -> Result<[f32; 4]> {
        if let Some(rect) = self.rects.get(name) {
            return Ok(*rect);
        }
        if !scale.is_finite()
            || scale <= 0.
            || physical_size
                .iter()
                .any(|v| !v.is_finite() || *v <= 0. || v.ceil() >= self.size as f32)
        {
            return Err("invalid SVG raster size or scale".into());
        }
        let key = RasterKey {
            name: name.into(),
            physical_size: physical_size.map(f32::to_bits),
            scale: scale.to_bits(),
        };
        if let Some(rect) = self.rasters.get(&key) {
            return Ok(*rect);
        }
        let tree = self
            .trees
            .get(name)
            .ok_or_else(|| format!("unregistered icon: {name}"))?;
        let [width, height] = physical_size.map(|v| v.ceil() as u32);
        let mut pixmap =
            resvg::tiny_skia::Pixmap::new(width, height).ok_or("SVG raster allocation failed")?;
        resvg::render(
            tree,
            resvg::tiny_skia::Transform::from_scale(
                physical_size[0] / tree.size().width(),
                physical_size[1] / tree.size().height(),
            ),
            &mut pixmap.as_mut(),
        );
        // tiny-skia already returns premultiplied RGBA. Preserve its coverage
        // without an unpremultiply/re-premultiply round trip.
        let rect = self.insert(width, height, pixmap.data())?;
        self.rasters.insert(key, rect);
        Ok(rect)
    }
}

fn downsample(image: &Image, width: u32, height: u32) -> Vec<u8> {
    let sx = f64::from(image.width) / f64::from(width);
    let sy = f64::from(image.height) / f64::from(height);
    let mut rgba = vec![0; (width * height * 4) as usize];
    for y in 0..height {
        let (top, bottom) = (f64::from(y) * sy, f64::from(y + 1) * sy);
        for x in 0..width {
            let (left, right) = (f64::from(x) * sx, f64::from(x + 1) * sx);
            let mut sum = [0.; 4];
            for iy in top.floor() as u32..(bottom.ceil() as u32).min(image.height) {
                let wy = (bottom.min(f64::from(iy + 1)) - top.max(f64::from(iy))).max(0.);
                for ix in left.floor() as u32..(right.ceil() as u32).min(image.width) {
                    let wx = (right.min(f64::from(ix + 1)) - left.max(f64::from(ix))).max(0.);
                    let at = ((iy * image.width + ix) * 4) as usize;
                    for (c, total) in sum.iter_mut().enumerate() {
                        *total += f64::from(image.rgba[at + c]) * wx * wy;
                    }
                }
            }
            let at = ((y * width + x) * 4) as usize;
            for (c, total) in sum.into_iter().enumerate() {
                rgba[at + c] = (total / (sx * sy)).round().clamp(0., 255.) as u8;
            }
        }
    }
    rgba
}
