// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//
// Adapted from QR Code generator library (MIT), Copyright (c) Project Nayuki,
// https://www.nayuki.io/page/qr-code-generator-library: the Reed-Solomon divisor and
// remainder, the zigzag codeword placement and the format/version bit layout follow
// its structure. Rewritten for one mode and one error-correction level; no source
// copied verbatim. Its notice, for the adapted portions:
//
//   Copyright (c) Project Nayuki. (MIT License)
//   https://www.nayuki.io/page/qr-code-generator-library
//
//   Permission is hereby granted, free of charge, to any person obtaining a copy of
//   this software and associated documentation files (the "Software"), to deal in
//   the Software without restriction, including without limitation the rights to
//   use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
//   the Software, and to permit persons to whom the Software is furnished to do so,
//   subject to the following conditions:
//   - The above copyright notice and this permission notice shall be included in
//     all copies or substantial portions of the Software.
//   - The Software is provided "as is", without warranty of any kind, express or
//     implied, including but not limited to the warranties of merchantability,
//     fitness for a particular purpose and noninfringement. In no event shall the
//     authors or copyright holders be liable for any claim, damages or other
//     liability, whether in an action of contract, tort or otherwise, arising from,
//     out of or in connection with the Software or the use or other dealings in the
//     Software.
//! A QR code for a short piece of text: byte mode, error correction level L,
//! versions 1 to 10 (up to 271 bytes). Enough for a pairing link; nothing more.

/// A square of modules; `true` is dark. Row-major, `size` per side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Qr {
    pub size: usize,
    modules: Vec<bool>,
}

/// Per version 1..=10 at level L: data codewords, error codewords per block, blocks.
const VERSIONS: [(usize, usize, usize); 10] = [
    (19, 7, 1),
    (34, 10, 1),
    (55, 15, 1),
    (80, 20, 1),
    (108, 26, 1),
    (136, 18, 2),
    (156, 20, 2),
    (194, 24, 2),
    (232, 30, 2),
    (274, 18, 4),
];

/// Alignment pattern centres per version 1..=10.
const ALIGNMENT: [&[usize]; 10] = [
    &[],
    &[6, 18],
    &[6, 22],
    &[6, 26],
    &[6, 30],
    &[6, 34],
    &[6, 22, 38],
    &[6, 24, 42],
    &[6, 26, 46],
    &[6, 28, 50],
];

impl Qr {
    pub fn dark(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x]
    }

    /// Encode `text`, or `None` when it is longer than version 10 holds.
    pub fn encode(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        let (version, &(data_len, ec_len, blocks)) =
            VERSIONS.iter().enumerate().find_map(|(index, entry)| {
                let version = index + 1;
                let header = if version < 10 { 2 } else { 3 };
                (bytes.len() + header <= entry.0).then_some((version, entry))
            })?;

        // Mode 0100, the byte count, the bytes, a terminator, then padding.
        let mut bits: Vec<bool> = Vec::with_capacity(data_len * 8);
        let mut push = |value: usize, count: usize| {
            bits.extend((0..count).rev().map(|i| (value >> i) & 1 == 1));
        };
        push(0b0100, 4);
        push(bytes.len(), if version < 10 { 8 } else { 16 });
        for byte in bytes {
            push(*byte as usize, 8);
        }
        let terminator = (data_len * 8 - bits.len()).min(4);
        bits.resize(bits.len() + terminator, false);
        bits.resize(bits.len().div_ceil(8) * 8, false);
        let mut data: Vec<u8> = bits
            .chunks(8)
            .map(|byte| byte.iter().fold(0, |acc, bit| acc << 1 | *bit as u8))
            .collect();
        for pad in [0xEC, 0x11].into_iter().cycle() {
            if data.len() == data_len {
                break;
            }
            data.push(pad);
        }

        // Split into blocks (short ones first), add error correction, interleave.
        let short = data_len / blocks;
        let long_blocks = data_len % blocks;
        let divisor = rs_divisor(ec_len);
        let mut at = 0;
        let parts: Vec<(&[u8], Vec<u8>)> = (0..blocks)
            .map(|block| {
                let len = short + usize::from(block >= blocks - long_blocks);
                let part = &data[at..at + len];
                at += len;
                (part, rs_remainder(part, &divisor))
            })
            .collect();
        let mut codewords = Vec::with_capacity(data_len + ec_len * blocks);
        for i in 0..=short {
            codewords.extend(parts.iter().filter_map(|(part, _)| part.get(i)));
        }
        for i in 0..ec_len {
            codewords.extend(parts.iter().map(|(_, ec)| ec[i]));
        }

        let size = 17 + 4 * version;
        let mut qr = Self {
            size,
            modules: vec![false; size * size],
        };
        let mut function = vec![false; size * size];
        qr.draw_function_patterns(version, &mut function);
        qr.draw_codewords(&codewords, &function);

        // Take the mask with the lowest penalty.
        let mut best: Option<(u32, Self)> = None;
        for mask in 0..8 {
            let mut candidate = qr.clone();
            candidate.apply_mask(mask, &function);
            candidate.draw_format(mask, &mut function.clone());
            let penalty = candidate.penalty();
            if best.as_ref().is_none_or(|(least, _)| penalty < *least) {
                best = Some((penalty, candidate));
            }
        }
        best.map(|(_, qr)| qr)
    }

    fn set(&mut self, function: &mut [bool], x: usize, y: usize, dark: bool) {
        self.modules[y * self.size + x] = dark;
        function[y * self.size + x] = true;
    }

    fn draw_function_patterns(&mut self, version: usize, function: &mut [bool]) {
        let size = self.size;
        for i in 0..size {
            self.set(function, 6, i, i % 2 == 0);
            self.set(function, i, 6, i % 2 == 0);
        }
        // Finders with their separators, at three corners.
        for (cx, cy) in [(3, 3), (size as i32 - 4, 3), (3, size as i32 - 4)] {
            for dy in -4..=4i32 {
                for dx in -4..=4i32 {
                    let (x, y) = (cx + dx, cy + dy);
                    if x < 0 || y < 0 || x >= size as i32 || y >= size as i32 {
                        continue;
                    }
                    let ring = dx.abs().max(dy.abs());
                    self.set(function, x as usize, y as usize, ring != 2 && ring != 4);
                }
            }
        }
        let centres = ALIGNMENT[version - 1];
        let last = centres.len().saturating_sub(1);
        for (i, cy) in centres.iter().enumerate() {
            for (j, cx) in centres.iter().enumerate() {
                // The three finder corners have no alignment pattern.
                if (i == 0 && j == 0) || (i == 0 && j == last) || (i == last && j == 0) {
                    continue;
                }
                for dy in -2..=2i32 {
                    for dx in -2..=2i32 {
                        let (x, y) = ((*cx as i32 + dx) as usize, (*cy as i32 + dy) as usize);
                        self.set(function, x, y, dx.abs().max(dy.abs()) != 1);
                    }
                }
            }
        }
        // Reserve the format area; the mask pass writes it.
        self.draw_format(0, function);
        if version >= 7 {
            let mut rem = version as u32;
            for _ in 0..12 {
                rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
            }
            let bits = (version as u32) << 12 | rem;
            for i in 0..18 {
                let dark = (bits >> i) & 1 == 1;
                let (a, b) = (size - 11 + i % 3, i / 3);
                self.set(function, a, b, dark);
                self.set(function, b, a, dark);
            }
        }
    }

    fn draw_format(&mut self, mask: u32, function: &mut [bool]) {
        // Level L is 01; fifteen bits with a BCH remainder, masked.
        let data = 1 << 3 | mask;
        let mut rem = data;
        for _ in 0..10 {
            rem = (rem << 1) ^ ((rem >> 9) * 0x537);
        }
        let bits = (data << 10 | rem) ^ 0x5412;
        let bit = |i: usize| (bits >> i) & 1 == 1;
        let size = self.size;
        for i in 0..=5 {
            self.set(function, 8, i, bit(i));
        }
        self.set(function, 8, 7, bit(6));
        self.set(function, 8, 8, bit(7));
        self.set(function, 7, 8, bit(8));
        for i in 9..15 {
            self.set(function, 14 - i, 8, bit(i));
        }
        for i in 0..8 {
            self.set(function, size - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.set(function, 8, size - 15 + i, bit(i));
        }
        self.set(function, 8, size - 8, true);
    }

    fn draw_codewords(&mut self, codewords: &[u8], function: &[bool]) {
        let size = self.size;
        let mut i = 0;
        let mut right = size as i32 - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            for vert in 0..size {
                for j in 0..2 {
                    let x = (right - j) as usize;
                    let upward = (right + 1) & 2 == 0;
                    let y = if upward { size - 1 - vert } else { vert };
                    if !function[y * size + x] && i < codewords.len() * 8 {
                        self.modules[y * size + x] = (codewords[i >> 3] >> (7 - (i & 7))) & 1 == 1;
                        i += 1;
                    }
                }
            }
            right -= 2;
        }
    }

    fn apply_mask(&mut self, mask: u32, function: &[bool]) {
        for y in 0..self.size {
            for x in 0..self.size {
                let invert = match mask {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => x * y % 2 + x * y % 3 == 0,
                    6 => (x * y % 2 + x * y % 3) % 2 == 0,
                    _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
                };
                if invert && !function[y * self.size + x] {
                    self.modules[y * self.size + x] ^= true;
                }
            }
        }
    }

    /// Long runs, solid 2×2 blocks and an uneven dark share make a code harder to read.
    fn penalty(&self) -> u32 {
        let size = self.size;
        let mut penalty = 0;
        for swap in [false, true] {
            for a in 0..size {
                let mut run = 0;
                let mut colour = false;
                for b in 0..size {
                    let dark = if swap {
                        self.dark(a, b)
                    } else {
                        self.dark(b, a)
                    };
                    if b > 0 && dark == colour {
                        run += 1;
                        if run == 5 {
                            penalty += 3;
                        } else if run > 5 {
                            penalty += 1;
                        }
                    } else {
                        colour = dark;
                        run = 1;
                    }
                }
            }
        }
        for y in 0..size - 1 {
            for x in 0..size - 1 {
                let dark = self.dark(x, y);
                if dark == self.dark(x + 1, y)
                    && dark == self.dark(x, y + 1)
                    && dark == self.dark(x + 1, y + 1)
                {
                    penalty += 3;
                }
            }
        }
        let dark = self.modules.iter().filter(|m| **m).count();
        let share = dark * 100 / self.modules.len();
        penalty + (share.abs_diff(50) / 5) as u32 * 10
    }
}

fn gf_mul(x: u8, y: u8) -> u8 {
    let mut z: u32 = 0;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x11D);
        z ^= ((y as u32 >> i) & 1) * x as u32;
    }
    z as u8
}

fn rs_divisor(degree: usize) -> Vec<u8> {
    let mut result = vec![0u8; degree];
    result[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            result[j] = gf_mul(result[j], root);
            if j + 1 < degree {
                result[j] ^= result[j + 1];
            }
        }
        root = gf_mul(root, 2);
    }
    result
}

fn rs_remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut result = vec![0u8; divisor.len()];
    for byte in data {
        let factor = byte ^ result.remove(0);
        result.push(0);
        for (slot, coefficient) in result.iter_mut().zip(divisor) {
            *slot ^= gf_mul(*coefficient, factor);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(qr: &Qr) -> Vec<String> {
        (0..qr.size)
            .map(|y| {
                (0..qr.size)
                    .map(|x| if qr.dark(x, y) { '#' } else { '.' })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn the_smallest_code_matches_the_standard_layout() {
        // "HELLO" in byte mode, level L, is version 1: 21 modules a side.
        let qr = Qr::encode("HELLO").unwrap();
        assert_eq!(qr.size, 21);
        let rows = rows(&qr);
        // The three finders and the timing row are where every reader looks first.
        assert_eq!(&rows[0][..7], "#######");
        assert_eq!(&rows[0][14..], "#######");
        assert_eq!(&rows[1][..7], "#.....#");
        assert_eq!(&rows[3][..7], "#.###.#");
        assert_eq!(&rows[20][..7], "#######");
        assert_eq!(&rows[6][7..14], ".#.#.#.");
        assert!(qr.dark(8, 13), "the fixed dark module");
        // No finder in the fourth corner.
        assert_ne!(&rows[20][14..], "#######");
    }

    #[test]
    fn size_follows_the_text_and_too_long_is_refused() {
        assert_eq!(Qr::encode(&"a".repeat(17)).unwrap().size, 21);
        assert_eq!(Qr::encode(&"a".repeat(18)).unwrap().size, 25);
        // A pairing link is about 120 bytes: version 6, 41 modules.
        let link = format!(
            "bboxy://pair?host=100.109.210.102:47450&token={}&name=Maksims-Mac-mini",
            "0123456789abcdef".repeat(4)
        );
        assert_eq!(Qr::encode(&link).unwrap().size, 41);
        assert_eq!(Qr::encode(&"a".repeat(154)).unwrap().size, 17 + 4 * 7);
        assert_eq!(Qr::encode(&"a".repeat(271)).unwrap().size, 57);
        assert!(Qr::encode(&"a".repeat(272)).is_none());
    }

    #[test]
    fn error_correction_matches_a_known_block() {
        // ISO/IEC 18004 Annex I: "01234567" at 1-M has these ten error codewords.
        let data = [
            0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11,
            0xEC, 0x11,
        ];
        assert_eq!(
            rs_remainder(&data, &rs_divisor(10)),
            [0xA5, 0x24, 0xD4, 0xC1, 0xED, 0x36, 0xC7, 0x87, 0x2C, 0x55]
        );
    }

    /// Prints the pairing-link code as rows of `#` and `.` for an outside reader:
    /// `cargo test -p bboxy450-ui qr::tests::print -- --ignored --nocapture`.
    #[test]
    #[ignore = "prints a code for an outside decoder"]
    fn print() {
        let text = std::env::var("QR_TEXT").unwrap_or_else(|_| "HELLO".into());
        for row in rows(&Qr::encode(&text).unwrap()) {
            println!("{row}");
        }
    }
}
