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
    let pad = 16.;
    let gap = 8.;
    let columns = if w >= 480. && w > h { 2 } else { 1 };
    let rows = ROWS.len() / columns;
    let width = (w - pad * 2. + gap) / columns as f32 - gap;
    let footer = h - 56. - pad;
    let row = ((footer - 80. - gap) / rows as f32 - gap).clamp(1., 56.);

    sky(0x0f1115);
    rect(0., 0., w, 64., 0x1b1f27, 1.);
    let title = "NAME";
    let scale = ((w - 144.) / (6. * title.len() as f32)).clamp(0.5, 3.);
    text(pad, 32. - 3.5 * scale, title, scale, 0xffffff);
    let mut size = Line::<24>::new();
    let _ = write!(size, "{}x{}", w as u32, h as u32);
    text(w - pad - 12. * size.as_str().len() as f32, 25., size.as_str(), 2., 0x95c6ff);

    // Use one rectangle for drawing and touch in both orientations. Resolve the
    // selection first so a tap never highlights two choices on the same frame.
    let cell = |n: usize| {
        (pad + (n % columns) as f32 * (width + gap), 80. + (n / columns) as f32 * (row + gap))
    };
    if i.tap != 0 {
        for n in 0..ROWS.len() {
            let (x, y) = cell(n);
            if tapped(&i, x, y, width, row) {
                world.selected = n as u32;
            }
        }
        if tapped(&i, pad, footer, w - 2. * pad, 56.) {
            world.count = world.count.saturating_add(1);
        }
    }
    for (n, name) in ROWS.iter().enumerate() {
        let (x, y) = cell(n);
        let on = world.selected == n as u32;
        rect(x, y, width, row, if on { 0x2f6fed } else { 0x1b1f27 }, 1.);
        text(x + pad, y + row / 2. - 7., name, 2., 0xffffff);
    }

    rect(pad, footer, w - 2. * pad, 56., 0x2fbf71, 1.);
    let mut line = Line::<32>::new();
    let _ = write!(line, "TAPPED {}", world.count);
    text(2. * pad, footer + 21., line.as_str(), 2., 0x08130c);
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
