// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
// License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
//! First Stroke. Draw on one sheet and send editable canvas_draw ops to the local view.
#![no_std]
use bboxy450_servitor::*;
use core::fmt::Write;

meta!(
    r#"{"title":"First Stroke","w":720,"h":420,"ports":["drawing"],"job":"restyle and extend a drawing","watch":"draw or press 1, 2, 3 for ink, Z to undo, R to reset","dismiss":"close the view"}"#
);

type Point = [u16; 2];
include!("../crates/bboxy450-canvas/src/ink.rs");
// Keep the fox and every added stroke independent of the brush.
const FOX: &[&[Point]] = &[
    &[
        [180, 70],
        [304, 140],
        [360, 132],
        [416, 140],
        [540, 70],
        [510, 232],
        [548, 270],
        [470, 279],
        [360, 357],
        [250, 279],
        [172, 270],
        [210, 232],
        [180, 70],
    ],
    &[[210, 232], [286, 214], [360, 324], [434, 214], [510, 232]],
    &[[204, 106], [227, 190], [267, 153], [204, 106]],
    &[[516, 106], [493, 190], [453, 153], [516, 106]],
    &[[284, 214], [313, 225], [301, 238]],
    &[[436, 214], [407, 225], [419, 238]],
    &[[342, 310], [378, 310], [360, 327], [342, 310]],
    &[[360, 327], [360, 356]],
];
#[repr(C)]
struct Sheet {
    ink: usize,
    held: u32,
    count: usize,
    used: usize,
    ends: [usize; 65],
    points: [Point; 2048],
}
static mut SHEET: Sheet = Sheet {
    ink: 0,
    held: 0,
    count: 0,
    used: 0,
    ends: [0; 65],
    points: [[0, 0]; 2048],
};
state!(SHEET);

#[unsafe(no_mangle)]
pub extern "C" fn frame(_: f32) {
    let s = unsafe { &mut *core::ptr::addr_of_mut!(SHEET) };
    let i = input();
    let mut held = 0;
    for (bit, code) in b"123zr".iter().enumerate() {
        if key(*code as u32) {
            held |= 1 << bit;
        }
    }
    let pressed = held & !s.held;
    s.held = held;
    if pressed & 16 != 0 {
        s.count = 0;
        s.used = 0;
        s.ink = 0;
    } else if pressed & 8 != 0 && s.count > 0 {
        s.count -= 1;
        s.used = s.ends[s.count];
    } else if pressed & 7 != 0 {
        s.ink = pressed.trailing_zeros() as usize;
    }
    let point = [i.x.clamp(0., 720.) as u16, i.y.clamp(0., 420.) as u16];
    if i.tap != 0 && s.count < 64 && s.used + 2 <= s.points.len() {
        s.count += 1;
        s.points[s.used] = point;
        s.points[s.used + 1] = point;
        s.used += 2;
        s.ends[s.count] = s.used;
    } else if i.down != 0 && s.count > 0 && s.used < s.points.len() && s.points[s.used - 1] != point
    {
        s.points[s.used] = point;
        s.used += 1;
        s.ends[s.count] = s.used;
    }
    let (rgb, width) = INKS[s.ink];
    let paths = FOX
        .iter()
        .copied()
        .chain((0..s.count).map(|j| &s.points[s.ends[j]..s.ends[j + 1]]));
    // 72 paths at <200 bytes plus 2,100 coordinate pairs at <=10 bytes.
    let mut json = Line::<40000>::new();
    let _ = json.write_str("[");
    for (n, path) in paths.clone().enumerate() {
        if n > 0 {
            let _ = json.write_str(",");
        }
        let _ = write!(
            json,
            r##"{{"op":"add","element":{{"id":"stroke-{n}","tags":["ink"],"style":{{"stroke":"#{rgb:06x}","stroke_width":{width}}},"content":{{"type":"path","points":["##
        );
        for (j, [x, y]) in path.iter().enumerate() {
            if j > 0 {
                let _ = json.write_str(",");
            }
            let _ = write!(json, "[{x},{y}]");
        }
        let _ = json.write_str("]}}}");
    }
    let _ = json.write_str("]");
    if send("drawing", json.as_str().as_bytes()) {
        return;
    }
    // Native cartridge hosts without the optional drawing port still paint the sheet.
    sky(0x101b2b);
    for path in paths {
        for pair in path.windows(2) {
            let [x, y] = pair[0].map(f32::from);
            let dx = pair[1][0] as f32 - x;
            let dy = pair[1][1] as f32 - y;
            let steps = (dx.abs().max(dy.abs()) / 2.) as usize + 1;
            for j in 0..=steps {
                let t = j as f32 / steps as f32;
                let w = width as f32;
                rect(x + t * dx - w / 2., y + t * dy - w / 2., w, w, rgb, 1.);
            }
        }
    }
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}
