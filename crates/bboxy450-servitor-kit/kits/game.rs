// Started from a bboxy450-servitor-kit template: https://github.com/bboxy450/bboxy450-singularity/blob/main/crates/bboxy450-servitor-kit
// Template license: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
// Credit request: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
// The code you write here is yours.
//! A game: move the square with the arrow keys or WASD, or hold a finger (or the mouse) away
//! from the middle of the view to steer that way, and collect the coin. It moves in fixed steps,
//! so it plays the same at 60 and 120 frames a second.
#![no_std]
use bboxy450_servitor::*;
use core::fmt::Write;

bboxy450_servitor::meta!(
    r#"{"title": "NAME", "w": 640, "h": 400, "job": "a small game: collect the coin", "watch": "play it where it is shown", "dismiss": "close its view"}"#
);

/// The whole world: plain numbers, no pointers. The host copies these bytes to rewind,
/// to swap new code under a running game and to move it to another machine.
#[repr(C)]
#[derive(Clone, Copy)]
struct World {
    x: f32,
    z: f32,
    coin_x: f32,
    coin_z: f32,
    score: u32,
    seed: u32,
    /// Frame time not yet simulated.
    owed: f32,
}
static mut WORLD: World =
    World { x: 0., z: 0., coin_x: 3., coin_z: 2., score: 0, seed: 7, owed: 0. };
/// One step of game time. Movement never uses the frame's dt directly.
const STEP: f32 = 1. / 120.;
const SPEED: f32 = 6.;
bboxy450_servitor::state!(WORLD);

fn random(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    (*seed >> 8) as f32 / (1u32 << 24) as f32
}

/// How far a held pointer steers on one axis, -1 to 1: its offset from the middle of the view
/// in units of the view's shorter side, with a small dead zone and full speed at a quarter.
/// The same at every view size. Screen right is +x, screen down is +z.
fn steer(offset: f32, unit: f32) -> f32 {
    let d = offset / unit;
    let amount = ((d.abs() - 0.05) / 0.2).clamp(0., 1.);
    if d < 0. { -amount } else { amount }
}

fn axis(minus: bool, plus: bool) -> f32 {
    plus as u32 as f32 - minus as u32 as f32
}

#[unsafe(no_mangle)]
pub extern "C" fn frame(dt: f32) {
    let w = unsafe { &mut *core::ptr::addr_of_mut!(WORLD) };
    let mut mx = axis(key(key::LEFT) || key('a' as u32), key(key::RIGHT) || key('d' as u32));
    let mut mz = axis(key(key::UP) || key('w' as u32), key(key::DOWN) || key('s' as u32));
    let i = input();
    // Steer only while the pointer is held on the view: (-1, -1) and other off-view points mean
    // it has left, and are ignored.
    let on_view = i.x >= 0. && i.y >= 0. && i.x <= i.w && i.y <= i.h;
    if i.down != 0 && i.w > 0. && i.h > 0. && on_view {
        let unit = i.w.min(i.h);
        mx = (mx + steer(i.x - i.w / 2., unit)).clamp(-1., 1.);
        mz = (mz + steer(i.y - i.h / 2., unit)).clamp(-1., 1.);
    }
    for _ in 0..steps(&mut w.owed, dt, STEP) {
        w.x = (w.x + mx * SPEED * STEP).clamp(-6., 6.);
        w.z = (w.z + mz * SPEED * STEP).clamp(-4., 4.);
        let (dx, dz) = (w.x - w.coin_x, w.z - w.coin_z);
        if dx * dx + dz * dz < 0.8 {
            w.score += 1;
            w.coin_x = random(&mut w.seed) * 12. - 6.;
            w.coin_z = random(&mut w.seed) * 8. - 4.;
        }
    }

    sky(0x101828);
    camera([0., 0., 0.], 0., 0.9, 16., 40.);
    box3([0., -0.2, 0.], [13., 0.2, 9.], 0x24324a, 0.);
    box3([w.coin_x, 0., w.coin_z], [0.5, 0.5, 0.5], 0xffd23a, 1.);
    box3([w.x, 0., w.z], [0.9, 0.9, 0.9], 0xff8a3a, 0.);
    let mut line = Line::<32>::new();
    let _ = write!(line, "SCORE {}", w.score);
    text(16., 16., line.as_str(), 3., 0xffffff);
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
