// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The runtime of a plugin built for `wasm32-wasip1`: the same plugin protocol on stdio as
//! a native plugin process, inside a sandbox. See README.md, "Contract plugins".
//!
//! The plugin gets WASI (files, clock, environment, stdio) and one more import,
//! `bboxy.call`, for what WASI lacks. Today that is `process.run`, and only for the
//! programs the module itself names in its `bboxy:run` section: what a plugin may start is
//! readable from its file and covered by the digest the operator trusts.
use serde_json::{Value, json};
use std::{
    fs::{File, OpenOptions},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use wasmtime::{Caller, Engine, Linker, Module, Store};
use wasmtime_wasi::{
    FsPerms, I32Exit, WasiCtxBuilder,
    p1::{self, WasiP1Ctx},
};

/// The custom section naming the programs a plugin may start, one path per line.
pub const RUN_SECTION: &str = "bboxy:run";

struct Host {
    wasi: WasiP1Ctx,
    may_run: Vec<String>,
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

/// Run the plugin in `wasm` with `args` on this process's stdio, environment and working
/// directory, to its exit code.
pub fn run(wasm: &[u8], args: &[String]) -> Result<i32, String> {
    let show = |e: wasmtime::Error| format!("{e:#}");
    let engine = Engine::default();
    let module = compiled(&engine, wasm).map_err(show)?;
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
                let said = match call(&caller.data().may_run, &asked) {
                    Ok(result) => json!({"result": result}),
                    Err(error) => json!({"error": error}),
                }
                .to_string();
                if said.len() > cap as usize
                    || memory
                        .write(&mut caller, answer as usize, said.as_bytes())
                        .is_err()
                {
                    return -1;
                }
                said.len() as i32
            },
        )
        .map_err(show)?;
    let mut wasi = WasiCtxBuilder::new();
    wasi.inherit_stdio().inherit_env().arg("plugin").args(args);
    // The whole filesystem, as the native plugin process had; no network, and no process
    // but through `process.run`.
    wasi.preopened_dir("/", "/", FsPerms::ReadWrite)
        .map_err(show)?;
    if let Ok(cwd) = std::env::current_dir() {
        wasi.env("PWD", cwd.to_string_lossy());
    }
    let mut store = Store::new(
        &engine,
        Host {
            wasi: wasi.build_p1(),
            may_run: may_run(wasm),
        },
    );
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

/// The module compiled to machine code, kept beside this user's caches under the digest of
/// its bytes: compiling a plugin takes seconds, loading it compiled takes milliseconds.
fn compiled(engine: &Engine, wasm: &[u8]) -> wasmtime::Result<Module> {
    use sha2::{Digest, Sha256};
    let Some(dir) = std::env::var_os("BBOXY_WASM_CACHE")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            let home = std::path::PathBuf::from(std::env::var_os("HOME")?);
            Some(home.join("Library/Caches/bboxy450-wasm"))
        })
    else {
        return Module::new(engine, wasm);
    };
    let digest: String = Sha256::digest(wasm)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let path = dir.join(format!("{digest}.cwasm"));
    // SAFETY: the file is this runtime's own output for exactly these bytes, and wasmtime
    // refuses one another engine version or configuration wrote. It is as trusted as the
    // user's other caches of executable code.
    if let Ok(module) = unsafe { Module::deserialize_file(engine, &path) } {
        return Ok(module);
    }
    let module = Module::new(engine, wasm)?;
    // Best effort: without the file the next start compiles again.
    if let Ok(bytes) = module.serialize() {
        let partial = dir.join(format!("{digest}.{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(&partial, bytes))
            .and_then(|()| std::fs::rename(&partial, &path));
    }
    Ok(module)
}

/// One `bboxy.call`.
fn call(may_run: &[String], asked: &Value) -> Result<Value, String> {
    match asked["call"].as_str() {
        Some("process.run") => process_run(may_run, &asked["params"]),
        other => Err(format!("unknown method {}", other.unwrap_or("(none)"))),
    }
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
