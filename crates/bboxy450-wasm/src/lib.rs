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

/// The "3D pixel art" finish: the world drawn small in high dynamic range, lit by a hemisphere, a sun
/// and point lights; then blurred out of focus (tilt-shift), bloomed, tone-mapped and snapped to a few
/// colour levels with an ordered dither, and scaled up with hard pixels. Rectangles and text stay sharp
/// on top. `lines` 0 (the default) is the plain picture: one fixed sun, distance fog, no finishing.
/// Colours are `0xRRGGBB` held in an f32 (exact up to 2^24).
/// Adapted from Lanterndelve's gfx.js (https://github.com/bboxy450/lanterndelve).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Rows of big pixels the world is drawn at (a pixel is never under 2 screen pixels). 0: plain.
    pub lines: f32,
    pub exposure: f32,
    pub saturation: f32,
    /// How dark the corners go, 0 to 1.
    pub vignette: f32,
    /// Colour levels a channel is snapped to.
    pub levels: f32,
    /// 1 is the original's bloom.
    pub bloom: f32,
    /// Tilt-shift: 1 is the original's blur; `focus` is how far (world units, in depth) from the
    /// camera's target stays sharp.
    pub blur: f32,
    pub focus: f32,
    /// A blocky brightness pattern on every face: how strong, and cells per world unit.
    pub grain: f32,
    pub grain_cells: f32,
    /// Film grain on the final picture.
    pub film: f32,
    /// 1: faces are shaded by which way they face in the box (top bright, bottom dark), as voxel art is.
    pub faces: f32,
    pub sky_rgb: f32,
    pub ground_rgb: f32,
    /// The hemisphere light: sky colour from above, ground colour from below.
    pub hemi: f32,
    pub sun_rgb: f32,
    pub sun: f32,
    /// Toward the sun.
    pub sun_dir: [f32; 3],
    /// Shadows from the sun: half the width (world units) of the square around the camera's target that
    /// casts them, the sun standing 34 units off toward `sun_dir` (as the original's moon). 0: none.
    pub shadow: f32,
}
impl Default for Look {
    fn default() -> Self {
        Look {
            lines: 0.,
            exposure: 1.,
            saturation: 1.08,
            vignette: 0.5,
            levels: 20.,
            bloom: 1.,
            blur: 1.,
            focus: 4.8,
            grain: 0.2,
            grain_cells: 16.,
            film: 0.028,
            faces: 1.,
            sky_rgb: 0x7890d8 as f32,
            ground_rgb: 0x1c1826 as f32,
            hemi: 0.8,
            sun_rgb: 0xa9bcff as f32,
            sun: 1.5,
            sun_dir: [-0.42, 0.9, 0.27],
            shadow: 0.,
        }
    }
}

/// How many f32s a [`Look`] is.
pub const LOOK_FLOATS: usize = size_of::<Look>() / 4;

impl Look {
    /// The fields in order, as a cartridge's memory and the wire hold them.
    pub fn floats(&self) -> [f32; LOOK_FLOATS] {
        // SAFETY: Look is repr(C) and all f32, so it is exactly these floats.
        unsafe { std::mem::transmute::<Look, [f32; LOOK_FLOATS]>(*self) }
    }

    pub fn from_floats(floats: [f32; LOOK_FLOATS]) -> Self {
        // SAFETY: as above.
        unsafe { std::mem::transmute::<[f32; LOOK_FLOATS], Look>(floats) }
    }
}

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

/// Key codes: a printable key is its lowercase ASCII code; the rest are below.
pub mod key {
    pub const ENTER: u32 = 13;
    pub const ESCAPE: u32 = 27;
    pub const SPACE: u32 = 32;
    pub const LEFT: u32 = 256;
    pub const RIGHT: u32 = 257;
    pub const UP: u32 = 258;
    pub const DOWN: u32 = 259;
    pub const SHIFT: u32 = 260;
    pub const BACKSPACE: u32 = 261;
    pub const TAB: u32 = 262;
}

/// The input record `bboxy.input(ptr)` writes into the cartridge: 32 bytes, little-endian.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RawInput {
    pub t: f64,
    pub w: f32,
    pub h: f32,
    pub x: f32,
    pub y: f32,
    pub down: u32,
    pub tap: u32,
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

/// The cartridge side, for Rust built for `wasm32-unknown-unknown`.
///
/// ```ignore
/// use bboxy450_wasm::guest::*;
/// #[repr(C)] #[derive(Clone, Copy)] struct World { x: f32 }
/// static mut WORLD: World = World { x: 0. };
/// bboxy450_wasm::state!(WORLD);
/// #[unsafe(no_mangle)] pub extern "C" fn frame(dt: f32) {
///     let w = unsafe { &mut *core::ptr::addr_of_mut!(WORLD) };
///     w.x += dt;
///     sky(0x101020);
///     box3([w.x, 0., 0.], [1., 1., 1.], 0xff8a3a, 0.);
/// }
/// ```
#[cfg(target_arch = "wasm32")]
pub mod guest {
    use crate::RawInput;
    pub use crate::key;
    #[link(wasm_import_module = "bboxy")]
    unsafe extern "C" {
        #[link_name = "box"]
        fn box_(x: f32, y: f32, z: f32, w: f32, h: f32, d: f32, rgb: u32, glow: f32);
        #[link_name = "box_yaw"]
        fn box_yaw_(x: f32, y: f32, z: f32, w: f32, h: f32, d: f32, rgb: u32, glow: f32, yaw: f32);
        #[link_name = "light"]
        fn light_(x: f32, y: f32, z: f32, rgb: u32, power: f32, range: f32, decay: f32);
        #[link_name = "look"]
        fn look_(ptr: *const crate::Look, len: usize);
        #[link_name = "rect"]
        fn rect_(x: f32, y: f32, w: f32, h: f32, rgb: u32, alpha: f32);
        #[link_name = "text"]
        fn text_(x: f32, y: f32, ptr: *const u8, len: usize, size: f32, rgb: u32, alpha: f32);
        #[link_name = "camera"]
        fn camera_(x: f32, y: f32, z: f32, yaw: f32, pitch: f32, dist: f32, fov: f32);
        #[link_name = "sky"]
        fn sky_(rgb: u32);
        #[link_name = "log"]
        fn log_(ptr: *const u8, len: usize);
        #[link_name = "input"]
        fn input_(ptr: *mut RawInput);
        #[link_name = "key"]
        fn key_(code: u32) -> u32;
        #[link_name = "send"]
        fn send_(port: *const u8, port_len: usize, ptr: *const u8, len: usize) -> i32;
        #[link_name = "recv"]
        fn recv_(port: *const u8, port_len: usize, ptr: *mut u8, cap: usize) -> i32;
    }
    pub fn box3(pos: [f32; 3], size: [f32; 3], rgb: u32, glow: f32) {
        unsafe { box_(pos[0], pos[1], pos[2], size[0], size[1], size[2], rgb, glow) }
    }
    /// A box turned by `yaw` radians about its centre line (y).
    pub fn box_yaw(pos: [f32; 3], size: [f32; 3], rgb: u32, glow: f32, yaw: f32) {
        unsafe {
            box_yaw_(
                pos[0], pos[1], pos[2], size[0], size[1], size[2], rgb, glow, yaw,
            )
        }
    }
    /// A point light for this frame (under a [`crate::Look`]).
    pub fn light(pos: [f32; 3], rgb: u32, power: f32, range: f32, decay: f32) {
        unsafe { light_(pos[0], pos[1], pos[2], rgb, power, range, decay) }
    }
    /// Finish this frame with `l` (see [`crate::Look`]).
    pub fn look(l: &crate::Look) {
        unsafe { look_(l, core::mem::size_of::<crate::Look>()) }
    }
    pub fn rect(x: f32, y: f32, w: f32, h: f32, rgb: u32, alpha: f32) {
        unsafe { rect_(x, y, w, h, rgb, alpha) }
    }
    pub fn text(x: f32, y: f32, s: &str, size: f32, rgb: u32) {
        unsafe { text_(x, y, s.as_ptr(), s.len(), size, rgb, 1.) }
    }
    pub fn camera(target: [f32; 3], yaw: f32, pitch: f32, dist: f32, fov: f32) {
        unsafe { camera_(target[0], target[1], target[2], yaw, pitch, dist, fov) }
    }
    pub fn sky(rgb: u32) {
        unsafe { sky_(rgb) }
    }
    pub fn log(s: &str) {
        unsafe { log_(s.as_ptr(), s.len()) }
    }
    pub fn input() -> RawInput {
        let mut i = RawInput::default();
        unsafe { input_(&mut i) };
        i
    }
    pub fn key(code: u32) -> bool {
        unsafe { key_(code) != 0 }
    }
    /// Send a message on a port. False when the host has not granted it.
    pub fn send(port: &str, msg: &[u8]) -> bool {
        unsafe { send_(port.as_ptr(), port.len(), msg.as_ptr(), msg.len()) >= 0 }
    }
    /// Take the next message waiting on a port into `buf`. `Err(n)`: it needs `n` bytes and is kept.
    /// `Ok(None)`: nothing waiting, or the port is not granted.
    pub fn recv(port: &str, buf: &mut [u8]) -> Result<Option<usize>, usize> {
        match unsafe { recv_(port.as_ptr(), port.len(), buf.as_mut_ptr(), buf.len()) } {
            n if n >= 0 => Ok(Some(n as usize)),
            -1 | -2 => Ok(None),
            n => Err((-n - 3) as usize),
        }
    }
    /// Export `state()` and `state_size()` for a static that holds the whole world.
    #[macro_export]
    macro_rules! state {
        ($world:ident) => {
            #[unsafe(no_mangle)]
            pub extern "C" fn state() -> *const u8 {
                unsafe { core::ptr::addr_of!($world) as *const u8 }
            }
            #[unsafe(no_mangle)]
            pub extern "C" fn state_size() -> usize {
                core::mem::size_of_val(unsafe { &*core::ptr::addr_of!($world) })
            }
        };
    }
}
