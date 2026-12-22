// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The WASI runtime, through the built runner: what a plugin may start is what its own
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
    let ran = Command::new(env!("CARGO_BIN_EXE_bboxy450-term-event_sink-wasm"))
        .args(["run", &at("plugin.wasm"), "go"])
        .env("BBOXY_WASM_CACHE", dir.join("cache"))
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
        std::fs::read_dir(dir.path().join("cache")).unwrap().count(),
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
