// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
// Adapted from bboxy450-wasm: https://github.com/bboxy450/bboxy450-wasm/blob/641fdadfc52e69be8355a1bd021d3b2b7d6cba17/src/lib.rs
//! A wasm artifact ("cartridge") is a sandboxed program a host runs frame by frame.
//!
//! What crosses the boundary is the whole interface, and it is small:
//!
//! | direction | name | meaning |
//! |---|---|---|
//! | cartridge → host | `bboxy.box`, `box_yaw`, `light`, `look`, `rect`, `text`, `camera`, `sky` | the frame's draw list ([`Draw`]): data, no renderer |
//! | cartridge → host | `bboxy.log` | a line for the host's log |
//! | cartridge → host | `bboxy.input`, `bboxy.key` | pointer, size, time and keys ([`Input`]) |
//! | both ways | `bboxy.send`, `bboxy.recv` | byte messages on a named **port**; the host grants ports and plumbs them (ACP to another harness, a network, a file) |
//! | host → cartridge | `init()`, `frame(dt)` | start; run one frame |
//! | host → cartridge | `state() -> ptr`, `state_size() -> len` | where the cartridge keeps its whole world |
//! | file | custom section `bboxy` | JSON [`Meta`]: title, size, the ports it asks for |
//!
//! **The world is bytes the host can hold.** A cartridge keeps everything that must survive in
//! one pointer-free block (`state()`, `state_size()` long). The host copies it to rewind, to
//! remember a block between sessions, and to hot-swap new code under a running world: the new
//! code takes the old bytes when the size (and `state_tag()`, if exported) still match.
//!
//! The host side is [`Cart`] (feature `host`). A cartridge written in Rust and built for
//! `wasm32-unknown-unknown` uses [`guest`].

#[cfg(all(feature = "host", not(target_arch = "wasm32")))]
mod host;
#[cfg(all(feature = "host", not(target_arch = "wasm32")))]
pub use host::*;
#[cfg(all(feature = "host", not(target_arch = "wasm32")))]
pub mod servitor;
#[cfg(all(feature = "host", not(target_arch = "wasm32")))]
pub mod stage;
#[cfg(all(feature = "render", not(target_arch = "wasm32")))]
mod font;
#[cfg(all(feature = "render", not(target_arch = "wasm32")))]
pub mod render;

/// One thing to draw. Colours are `0xRRGGBB` in sRGB; screen units are points from the top left;
/// world units are whatever the cartridge likes, with y up.
#[derive(Clone, Debug, PartialEq)]
pub enum Draw {
    /// A box centred on x and z, standing on y, turned by `yaw` (radians, about y). `glow` > 0 is unlit
    /// and that much brighter: `1 + glow` times its colour, or `glow` times under a [`Look`]. `glow` < 0 is
    /// ground: every side is lit as its top (and its grain is laid in world space), so a field of columns
    /// reads as one surface whose slopes the cartridge has shaded into the colours.
    Box {
        pos: [f32; 3],
        size: [f32; 3],
        rgb: u32,
        glow: f32,
        yaw: f32,
    },
    /// A point light (only under a [`Look`]; at most [`MAX_LIGHTS`] a frame). It falls off as
    /// `power / dist^decay` and is gone at `range`.
    Light {
        pos: [f32; 3],
        rgb: u32,
        power: f32,
        range: f32,
        decay: f32,
    },
    /// How the world is lit and finished; see [`Look`].
    Look(Look),
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rgb: u32,
        alpha: f32,
    },
    /// `size` is points per font pixel of the host's 5x7 font: letters are 6 of them wide, lines 9 high.
    Text {
        x: f32,
        y: f32,
        text: String,
        size: f32,
        rgb: u32,
        alpha: f32,
    },
    /// Look at `target` from `dist` away, turned by `yaw` and looking down by `pitch` (radians).
    /// `fov` 0 is orthographic, and `dist` is then the height of the view in world units.
    Camera {
        target: [f32; 3],
        yaw: f32,
        pitch: f32,
        dist: f32,
        fov: f32,
    },
    /// Clear the frame (and fog the world) with this colour.
    Sky { rgb: u32 },
}

/// The most point lights a frame lights the world with.
pub const MAX_LIGHTS: usize = 16;

pub use bboxy450_servitor::{IMPORTS, Import, LOOK_FLOATS, Look, RawInput, key, state};
/// The cartridge side, for Rust built for `wasm32-unknown-unknown`: the `bboxy450-servitor` crate.
#[cfg(target_arch = "wasm32")]
pub use bboxy450_servitor::guest;

/// What the player is doing. `tap` is true on the frame the pointer goes down.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    pub t: f64,
    pub w: f32,
    pub h: f32,
    pub x: f32,
    pub y: f32,
    pub down: bool,
    pub tap: bool,
    /// Held keys, by [`key`] code.
    pub keys: std::collections::BTreeSet<u32>,
}

/// What a cartridge says about itself in its `bboxy` custom section (JSON). All fields are optional.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub title: Option<String>,
    pub w: Option<f32>,
    pub h: Option<f32>,
    pub ports: Vec<String>,
}

/// Read the `bboxy` custom section of a wasm file, if it has one. Not a JSON parser: it reads the
/// four known fields of a flat object and ignores everything else.
pub fn meta(wasm: &[u8]) -> Meta {
    let Some(json) = custom_section(wasm, "bboxy") else {
        return Meta::default();
    };
    let s = String::from_utf8_lossy(json);
    let field = |k: &str| {
        s.find(&format!("\"{k}\"")).map(|i| {
            s[i + k.len() + 2..]
                .trim_start()
                .trim_start_matches(':')
                .trim_start()
                .to_string()
        })
    };
    let string = |k| {
        field(k).and_then(|v| {
            v.strip_prefix('"')
                .and_then(|v| v.split('"').next())
                .map(str::to_string)
        })
    };
    let number = |k| {
        field(k).and_then(|v| {
            v.split(|c: char| !(c.is_ascii_digit() || c == '.'))
                .next()
                .and_then(|n| n.parse().ok())
        })
    };
    let ports = field("ports")
        .and_then(|v| {
            v.strip_prefix('[').map(|v| {
                v.split(']')
                    .next()
                    .unwrap_or("")
                    .split(',')
                    .filter_map(|p| {
                        let p = p.trim().trim_matches('"');
                        (!p.is_empty()).then(|| p.to_string())
                    })
                    .collect()
            })
        })
        .unwrap_or_default();
    Meta {
        title: string("title"),
        w: number("w"),
        h: number("h"),
        ports,
    }
}

/// The bytes of the first custom section called `name`.
pub fn custom_section<'a>(wasm: &'a [u8], name: &str) -> Option<&'a [u8]> {
    fn leb(b: &[u8], i: &mut usize) -> Option<usize> {
        let (mut n, mut shift) = (0usize, 0);
        loop {
            let byte = *b.get(*i)?;
            *i += 1;
            n |= ((byte & 0x7f) as usize) << shift;
            if byte & 0x80 == 0 {
                return Some(n);
            }
            shift += 7;
            if shift > 35 {
                return None;
            }
        }
    }
    if wasm.get(..4)? != b"\0asm" {
        return None;
    }
    let mut i = 8;
    while i < wasm.len() {
        let id = wasm[i];
        i += 1;
        let len = leb(wasm, &mut i)?;
        let end = i.checked_add(len).filter(|&e| e <= wasm.len())?;
        if id == 0 {
            let mut j = i;
            let n = leb(wasm, &mut j)?;
            if wasm.get(j..j + n)? == name.as_bytes() {
                return Some(&wasm[j + n..end]);
            }
        }
        i = end;
    }
    None
}
