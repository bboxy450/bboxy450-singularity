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

fn servitor_binary() -> std::path::PathBuf {
    std::env::var_os("SERVITOR_BIN")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_bboxy450-servitor").into())
        .into()
}

fn x(shown: &bboxy450_wasm::stage::Shown) -> f32 {
    match shown.draws.as_deref() {
        Some([Draw::Rect { x, .. }]) => *x,
        other => panic!("one rectangle expected, drew {other:?}"),
    }
}

/// A pane's cartridge in the helper process shows what it shows in this one: every frame,
/// a replacement that keeps its world, and a replacement that fails to load.
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "a test fixture reads its cartridge"
)]
fn a_stage_shows_the_same_frames_in_the_helper_and_here() {
    use bboxy450_wasm::stage::Stage;
    let (mut there, mut here) = (Stage::with_helper(&servitor_binary()), Stage::new());
    assert!(there.in_helper(), "{:?}", there.note);
    assert!(
        there
            .note
            .as_deref()
            .unwrap()
            .ends_with(bboxy450_wasm::engine_name())
    );
    let input = Input {
        x: 3.,
        y: 4.,
        ..Input::default()
    };
    let size = [960., 600.];
    let mut both = |revision, wasm: &[u8]| {
        let a = there.step(revision, wasm, size, 1. / 60., input.clone());
        assert!(there.in_helper(), "the helper was lost: {:?}", there.note);
        assert_eq!(a, here.step(revision, wasm, size, 1. / 60., input.clone()));
        a
    };
    let (one, five) = (counter(1), counter(5));
    assert_eq!(
        (1..=3).map(|_| x(&both(1, &one))).collect::<Vec<_>>(),
        [1., 2., 3.]
    );
    assert_eq!(
        x(&both(2, &five)),
        8.,
        "the replacement continues the world"
    );
    let broken = both(3, b"not wasm");
    assert!(broken.error.is_some() && !broken.stopped);
    assert_eq!(
        x(&broken),
        13.,
        "a replacement that fails leaves the old cartridge playing"
    );

    // The viewport belongs to the pane. Resizing must not load code, clear a
    // refused revision, or displace the last accepted cartridge's own size.
    for (index, (requested, expected)) in [
        ([320., 568.], [320., 568.]),
        ([568., 320.], [568., 320.]),
        ([4097., 100.], size),
        ([0., 844.], size),
        ([0., 0.], size),
    ].into_iter().enumerate() {
        let mut input = input.clone();
        [input.w, input.h] = requested;
        let frame = there.step(3, b"not wasm", size, 1. / 60., input.clone());
        assert_eq!(frame, here.step(3, b"not wasm", size, 1. / 60., input));
        assert!(there.in_helper() && frame.error.is_some() && !frame.stopped);
        assert_eq!(frame.size, expected);
        assert_eq!(x(&frame), 18. + index as f32 * 5.);
    }

    // A real cartridge's whole draw list crosses the pipe unchanged.
    if let Some(path) = std::env::var_os("SERVITOR_CART") {
        let wasm = std::fs::read(path).expect("SERVITOR_CART is readable");
        let (mut there, mut here) = (Stage::with_helper(&servitor_binary()), Stage::new());
        let started = Instant::now();
        let mut draws = 0;
        for frame in 0..60 {
            let input = Input {
                t: f64::from(frame) / 60.,
                ..Input::default()
            };
            let a = there.step(1, &wasm, size, 1. / 60., input.clone());
            assert!(
                there.in_helper(),
                "frame {frame}: the helper was lost: {:?}",
                there.note
            );
            assert!(a.error.is_none(), "{:?}", a.error);
            draws += a.draws.as_ref().map_or(0, Vec::len);
            assert!(
                a == here.step(1, &wasm, size, 1. / 60., input),
                "frame {frame} differs"
            );
        }
        println!(
            "stage: 60 frames, {} draws a frame, {:?} for both stages",
            draws / 60,
            started.elapsed()
        );
    }
}

/// A script standing in for a helper that misbehaves. `body` runs after `#!/bin/sh`.
#[allow(
    clippy::disallowed_methods,
    reason = "a test fixture writes one script"
)]
fn fake_helper(name: &str, body: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = std::env::temp_dir().join(format!("bboxy450-stage-{name}-{}", std::process::id()));
    std::fs::write(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// `HELLO` with engine "hi", as printf escapes.
const HI: &str = r"printf '\006\000\000\000\060\002\000\000\000hi'";

/// No helper, or one that leaves, costs nothing the pane can see but the engine.
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "a test fixture removes its script"
)]
fn a_stage_plays_here_when_its_helper_is_missing_or_leaves() {
    use bboxy450_wasm::stage::Stage;
    let one = counter(1);
    let step =
        |stage: &mut Stage| x(&stage.step(1, &one, [960., 600.], 1. / 60., Input::default()));

    let mut missing = Stage::with_helper(std::path::Path::new("/nonexistent/bboxy450-servitor"));
    assert!(!missing.in_helper());
    assert!(missing.note.as_deref().unwrap().contains("failed to start"));
    assert_eq!([step(&mut missing), step(&mut missing)], [1., 2.]);

    // A helper that says hello and leaves: the first step finds it gone and plays here.
    let script = fake_helper("leaves", HI);
    let mut leaving = Stage::with_helper(&script);
    std::fs::remove_file(&script).unwrap();
    assert!(leaving.in_helper() && leaving.note.as_deref().unwrap().ends_with("hi"));
    assert_eq!([step(&mut leaving), step(&mut leaving)], [1., 2.]);
    assert!(!leaving.in_helper());
    assert!(leaving.note.as_deref().unwrap().contains("helper failed"));

    // A helper that may not run machine code (hardened runtime, no entitlement) never says
    // hello, so no pane depends on it. lab/servitor/macos-helper.sh supplies one.
    if let Some(forbidden) = std::env::var_os("SERVITOR_FORBIDDEN_BIN") {
        let mut stage = Stage::with_helper(std::path::Path::new(&forbidden));
        assert!(!stage.in_helper(), "{:?}", stage.note);
        assert_eq!([step(&mut stage), step(&mut stage)], [1., 2.]);
    }
}

/// A helper that stops answering is killed at its time limit, wherever it stopped: before
/// its hello, before an answer, or part way through one. The pane plays on here.
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "a test fixture removes its scripts"
)]
fn a_stage_kills_a_helper_that_stops_answering() {
    use bboxy450_wasm::stage::Stage;
    let one = counter(1);
    let limit = Duration::from_millis(300);
    let started = Instant::now();

    let silent = fake_helper("silent", "exec sleep 30");
    let mut stage = Stage::with_helper_within(&silent, limit);
    assert!(!stage.in_helper(), "{:?}", stage.note);
    assert_eq!(
        x(&stage.step(1, &one, [960., 600.], 1. / 60., Input::default())),
        1.
    );

    for (name, after_hello) in [
        ("stalls", "exec sleep 30".to_string()),
        // Five bytes of a SHOWN header that promises a megabyte, then nothing.
        (
            "partial",
            r"printf '\000\000\020\000\061'; exec sleep 30".to_string(),
        ),
    ] {
        let script = fake_helper(name, &format!("{HI}\n{after_hello}"));
        let mut stage = Stage::with_helper_within(&script, limit);
        assert!(stage.in_helper(), "{name}: {:?}", stage.note);
        assert_eq!(
            x(&stage.step(1, &one, [960., 600.], 1. / 60., Input::default())),
            1.,
            "{name}"
        );
        assert!(!stage.in_helper(), "{name}");
        std::fs::remove_file(script).unwrap();
    }
    std::fs::remove_file(silent).unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "three limits took {:?}",
        started.elapsed()
    );
}

/// The helper dies after it refused a replacement: the cartridge it last accepted plays on
/// here from the world it last sent, and the refusal is still reported.
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "a test fixture finds and kills the one helper it started"
)]
fn a_stage_keeps_the_accepted_cartridge_and_its_world_when_the_helper_dies() {
    use bboxy450_wasm::stage::Stage;
    let (one, size) = (counter(1), [960., 600.]);
    let mut stage = Stage::with_helper(&servitor_binary());
    assert!(stage.in_helper(), "{:?}", stage.note);
    let step = |stage: &mut Stage, revision, wasm: &[u8]| {
        stage.step(revision, wasm, size, 1. / 60., Input::default())
    };
    // Reach the old periodic checkpoint, then draw one more frame during a rejected swap.
    for n in 1..=60 {
        assert_eq!(x(&step(&mut stage, 1, &one)), n as f32);
    }
    let refused = step(&mut stage, 2, b"not wasm");
    assert!(refused.error.is_some());
    assert_eq!(x(&refused), 61.);

    // Each test is its own process, so its only child is this helper.
    let children = Command::new("pgrep")
        .args(["-P", &std::process::id().to_string()])
        .output()
        .unwrap();
    let pid = String::from_utf8(children.stdout)
        .unwrap()
        .trim()
        .to_owned();
    assert!(
        !pid.is_empty() && !pid.contains('\n'),
        "one helper expected, found {pid:?}"
    );
    assert!(
        Command::new("kill")
            .args(["-9", &pid])
            .status()
            .unwrap()
            .success()
    );

    let after = step(&mut stage, 2, b"not wasm");
    assert!(!stage.in_helper());
    assert_eq!(
        x(&after),
        62.,
        "the accepted cartridge continues after its last acknowledged frame"
    );
    assert_eq!(after.error, refused.error, "the refusal is still reported");
    let next = step(&mut stage, 2, b"not wasm");
    assert_eq!(x(&next), 63.);
    assert_eq!(next.error, refused.error);
}

/// A pane can close before HELLO, during a blocked write or while reading a frame.
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "the test observes only the child it spawned"
)]
fn a_stage_closes_without_waiting_for_the_helper_deadline() {
    use bboxy450_wasm::stage::Stage;
    for (name, command) in [
        ("hello", ""),
        ("writing", HI),
        ("reading", &format!("{HI}\ndd bs=1 count=5 >/dev/null 2>&1")),
    ] {
        let script = fake_helper(
            name,
            &format!("{command}\necho $$ > \"$0.pid\"\nexec sleep 30"),
        );
        let ready = script.with_extension("pid");
        let binary = script.clone();
        let (close, stage) = Stage::for_pane();
        let worker = std::thread::spawn(move || {
            let mut stage = stage.start_helper(&binary, Duration::from_secs(15));
            let wasm = vec![0; if name == "reading" { 16 } else { 2 << 20 }];
            stage.step(1, &wasm, [1., 1.], 0., Input::default())
        });
        let start = Instant::now();
        let pid = loop {
            if let Ok(pid) = std::fs::read_to_string(&ready)
                && !pid.trim().is_empty()
            {
                break pid;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "{name}");
            std::thread::sleep(Duration::from_millis(5));
        };
        let start = Instant::now();
        drop(close);
        let shown = worker.join().unwrap();
        assert!(shown.stopped && shown.error.is_none());
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "{name} waited for the deadline"
        );
        assert!(
            !Command::new("ps")
                .args(["-p", pid.trim()])
                .output()
                .unwrap()
                .status
                .success()
        );
        std::fs::remove_file(script).unwrap();
        std::fs::remove_file(ready).unwrap();
    }
}

#[test]
fn a_stage_refuses_excessive_text_before_copying_it() {
    use bboxy450_wasm::stage::Stage;
    let wasm = wat::parse_str(
        r#"(module
        (import "bboxy" "text" (func $text (param f32 f32 i32 i32 f32 i32 f32)))
        (memory (export "memory") 64)
        (func (export "frame") (param f32)
          (call $text (f32.const 0) (f32.const 0) (i32.const 0) (i32.const 4194304)
            (f32.const 1) (i32.const 0) (f32.const 1))
          (call $text (f32.const 0) (f32.const 0) (i32.const 0) (i32.const 1)
            (f32.const 1) (i32.const 0) (f32.const 1))))"#,
    )
    .unwrap();
    for mut stage in [Stage::new(), Stage::with_helper(&servitor_binary())] {
        let shown = stage.step(1, &wasm, [1., 1.], 0., Input::default());
        assert!(shown.stopped && shown.draws.is_none() && shown.error.is_some());
    }
}

/// The helper ends with its link: closing stdin is all it takes.
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "a test fixture starts one process and reaps it"
)]
fn the_stage_helper_ends_when_its_stdin_closes() {
    let mut child = Command::new(servitor_binary())
        .arg("--stage")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("start bboxy450-servitor --stage");
    drop(child.stdin.take());
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        assert!(Instant::now() < deadline, "the helper outlived its link");
        std::thread::sleep(Duration::from_millis(5));
    }
}
