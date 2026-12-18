// Started from a bboxy450-servitor-kit template: https://github.com/bboxy450/bboxy450-singularity/blob/main/crates/bboxy450-servitor-kit
// Template license: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
// Credit request: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
// The code you write here is yours.
//! A CAD part: a plate with a row of holes, described by a few numbers. The numbers are the
//! world, so every edit can be rewound, and the same part can be re-evaluated anywhere.
//! Arrow keys change width and depth, H adds a hole, E sends the part on the `model` port.
#![no_std]
use bboxy450_servitor::*;
use core::fmt::Write;

bboxy450_servitor::meta!(
    r#"{"title": "NAME", "w": 720, "h": 480, "ports": ["model"], "job": "a parametric plate with holes, in millimetres", "watch": "open it; the dimensions are on screen", "dismiss": "close its view"}"#
);

/// The part, in millimetres. This is the design: geometry is computed from it each frame.
#[repr(C)]
#[derive(Clone, Copy)]
struct World {
    width: f32,
    depth: f32,
    thick: f32,
    hole: f32,
    holes: u32,
    turn: f32,
    held: u32,
    sent: u32,
}
static mut WORLD: World =
    World { width: 120., depth: 60., thick: 6., hole: 8., holes: 3, turn: 0.6, held: 0, sent: 0 };
bboxy450_servitor::state!(WORLD);

/// Where hole `n` sits along the plate.
fn hole_x(w: &World, n: u32) -> f32 {
    let gap = w.width / (w.holes + 1) as f32;
    -w.width / 2. + gap * (n + 1) as f32
}

#[unsafe(no_mangle)]
pub extern "C" fn frame(dt: f32) {
    let w = unsafe { &mut *core::ptr::addr_of_mut!(WORLD) };
    if key(key::RIGHT) { w.width += 40. * dt }
    if key(key::LEFT) { w.width -= 40. * dt }
    if key(key::UP) { w.depth += 40. * dt }
    if key(key::DOWN) { w.depth -= 40. * dt }
    w.width = w.width.clamp(20., 300.);
    w.depth = w.depth.clamp(20., 200.);
    w.turn += 0.3 * dt;

    // Act once per key press, not once per frame.
    let held = key('h' as u32) as u32 | (key('e' as u32) as u32) << 1;
    let pressed = held & !w.held;
    w.held = held;
    if pressed & 1 != 0 {
        w.holes = w.holes % 8 + 1;
    }
    if pressed & 2 != 0 {
        let mut part = Line::<128>::new();
        let _ = write!(
            part,
            "plate width={} depth={} thick={} holes={} hole={}",
            w.width, w.depth, w.thick, w.holes, w.hole
        );
        w.sent = if send("model", part.as_str().as_bytes()) { 1 } else { 2 };
    }

    // Draw at one world unit per 10 mm.
    let s = 0.1;
    sky(0x14161c);
    camera([0., 0., 0.], w.turn, 0.7, 26., 40.);
    box3([0., 0., 0.], [w.width * s, w.thick * s, w.depth * s], 0x9aa7b8, 0.);
    for n in 0..w.holes {
        box3([hole_x(w, n) * s, 0.01, 0.], [w.hole * s, w.thick * s, w.hole * s], 0x14161c, 0.);
    }
    let mut line = Line::<64>::new();
    let _ = write!(line, "{} X {} X {} MM  {} HOLES", w.width as u32, w.depth as u32, w.thick as u32, w.holes);
    text(16., 16., line.as_str(), 2., 0xffffff);
    let note = match w.sent {
        1 => "SENT ON PORT MODEL",
        2 => "PORT MODEL NOT GRANTED",
        _ => "ARROWS SIZE  H HOLES  E SEND",
    };
    text(16., 40., note, 2., 0x8fa3bf);
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
