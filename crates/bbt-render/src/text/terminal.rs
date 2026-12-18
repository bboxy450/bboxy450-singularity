// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Cell-aligned shaping with styled faces and colour glyphs.

pub use super::Format;

pub struct Glyph {
    pub width: u32,
    pub height: u32,
    pub left: i16,
    pub top: i16,
    pub format: Format,
    pub pixels: Vec<u8>,
    pub faces: Vec<String>,
}

#[cfg(target_vendor = "apple")]
#[path = "terminal_macos.rs"]
mod platform;
#[cfg(target_vendor = "apple")]
pub use platform::Fonts;

#[cfg(not(target_vendor = "apple"))]
pub use super::portable::Fonts;
