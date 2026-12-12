// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The game kit, played as a guest on the real host: keys and touch steer it, the same timed
//! inputs end in the same world at 60 and 120 Hz and at any phone size, and a same-state reload
//! keeps it playable.
#![cfg(feature = "check")]
#![allow(clippy::disallowed_methods, reason = "tests build crates in a temporary directory")]

use bboxy450_servitor_kit::{build, new};
use bboxy450_wasm::{Cart, Input, Limits, Swap};
use std::path::PathBuf;

/// The game's world, read from its state bytes: `x, z, coin_x, coin_z, score, seed, owed`.
#[derive(Debug, PartialEq)]
struct World {
    x: f32,
    z: f32,
    coin: (f32, f32),
    score: u32,
}

fn world(cart: &Cart) -> World {
    let b = cart.state().expect("the game exports its world");
    assert_eq!(b.len(), 28, "World is seven 4-byte fields");
    let f = |at: usize| f32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    let u = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    World { x: f(0), z: f(4), coin: (f(8), f(12)), score: u(16) }
}

/// The game template, built once for wasm32.
fn game() -> Vec<u8> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("game-kit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    new(&dir.join("game"), "my-game", "game").unwrap();
    let wasm = std::fs::read(build(&dir.join("game"), Some(&dir.join("target"))).unwrap()).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    wasm
}

fn start(wasm: &[u8]) -> Cart {
    let mut cart = Cart::new(wasm, &[], Limits::default()).unwrap();
    cart.init().unwrap();
    cart
}

/// Hold each input for its stretch of seconds, at `rate` frames a second.
fn play(cart: &mut Cart, rate: u32, script: &[(f32, Input)]) {
    for (seconds, input) in script {
        for _ in 0..(seconds * rate as f32).round() as u32 {
            cart.frame(1. / rate as f32, input).unwrap();
        }
    }
}

fn keys(codes: &[char]) -> Input {
    Input { keys: codes.iter().map(|c| *c as u32).collect(), ..Input::default() }
}

/// A finger held at `(dx, dy)` view-shorter-sides from the middle of a `w` by `h` view.
fn touch(w: f32, h: f32, dx: f32, dy: f32) -> Input {
    let unit = w.min(h);
    Input { w, h, x: w / 2. + dx * unit, y: h / 2. + dy * unit, down: true, ..Input::default() }
}

#[test]
fn keys_and_touch_end_in_the_same_world_at_60_and_120_hz() {
    let wasm = game();
    let script = [
        (0.5, keys(&['d'])),
        (0.25, keys(&['s', 'd'])),
        (0.4, touch(390., 844., -0.3, 0.1)),
        (0.3, Input::default()),
        (0.6, touch(390., 844., 0.2, -0.3)),
        (0.5, keys(&['w'])),
    ];
    let mut slow = start(&wasm);
    let mut fast = start(&wasm);
    play(&mut slow, 60, &script);
    play(&mut fast, 120, &script);
    let (a, b) = (world(&slow), world(&fast));
    assert_eq!(a, b, "60 Hz against 120 Hz");
    assert_eq!(slow.state(), fast.state(), "including seed and residual time");
    assert!(a.score >= 1, "the run passes the first coin: {a:?}");
}

#[test]
fn touch_alone_collects_the_first_coin_the_same_at_two_phone_sizes() {
    let wasm = game();
    let mut ends = vec![];
    for (w, h) in [(390., 844.), (1024., 1366.)] {
        let mut cart = start(&wasm);
        assert_eq!(world(&cart).coin, (3., 2.));
        // Down and to the right of the middle: toward the coin at (3, 2).
        play(&mut cart, 60, &[(0.45, touch(w, h, 0.3, 0.3))]);
        let end = world(&cart);
        assert_eq!(end.score, 1, "{w}x{h}: {end:?}");
        ends.push(end);
    }
    assert_eq!(ends[0], ends[1], "the same steering at every view size");
}

#[test]
fn a_pointer_off_the_view_or_in_the_dead_zone_does_not_steer() {
    let wasm = game();
    let mut cart = start(&wasm);
    let off = Input { w: 390., h: 844., x: -1., y: -1., down: true, ..Input::default() };
    let past = Input { w: 390., h: 844., x: 400., y: 900., down: true, ..Input::default() };
    let right = Input { x: 390., y: 422., ..off.clone() };
    let bottom = Input { x: 195., y: 844., ..off.clone() };
    play(&mut cart, 60, &[
        (0.5, off), (0.5, past), (0.5, right), (0.5, bottom),
        (0.5, touch(390., 844., 0.04, -0.04)),
    ]);
    let end = world(&cart);
    assert_eq!((end.x, end.z), (0., 0.), "{end:?}");
}

#[test]
fn after_a_same_state_reload_keys_and_touch_still_move_it() {
    let wasm = game();
    let mut cart = start(&wasm);
    play(&mut cart, 60, &[(0.5, keys(&['d'])), (1. / 3., keys(&['s']))]);
    let before = world(&cart);
    assert_eq!(before.score, 1);
    assert_eq!(cart.swap(&wasm).unwrap(), Swap::Kept);
    assert_eq!(world(&cart), before, "reload keeps the world");

    play(&mut cart, 60, &[(0.25, keys(&['a']))]);
    let after_keys = world(&cart);
    assert!(after_keys.x < before.x, "keys move it after reload: {after_keys:?}");
    play(&mut cart, 60, &[(0.25, touch(390., 844., 0., -0.3))]);
    let after_touch = world(&cart);
    assert!(after_touch.z < after_keys.z, "touch moves it after reload: {after_touch:?}");
}
