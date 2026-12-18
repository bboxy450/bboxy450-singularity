// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Bounded PNG preparation shared by document pictures and retained SVG images.
use crate::Result;

pub const MAX_PNG_BYTES: usize = 16_777_216;
pub const MAX_PNG_SIDE: u32 = 2047;

pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Straight-alpha sRGB, as consumed by the existing color atlas.
    pub rgba: Vec<u8>,
}

/// Inspect IHDR before allocating a decompression buffer. The decoder checks
/// the complete file, including chunk checksums, when pixels are requested.
pub fn png_dimensions(bytes: &[u8]) -> Result<[u32; 2]> {
    if bytes.len() > MAX_PNG_BYTES
        || bytes.len() < 33
        || &bytes[..8] != b"\x89PNG\r\n\x1a\n"
        || bytes[8..12] != 13_u32.to_be_bytes()
        || &bytes[12..16] != b"IHDR"
    {
        return Err("invalid or oversized PNG".into());
    }
    let dimensions = [
        u32::from_be_bytes(bytes[16..20].try_into().unwrap()),
        u32::from_be_bytes(bytes[20..24].try_into().unwrap()),
    ];
    if dimensions.iter().any(|n| *n == 0 || *n > MAX_PNG_SIDE) {
        return Err("image dimensions exceed the color atlas".into());
    }
    Ok(dimensions)
}

// Adapted from bboxy450-term src/documents/images.rs and src/assets.rs:
// https://github.com/bboxy450/bboxy450-term/tree/main/crates/bboxy450-term/src
pub fn decode_png(bytes: &[u8], remaining_pixels: u64) -> Result<Image> {
    let [width, height] = png_dimensions(bytes)?;
    let pixels = u64::from(width) * u64::from(height);
    if pixels > remaining_pixels {
        return Err("decoded PNG pixels exceed the image budget".into());
    }
    let mut decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(bytes),
        png::Limits {
            bytes: 32 * 1024 * 1024,
        },
    );
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    if reader.info().animation_control.is_some() {
        return Err("animated PNG is unsupported".into());
    }
    let size = reader
        .output_buffer_size()
        .ok_or("PNG output unavailable")?;
    if size > pixels as usize * 4 {
        return Err("PNG output exceeds its admitted dimensions".into());
    }
    let mut data = vec![0; size];
    let info = reader.next_frame(&mut data).map_err(|e| e.to_string())?;
    let data = &data[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|v| [*v, *v, *v, 255]).collect(),
        png::ColorType::GrayscaleAlpha => data
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        _ => return Err("unsupported PNG color format".into()),
    };
    Ok(Image {
        width,
        height,
        rgba,
    })
}

/// Largest encoded file `decode_image` accepts: a camera JPEG or a big screenshot.
pub const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;

/// Any image the platform can read. A PNG that fits the atlas uses the bounded
/// decoder above. On Apple platforms everything else (JPEG, GIF, HEIC, WebP,
/// TIFF, BMP, an oversized PNG) goes through the system's ImageIO and is scaled
/// to fit `MAX_PNG_SIDE`. Elsewhere only PNG is readable.
pub fn decode_image(bytes: &[u8], remaining_pixels: u64) -> Result<Image> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("image file exceeds its read bound".into());
    }
    if png_dimensions(bytes).is_ok() {
        return decode_png(bytes, remaining_pixels);
    }
    #[cfg(target_vendor = "apple")]
    return system::decode(bytes, remaining_pixels);
    #[cfg(not(target_vendor = "apple"))]
    decode_png(bytes, remaining_pixels)
}

/// ImageIO + CoreGraphics through their C entry points: one thumbnail request
/// (decode, EXIF orientation, downscale) and one draw into an sRGB RGBA bitmap.
#[cfg(target_vendor = "apple")]
#[allow(unsafe_code, non_upper_case_globals)]
mod system {
    use super::{Image, MAX_PNG_SIDE, Result};
    use std::ffi::c_void;
    type Ref = *const c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        static kCFBooleanTrue: Ref;
        fn CFDataCreate(allocator: Ref, bytes: *const u8, length: isize) -> Ref;
        fn CFNumberCreate(allocator: Ref, kind: isize, value: *const c_void) -> Ref;
        fn CFDictionaryCreate(
            allocator: Ref,
            keys: *const Ref,
            values: *const Ref,
            count: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> Ref;
        fn CFRelease(value: Ref);
    }
    #[link(name = "ImageIO", kind = "framework")]
    unsafe extern "C" {
        static kCGImageSourceCreateThumbnailFromImageAlways: Ref;
        static kCGImageSourceCreateThumbnailWithTransform: Ref;
        static kCGImageSourceThumbnailMaxPixelSize: Ref;
        fn CGImageSourceCreateWithData(data: Ref, options: Ref) -> Ref;
        fn CGImageSourceCreateThumbnailAtIndex(source: Ref, index: usize, options: Ref) -> Ref;
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        static kCGColorSpaceSRGB: Ref;
        fn CGImageGetWidth(image: Ref) -> usize;
        fn CGImageGetHeight(image: Ref) -> usize;
        fn CGColorSpaceCreateWithName(name: Ref) -> Ref;
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: Ref,
            bitmap_info: u32,
        ) -> Ref;
        fn CGContextDrawImage(context: Ref, rect: Rect, image: Ref);
    }
    /// CGRect: origin then size.
    #[repr(C)]
    struct Rect([f64; 4]);
    const kCFNumberSInt32Type: isize = 3;
    /// kCGImageAlphaPremultipliedLast | kCGBitmapByteOrderDefault: RGBA bytes.
    const RGBA_PREMULTIPLIED: u32 = 1;

    /// Releases a Core Foundation object when it leaves scope.
    struct Owned(Ref);
    impl Owned {
        fn new(value: Ref, what: &str) -> Result<Self> {
            if value.is_null() {
                Err(format!("{what} unavailable").into())
            } else {
                Ok(Self(value))
            }
        }
    }
    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0) }
        }
    }

    pub(super) fn decode(bytes: &[u8], remaining_pixels: u64) -> Result<Image> {
        unsafe {
            let data = Owned::new(
                CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize),
                "image data",
            )?;
            let source = Owned::new(
                CGImageSourceCreateWithData(data.0, std::ptr::null()),
                "image decoder",
            )?;
            let side = MAX_PNG_SIDE as i32;
            let side = Owned::new(
                CFNumberCreate(
                    std::ptr::null(),
                    kCFNumberSInt32Type,
                    (&raw const side).cast(),
                ),
                "image size",
            )?;
            let keys = [
                kCGImageSourceCreateThumbnailFromImageAlways,
                kCGImageSourceCreateThumbnailWithTransform,
                kCGImageSourceThumbnailMaxPixelSize,
            ];
            let values = [kCFBooleanTrue, kCFBooleanTrue, side.0];
            let options = Owned::new(
                CFDictionaryCreate(
                    std::ptr::null(),
                    keys.as_ptr(),
                    values.as_ptr(),
                    keys.len() as isize,
                    &raw const kCFTypeDictionaryKeyCallBacks,
                    &raw const kCFTypeDictionaryValueCallBacks,
                ),
                "image options",
            )?;
            let image = Owned::new(
                CGImageSourceCreateThumbnailAtIndex(source.0, 0, options.0),
                "unreadable image; decoded image",
            )?;
            let (width, height) = (CGImageGetWidth(image.0), CGImageGetHeight(image.0));
            if width == 0
                || height == 0
                || width > MAX_PNG_SIDE as usize
                || height > MAX_PNG_SIDE as usize
            {
                return Err("image dimensions exceed the color atlas".into());
            }
            if (width * height) as u64 > remaining_pixels {
                return Err("decoded image pixels exceed the image budget".into());
            }
            let mut rgba = vec![0_u8; width * height * 4];
            let space = Owned::new(CGColorSpaceCreateWithName(kCGColorSpaceSRGB), "sRGB space")?;
            let context = Owned::new(
                CGBitmapContextCreate(
                    rgba.as_mut_ptr().cast(),
                    width,
                    height,
                    8,
                    width * 4,
                    space.0,
                    RGBA_PREMULTIPLIED,
                ),
                "bitmap context",
            )?;
            CGContextDrawImage(
                context.0,
                Rect([0., 0., width as f64, height as f64]),
                image.0,
            );
            drop(context);
            // The atlas takes straight alpha; CoreGraphics draws premultiplied.
            for pixel in rgba.as_chunks_mut::<4>().0 {
                let alpha = u32::from(pixel[3]);
                if alpha != 0 && alpha != 255 {
                    for channel in &mut pixel[..3] {
                        *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
                    }
                }
            }
            Ok(Image {
                width: width as u32,
                height: height as u32,
                rgba,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_image_reads_png_and_refuses_garbage() {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 3, 2);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&[9; 18])
                .unwrap();
        }
        let image = decode_image(&bytes, 6).unwrap();
        assert_eq!(
            (image.width, image.height, image.rgba[..4].to_vec()),
            (3, 2, vec![9, 9, 9, 255])
        );
        assert!(decode_image(b"not an image at all, just text bytes", 1_000).is_err());
    }

    /// A 4096-wide PNG is past the atlas; the system decoder scales it to fit.
    #[cfg(target_vendor = "apple")]
    #[test]
    fn system_decoder_scales_an_oversized_image_to_the_atlas() {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 4096, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let pixels: Vec<u8> = (0..4096 * 2).flat_map(|_| [200, 100, 50, 128]).collect();
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
        let image = decode_image(&bytes, 4_000_000).unwrap();
        assert_eq!((image.width, image.height), (2047, 1));
        let pixel = &image.rgba[4000..4004];
        assert_eq!(pixel[3], 128);
        assert!(
            pixel[0].abs_diff(200) <= 3 && pixel[1].abs_diff(100) <= 3,
            "{pixel:?}"
        );
        assert!(decode_image(&bytes, 100).is_err());
    }
    // keeps: spec svg-renderer — dimensions and aggregate pixels precede decode.
    #[test]
    fn bounded_png_preserves_alpha_and_refuses_before_allocation() {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&[255, 0, 0, 128, 0, 255, 0, 0])
                .unwrap();
        }
        assert_eq!(
            decode_png(&bytes, 2).unwrap().rgba,
            [255, 0, 0, 128, 0, 255, 0, 0]
        );
        assert!(decode_png(&bytes, 1).is_err());
        bytes[16..20].copy_from_slice(&2048_u32.to_be_bytes());
        assert!(png_dimensions(&bytes).is_err());
        assert!(png_dimensions(&[0; 33]).is_err());
    }
}
