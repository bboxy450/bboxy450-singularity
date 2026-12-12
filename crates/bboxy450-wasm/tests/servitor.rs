// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! A servitor on another body: it runs unwatched, home draws its world from a replica,
//! the world moves between bodies, and an old generation changes nothing.

use bboxy450_wasm::{
    Draw, Input,
    servitor::{Body, Link, Replica, ToBody, ToHome},
};
use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// A counter world: 8 bytes at 1024. A frame with time adds `step`; every frame draws the
/// count as a rectangle's x, so the picture follows from the world alone.
fn counter(step: i32) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
      (import "bboxy" "rect" (func $rect (param f32 f32 f32 f32 i32 f32)))
      (memory (export "memory") 1)
      (func (export "state") (result i32) i32.const 1024)
      (func (export "state_size") (result i32) i32.const 8)
      (func (export "init") (i32.store (i32.const 1024) (i32.const 0)))
      (func (export "frame") (param $dt f32)
        (if (f32.gt (local.get $dt) (f32.const 0))
          (then (i32.store (i32.const 1024) (i32.add (i32.load (i32.const 1024)) (i32.const {step})))))
        (call $rect (f32.convert_i32_s (i32.load (i32.const 1024))) (f32.const 0) (f32.const 1) (f32.const 1) (i32.const 0xffffff) (f32.const 1))))"#
    ))
    .expect("valid wat")
}

fn load(generation: u64, wasm: &[u8], world: Option<Vec<u8>>) -> ToBody {
    ToBody::Load {
        generation,
        wasm: wasm.to_vec(),
        world,
    }
}

fn count(world: &[u8]) -> i32 {
    i32::from_le_bytes(world[..4].try_into().unwrap())
}

fn drawn(replica: &mut Replica) -> f32 {
    match replica.frame(&Input::default()).unwrap() {
        [Draw::Rect { x, .. }] => *x,
        other => panic!("one rectangle expected, drew {other:?}"),
    }
}

fn ticks(body: &mut Body, n: usize) -> Vec<ToHome> {
    let mut out = vec![];
    for _ in 0..n {
        body.tick(1. / 60., &mut out);
    }
    out
}

#[test]
fn it_runs_unwatched_and_a_replica_draws_its_world() {
    let wasm = counter(1);
    let (mut body, mut out) = (Body::new(), vec![]);
    assert!(body.handle(load(1, &wasm, None), &mut out));
    assert_eq!(
        out,
        [ToHome::Loaded {
            generation: 1,
            state_size: 8
        }]
    );
    // Headless: ten frames run and nothing is sent.
    assert_eq!(ticks(&mut body, 10), []);

    // Watched: the first world is whole, the rest are changes; credit bounds how many.
    body.handle(ToBody::Watch(3), &mut out);
    let worlds = ticks(&mut body, 5);
    assert_eq!(worlds.len(), 3, "three worlds for three credits");
    assert!(matches!(
        &worlds[0],
        ToHome::World {
            full: true,
            tick: 11,
            ..
        }
    ));
    assert!(
        matches!(&worlds[2], ToHome::World { full: false, tick: 13, bytes, .. } if bytes.len() < 16)
    );

    let mut replica = Replica::new(&wasm, 1).unwrap();
    for world in worlds {
        assert!(replica.receive(world));
    }
    assert_eq!(replica.tick, 13);
    assert_eq!(count(replica.world().unwrap()), 13);
    // Drawing is repeatable and passes no time: the replica never runs ahead of the body.
    assert_eq!(drawn(&mut replica), 13.);
    assert_eq!(drawn(&mut replica), 13.);

    // A new watcher after a detach starts from a whole world again.
    body.detach();
    assert_eq!(ticks(&mut body, 2), []);
    body.handle(ToBody::Watch(1), &mut out);
    assert!(matches!(
        ticks(&mut body, 1)[..],
        [ToHome::World {
            full: true,
            tick: 18,
            ..
        }]
    ));
}

#[test]
fn a_world_moves_between_bodies_and_the_old_generation_changes_nothing() {
    let wasm = counter(1);
    let (mut a, mut b, mut out) = (Body::new(), Body::new(), vec![]);
    a.handle(load(1, &wasm, None), &mut out);
    ticks(&mut a, 7);
    out.clear();
    a.handle(ToBody::Take, &mut out);
    let [
        ToHome::Taken {
            generation: 1,
            tick: 7,
            world,
            ..
        },
    ] = &out[..]
    else {
        panic!("a whole world expected, got {out:?}");
    };
    assert_eq!(count(world), 7);

    // The same world, one generation up, on another body: the count goes on from 7.
    let mut moved = vec![];
    b.handle(load(2, &wasm, Some(world.clone())), &mut moved);
    b.handle(ToBody::Watch(1), &mut moved);
    moved.extend(ticks(&mut b, 1));
    let mut home = Replica::new(&wasm, 2).unwrap();
    for message in moved {
        assert!(home.receive(message));
    }
    assert_eq!(drawn(&mut home), 8.);

    // The old body was never stopped and is still computing. Home ignores it.
    a.handle(ToBody::Watch(2), &mut out);
    for stale in ticks(&mut a, 2) {
        assert!(
            !home.receive(stale),
            "a generation 1 world reached a generation 2 home"
        );
    }
    assert_eq!(drawn(&mut home), 8.);

    // A body never goes back: a load that is not newer is refused and the servitor runs on.
    let mut refused = vec![];
    b.handle(load(2, &wasm, None), &mut refused);
    b.handle(load(1, &wasm, None), &mut refused);
    assert!(
        refused.iter().all(
            |m| matches!(m, ToHome::Failed { error, .. } if error.contains("stale generation"))
        )
    );
    assert_eq!(refused.len(), 2);
    assert!(b.running());

    // A world that does not fit the code is refused, not half-loaded.
    let mut c = Body::new();
    let mut misfit = vec![];
    c.handle(load(1, &wasm, Some(vec![0; 7])), &mut misfit);
    assert!(matches!(
        &misfit[..],
        [ToHome::Failed { generation: 1, .. }]
    ));
    assert!(!c.running());
}

#[test]
fn a_replica_refuses_a_change_it_has_no_world_for() {
    let wasm = counter(1);
    let mut replica = Replica::new(&wasm, 1).unwrap();
    assert!(!replica.receive(ToHome::World {
        generation: 1,
        tick: 5,
        t: 0.,
        full: false,
        bytes: vec![0, 0, 0, 0, 1, 0, 0, 0, 9],
    }));
    assert_eq!(replica.world(), None);
    assert_eq!(replica.tick, 0);
}

/// The real process: load, watch, take, stop. Over its stdio by default; with
/// `SERVITOR_REMOTE=host:port` the same checks run against a `bboxy450-servitor --listen`
/// on another machine (lab/servitor/linux/run.sh boots one in a Linux VM).
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "a test fixture reads its cartridge, starts one process and reaps it"
)]
fn the_process_body_serves_a_servitor_over_stdio() {
    let wasm = match std::env::var_os("SERVITOR_CART") {
        Some(path) => std::fs::read(path).expect("SERVITOR_CART is readable"),
        None => counter(1),
    };
    if let Ok(address) = std::env::var("SERVITOR_REMOTE") {
        let stream = std::net::TcpStream::connect(&address).expect("connect to SERVITOR_REMOTE");
        stream.set_nodelay(true).unwrap();
        serve_checks(Link::new(stream.try_clone().unwrap(), stream), &wasm);
        return;
    }
    // SERVITOR_BIN runs another build of the same body, such as a signed copy.
    let binary = std::env::var_os("SERVITOR_BIN")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_bboxy450-servitor").into());
    let mut child = Command::new(binary)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("start bboxy450-servitor");
    serve_checks(
        Link::new(child.stdout.take().unwrap(), child.stdin.take().unwrap()),
        &wasm,
    );
    assert!(child.wait().unwrap().success());
}

#[allow(
    clippy::disallowed_methods,
    reason = "a test fixture waits on a process or a socket"
)]
fn serve_checks<W: std::io::Write>(mut link: Link<W>, wasm: &[u8]) {
    link.send(&load(1, wasm, None)).unwrap();
    let mut replica = Replica::new(wasm, 1).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let next = |link: &mut Link<_>| loop {
        if let Some(message) = link.poll() {
            break message;
        }
        assert!(
            Instant::now() < deadline,
            "the body did not answer within a minute"
        );
        std::thread::sleep(Duration::from_millis(2));
    };
    assert!(
        matches!(next(&mut link), ToHome::Loaded { generation: 1, state_size } if state_size > 0)
    );

    // Unwatched it still runs: the first world we ask for is already past tick 1.
    std::thread::sleep(Duration::from_millis(200));
    link.send(&ToBody::Watch(60)).unwrap();
    let (mut worlds, mut sent) = (0, 0);
    while worlds < 60 {
        let message = next(&mut link);
        assert!(replica.receive(message.clone()), "home refused {message:?}");
        if let ToHome::World {
            bytes, full, tick, ..
        } = message
        {
            if worlds == 0 {
                assert!(full && tick > 1, "first world: full {full}, tick {tick}");
            } else {
                sent += bytes.len();
            }
            worlds += 1;
        }
    }
    replica
        .frame(&Input::default())
        .expect("the replica draws the body's world");
    println!("servitor: 59 world changes, {} bytes a frame", sent / 59);

    // Take while watching: the whole world the body holds is the world the replica built
    // from changes. The body answers between two frames, after the world of the frame before.
    link.send(&ToBody::Watch(u32::MAX)).unwrap();
    loop {
        let message = next(&mut link);
        let world = matches!(message, ToHome::World { .. });
        assert!(replica.receive(message));
        if world {
            break;
        }
    }
    link.send(&ToBody::Take).unwrap();
    let (tick, world) = loop {
        match next(&mut link) {
            ToHome::Taken { tick, world, .. } => break (tick, world),
            message => assert!(replica.receive(message)),
        }
    };
    assert_eq!(tick, replica.tick);
    assert_eq!(
        Some(&world[..]),
        replica.world(),
        "replica world differs from the body's"
    );

    link.send(&ToBody::Stop).unwrap();
}
