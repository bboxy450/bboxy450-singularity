// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The WASI runtime, through the built binary: what a plugin may start is what its own
//! `bboxy:run` section names.
#![allow(clippy::disallowed_methods)] // A test process: no UI thread.

use std::process::Command;

/// A plugin that asks the runtime for one `process.run` and prints the answer.
fn asking(request: &str, may_run: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
          (import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
          (import "bboxy" "call" (func $call (param i32 i32 i32 i32) (result i32)))
          (memory (export "memory") 2)
          (@custom "bboxy:run" "{may_run}\n")
          (data (i32.const 1024) "{text}")
          (func (export "_start")
            (i32.store (i32.const 0) (i32.const 8192))
            (i32.store (i32.const 4)
              (call $call (i32.const 1024) (i32.const {len}) (i32.const 8192) (i32.const 4096)))
            (drop (call $write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 16)))))"#,
        text = request.replace('"', "\\\""),
        len = request.len(),
    ))
    .unwrap()
}

fn answer(dir: &std::path::Path, may_run: &str) -> serde_json::Value {
    let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
    std::fs::write(at("in"), "").unwrap();
    let request = serde_json::json!({"call": "process.run", "params": {
        "program": "/bin/sh", "args": ["-c", "echo $SAID"], "cwd": dir,
        "env": [["SAID", "from the child"]],
        "stdin": at("in"), "stdout": at("out"), "stderr": at("err"),
        "cap": 1024, "timeout_ms": 10_000,
    }});
    std::fs::write(at("plugin.wasm"), asking(&request.to_string(), may_run)).unwrap();
    let ran = Command::new(env!("CARGO_BIN_EXE_bboxy450-term-wasm"))
        .args(["run", "--native", &at("native"), "--dir", &at(""), &at("plugin.wasm"), "go"])
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    serde_json::from_slice(&ran.stdout).unwrap()
}

#[test]
fn a_plugin_starts_the_program_its_section_names() {
    let dir = tempfile::tempdir().unwrap();
    for _ in 0..2 {
        // The second start loads the module compiled by the first.
        assert_eq!(
            answer(dir.path(), "/bin/sh"),
            serde_json::json!({"result": {"code": 0}})
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("out")).unwrap(),
            "from the child\n"
        );
    }
    assert_eq!(
        std::fs::read_dir(dir.path().join("native")).unwrap().count(),
        1
    );
}

#[test]
fn a_program_outside_the_section_is_refused_and_never_starts() {
    let dir = tempfile::tempdir().unwrap();
    let said = answer(dir.path(), "/bin/echo");
    assert!(
        said["error"]
            .as_str()
            .is_some_and(|e| e.contains("bboxy:run")),
        "{said}"
    );
    assert!(!dir.path().join("out").exists());
}

/// A plugin that opens `path` for reading and exits 0 when it could, 1 when it could not.
fn opening(path: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
          (import "wasi_snapshot_preview1" "path_open"
            (func $open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
          (import "wasi_snapshot_preview1" "fd_prestat_get" (func $prestat (param i32 i32) (result i32)))
          (import "wasi_snapshot_preview1" "proc_exit" (func $exit (param i32)))
          (memory (export "memory") 1)
          (data (i32.const 1024) "{path}")
          (func (export "_start") (local $fd i32) (local $ok i32)
            (local.set $fd (i32.const 3))
            (block $done
              (loop $next
                (br_if $done (call $prestat (local.get $fd) (i32.const 0)))
                (if (i32.eqz (call $open (local.get $fd) (i32.const 0) (i32.const 1024) (i32.const {len})
                      (i32.const 0) (i64.const 2) (i64.const 0) (i32.const 0) (i32.const 8)))
                  (then (local.set $ok (i32.const 1))))
                (local.set $fd (i32.add (local.get $fd) (i32.const 1)))
                (br $next)))
            (call $exit (i32.eqz (local.get $ok)))))"#,
        len = path.len(),
    ))
    .unwrap()
}

#[test]
fn a_plugin_reaches_its_own_directories_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let (data, root, other) = (dir.path().join("data"), dir.path().join("root"), dir.path().join("other"));
    for made in [&data, &root, &other] {
        std::fs::create_dir(made).unwrap();
        std::fs::write(made.join("file"), "here").unwrap();
    }
    // Each preopened directory is tried with the path relative to it: only a directory the
    // plugin was given can open its own `file`, and `../other/file` leaves every one of them.
    let reached = |relative: &str, dirs: &[&std::path::Path]| {
        let wasm = dir.path().join("plugin.wasm");
        std::fs::write(&wasm, opening(relative)).unwrap();
        let mut run = Command::new(env!("CARGO_BIN_EXE_bboxy450-term-wasm"));
        run.arg("run");
        for dir in dirs {
            run.arg("--dir").arg(dir);
        }
        run.arg(&wasm)
            .arg("go")
            .current_dir(&data)
            .env("HOME", &data)
            .env("TMPDIR", &data)
            .status()
            .unwrap()
            .code()
            == Some(0)
    };
    assert!(reached("file", &[]));
    assert!(reached("file", &[&root]));
    assert!(!reached("../other/file", &[&root]));
    assert!(!reached("../root/file", &[]));
}

#[test]
fn compile_writes_the_machine_code_a_later_start_loads() {
    let dir = tempfile::tempdir().unwrap();
    let wasm = dir.path().join("plugin.wasm");
    std::fs::write(&wasm, opening("file")).unwrap();
    std::fs::write(dir.path().join("file"), "here").unwrap();
    let native = dir.path().join("native");
    let runtime = env!("CARGO_BIN_EXE_bboxy450-term-wasm");
    let compiled = Command::new(runtime)
        .arg("compile")
        .arg(&wasm)
        .arg(&native)
        .output()
        .unwrap();
    assert!(compiled.status.success());
    let file = std::path::PathBuf::from(String::from_utf8(compiled.stdout).unwrap().trim());
    assert!(file.starts_with(&native) && file.extension().is_some_and(|e| e == "cwasm"));
    let made = std::fs::metadata(&file).unwrap().len();
    // The start loads that file: with the directory read-only it still runs, and no second
    // file appears.
    let ran = Command::new(runtime)
        .arg("run")
        .arg("--native")
        .arg(&native)
        .arg(&wasm)
        .arg("go")
        .current_dir(dir.path())
        .status()
        .unwrap();
    assert_eq!(ran.code(), Some(0));
    assert_eq!(std::fs::read_dir(&native).unwrap().count(), 1);
    assert_eq!(std::fs::metadata(&file).unwrap().len(), made);
}

/// A plugin that grows its memory by `pages` and exits 0 when that was refused.
fn growing(pages: u32) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
          (import "wasi_snapshot_preview1" "proc_exit" (func $exit (param i32)))
          (memory (export "memory") 1)
          (func (export "_start")
            (call $exit (i32.ne (memory.grow (i32.const {pages})) (i32.const -1)))))"#
    ))
    .unwrap()
}

#[test]
fn a_plugin_cannot_grow_its_memory_past_the_cap() {
    let dir = tempfile::tempdir().unwrap();
    let refused = |pages: u32| {
        let wasm = dir.path().join("plugin.wasm");
        std::fs::write(&wasm, growing(pages)).unwrap();
        Command::new(env!("CARGO_BIN_EXE_bboxy450-term-wasm"))
            .arg("run")
            .arg(&wasm)
            .arg("go")
            .current_dir(dir.path())
            .status()
            .unwrap()
            .code()
            == Some(0)
    };
    let page = 64 * 1024;
    // Control: a growth inside the cap is granted, so a refusal below is the cap's.
    assert!(!refused(16));
    assert!(refused((bboxy450_term_wasm::MEMORY / page) as u32 + 1));
}
