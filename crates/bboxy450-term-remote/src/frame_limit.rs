// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

/// Largest frame body, in bytes. The IR caps a single envelope at 256 KiB.
pub const MAX_FRAME: usize = 1024 * 1024;

/// The read path checks this predicate before allocating a frame body.
pub const fn frame_length_allowed(length: usize) -> bool {
    length <= MAX_FRAME
}
