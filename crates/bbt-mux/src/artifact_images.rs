// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Shared preparation for document and transcript images.
use crate::{
    Ulid,
    store::{Result, invalid},
};
#[cfg(feature = "artifact-image")]
use bbt_render::chrome::icons::Image;
use bbt_supervisor::store::{Blobs, blobs::LocalBlobs};
#[cfg(feature = "artifact-image")]
use bbt_ui_model::draw::{ImageAsset, RetainedImage};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
#[cfg(feature = "artifact-image")]
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex},
};

#[cfg(feature = "artifact-image")]
const MAX_PIXELS: u64 = 4_000_000;
#[cfg(feature = "artifact-image")]
const MAX_ATTEMPTS: usize = 16;

pub(crate) fn object_path(runtime: &Path, root: &str) -> PathBuf {
    runtime.join("artifact-objects").join(root)
}

pub(crate) fn payload(objects: &Path, digest: &str, bytes: usize) -> Result<Vec<u8>> {
    bbt_rt::assert_not_ui_thread();
    let value = LocalBlobs::open(objects)?
        .get(digest)
        .map_err(|e| invalid(format!("artifact_unavailable: {e}")))?;
    if value.len() != bytes || bytes > crate::provenance::stored::MAX_FILE {
        return Err(invalid(
            "artifact_unavailable: stored byte length disagrees",
        ));
    }
    Ok(value)
}

/// A small answer from the native artifact reader, scoped by the read owner.
/// The actual bytes remain in Blobs and are verified before image preparation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Resolved {
    pub root: String,
    pub id: Ulid,
    pub revision: u64,
    pub digest: String,
    pub media_type: String,
    pub bytes: usize,
}
impl Resolved {
    pub fn reference(&self) -> String {
        format!("artifact:{}:{}", self.id, self.revision)
    }
    pub fn is_display_image(&self) -> bool {
        crate::provenance::stored::is_display_image(&self.media_type)
    }
    pub fn bytes(&self, runtime: &Path) -> Result<Vec<u8>> {
        if self.root.len() != 64
            || !self
                .root
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(invalid("artifact has no canonical native root"));
        }
        payload(&object_path(runtime, &self.root), &self.digest, self.bytes)
    }
}
#[cfg(feature = "artifact-image")]
#[derive(Clone)]
struct Geometry {
    picture: RetainedImage,
    png_pixels: u64,
}
#[cfg(feature = "artifact-image")]
#[derive(Default)]
pub struct GeometryCache(Mutex<VecDeque<(String, Geometry)>>);

#[cfg(feature = "artifact-image")]
impl GeometryCache {
    fn scene(
        &self,
        digest: &str,
        remaining: u64,
        source: impl FnOnce() -> Result<Vec<u8>>,
    ) -> Result<Geometry> {
        let fonts = bboxy450_svg::FontSet::bundled()?;
        let key = format!("{digest}/{}", fonts.identity());
        if let Ok(mut cache) = self.0.try_lock()
            && let Some(i) = cache.iter().position(|(cached, _)| *cached == key)
        {
            let (_, geometry) = cache.remove(i).expect("found retained scene");
            if geometry.png_pixels > remaining {
                return Err(invalid("image exceeds the host decoded PNG budget"));
            }
            cache.push_back((key, geometry.clone()));
            return Ok(geometry);
        }
        let scene = bboxy450_svg::prepare_image(&source()?, remaining)?;
        let geometry = Geometry {
            png_pixels: scene.decoded_pixels(),
            picture: scene.retained_image(),
        };
        if let Ok(mut cache) = self.0.try_lock() {
            while cache.len() >= 8
                || cache.iter().map(|(_, value)| value.png_pixels).sum::<u64>()
                    + geometry.png_pixels
                    > MAX_PIXELS
            {
                cache.pop_front();
            }
            cache.push_back((key, geometry.clone()));
        }
        Ok(geometry)
    }
}

#[cfg(feature = "artifact-image")]
pub struct Prepared {
    asset: ImageAsset,
    raster: Option<Arc<Image>>,
    png_pixels: u64,
}

#[cfg(feature = "artifact-image")]
impl Prepared {
    pub fn asset_mut(&mut self) -> &mut ImageAsset {
        &mut self.asset
    }
    pub fn raster(raster: Image) -> Self {
        let asset = ImageAsset {
            key: raster.name.clone(),
            width: raster.width,
            height: raster.height,
            retained: None,
            revision: None,
        };
        let png_pixels = u64::from(raster.width) * u64::from(raster.height);
        Self {
            asset,
            raster: Some(Arc::new(raster)),
            png_pixels,
        }
    }
    pub fn artifact(
        image: &Resolved,
        runtime: &Path,
        cache: &GeometryCache,
        remaining: u64,
    ) -> Result<Self> {
        use crate::provenance::stored::{PNG, SVG, WASM};
        let key = format!("artifact/{}", image.digest);
        let mut prepared = match image.media_type.as_str() {
            PNG => {
                let raster = bbt_render::image::decode_png(&image.bytes(runtime)?, remaining)?;
                Self::raster(Image {
                    name: key,
                    width: raster.width,
                    height: raster.height,
                    rgba: raster.rgba,
                })
            }
            SVG => {
                let bytes = image.bytes(runtime)?;
                let geometry = cache.scene(&image.digest, remaining, || Ok(bytes))?;
                let [width, height] = geometry.picture.size();
                Self {
                    asset: ImageAsset {
                        key,
                        width: width.ceil() as u32,
                        height: height.ceil() as u32,
                        revision: None,
                        retained: Some(geometry.picture),
                    },
                    raster: None,
                    png_pixels: geometry.png_pixels,
                }
            }
            WASM => return Self::wasm_frame(image, &image.bytes(runtime)?, remaining, 30),
            _ => return Err(invalid("stored artifact is not a display image")),
        };
        prepared.asset.revision = Some(image.reference());
        Ok(prepared)
    }

    /// An inline player needs its first frame; a static export samples half a second.
    pub fn wasm_frame(image: &Resolved, wasm: &[u8], remaining: u64, frames: u32) -> Result<Self> {
        let (width, height) = still_size(&bboxy450_wasm::meta(wasm), remaining)?;
        let name = if frames == 30 {
            format!("artifact/{}", image.digest)
        } else {
            format!("artifact/{}/frame-{frames}", image.digest)
        };
        let mut prepared = Self::raster(Image {
            name,
            width,
            height,
            rgba: still(wasm, width, height, frames)?,
        });
        prepared.asset.revision = Some(image.reference());
        Ok(prepared)
    }
}

/// How big a wasm artifact's still is: the size it asks for in its `bboxy` section, else 480x270
/// points, at one pixel a point and within the caller's pixel budget.
#[cfg(feature = "artifact-image")]
fn still_size(meta: &bboxy450_wasm::Meta, remaining: u64) -> Result<(u32, u32)> {
    let side = |v: Option<f32>, default: u32| v.map_or(default, |v| v.clamp(1., 4096.) as u32);
    let (width, height) = (side(meta.w, 480), side(meta.h, 270));
    if u64::from(width) * u64::from(height) > remaining {
        return Err(invalid("wasm artifact still exceeds the host image budget"));
    }
    Ok((width, height))
}

/// The still a wasm artifact shows in a document: its frame after half a second, run with no
/// ports. One headless renderer serves every still; it is made on first use.
#[cfg(feature = "artifact-image")]
fn still(wasm: &[u8], width: u32, height: u32, frames: u32) -> Result<Vec<u8>> {
    static RENDERER: std::sync::Mutex<Option<bboxy450_wasm::render::Renderer>> =
        std::sync::Mutex::new(None);
    let draws = bboxy450_wasm::render::still_draws(wasm, width, height, frames)
        .map_err(|reason| invalid(format!("wasm artifact did not draw: {reason}")))?;
    let mut slot = RENDERER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if slot.is_none() {
        *slot = Some(bboxy450_wasm::render::Renderer::headless().map_err(invalid)?);
    }
    let renderer = slot.as_mut().ok_or_else(|| invalid("no wasm renderer"))?;
    renderer.snapshot(width, height, &draws, 1.).map_err(invalid)
}

#[cfg(feature = "artifact-image")]
#[derive(Default)]
pub struct Images {
    attempts: BTreeMap<String, Option<ImageAsset>>,
    rasters: BTreeMap<String, Arc<Image>>,
    pixels: u64,
}
#[cfg(feature = "artifact-image")]
impl Images {
    pub fn prepare(
        &mut self,
        target: &str,
        read: impl FnOnce(u64) -> Result<Prepared>,
    ) -> Option<ImageAsset> {
        if let Some(value) = self.attempts.get(target) {
            return value.clone();
        }
        if self.attempts.len() >= MAX_ATTEMPTS {
            return None;
        }
        self.attempts.insert(target.to_owned(), None);
        let remaining = MAX_PIXELS - self.pixels;
        let Prepared {
            asset,
            raster,
            png_pixels,
        } = read(remaining).ok()?;
        if png_pixels > remaining {
            return None;
        }
        self.pixels += png_pixels;
        if let Some(raster) = raster {
            self.rasters.insert(raster.name.clone(), raster);
        }
        self.attempts.insert(target.to_owned(), Some(asset.clone()));
        Some(asset)
    }
    pub fn assets(&self) -> BTreeMap<String, ImageAsset> {
        self.attempts
            .iter()
            .filter_map(|(target, result)| result.clone().map(|asset| (target.clone(), asset)))
            .collect()
    }
    pub fn into_rasters(self) -> Vec<Arc<Image>> {
        self.rasters.into_values().collect()
    }
}

/// A canonical artifact ID with an optional exact retained revision. The
/// caller supplies the root capability separately, never through this address.
pub fn artifact_address(target: &str) -> Option<(ulid::Ulid, Option<u64>)> {
    let (identity, revision) = target
        .split_once(':')
        .map_or((target, None), |(id, rev)| (id, Some(rev)));
    let id: ulid::Ulid = identity.parse().ok()?;
    if id.is_nil() || id.to_string() != identity {
        return None;
    }
    let revision = match revision {
        Some(text) => {
            let parsed: u64 = text.parse().ok()?;
            if parsed == 0 || parsed.to_string() != text {
                return None;
            }
            Some(parsed)
        }
        None => None,
    };
    Some((id, revision))
}

#[cfg(all(test, feature = "artifact-image"))]
mod wasm_still {
    use super::*;

    const RED_SKY: &str = r#"(module (import "bboxy" "sky" (func $sky (param i32)))
      (memory (export "memory") 1)
      (func (export "frame") (param f32) (call $sky (i32.const 0xff0000))))"#;

    #[test]
    fn a_wasm_artifact_shows_its_frame_at_the_size_it_asks_for() {
        let mut wasm = wat::parse_str(RED_SKY).unwrap();
        let meta = br#"{"w":40,"h":20}"#;
        wasm.extend([0, (6 + meta.len()) as u8, 5]);
        wasm.extend(b"bboxy");
        wasm.extend(meta);
        let size = still_size(&bboxy450_wasm::meta(&wasm), 4_000_000).unwrap();
        assert_eq!(size, (40, 20));
        assert!(still_size(&bboxy450_wasm::meta(&wasm), 799).is_err(), "the pixel budget holds");
        let Ok(rgba) = still(&wasm, 40, 20, 30) else {
            eprintln!("SKIPPED: no GPU adapter for the still");
            return;
        };
        assert_eq!(rgba.len(), 40 * 20 * 4);
        assert!(rgba.chunks(4).all(|p| p == [255, 0, 0, 255]));
        assert!(still(b"not wasm", 8, 8, 1).is_err());
    }
}
