// Started from a bboxy450-servitor-kit template: https://github.com/bboxy450/bboxy450-singularity/blob/main/crates/bboxy450-servitor-kit
// Template license: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
// Credit request: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
// The code you write here is yours.
//! A phone screen: a title bar, a list you tap to select, and a button that counts.
//! Everything is laid out from the size the host reports, so it fits a pane and a phone.
#![no_std]
use bboxy450_servitor::*;
use core::fmt::Write;

bboxy450_servitor::meta!(
    r#"{"title": "NAME", "w": 390, "h": 700, "job": "a screen with a list and a button", "watch": "open it in a pane or on the paired phone", "dismiss": "close its view"}"#
);

const ROWS: [&str; 4] = ["INBOX", "TODAY", "PROJECTS", "ARCHIVE"];

#[repr(C)]
#[derive(Clone, Copy)]
struct World {
    selected: u32,
    count: u32,
}
static mut WORLD: World = World { selected: 0, count: 0 };
bboxy450_servitor::state!(WORLD);

/// True when this frame's tap landed in the rectangle.
fn tapped(i: &RawInput, x: f32, y: f32, w: f32, h: f32) -> bool {
    i.tap != 0 && i.x >= x && i.x < x + w && i.y >= y && i.y < y + h
}

#[unsafe(no_mangle)]
pub extern "C" fn frame(_dt: f32) {
    let world = unsafe { &mut *core::ptr::addr_of_mut!(WORLD) };
    let i = input();
    let (w, h) = (if i.w > 0. { i.w } else { 390. }, if i.h > 0. { i.h } else { 700. });
    let (pad, row) = (16., 56.);

    sky(0x0f1115);
    rect(0., 0., w, 64., 0x1b1f27, 1.);
    text(pad, 24., "NAME", 3., 0xffffff);

    for (n, name) in ROWS.iter().enumerate() {
        let y = 80. + n as f32 * (row + 8.);
        if tapped(&i, pad, y, w - 2. * pad, row) {
            world.selected = n as u32;
        }
        let on = world.selected == n as u32;
        rect(pad, y, w - 2. * pad, row, if on { 0x2f6fed } else { 0x1b1f27 }, 1.);
        text(pad + 16., y + 20., name, 2., 0xffffff);
    }

    let (bw, bh) = (w - 2. * pad, 56.);
    let by = h - bh - pad;
    if tapped(&i, pad, by, bw, bh) {
        world.count += 1;
    }
    rect(pad, by, bw, bh, 0x2fbf71, 1.);
    let mut line = Line::<32>::new();
    let _ = write!(line, "TAPPED {}", world.count);
    text(pad + 16., by + 20., line.as_str(), 2., 0x08130c);
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
