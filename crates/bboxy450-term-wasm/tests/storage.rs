// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! A plugin's own database, through the built binary: the runtime keeps it, one event's
//! writes land together or not at all, and its SQL reaches no other file.
#![allow(clippy::disallowed_methods)] // A test process: no UI thread.

use serde_json::{Value, json};
use std::{path::Path, process::Command};

/// A plugin that makes these calls in order, each with this much room for its answer,
/// prints the last answer, and then traps when `trap` is set.
fn calling(calls: &[(Value, u32)], trap: bool) -> Vec<u8> {
    let (mut data, mut code) = (String::new(), String::new());
    for (i, (request, cap)) in calls.iter().enumerate() {
        let (text, at) = (request.to_string(), 1024 + i * 1024);
        assert!(text.len() < 1024);
        data += &format!(
            "(data (i32.const {at}) \"{}\")\n",
            text.replace('"', "\\\"")
        );
        code += &format!(
            "(i32.store (i32.const 4) (call $call (i32.const {at}) (i32.const {}) (i32.const 16384) (i32.const {cap})))\n",
            text.len()
        );
    }
    wat::parse_str(format!(
        r#"(module
          (import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
          (import "bboxy" "call" (func $call (param i32 i32 i32 i32) (result i32)))
          (memory (export "memory") 2)
          {data}
          (func (export "_start")
            (i32.store (i32.const 0) (i32.const 16384))
            {code}
            (drop (call $write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 16)))
            {end}))"#,
        end = if trap { "unreachable" } else { "" },
    ))
    .unwrap()
}

fn exec(sql: &str) -> (Value, u32) {
    (json!({"call": "sql.exec", "params": {"sql": sql}}), 4096)
}

fn end(how: &str) -> (Value, u32) {
    (json!({"call": how}), 4096)
}

/// Run the plugin in `dir` as its data directory: whether it ended well, and what it printed.
fn run(dir: &Path, calls: &[(Value, u32)], trap: bool) -> (bool, String) {
    let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
    std::fs::write(at("plugin.wasm"), calling(calls, trap)).unwrap();
    let ran = Command::new(env!("CARGO_BIN_EXE_bboxy450-term-wasm"))
        .args(["run", "--native", &at("native"), &at("plugin.wasm"), "go"])
        .current_dir(dir)
        .output()
        .unwrap();
    (
        ran.status.success(),
        String::from_utf8_lossy(&ran.stdout).into_owned(),
    )
}

/// The rows of `t`, read the way the operator would: from outside, read-only.
fn count(dir: &Path) -> i64 {
    rusqlite::Connection::open_with_flags(
        dir.join("state.sqlite"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap()
    .query_row("select count(*) from t", [], |row| row.get(0))
    .unwrap()
}

fn made(dir: &Path) {
    let (ok, said) = run(
        dir,
        &[
            (
                json!({"call": "sql.batch", "params": {"sql": "create table t(x); insert into t values (1);"}}),
                4096,
            ),
            end("sql.commit"),
        ],
        false,
    );
    assert!(ok && said.contains("\"result\""), "{said}");
    assert_eq!(count(dir), 1);
}

#[test]
fn an_event_that_commits_keeps_its_writes_and_answers_with_rows() {
    let dir = tempfile::tempdir().unwrap();
    made(dir.path());
    let insert = json!({"call": "sql.exec", "params": {
        "sql": "insert into t values (?1), (?2)", "params": ["two", 3.5]}});
    let (ok, _) = run(dir.path(), &[(insert, 4096), end("sql.commit")], false);
    assert!(ok);
    let (ok, said) = run(dir.path(), &[exec("select x from t order by rowid")], false);
    assert!(ok);
    let said: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(said["result"]["columns"], json!(["x"]));
    assert_eq!(said["result"]["rows"], json!([[1], ["two"], [3.5]]));
}

#[test]
fn an_event_that_traps_or_rolls_back_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    made(dir.path());
    let (ok, _) = run(dir.path(), &[exec("insert into t values (2)")], true);
    assert!(!ok, "the plugin trapped");
    assert_eq!(count(dir.path()), 1);
    let (ok, _) = run(
        dir.path(),
        &[exec("insert into t values (2)"), end("sql.rollback")],
        false,
    );
    assert!(ok);
    assert_eq!(count(dir.path()), 1);
    // Broken control: the same writes with a commit do land.
    let (ok, _) = run(
        dir.path(),
        &[exec("insert into t values (2)"), end("sql.commit")],
        true,
    );
    assert!(!ok);
    assert_eq!(count(dir.path()), 2);
}

#[test]
fn sql_reaches_no_file_but_the_plugins_own() {
    let dir = tempfile::tempdir().unwrap();
    made(dir.path());
    let other = dir.path().join("other.sqlite");
    for sql in [
        format!("attach '{}' as o", other.display()),
        format!("vacuum into '{}'", other.display()),
    ] {
        let (ok, said) = run(dir.path(), &[end("sql.commit"), exec(&sql)], false);
        assert!(ok && said.contains("\"error\""), "{sql}: {said}");
        assert!(!other.exists(), "{sql}");
    }
}

#[test]
fn an_answer_larger_than_the_buffer_is_kept_for_the_next_call() {
    let dir = tempfile::tempdir().unwrap();
    made(dir.path());
    let big = (
        json!({"call": "sql.exec", "params": {"sql": "insert into t values (2) returning printf('%.300c', 'a')"}}),
        64,
    );
    let (ok, said) = run(dir.path(), &[big, end("answer"), end("sql.commit")], false);
    assert!(ok, "{said}");
    // The statement ran once: its answer was kept, not asked for again.
    assert_eq!(count(dir.path()), 2);
    let (ok, said) = run(
        dir.path(),
        &[exec("select 1"), (json!({"call": "answer"}), 4096)],
        false,
    );
    assert!(
        ok && said.contains("unknown method"),
        "nothing is kept after a fitting answer: {said}"
    );
}
