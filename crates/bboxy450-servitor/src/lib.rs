// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
// Adapted from bboxy450-wasm: https://github.com/bboxy450/bboxy450-wasm/blob/641fdadfc52e69be8355a1bd021d3b2b7d6cba17/src/lib.rs
//! What a servitor is written against: the whole guest side, in one file with no dependencies.
//!
//! A servitor is a WASM program ("cartridge") with one named job. A host runs it frame by frame;
//! it draws by calling the imports below, reads input, talks over granted ports and keeps its
//! whole world in one block of bytes the host can copy, rewind, swap code under and move.
//!
//! ```ignore
//! #![no_std]
//! use bboxy450_servitor::*;
//! #[repr(C)] #[derive(Clone, Copy)] struct World { x: f32 }
//! static mut WORLD: World = World { x: 0. };
//! bboxy450_servitor::state!(WORLD);
//! #[unsafe(no_mangle)] pub extern "C" fn frame(dt: f32) {
//!     let w = unsafe { &mut *core::ptr::addr_of_mut!(WORLD) };
//!     w.x += dt;
//!     sky(0x101020);
//!     box3([w.x, 0., 0.], [1., 1., 1.], 0xff8a3a, 0.);
//! }
//! ```
//!
//! The host is `bboxy450-wasm`, which re-exports this crate's items under their old paths.
#![no_std]

/// One function the host provides, in module `bboxy`. `params` and `result` spell WASM value
/// types one letter each: `i` is i32 (also every pointer and length), `f` is f32.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Import {
    pub name: &'static str,
    pub params: &'static str,
    pub result: &'static str,
}

/// Every import a servitor may use. Additive only: a row is never renamed, retyped or removed.
/// The host's linker and `servitor check` are tested against this one table.
pub const IMPORTS: &[Import] = &[
    Import { name: "box", params: "ffffffif", result: "" },
    Import { name: "box_yaw", params: "ffffffiff", result: "" },
    Import { name: "light", params: "fffifff", result: "" },
    Import { name: "look", params: "ii", result: "" },
    Import { name: "rect", params: "ffffif", result: "" },
    Import { name: "text", params: "ffiifif", result: "" },
    Import { name: "camera", params: "fffffff", result: "" },
    Import { name: "sky", params: "i", result: "" },
    Import { name: "log", params: "ii", result: "" },
    Import { name: "input", params: "i", result: "" },
    Import { name: "key", params: "i", result: "i" },
    Import { name: "send", params: "iiii", result: "i" },
    Import { name: "recv", params: "iiii", result: "i" },
];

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
        unsafe { core::mem::transmute::<Look, [f32; LOOK_FLOATS]>(*self) }
    }

    pub fn from_floats(floats: [f32; LOOK_FLOATS]) -> Self {
        // SAFETY: as above.
        unsafe { core::mem::transmute::<[f32; LOOK_FLOATS], Look>(floats) }
    }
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

/// The cartridge side, for Rust built for `wasm32-unknown-unknown`.
///
/// ```ignore
/// use bboxy450_servitor::*;
/// #[repr(C)] #[derive(Clone, Copy)] struct World { x: f32 }
/// static mut WORLD: World = World { x: 0. };
/// bboxy450_servitor::state!(WORLD);
/// #[unsafe(no_mangle)] pub extern "C" fn frame(dt: f32) {
///     let w = unsafe { &mut *core::ptr::addr_of_mut!(WORLD) };
///     w.x += dt;
///     sky(0x101020);
///     box3([w.x, 0., 0.], [1., 1., 1.], 0xff8a3a, 0.);
/// }
/// ```
#[cfg(target_arch = "wasm32")]
mod calls {
    use crate::RawInput;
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
}
#[cfg(target_arch = "wasm32")]
pub use calls::*;

/// The old path: `bboxy450_wasm::guest::*` is this crate.
#[cfg(target_arch = "wasm32")]
pub mod guest {
    pub use crate::*;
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

/// Put a `bboxy` section in the file: what the servitor says about itself, as flat JSON.
/// The host reads `title`, `w`, `h` and `ports` and skips keys it does not know; `job`, `watch`
/// and `dismiss` describe the servitor to whoever finds it.
///
/// ```ignore
/// bboxy450_servitor::meta!(r#"{"title": "Clock", "w": 320, "h": 200, "job": "shows the time"}"#);
/// ```
#[macro_export]
macro_rules! meta {
    ($json:expr) => {
        #[unsafe(link_section = "bboxy")]
        #[used]
        pub static BBOXY_META: [u8; $json.len()] = {
            let (from, mut to, mut i) = ($json.as_bytes(), [0u8; $json.len()], 0);
            while i < from.len() {
                to[i] = from[i];
                i += 1;
            }
            to
        };
    };
}

/// Fixed-step time: add the frame's `dt` to `owed` (at most a quarter second in all) and take
/// back the whole `step`s it now covers; returns how many to run. A count within a thousandth
/// of a step of the next whole number rounds up, and the signed remainder stays in `owed`, so
/// two 1/120 s frames and one 1/60 s frame both give 2 steps of 1/120 s and odd rates (90 Hz,
/// 144 Hz) keep the fractional time. Negative or non-finite frame deltas add nothing.
/// A non-finite remainder resets to zero. A
/// `step` that is not positive and finite runs nothing. Advance the world by exactly the
/// returned number of steps and it ends the same whatever the display rate. Keep `owed` in
/// the world.
pub fn steps(owed: &mut f32, dt: f32, step: f32) -> u32 {
    if !(step > 0. && step.is_finite()) {
        return 0;
    }
    let dt = if dt.is_finite() { dt.max(0.) } else { 0. };
    let carried = if owed.is_finite() { owed.clamp(-step, 0.25) } else { 0. };
    let total = (carried + dt).min(0.25);
    let n = (total / step + 1e-3).max(0.) as u32;
    *owed = total - n as f32 * step;
    n
}

#[cfg(test)]
mod steps_tests {
    use super::steps;
    const STEP: f32 = 1. / 120.;

    fn run(rate: f32, seconds: f32) -> u32 {
        let (mut owed, mut total) = (0., 0);
        for _ in 0..(rate * seconds).round() as u32 {
            total += steps(&mut owed, 1. / rate, STEP);
        }
        total
    }

    #[test]
    fn every_rate_runs_the_same_steps_for_the_same_time() {
        assert_eq!(run(60., 1.), 120);
        assert_eq!(run(120., 1.), 120);
        // Fractional cadences: the signed remainder carries, so no time is lost or invented.
        assert_eq!(run(90., 1.), 120);
        assert_eq!(run(144., 1.), 120);
        assert_eq!(run(144., 10.), 1200);
        assert_eq!(run(59.94, 10.), 1199);
        // Per frame at 60 and 120 Hz, the counts line up exactly.
        let (mut a, mut b) = (0., 0.);
        for _ in 0..600 {
            assert_eq!(steps(&mut a, 1. / 60., STEP), steps(&mut b, 1. / 120., STEP) + steps(&mut b, 1. / 120., STEP));
        }
    }

    #[test]
    fn a_long_pause_runs_a_quarter_second_and_bad_numbers_run_nothing() {
        let mut owed = 0.;
        assert_eq!(steps(&mut owed, 10., STEP), 30);
        assert!(owed.abs() < STEP);
        for dt in [-1., f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut owed = 0.;
            assert_eq!(steps(&mut owed, dt, STEP), 0, "dt {dt}");
            assert_eq!(owed, 0.);
        }
        for step in [0., -STEP, f32::NAN, f32::INFINITY] {
            assert_eq!(steps(&mut 0., 1. / 60., step), 0, "step {step}");
        }
        let mut owed = f32::NAN;
        assert_eq!(steps(&mut owed, 1. / 60., STEP), 2);
        assert!(owed.is_finite());
    }
}

/// A line of text built without an allocator: `write!(line, "score {n}")`, then `line.as_str()`.
/// Text past `N` bytes is dropped.
pub struct Line<const N: usize> {
    bytes: [u8; N],
    len: usize,
}
impl<const N: usize> Line<N> {
    pub const fn new() -> Self {
        Line { bytes: [0; N], len: 0 }
    }
    pub fn as_str(&self) -> &str {
        // Only whole characters are ever copied in.
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
    pub fn clear(&mut self) {
        self.len = 0;
    }
}
impl<const N: usize> Default for Line<N> {
    fn default() -> Self {
        Self::new()
    }
}
impl<const N: usize> core::fmt::Write for Line<N> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for c in s.chars() {
            let n = c.len_utf8();
            if self.len + n > N {
                break;
            }
            c.encode_utf8(&mut self.bytes[self.len..self.len + n]);
            self.len += n;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::fmt::Write;

    #[test]
    fn a_line_keeps_whole_characters_and_drops_the_rest() {
        let mut line = Line::<5>::new();
        write!(line, "ab{}é!", 7).unwrap();
        assert_eq!(line.as_str(), "ab7é");
    }

    #[test]
    fn import_names_are_unique_and_types_are_spelled_i_or_f() {
        for (n, a) in IMPORTS.iter().enumerate() {
            assert!(IMPORTS[n + 1..].iter().all(|b| b.name != a.name), "{}", a.name);
            assert!(a.params.chars().chain(a.result.chars()).all(|c| c == 'i' || c == 'f'));
        }
    }

    #[test]
    fn the_input_record_is_32_bytes() {
        assert_eq!(size_of::<RawInput>(), 32);
        assert_eq!(LOOK_FLOATS * 4, size_of::<Look>());
    }
}
