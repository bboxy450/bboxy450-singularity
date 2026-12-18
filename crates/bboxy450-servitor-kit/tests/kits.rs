// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The toolkit's promises: every template becomes a cartridge a real host plays, nothing is
//! overwritten, a cartridge no host could run is refused by name, and the import table is the
//! host's linker, row for row.
#![allow(clippy::disallowed_methods, reason = "tests build crates in a temporary directory")]

use bboxy450_servitor::IMPORTS;
use bboxy450_servitor_kit::{FRAMES, KITS, build, check, new};
use bboxy450_wasm::{Cart, Input, Limits};
use std::path::PathBuf;

/// A fresh directory under the test's own target folder, removed when dropped.
struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wat_type(letters: &str) -> String {
    letters.chars().map(|c| if c == 'i' { " i32" } else { " f32" }).collect()
}

/// A module that imports every row of the table with its stated type.
fn imports_everything() -> String {
    IMPORTS
        .iter()
        .map(|i| {
            let result = if i.result.is_empty() {
                String::new()
            } else {
                format!("(result{})", wat_type(i.result))
            };
            format!("(import \"bboxy\" \"{}\" (func (param{}) {result}))\n", i.name, wat_type(i.params))
        })
        .collect()
}

fn play_interactive_kit(name: &str, wasm: &[u8]) {
    use bboxy450_wasm::Draw;
    let has_text = |draws: &[Draw], label: &str| {
        draws.iter().any(|draw| matches!(draw, Draw::Text { text, .. } if text == label))
    };
    let mut cart = Cart::new(wasm, &[], Limits::default()).unwrap();
    cart.init().unwrap();
    let dt = 1. / 60.;
    if name == "game" {
        let mut input = Input::default();
        assert!(has_text(cart.frame(dt, &input).unwrap(), "SCORE 0"));
        for (key, frames) in [('d', 30), ('s', 20)] {
            input.keys.clear();
            input.keys.insert(key as u32);
            for _ in 0..frames {
                cart.frame(dt, &input).unwrap();
            }
        }
        assert!(has_text(cart.frame(dt, &Input::default()).unwrap(), "SCORE 1"));
    } else {
        let mut input = Input {
            w: 390., h: 700., x: 80., y: 155., tap: true, down: true, ..Input::default()
        };
        let draws = cart.frame(dt, &input).unwrap();
        assert!(draws.iter().any(|draw| {
            matches!(draw, Draw::Rect { y, rgb: 0x2f6fed, .. } if *y == 144.)
        }));
        assert!(has_text(draws, "TAPPED 0"));
        input.y = 650.;
        assert!(has_text(cart.frame(dt, &input).unwrap(), "TAPPED 1"));
        input.tap = false;
        assert!(has_text(cart.frame(dt, &input).unwrap(), "TAPPED 1"));
    }
    let world = cart.state().unwrap();
    cart.swap(wasm).unwrap();
    assert_eq!(cart.state().unwrap(), world, "reload must keep {name} state");
}

fn play_phone_sizes(original: &[u8], revised: &[u8]) {
    use bboxy450_wasm::{Draw, stage::Stage};
    let mut stage = Stage::new();
    let declared = [390., 700.];
    // Select the last row in portrait, rotate, tap twice, replace the code and
    // restore the original viewport. The selection and count live in the guest.
    for (revision, w, h, tap, label) in [
        (1, 320., 568., Some((80., 288.)), "TAPPED 0"),
        (1, 568., 320., Some((300., 260.)), "TAPPED 1"),
        (1, 390., 844., Some((340., 800.)), "TAPPED 2"),
        (2, 844., 390., None, "COUNT 2"),
        (2, 0., 0., None, "COUNT 2"),
    ] {
        let (x, y) = tap.unwrap_or((-1., -1.));
        let input = Input { w, h, x, y, tap: tap.is_some(), ..Input::default() };
        let wasm = if revision == 1 { original } else { revised };
        let frame = stage.step(revision, wasm, declared, 1. / 60., input);
        let [width, height] = if w == 0. { declared } else { [w, h] };
        assert_eq!(frame.size, [width, height]);
        assert!(frame.error.is_none());
        let draws = frame.draws.unwrap();
        for text in [label, &format!("{width}x{height}")] {
            assert!(draws.iter().any(|d| matches!(d, Draw::Text { text: s, .. } if s == text)));
        }
        let mut selected = Vec::new();
        for draw in &draws {
            if let Draw::Rect { x, y, w, h, rgb, .. } = *draw {
                assert!(x >= 0. && y >= 0. && x + w <= width && y + h <= height);
                if rgb == 0x2f6fed {
                    assert!(y + h < height - 72.);
                    selected.push((x, y));
                }
            }
        }
        let archive = if width > height { (width / 2. + 4., 144.) } else { (16., 272.) };
        assert_eq!(selected, [archive]);
    }
}

#[test]
fn every_kit_builds_and_a_host_plays_it() {
    let scratch = Scratch::new("kits");
    let target = scratch.0.join("target");
    for kit in KITS {
        let dir = scratch.0.join(kit.name);
        let name = format!("my-{}", kit.name);
        let files = new(&dir, &name, kit.name).unwrap();
        assert_eq!(files.len(), 5, "{}", kit.name);
        let wasm = std::fs::read(build(&dir, Some(&target)).unwrap()).unwrap();
        let checked = check(&wasm).unwrap_or_else(|e| panic!("{}: {e}", kit.name));
        assert_eq!(checked.title.as_deref(), Some(name.as_str()), "{}", kit.name);
        assert!(checked.job.is_some(), "{} states its job", kit.name);
        assert!(checked.world.is_some(), "{} keeps its world in the state block", kit.name);
        if matches!(kit.name, "screen" | "game") {
            play_interactive_kit(kit.name, &wasm);
        }
        if kit.name == "screen" {
            let source = dir.join("src/lib.rs");
            let old = std::fs::read_to_string(&source).unwrap();
            std::fs::write(source, old.replace("TAPPED", "COUNT")).unwrap();
            let revised = std::fs::read(build(&dir, Some(&target)).unwrap()).unwrap();
            play_phone_sizes(&wasm, &revised);
        }
        if kit.name == "game" {
            let manifest = dir.join("Cargo.toml");
            let old = std::fs::read_to_string(&manifest).unwrap();
            std::fs::write(&manifest, old.replace("cdylib", "rlib")).unwrap();
            assert!(build(&dir, Some(&target)).unwrap_err().contains("cdylib"));
        }
        // Only the worker has no picture.
        assert_eq!(checked.draws == 0, kit.name == "worker", "{}", kit.name);
    }
}

#[test]
fn the_worker_answers_jobs_and_the_fixed_step_simulation_repeats() {
    let scratch = Scratch::new("behaviour");
    let target = scratch.0.join("target");
    let cartridge = |kit: &str| {
        let dir = scratch.0.join(kit);
        new(&dir, kit, kit).unwrap();
        std::fs::read(build(&dir, Some(&target)).unwrap()).unwrap()
    };

    let mut worker = Cart::new(&cartridge("worker"), &["jobs", "results"], Limits::default()).unwrap();
    worker.init().unwrap();
    worker.port("jobs").unwrap().inbox.push_back(vec![1, 2, 3]);
    worker.frame(1. / 60., &Input::default()).unwrap();
    assert_eq!(worker.port("results").unwrap().outbox.pop_front(), Some(b"6".to_vec()));

    // The same total time in different frame sizes ends in the same world.
    let sim = cartridge("sim");
    let run = |frames: usize, dt: f32| {
        let mut cart = Cart::new(&sim, &[], Limits::default()).unwrap();
        cart.init().unwrap();
        for _ in 0..frames {
            cart.frame(dt, &Input::default()).unwrap();
        }
        cart.state().unwrap()
    };
    let (a, b) = (run(120, 1. / 120.), run(60, 1. / 60.));
    assert_eq!(a, b, "a simulation repeats exactly");
    let steps = |world: &[u8]| {
        let at = world.len() - 12;
        u32::from_le_bytes(world[at..at + 4].try_into().unwrap())
    };
    assert_eq!(steps(&a), 120);
}

#[test]
fn new_never_overwrites_and_names_its_refusals() {
    let scratch = Scratch::new("new");
    let dir = scratch.0.join("thing");
    new(&dir, "thing", "game").unwrap();
    let before = std::fs::read(dir.join("src/lib.rs")).unwrap();
    assert!(new(&dir, "thing", "screen").unwrap_err().contains("choose a new directory"));
    assert_eq!(std::fs::read(dir.join("src/lib.rs")).unwrap(), before);
    assert!(new(&scratch.0.join("a"), "Bad Name", "game").unwrap_err().contains("lowercase"));
    assert!(new(&scratch.0.join("b"), "ok", "spaceship").unwrap_err().contains("game, screen, sim, cad, worker"));
    assert!(!scratch.0.join("a").exists() && !scratch.0.join("b").exists());
}

#[test]
fn a_cartridge_no_host_could_run_is_refused_by_name() {
    let module = |body: &str| wat::parse_str(format!("(module {body})")).unwrap();
    let ok = r#"(memory (export "memory") 1) (func (export "frame") (param f32))"#;
    assert_eq!(check(&module(ok)).unwrap().imports, Vec::<String>::new());

    let unknown = module(&format!(r#"(import "bboxy" "teleport" (func (param i32))) {ok}"#));
    let e = check(&unknown).unwrap_err();
    assert!(e.contains("bboxy.teleport is not provided") && e.contains("box_yaw"), "{e}");

    let wasi = module(&format!(r#"(import "wasi_snapshot_preview1" "fd_write" (func (param i32 i32 i32 i32) (result i32))) {ok}"#));
    assert!(check(&wasi).unwrap_err().contains("wasi_snapshot_preview1.fd_write is not provided"));

    let retyped = module(&format!(r#"(import "bboxy" "sky" (func (param f32))) {ok}"#));
    let e = check(&retyped).unwrap_err();
    assert!(e.contains("bboxy.sky has type (f) -> ()") && e.contains("(i) -> ()"), "{e}");

    assert!(check(&module(r#"(memory (export "memory") 1)"#)).unwrap_err().contains("frame"));
    assert!(check(&module(r#"(func (export "frame") (param f32))"#)).unwrap_err().contains("memory"));
    let half = module(&format!(r#"{ok} (func (export "state") (result i32) i32.const 0)"#));
    assert!(check(&half).unwrap_err().contains("state_size"));
    let trapping = module(r#"(memory (export "memory") 1) (func (export "frame") (param f32) unreachable)"#);
    assert!(check(&trapping).unwrap_err().starts_with("frame 0 trapped"));
    assert!(check(b"not wasm").unwrap_err().contains("not a WASM module"));
    assert_eq!(FRAMES, 60);
}

#[test]
fn the_import_table_is_the_hosts_linker_row_for_row() {
    // Every row links and runs against the real host with exactly its stated type.
    let all = wat::parse_str(format!(
        r#"(module {} (memory (export "memory") 1) (func (export "frame") (param f32)))"#,
        imports_everything()
    ))
    .unwrap();
    let checked = check(&all).unwrap();
    assert_eq!(checked.imports.len(), IMPORTS.len());

    // And the host provides nothing the table leaves out.
    let host = include_str!("../../bboxy450-wasm/src/host.rs");
    let mut provided = vec![];
    for (at, _) in host.match_indices("\"bboxy\",") {
        let rest = host[at + 8..].trim_start();
        if let Some(name) = rest.strip_prefix('"').and_then(|r| r.split('"').next()) {
            provided.push(name);
        }
    }
    let table: Vec<_> = IMPORTS.iter().map(|i| i.name).collect();
    assert_eq!(provided, table, "host.rs func_wrap order and names against IMPORTS");
}

/// A cartridge written before the guest moved out of the host crate (std, as Lanternkit's horde) still builds, untouched:
/// `bboxy450_wasm::guest::*`, `bboxy450_wasm::state!`, `RawInput`, `key` and `Look` by their old paths.
#[test]
fn a_cartridge_written_against_the_old_paths_still_builds_and_plays() {
    let scratch = Scratch::new("old-paths");
    let dir = scratch.0.join("old");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let host = concat!(env!("CARGO_MANIFEST_DIR"), "/../bboxy450-wasm");
    std::fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"old\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[lib]\ncrate-type = [\"cdylib\"]\n\
             [dependencies]\nbboxy450-wasm = {{ path = \"{host}\", default-features = false }}\n\
             [profile.release]\npanic = \"abort\"\n[workspace]\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        r#"use bboxy450_wasm::guest::*;
use bboxy450_wasm::{Look, RawInput};
#[repr(C)] #[derive(Clone, Copy)] struct World { x: f32, taps: u32 }
static mut WORLD: World = World { x: 0., taps: 0 };
bboxy450_wasm::state!(WORLD);
#[unsafe(no_mangle)] pub extern "C" fn frame(dt: f32) {
    let w = unsafe { &mut *std::ptr::addr_of_mut!(WORLD) };
    let i: RawInput = input();
    w.taps += i.tap;
    if key(key::RIGHT) || bboxy450_wasm::guest::key(bboxy450_wasm::key::SPACE) { w.x += dt }
    look(&Look::default());
    sky(0x101020);
    box3([w.x, 0., 0.], [1., 1., 1.], 0xff8a3a, 0.);
}
"#,
    )
    .unwrap();
    let wasm = std::fs::read(build(&dir, None).unwrap()).unwrap();
    let checked = check(&wasm).unwrap();
    assert_eq!(checked.world, Some(8));
    assert_eq!(checked.draws, 3);
}
