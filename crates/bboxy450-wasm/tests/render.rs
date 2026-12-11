// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
// Adapted from bboxy450-wasm: https://github.com/bboxy450/bboxy450-wasm/blob/641fdadfc52e69be8355a1bd021d3b2b7d6cba17/tests/render.rs
//! The renderer against a cartridge whose picture is known: a red sky, a green rectangle in the
//! top left quarter, white text and a glowing box in the middle of the world.
#![cfg(feature = "render")]

use bboxy450_wasm::{
    Draw,
    render::{Renderer, still, text_width},
};

const ART: &str = r#"(module
  (import "bboxy" "box" (func $box (param f32 f32 f32 f32 f32 f32 i32 f32)))
  (import "bboxy" "rect" (func $rect (param f32 f32 f32 f32 i32 f32)))
  (import "bboxy" "sky" (func $sky (param i32)))
  (memory (export "memory") 1)
  (func (export "frame") (param f32)
    (call $sky (i32.const 0xff0000))
    (call $rect (f32.const 0) (f32.const 0) (f32.const 32) (f32.const 32) (i32.const 0x00ff00) (f32.const 1))
    (call $box (f32.const 0) (f32.const 0) (f32.const 0) (f32.const 3) (f32.const 3) (f32.const 3) (i32.const 0x0000ff) (f32.const 1))))"#;

fn px(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    rgba[i..i + 4].try_into().unwrap()
}

/// A machine without a GPU cannot draw; say so instead of pretending to pass.
fn renderer() -> Option<Renderer> {
    match Renderer::headless() {
        Ok(r) => Some(r),
        Err(e) => {
            eprintln!("SKIPPED: no GPU adapter ({e})");
            None
        }
    }
}

#[test]
fn a_still_shows_what_the_artifact_drew() {
    let Some(mut r) = renderer() else { return };
    let wasm = wat::parse_str(ART).unwrap();
    let rgba = still(&mut r, &wasm, 64, 64, 3).unwrap();
    assert_eq!(rgba.len(), 64 * 64 * 4);
    assert_eq!(
        px(&rgba, 64, 8, 8),
        [0, 255, 0, 255],
        "the rectangle covers the top left"
    );
    assert_eq!(
        px(&rgba, 64, 60, 4),
        [255, 0, 0, 255],
        "the sky fills the rest"
    );
    let mid = px(&rgba, 64, 32, 34);
    assert!(
        mid[2] > 200 && mid[0] < 80,
        "the glowing blue box stands in the middle: {mid:?}"
    );
}

#[test]
fn text_draws_in_the_host_font_and_scale_is_pixels_per_point() {
    let Some(mut r) = renderer() else { return };
    let text = |x| Draw::Text {
        x,
        y: 0.,
        text: "I".into(),
        size: 1.,
        rgb: 0xffffff,
        alpha: 1.,
    };
    let sky = Draw::Sky { rgb: 0 };
    // 'I' is lit in its middle column (2) from row 0 to row 6.
    let one = r.snapshot(12, 12, &[sky.clone(), text(0.)], 1.).unwrap();
    assert_eq!(px(&one, 12, 2, 3), [255, 255, 255, 255]);
    assert_eq!(px(&one, 12, 0, 3), [0, 0, 0, 255]);
    let two = r.snapshot(24, 24, &[sky, text(0.)], 2.).unwrap();
    assert_eq!(
        px(&two, 24, 5, 7),
        [255, 255, 255, 255],
        "at scale 2 the column is pixels 4 and 5"
    );
    assert_eq!(text_width("ab\nabc", 2.), 36.);
}

#[test]
fn a_broken_artifact_gives_an_error_not_a_picture() {
    let Some(mut r) = renderer() else { return };
    assert!(still(&mut r, b"not wasm", 8, 8, 1).is_err());
    let trap = wat::parse_str(
        r#"(module (memory (export "memory") 1) (func (export "frame") (param f32) unreachable))"#,
    )
    .unwrap();
    assert!(still(&mut r, &trap, 8, 8, 1).is_err());
}

/// A Look with the sun low enough to throw a pillar's shadow onto a slab, seen from above.
fn pillar(shadow: f32, ground: f32) -> Vec<Draw> {
    let look = bboxy450_wasm::Look {
        lines: 96.,
        bloom: 0.,
        blur: 0.,
        vignette: 0.,
        film: 0.,
        grain: 0.,
        levels: 255.,
        shadow,
        ..Default::default()
    };
    vec![
        Draw::Sky { rgb: 0 },
        Draw::Camera {
            target: [0., 0., 0.],
            yaw: 0.,
            pitch: 1.2,
            dist: 12.,
            fov: 0.,
        },
        Draw::Look(look),
        Draw::Box {
            pos: [0., -0.4, 0.],
            size: [12., 0.4, 12.],
            rgb: 0x808080,
            glow: ground,
            yaw: 0.,
        },
        Draw::Box {
            pos: [0., 0., 0.],
            size: [1., 5., 1.],
            rgb: 0x808080,
            glow: ground,
            yaw: 0.,
        },
    ]
}
fn sum(rgba: &[u8]) -> u64 {
    rgba.chunks(4)
        .map(|p| p[0] as u64 + p[1] as u64 + p[2] as u64)
        .sum()
}

#[test]
fn the_sun_casts_shadows_away_from_itself() {
    let Some(mut r) = renderer() else { return };
    let (w, h) = (96, 96);
    let lit = r.snapshot(w, h, &pillar(0., 0.), 1.).unwrap();
    let shaded = r.snapshot(w, h, &pillar(20., 0.), 1.).unwrap();
    assert!(
        sum(&shaded) < sum(&lit) * 995 / 1000,
        "a shadow darkens the picture: {} vs {}",
        sum(&shaded),
        sum(&lit)
    );
    // the sun stands toward -x and +z: the darkening falls toward +x (right on screen)
    let (mut right, mut left) = (0i64, 0i64);
    for y in 0..h {
        for x in 0..w {
            let d = (sum(&lit[((y * w + x) * 4) as usize..][..4]) as i64)
                - (sum(&shaded[((y * w + x) * 4) as usize..][..4]) as i64);
            if x > w / 2 {
                right += d;
            } else {
                left += d;
            }
        }
    }
    assert!(
        right > left * 3 && right > 0,
        "the shadow lies on the side away from the sun: right {right}, left {left}"
    );
}

#[test]
fn ground_boxes_are_lit_as_their_top_on_every_side() {
    let Some(mut r) = renderer() else { return };
    let plain = r.snapshot(96, 96, &pillar(0., 0.), 1.).unwrap();
    let ground = r.snapshot(96, 96, &pillar(0., -1.), 1.).unwrap();
    assert!(
        sum(&ground) > sum(&plain),
        "sides no longer darker than the top: {} vs {}",
        sum(&ground),
        sum(&plain)
    );
}
