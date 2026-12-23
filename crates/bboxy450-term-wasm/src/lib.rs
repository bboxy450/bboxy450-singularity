// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The runtime of a plugin built for `wasm32-wasip1`: the same plugin protocol on stdio as
//! a native plugin process, inside a sandbox. See README.md.
//!
//! The plugin runs as native machine code. Cranelift compiles the module once, ahead of
//! its first start ([`compile`], which the host runs when the operator trusts the plugin);
//! every start after that maps the compiled code and runs it. Nothing is interpreted.
//!
//! The plugin gets WASI (files, clock, environment, stdio) and one more import,
//! `bboxy.call`, for what WASI lacks: every low-level resource is handed over by this host.
//! `process.run` starts only the programs the module itself names in its `bboxy:run`
//! section: what a plugin may start is readable from its file and covered by the digest
//! the operator trusts. `sql.exec` and `sql.batch` run on the plugin's own database,
//! [`STORAGE`] in its data directory, which this process opens: the plugin links no SQLite.
//! What one event writes stays in one transaction until `sql.commit` or `sql.rollback`
//! (the SDK sends one when the event's handler returns); a plugin that traps or is killed
//! first leaves nothing behind.
//!
//! Of the filesystem it gets its working directory (the host makes that its data
//! directory), `TMPDIR`, each directory the host names with `--dir` (the root it
//! serves), and, read-only, the directory of each program it may start. Its memory is
//! capped at [`MEMORY`].
#![allow(clippy::disallowed_methods)] // A plugin process: no UI thread.

use rusqlite::{Connection, limits::Limit};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime},
};
use wasmtime::{Caller, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};
use wasmtime_wasi::{
    FsPerms, I32Exit, WasiCtxBuilder,
    p1::{self, WasiP1Ctx},
};

/// The custom section naming the programs a plugin may start, one path per line.
pub const RUN_SECTION: &str = "bboxy:run";

/// The most linear memory one plugin may grow to.
pub const MEMORY: usize = 2 << 30;

/// A plugin's own database, in its data directory (the working directory).
pub const STORAGE: &str = "state.sqlite";

/// The most a plugin's database may hold: this many 4 KiB pages, 1 GiB.
const STORAGE_PAGES: u32 = 262_144;

/// The largest answer to one call. One that does not fit the plugin's buffer is kept for
/// its next call, `answer`.
const ANSWER: usize = 16 << 20;

/// Compiled code nothing has started for this long is removed when another is compiled.
const UNUSED: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// What the host gives one plugin beyond its working directory.
#[derive(Debug, Default, Clone)]
pub struct Sandbox {
    /// Where compiled code is kept (`<sha256>.cwasm`). Without it the module is compiled in
    /// memory at every start.
    pub native: Option<PathBuf>,
    /// Directories the plugin may read and write, at their own paths.
    pub dirs: Vec<PathBuf>,
}

struct Host {
    wasi: WasiP1Ctx,
    limits: StoreLimits,
    state: State,
}

/// What `bboxy.call` works on for one plugin process.
#[derive(Default)]
struct State {
    may_run: Vec<String>,
    /// The plugin's database, opened at its first statement.
    storage: Option<Connection>,
    /// An answer that did not fit the plugin's buffer, until it asks for it.
    kept: Option<String>,
}

/// The programs `wasm` declares it may start.
pub fn may_run(wasm: &[u8]) -> Vec<String> {
    bboxy450_wasm::custom_section(wasm, RUN_SECTION)
        .map(|bytes| {
            String::from_utf8_lossy(bytes)
                .lines()
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn show(e: wasmtime::Error) -> String {
    format!("{e:#}")
}

/// The directories a plugin with these programs and this sandbox may reach, and how.
fn preopens(may_run: &[String], sandbox: &Sandbox) -> BTreeMap<PathBuf, FsPerms> {
    let mut open = BTreeMap::new();
    for program in may_run {
        if let Some(dir) = Path::new(program).parent().filter(|d| d.is_absolute()) {
            open.insert(dir.to_owned(), FsPerms::ReadOnly);
        }
    }
    let own = std::env::var_os("TMPDIR")
        .map(PathBuf::from)
        .into_iter()
        .chain(std::env::current_dir().ok())
        .chain(sandbox.dirs.iter().cloned());
    for dir in own {
        if dir.is_absolute() && dir.is_dir() {
            open.insert(dir, FsPerms::ReadWrite);
        }
    }
    open
}

/// Run the plugin in `wasm` with `args` on this process's stdio, environment and working
/// directory, to its exit code.
pub fn run(wasm: &[u8], args: &[String], sandbox: &Sandbox) -> Result<i32, String> {
    let engine = Engine::default();
    let module = match &sandbox.native {
        Some(dir) => native(&engine, wasm, dir),
        None => Module::new(&engine, wasm),
    }
    .map_err(show)?;
    let mut linker: Linker<Host> = Linker::new(&engine);
    p1::add_to_linker_sync(&mut linker, |host: &mut Host| &mut host.wasi).map_err(show)?;
    linker
        .func_wrap(
            "bboxy",
            "call",
            |mut caller: Caller<'_, Host>, request: u32, len: u32, answer: u32, cap: u32| -> i32 {
                let Some(memory) = caller.get_export("memory").and_then(|e| e.into_memory()) else {
                    return -1;
                };
                let (request, len) = (request as usize, len as usize);
                let Some(asked) = request
                    .checked_add(len)
                    .and_then(|end| memory.data(&caller).get(request..end))
                    .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
                else {
                    return -1;
                };
                let state = &mut caller.data_mut().state;
                let said = match asked["call"].as_str() {
                    Some("answer") => state.kept.take(),
                    _ => None,
                }
                .unwrap_or_else(|| {
                    match call(state, &asked) {
                        Ok(result) => json!({"result": result}),
                        Err(error) => json!({"error": error}),
                    }
                    .to_string()
                });
                if said.len() > cap as usize {
                    // The call has happened: keep its answer and say how much room it needs.
                    let needs = -(said.len() as i32);
                    state.kept = Some(said);
                    return needs;
                }
                if memory
                    .write(&mut caller, answer as usize, said.as_bytes())
                    .is_err()
                {
                    return -1;
                }
                said.len() as i32
            },
        )
        .map_err(show)?;
    let may_run = may_run(wasm);
    let mut wasi = WasiCtxBuilder::new();
    wasi.inherit_stdio().inherit_env().arg("plugin").args(args);
    // No network, and no process but through `process.run`.
    for (dir, perms) in preopens(&may_run, sandbox) {
        let guest = dir.to_string_lossy().into_owned();
        wasi.preopened_dir(&dir, guest, perms).map_err(show)?;
    }
    if let Ok(cwd) = std::env::current_dir() {
        wasi.env("PWD", cwd.to_string_lossy());
    }
    let mut store = Store::new(
        &engine,
        Host {
            wasi: wasi.build_p1(),
            limits: StoreLimitsBuilder::new().memory_size(MEMORY).build(),
            state: State {
                may_run,
                ..State::default()
            },
        },
    );
    store.limiter(|host| &mut host.limits);
    let start = linker
        .instantiate(&mut store, &module)
        .and_then(|instance| instance.get_typed_func::<(), ()>(&mut store, "_start"))
        .map_err(show)?;
    match start.call(&mut store, ()) {
        Ok(()) => Ok(0),
        Err(e) => match e.downcast_ref::<I32Exit>() {
            Some(exit) => Ok(exit.0),
            None => Err(show(e)),
        },
    }
}

fn digest(wasm: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(wasm)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Compile `wasm` to machine code in `dir`, as `<sha256>.cwasm`, and remove compiled code
/// there that nothing has started for [`UNUSED`]. Returns the file.
pub fn compile(wasm: &[u8], dir: &Path) -> Result<PathBuf, String> {
    let engine = Engine::default();
    let path = dir.join(format!("{}.cwasm", digest(wasm)));
    let bytes = engine.precompile_module(wasm).map_err(show)?;
    let partial = dir.join(format!(".{}.{}", digest(wasm), std::process::id()));
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&partial, bytes))
        .and_then(|()| std::fs::rename(&partial, &path))
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = entry.path();
        let unused = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age > UNUSED);
        if unused && old != path && old.extension().is_some_and(|e| e == "cwasm") {
            let _ = std::fs::remove_file(old);
        }
    }
    Ok(path)
}

/// The machine code of `wasm` from `dir`, compiled there first when it is missing or was
/// made by another engine. Loading marks it used.
fn native(engine: &Engine, wasm: &[u8], dir: &Path) -> wasmtime::Result<Module> {
    let path = dir.join(format!("{}.cwasm", digest(wasm)));
    // SAFETY: the file is this runtime's own output for exactly these bytes, in a directory
    // the host keeps beside the trusted copy of the plugin, and wasmtime refuses one another
    // engine version or configuration wrote.
    if let Ok(module) = unsafe { Module::deserialize_file(engine, &path) } {
        if let Ok(file) = File::options().write(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        return Ok(module);
    }
    match compile(wasm, dir) {
        // SAFETY: as above; this process wrote the file a moment ago.
        Ok(path) => unsafe { Module::deserialize_file(engine, &path) },
        // The directory cannot be written: run from memory, compiled this once.
        Err(_) => Module::new(engine, wasm),
    }
}

/// One `bboxy.call`.
fn call(state: &mut State, asked: &Value) -> Result<Value, String> {
    let params = &asked["params"];
    match asked["call"].as_str() {
        Some("process.run") => process_run(&state.may_run, params),
        Some("sql.exec") => sql_exec(storage(state)?, params),
        Some("sql.batch") => {
            let script = params["sql"].as_str().ok_or("sql.batch: sql")?;
            let db = storage(state)?;
            db.execute_batch(script).map_err(sql)?;
            Ok(json!({"changes": db.changes()}))
        }
        Some(end @ ("sql.commit" | "sql.rollback")) => {
            // Nothing open means nothing was written, or the plugin ended it itself.
            if let Some(db) = state.storage.as_ref().filter(|db| !db.is_autocommit()) {
                db.execute_batch(if end == "sql.commit" {
                    "COMMIT"
                } else {
                    "ROLLBACK"
                })
                .map_err(sql)?;
            }
            Ok(Value::Null)
        }
        other => Err(format!("unknown method {}", other.unwrap_or("(none)"))),
    }
}

fn sql(e: rusqlite::Error) -> String {
    format!("sql: {e}")
}

/// The plugin's database inside the transaction of the event being served, opening both
/// when needed. No other file can be attached, so `ATTACH` and `VACUUM` are refused: the
/// database is the one file this plugin's SQL can reach.
fn storage(state: &mut State) -> Result<&Connection, String> {
    if state.storage.is_none() {
        let db = Connection::open(STORAGE).map_err(sql)?;
        db.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0).map_err(sql)?;
        db.busy_timeout(Duration::from_secs(5)).map_err(sql)?;
        db.execute_batch(&format!(
            "PRAGMA journal_mode=WAL; PRAGMA max_page_count={STORAGE_PAGES};"
        ))
        .map_err(sql)?;
        state.storage = Some(db);
    }
    let db = state.storage.as_ref().expect("opened above");
    if db.is_autocommit() {
        db.execute_batch("BEGIN IMMEDIATE").map_err(sql)?;
    }
    Ok(db)
}

/// One statement with its parameters: `{"columns", "rows", "changes", "last_insert_rowid"}`.
/// A blob comes back as `{"blob": "<hex>"}`.
fn sql_exec(db: &Connection, p: &Value) -> Result<Value, String> {
    use rusqlite::types::{Value as Bound, ValueRef};
    let text = p["sql"].as_str().ok_or("sql.exec: sql")?;
    let bound = p["params"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|value| match value {
            Value::Null => Ok(Bound::Null),
            Value::Bool(yes) => Ok(Bound::Integer(i64::from(*yes))),
            Value::Number(n) => n
                .as_i64()
                .map(Bound::Integer)
                .or_else(|| n.as_f64().map(Bound::Real))
                .ok_or_else(|| format!("sql.exec: {n} is not a number SQLite holds")),
            Value::String(s) => Ok(Bound::Text(s.clone())),
            other => Err(format!("sql.exec: a parameter cannot be {other}")),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut statement = db.prepare(text).map_err(sql)?;
    let columns: Vec<String> = statement
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut rows = statement
        .query(rusqlite::params_from_iter(bound))
        .map_err(sql)?;
    let (mut found, mut size) = (Vec::new(), 0usize);
    while let Some(row) = rows.next().map_err(sql)? {
        let mut line = Vec::with_capacity(columns.len());
        for i in 0..columns.len() {
            line.push(match row.get_ref(i).map_err(sql)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(n) => json!(n),
                ValueRef::Real(n) => json!(n),
                ValueRef::Text(bytes) => {
                    size += bytes.len();
                    json!(String::from_utf8_lossy(bytes))
                }
                ValueRef::Blob(bytes) => {
                    size += bytes.len() * 2;
                    json!({"blob": bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()})
                }
            });
            size += 8;
        }
        if size > ANSWER {
            return Err("sql.exec: the result is over 16 MiB; select less".into());
        }
        found.push(Value::Array(line));
    }
    drop(rows);
    drop(statement);
    Ok(json!({
        "columns": columns, "rows": found,
        "changes": db.changes(), "last_insert_rowid": db.last_insert_rowid(),
    }))
}

/// Start `program` with exactly `env`, its stdio on the three named files, and wait for
/// it: `{"code": …}`, or `{"stopped": "deadline" | "too_large"}` once it has been killed.
fn process_run(may_run: &[String], p: &Value) -> Result<Value, String> {
    let text = |key: &str| p[key].as_str().ok_or_else(|| format!("process.run: {key}"));
    let program = text("program")?;
    if !may_run.iter().any(|allowed| allowed == program) {
        return Err(format!(
            "process.run: {program} is not in this plugin's {RUN_SECTION} section"
        ));
    }
    let io = |e: std::io::Error| format!("process.run: {e}");
    let (out, err) = (text("stdout")?, text("stderr")?);
    let made = |path: &str| {
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
    };
    let mut child = Command::new(program)
        .args(
            p["args"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        )
        .current_dir(text("cwd")?)
        .env_clear()
        .envs(
            p["env"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|pair| Some((pair.get(0)?.as_str()?, pair.get(1)?.as_str()?))),
        )
        .stdin(Stdio::from(File::open(text("stdin")?).map_err(io)?))
        .stdout(Stdio::from(made(out).map_err(io)?))
        .stderr(Stdio::from(made(err).map_err(io)?))
        .spawn()
        .map_err(io)?;
    let cap = p["cap"].as_u64().unwrap_or(u64::MAX);
    let deadline = Instant::now() + Duration::from_millis(p["timeout_ms"].as_u64().unwrap_or(0));
    let size = |path: &str| Path::new(path).metadata().map(|m| m.len()).unwrap_or(0);
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(io)? {
            return Ok(json!({"code": status.code()}));
        }
        let stopped = if Instant::now() >= deadline {
            Some("deadline")
        } else if size(out).max(size(err)) > cap {
            Some("too_large")
        } else {
            None
        };
        if let Some(stopped) = stopped {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(json!({"stopped": stopped}));
        }
        // Short polls first: most calls finish in tens of milliseconds.
        std::thread::sleep(Duration::from_millis(
            if started.elapsed() < Duration::from_millis(50) {
                1
            } else {
                5
            },
        ));
    }
}
