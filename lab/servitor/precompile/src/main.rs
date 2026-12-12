// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// Spike: the native side. `compile in.wasm out.cwasm [TARGET]` precompiles a cartridge for
// a body with no compiler: Pulley bytecode by default, or Cranelift machine code for a
// native TARGET such as aarch64-unknown-uefi. `run out.cwasm` runs Pulley output through
// the same host loop as the UEFI body; `jit in.wasm` runs the source on Cranelift, the
// home pane's engine.
// The digests of all three must match line by line.
extern crate alloc;
#[path = "../../host.rs"]
mod host;

fn now_us() -> u64 {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_micros() as u64
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let engine = wasmtime::Engine::new(&host::config("pulley64")).unwrap();
    match a[1].as_str() {
        "compile" => {
            let target = a.get(4).map(String::as_str).unwrap_or("pulley64");
            let engine = wasmtime::Engine::new(&host::config(target)).unwrap();
            let bytes = engine.precompile_module(&std::fs::read(&a[2]).unwrap()).unwrap();
            std::fs::write(&a[3], &bytes).unwrap();
            eprintln!("{} -> {} ({} bytes)", a[2], a[3], bytes.len());
        }
        "run" => {
            let module = unsafe { wasmtime::Module::deserialize_file(&engine, &a[2]) }.unwrap();
            println!("servitor: body native-pulley");
            host::run(&engine, &module, now_us, |line| println!("{line}"));
        }
        "jit" => {
            // The home pane's engine: native Cranelift code, same host loop.
            let engine = wasmtime::Engine::default();
            let module = wasmtime::Module::from_file(&engine, &a[2]).unwrap();
            println!("servitor: body native-cranelift");
            host::run(&engine, &module, now_us, |line| println!("{line}"));
        }
        _ => panic!("usage: compile in.wasm out.cwasm | run out.cwasm | jit in.wasm"),
    }
}
