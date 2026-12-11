// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
// Adapted from bboxy450-wasm: https://github.com/bboxy450/bboxy450-wasm/blob/641fdadfc52e69be8355a1bd021d3b2b7d6cba17/tests/cart.rs
//! The host against hand-written cartridges: every row of the ABI table, and every way out.

use bboxy450_wasm::{Cart, Draw, Error, Input, Limits, Rewind, Swap, key, meta};
use std::time::{Duration, Instant};

const IMPORTS: &str = r#"
  (import "bboxy" "box" (func $box (param f32 f32 f32 f32 f32 f32 i32 f32)))
  (import "bboxy" "rect" (func $rect (param f32 f32 f32 f32 i32 f32)))
  (import "bboxy" "text" (func $text (param f32 f32 i32 i32 f32 i32 f32)))
  (import "bboxy" "camera" (func $camera (param f32 f32 f32 f32 f32 f32 f32)))
  (import "bboxy" "sky" (func $sky (param i32)))
  (import "bboxy" "log" (func $log (param i32 i32)))
  (import "bboxy" "input" (func $input (param i32)))
  (import "bboxy" "key" (func $key (param i32) (result i32)))
  (import "bboxy" "send" (func $send (param i32 i32 i32 i32) (result i32)))
  (import "bboxy" "recv" (func $recv (param i32 i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
"#;

fn cart(body: &str) -> Vec<u8> {
    wat::parse_str(format!("(module {IMPORTS} {body})")).expect("valid wat")
}

/// A counter world: 8 bytes at 1024, the count and how much a frame adds (`step`).
fn counter(step: i32, extra: &str) -> Vec<u8> {
    cart(&format!(
        r#"
      (func (export "state") (result i32) i32.const 1024)
      (func (export "state_size") (result i32) i32.const 8)
      (func (export "init") (i32.store (i32.const 1024) (i32.const 0)) (i32.store (i32.const 1028) (i32.const {step})))
      (func (export "frame") (param f32)
        (i32.store (i32.const 1024) (i32.add (i32.load (i32.const 1024)) (i32.const {step}))))
      {extra}"#
    ))
}
fn count(c: &Cart) -> i32 {
    i32::from_le_bytes(c.state().unwrap()[..4].try_into().unwrap())
}
fn run(c: &mut Cart, n: usize) {
    for _ in 0..n {
        c.frame(1. / 60., &Input::default()).unwrap();
    }
}

#[test]
fn a_frame_returns_what_it_drew() {
    let mut c = Cart::new(&cart(r#"
      (data (i32.const 16) "Level 3")
      (func (export "frame") (param f32)
        (call $sky (i32.const 0x102030))
        (call $camera (f32.const 1) (f32.const 2) (f32.const 3) (f32.const 0.5) (f32.const 0.75) (f32.const 14) (f32.const 40))
        (call $box (f32.const 0) (f32.const 0) (f32.const 0) (f32.const 1) (f32.const 2) (f32.const 1) (i32.const 0xff8a3a) (f32.const 0))
        (call $rect (f32.const 10) (f32.const 20) (f32.const 30) (f32.const 40) (i32.const 0xffffff) (f32.const 0.5))
        (call $text (f32.const 4) (f32.const 4) (i32.const 16) (i32.const 7) (f32.const 2) (i32.const 0xffe08a) (f32.const 1)))"#), &[], Limits::default()).unwrap();
    let d = c.frame(0.016, &Input::default()).unwrap().to_vec();
    assert_eq!(
        d,
        vec![
            Draw::Sky { rgb: 0x102030 },
            Draw::Camera {
                target: [1., 2., 3.],
                yaw: 0.5,
                pitch: 0.75,
                dist: 14.,
                fov: 40.
            },
            Draw::Box {
                pos: [0., 0., 0.],
                size: [1., 2., 1.],
                rgb: 0xff8a3a,
                glow: 0.,
                yaw: 0.
            },
            Draw::Rect {
                x: 10.,
                y: 20.,
                w: 30.,
                h: 40.,
                rgb: 0xffffff,
                alpha: 0.5
            },
            Draw::Text {
                x: 4.,
                y: 4.,
                text: "Level 3".into(),
                size: 2.,
                rgb: 0xffe08a,
                alpha: 1.
            },
        ]
    );
    assert_eq!(
        c.frame(0.016, &Input::default()).unwrap().len(),
        5,
        "each frame starts from an empty list"
    );
}

#[test]
fn input_and_keys_reach_the_cartridge() {
    // Draws a rect at the pointer, as wide as the screen's width / 100, and a box when Left is held.
    let mut c = Cart::new(&cart(r#"
      (func (export "frame") (param f32)
        (call $input (i32.const 512))
        (call $rect (f32.load (i32.const 528)) (f32.load (i32.const 532)) (f32.div (f32.load (i32.const 520)) (f32.const 100)) (f32.convert_i32_u (i32.load (i32.const 540))) (i32.const 0) (f32.const 1))
        (if (call $key (i32.const 256)) (then (call $box (f32.const 0) (f32.const 0) (f32.const 0) (f32.const 1) (f32.const 1) (f32.const 1) (i32.const 0) (f32.const 0)))))"#), &[], Limits::default()).unwrap();
    let mut i = Input {
        w: 800.,
        h: 600.,
        x: 120.,
        y: 45.,
        down: true,
        tap: true,
        ..Default::default()
    };
    i.keys.insert(key::LEFT);
    let d = c.frame(0.016, &i).unwrap().to_vec();
    assert_eq!(
        d[0],
        Draw::Rect {
            x: 120.,
            y: 45.,
            w: 8.,
            h: 1.,
            rgb: 0,
            alpha: 1.
        },
        "tap reads as 1"
    );
    assert!(matches!(d[1], Draw::Box { .. }), "Left is held");
    i.keys.clear();
    i.tap = false;
    assert_eq!(
        c.frame(0.016, &i).unwrap().len(),
        1,
        "no box once Left is let go"
    );
}

#[test]
fn the_world_is_bytes_the_host_can_hold_and_rewind() {
    let mut c = Cart::new(&counter(1, ""), &[], Limits::default()).unwrap();
    c.init().unwrap();
    let mut r = Rewind::new(3);
    for _ in 0..5 {
        run(&mut c, 1);
        r.push(c.state().unwrap());
    }
    assert_eq!(count(&c), 5);
    assert_eq!(r.len(), 3, "only the last three worlds are kept");
    assert_eq!(r.back(), c.state(), "the newest world is the one we are in");
    assert!(c.set_state(&r.back().unwrap()));
    assert_eq!(count(&c), 4, "one step back");
    run(&mut c, 2);
    assert_eq!(count(&c), 6, "and it plays on from there");
    assert!(
        !c.set_state(&[0; 7]),
        "a world of the wrong size is refused"
    );
    assert_eq!(count(&c), 6);
}

#[test]
fn new_code_runs_on_under_the_running_world_a_b_a() {
    let (a, b) = (counter(1, ""), counter(10, ""));
    let mut c = Cart::new(&a, &[], Limits::default()).unwrap();
    c.init().unwrap();
    run(&mut c, 3);
    assert_eq!(c.swap(&b).unwrap(), Swap::Kept);
    assert_eq!(count(&c), 3, "the world survived the swap");
    run(&mut c, 2);
    assert_eq!(count(&c), 23, "under the new rules");
    assert_eq!(c.swap(&a).unwrap(), Swap::Kept);
    run(&mut c, 1);
    assert_eq!(count(&c), 24, "and back again");
}

#[test]
fn a_changed_world_starts_fresh_and_a_tagged_one_only_with_its_tag() {
    let mut c = Cart::new(&counter(1, ""), &[], Limits::default()).unwrap();
    c.init().unwrap();
    run(&mut c, 4);
    let wider = cart(
        r#"
      (func (export "state") (result i32) i32.const 1024)
      (func (export "state_size") (result i32) i32.const 12)
      (func (export "init") (i32.store (i32.const 1024) (i32.const 100)))
      (func (export "frame") (param f32))"#,
    );
    assert_eq!(c.swap(&wider).unwrap(), Swap::Fresh);
    assert_eq!(count(&c), 100, "init ran instead");
    let mut c = Cart::new(
        &counter(1, r#"(func (export "state_tag") (result i64) i64.const 1)"#),
        &[],
        Limits::default(),
    )
    .unwrap();
    c.init().unwrap();
    run(&mut c, 4);
    assert_eq!(
        c.swap(&counter(
            1,
            r#"(func (export "state_tag") (result i64) i64.const 2)"#
        ))
        .unwrap(),
        Swap::Fresh,
        "same size, new tag: a different world"
    );
    assert_eq!(count(&c), 0);
}

#[test]
fn code_that_does_not_load_leaves_the_old_running() {
    let mut c = Cart::new(&counter(1, ""), &["acp"], Limits::default()).unwrap();
    c.init().unwrap();
    run(&mut c, 2);
    c.port("acp").unwrap().inbox.push_back(b"queued".to_vec());
    assert!(matches!(c.swap(b"\0asm not really"), Err(Error::Load(_))));
    run(&mut c, 1);
    assert_eq!(count(&c), 3, "the old code is still running");
    assert_eq!(
        c.port("acp").unwrap().inbox.len(),
        1,
        "and its port kept its message"
    );
}

#[test]
fn ports_carry_bytes_both_ways_and_only_when_granted() {
    // Echo: whatever arrives on "acp" goes back out on "acp", with its length in the log.
    // A send on "net", which is not granted, must report -1.
    let echo = cart(
        r#"
      (data (i32.const 16) "acp")
      (data (i32.const 32) "net")
      (data (i32.const 48) "x")
      (func (export "frame") (param f32) (local $n i32)
        (local.set $n (call $recv (i32.const 16) (i32.const 3) (i32.const 2048) (i32.const 1024)))
        (if (i32.ge_s (local.get $n) (i32.const 0))
          (then (drop (call $send (i32.const 16) (i32.const 3) (i32.const 2048) (local.get $n)))))
        (if (i32.eq (call $send (i32.const 32) (i32.const 3) (i32.const 48) (i32.const 1)) (i32.const -1))
          (then (call $log (i32.const 32) (i32.const 3)))))"#,
    );
    let mut c = Cart::new(&echo, &["acp"], Limits::default()).unwrap();
    let msg = br#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#.to_vec();
    c.port("acp").unwrap().inbox.push_back(msg.clone());
    run(&mut c, 1);
    assert_eq!(
        c.port("acp").unwrap().outbox.pop_front(),
        Some(msg),
        "the message came back"
    );
    assert_eq!(
        c.take_log(),
        vec!["net".to_string()],
        "the ungranted port said no"
    );
    assert!(c.port("net").is_none(), "and the host never made it");
    run(&mut c, 1);
    assert!(
        c.port("acp").unwrap().outbox.is_empty(),
        "nothing waiting, nothing sent"
    );
    // A message bigger than the cartridge's buffer stays queued.
    c.port("acp").unwrap().inbox.push_back(vec![7; 2000]);
    run(&mut c, 1);
    assert_eq!(c.port("acp").unwrap().inbox.len(), 1);
}

#[test]
fn a_runaway_frame_is_stopped_and_the_host_goes_on() {
    let mut c = Cart::new(
        &cart(r#"(func (export "frame") (param f32) (loop $l (br $l)))"#),
        &[],
        Limits {
            call: Duration::from_millis(50),
            ..Default::default()
        },
    )
    .unwrap();
    let t = Instant::now();
    assert_eq!(
        c.frame(0.016, &Input::default()).unwrap_err(),
        Error::Timeout
    );
    assert!(
        t.elapsed() < Duration::from_secs(2),
        "stopped in {:?}",
        t.elapsed()
    );
    assert_eq!(
        c.frame(0.016, &Input::default()).unwrap_err(),
        Error::Timeout,
        "and stopped again next frame"
    );
}

#[test]
fn memory_stops_at_the_cap() {
    // Logs "ok" when growing by 2 pages works and "no" when it does not.
    let grow = cart(
        r#"
      (data (i32.const 16) "okno")
      (func (export "frame") (param f32)
        (if (i32.eq (memory.grow (i32.const 2)) (i32.const -1))
          (then (call $log (i32.const 18) (i32.const 2)))
          (else (call $log (i32.const 16) (i32.const 2)))))"#,
    );
    let mut c = Cart::new(
        &grow,
        &[],
        Limits {
            memory: 4 * 65536,
            ..Default::default()
        },
    )
    .unwrap();
    run(&mut c, 3);
    assert_eq!(
        c.take_log(),
        vec!["ok", "no", "no"],
        "1 page, then 3, then refused at 4"
    );
}

#[test]
fn an_import_nobody_provides_does_not_load() {
    let wasm = wat::parse_str(
        r#"(module (import "bboxy" "spawn_process" (func)) (func (export "frame") (param f32)))"#,
    )
    .unwrap();
    assert!(matches!(
        Cart::new(&wasm, &[], Limits::default()),
        Err(Error::Load(_))
    ));
    let wasi = wat::parse_str(r#"(module (import "wasi_snapshot_preview1" "fd_write" (func (param i32 i32 i32 i32) (result i32))))"#).unwrap();
    assert!(
        matches!(
            Cart::new(&wasi, &[], Limits::default()),
            Err(Error::Load(_))
        ),
        "no back door through WASI"
    );
}

#[test]
fn a_trap_is_reported_and_the_cartridge_stays() {
    let mut c = Cart::new(
        &cart(r#"(func (export "frame") (param f32) unreachable)"#),
        &[],
        Limits::default(),
    )
    .unwrap();
    assert!(matches!(
        c.frame(0.016, &Input::default()),
        Err(Error::Trap(_))
    ));
    assert!(matches!(
        c.frame(0.016, &Input::default()),
        Err(Error::Trap(_))
    ));
}

#[test]
fn the_artifact_says_what_it_is_in_its_bboxy_section() {
    let wasm = wat::parse_str(r#"(module (@custom "bboxy" "{\"title\": \"Lanterndelve\", \"w\": 640, \"h\": 360, \"ports\": [\"acp\", \"net\"]}"))"#).unwrap();
    let m = meta(&wasm);
    assert_eq!(m.title.as_deref(), Some("Lanterndelve"));
    assert_eq!((m.w, m.h), (Some(640.), Some(360.)));
    assert_eq!(m.ports, vec!["acp", "net"]);
    assert_eq!(meta(&cart("")), Default::default(), "no section, no claims");
    assert_eq!(meta(b"not wasm"), Default::default());
}

#[test]
fn an_init_trap_does_not_consume_the_running_world_or_port_queues() {
    let mut running = Cart::new(&counter(1, ""), &["acp"], Limits::default()).unwrap();
    running.init().unwrap();
    run(&mut running, 2);
    let world = running.state().unwrap();
    let port = running.port("acp").unwrap();
    port.inbox.push_back(b"pending input".to_vec());
    port.outbox.push_back(b"pending reply".to_vec());
    let replacement = cart(
        r#"
        (data (i32.const 16) "acp")
        (data (i32.const 32) "x")
        (func (export "init")
          (drop (call $recv (i32.const 16) (i32.const 3) (i32.const 2048) (i32.const 1024)))
          (drop (call $send (i32.const 16) (i32.const 3) (i32.const 32) (i32.const 1)))
          unreachable)
        (func (export "frame") (param f32))"#,
    );
    assert!(matches!(running.swap(&replacement), Err(Error::Trap(_))));
    assert_eq!(running.state().unwrap(), world);
    let port = running.port("acp").unwrap();
    assert_eq!(
        port.inbox.pop_front().as_deref(),
        Some(&b"pending input"[..])
    );
    assert_eq!(
        port.outbox.pop_front().as_deref(),
        Some(&b"pending reply"[..])
    );
    assert!(port.inbox.is_empty() && port.outbox.is_empty());
    run(&mut running, 1);
    assert_eq!(count(&running), 3);
}

#[test]
fn a_candidate_that_traps_on_its_first_frame_leaves_the_running_cartridge() {
    let mut running = Cart::new(&counter(1, ""), &["workspace"], Limits::default()).unwrap();
    running.init().unwrap();
    run(&mut running, 2);
    running
        .port("workspace")
        .unwrap()
        .inbox
        .push_back(b"pending".to_vec());
    let code = cart(
        r#"
        (func (export "state") (result i32) i32.const 1024)
        (func (export "state_size") (result i32) i32.const 8)
        (func (export "frame") (param f32) unreachable)"#,
    );
    let (mut candidate, policy) = running.replacement(&code).unwrap();
    assert_eq!(policy, Swap::Kept);
    assert_eq!(candidate.state(), running.state());
    assert!(matches!(
        candidate.frame(0.016, &Input::default()),
        Err(Error::Trap(_))
    ));
    assert_eq!(count(&running), 2);
    assert_eq!(
        running
            .port("workspace")
            .unwrap()
            .inbox
            .front()
            .map(Vec::as_slice),
        Some(&b"pending"[..])
    );
    run(&mut running, 1);
    assert_eq!(count(&running), 3);
}

#[test]
fn cartridge_ports_bound_messages_and_keep_an_unread_reply() {
    let code = cart(
        r#"
        (data (i32.const 16) "workspace")
        (data (i32.const 32) "request")
        (func (export "frame") (param f32)
          (if (i32.ne
                (call $send (i32.const 16) (i32.const 9) (i32.const 0) (i32.const 65537))
                (i32.const -3))
            (then unreachable))
          (drop (call $send (i32.const 16) (i32.const 9) (i32.const 32) (i32.const 7)))
          (if (i32.ne
                (call $recv (i32.const 16) (i32.const 9) (i32.const 65535) (i32.const 100))
                (i32.const -1))
            (then unreachable)))"#,
    );
    let mut cartridge = Cart::new(&code, &["workspace"], Limits::default()).unwrap();
    cartridge
        .port("workspace")
        .unwrap()
        .inbox
        .push_back(b"reply".to_vec());
    run(&mut cartridge, 1);
    let port = cartridge.port("workspace").unwrap();
    assert_eq!(port.outbox.pop_front().as_deref(), Some(&b"request"[..]));
    assert_eq!(port.inbox.pop_front().as_deref(), Some(&b"reply"[..]));
    assert!(port.outbox.is_empty() && port.inbox.is_empty());
}
