// Started from a bboxy450-servitor-kit template: https://github.com/bboxy450/bboxy450-singularity/blob/main/crates/bboxy450-servitor-kit
// Template license: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
// Credit request: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
// The code you write here is yours.
//! A simulation: balls under gravity in a box, advanced in fixed steps so the same inputs
//! always give the same world bytes, whatever the display rate. Space gives them a kick.
#![no_std]
use bboxy450_servitor::*;
use core::fmt::Write;

bboxy450_servitor::meta!(
    r#"{"title": "NAME", "w": 640, "h": 400, "job": "simulates balls in a box in fixed steps", "watch": "open it; the step count is on screen", "dismiss": "close its view"}"#
);

const BALLS: usize = 12;
/// One step of simulated time. Never the frame's dt: that is what keeps runs repeatable.
const STEP: f32 = 1. / 120.;

#[repr(C)]
#[derive(Clone, Copy)]
struct Ball {
    pos: [f32; 2],
    vel: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct World {
    balls: [Ball; BALLS],
    /// Frame time not yet simulated.
    owed: f32,
    steps: u32,
    started: u32,
    was_down: u32,
}
static mut WORLD: World = World {
    balls: [Ball { pos: [0., 0.], vel: [0., 0.] }; BALLS],
    owed: 0.,
    steps: 0,
    started: 0,
    was_down: 0,
};
bboxy450_servitor::state!(WORLD);

fn step(w: &mut World) {
    for b in &mut w.balls {
        b.vel[1] -= 9.8 * STEP;
        for axis in 0..2 {
            b.pos[axis] += b.vel[axis] * STEP;
            let (low, high) = if axis == 0 { (-6., 6.) } else { (0., 7.) };
            if b.pos[axis] < low {
                b.pos[axis] = low;
                b.vel[axis] = -b.vel[axis] * 0.9;
            }
            if b.pos[axis] > high {
                b.pos[axis] = high;
                b.vel[axis] = -b.vel[axis] * 0.9;
            }
        }
    }
    w.steps += 1;
}

#[unsafe(no_mangle)]
pub extern "C" fn frame(dt: f32) {
    let w = unsafe { &mut *core::ptr::addr_of_mut!(WORLD) };
    if w.started == 0 {
        w.started = 1;
        for (n, b) in w.balls.iter_mut().enumerate() {
            let n = n as f32;
            *b = Ball { pos: [n - 5.5, 2. + n * 0.4], vel: [3. - n * 0.5, 0.] };
        }
    }
    let down = key(key::SPACE) as u32;
    if down == 1 && w.was_down == 0 {
        for b in &mut w.balls {
            b.vel[1] += 6.;
        }
    }
    w.was_down = down;

    // A long frame is paid off in whole steps, at most a quarter second of them.
    w.owed = (w.owed + dt).min(0.25);
    while w.owed >= STEP {
        step(w);
        w.owed -= STEP;
    }

    sky(0x0c1018);
    camera([0., 3.5, 0.], 0., 0.1, 14., 40.);
    box3([0., -0.2, 0.], [13., 0.2, 1.], 0x2a3550, 0.);
    for (n, b) in w.balls.iter().enumerate() {
        box3([b.pos[0], b.pos[1], 0.], [0.5, 0.5, 0.5], 0x40a0ff + (n as u32) * 0x0a0500, 0.5);
    }
    let mut line = Line::<32>::new();
    let _ = write!(line, "STEP {}", w.steps);
    text(16., 16., line.as_str(), 2., 0xffffff);
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
