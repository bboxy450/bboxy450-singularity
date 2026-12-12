// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// Spike: the one servitor host loop, shared by every body (UEFI image, native process).
// It gives the cartridge its `bboxy` imports, steps frames with a fixed clock and the
// boot message, and reports draw count, a draw hash and a digest of the state bytes.
use alloc::{format, string::String};
use wasmtime::{Caller, Config, Engine, Linker, Module, Store};

const BOOT: &[u8] = b"7 ember bot";
pub const FRAMES: u32 = 600;

struct Host { t: f64, draws: u64, boot_sent: bool, hash: u64 }

fn fnv(h: &mut u64, bytes: &[u8]) { for b in bytes { *h ^= *b as u64; *h = h.wrapping_mul(0x100000001b3); } }

/// Must match between the precompiler and every body that loads its output.
/// `target` is "pulley64" (portable bytecode, interpreted) or a native triple such as
/// "aarch64-unknown-uefi" (Cranelift machine code). Traps are explicit checks in both,
/// so a body needs no signal handler and no virtual memory.
pub fn config(target: &str) -> Config {
    let mut c = Config::new();
    c.target(target).unwrap();
    c.signals_based_traps(false);
    c.memory_reservation(0);
    c.memory_guard_size(0);
    c.memory_reservation_for_growth(1 << 20);
    c.memory_init_cow(false);
    c.wasm_backtrace_max_frames(None);
    c
}

pub fn run(engine: &Engine, module: &Module, now_us: fn() -> u64, mut out: impl FnMut(String)) {
    let t0 = now_us();
    let mut store = Store::new(engine, Host { t: 0.0, draws: 0, boot_sent: false, hash: 0xcbf29ce484222325 });
    let mut l: Linker<Host> = Linker::new(engine);
    macro_rules! draw { ($n:literal, $($a:ident : $t:ty),*) => {
        l.func_wrap("bboxy", $n, |mut c: Caller<'_, Host>, $($a: $t),*| {
            let h = c.data_mut(); h.draws += 1; $( fnv(&mut h.hash, &$a.to_le_bytes()); )*
        }).unwrap();
    }}
    draw!("sky", rgb: u32);
    draw!("box", x: f32, y: f32, z: f32, w: f32, h: f32, d: f32, rgb: u32, g: f32);
    draw!("box_yaw", x: f32, y: f32, z: f32, w: f32, h: f32, d: f32, rgb: u32, g: f32, yaw: f32);
    draw!("look", p: u32, n: u32);
    draw!("rect", x: f32, y: f32, w: f32, h: f32, rgb: u32, a: f32);
    draw!("text", x: f32, y: f32, p: u32, n: u32, s: f32, rgb: u32, a: f32);
    draw!("light", x: f32, y: f32, z: f32, rgb: u32, p: f32, r: f32, d: f32);
    draw!("camera", a: f32, b: f32, c2: f32, d: f32, e: f32, f: f32, g: f32);
    l.func_wrap("bboxy", "key", |_: Caller<'_, Host>, _k: u32| -> u32 { 0 }).unwrap();
    l.func_wrap("bboxy", "log", |_: Caller<'_, Host>, _p: u32, _n: u32| {}).unwrap();
    l.func_wrap("bboxy", "send", |_: Caller<'_, Host>, _a: u32, _b: u32, _c: u32, _d: u32| -> i32 { -1 }).unwrap();
    l.func_wrap("bboxy", "recv", |mut c: Caller<'_, Host>, pp: u32, pl: u32, p: u32, cap: u32| -> i32 {
        let mem = c.get_export("memory").unwrap().into_memory().unwrap();
        let mut name = [0u8; 16];
        let n = (pl as usize).min(16);
        mem.read(&c, pp as usize, &mut name[..n]).unwrap();
        if &name[..n] != b"boot" || c.data().boot_sent || (cap as usize) < BOOT.len() { return -1; }
        c.data_mut().boot_sent = true;
        mem.write(&mut c, p as usize, BOOT).unwrap();
        BOOT.len() as i32
    }).unwrap();
    l.func_wrap("bboxy", "input", |mut c: Caller<'_, Host>, p: u32| {
        let mem = c.get_export("memory").unwrap().into_memory().unwrap();
        let mut r = [0u8; 32];
        r[0..8].copy_from_slice(&c.data().t.to_le_bytes());
        r[8..12].copy_from_slice(&960f32.to_le_bytes());
        r[12..16].copy_from_slice(&600f32.to_le_bytes());
        r[16..20].copy_from_slice(&480f32.to_le_bytes());
        r[20..24].copy_from_slice(&300f32.to_le_bytes());
        mem.write(&mut c, p as usize, &r).unwrap();
    }).unwrap();
    let inst = l.instantiate(&mut store, module).expect("instantiate");
    if let Ok(init) = inst.get_typed_func::<(), ()>(&mut store, "init") { init.call(&mut store, ()).expect("init"); }
    let frame = inst.get_typed_func::<f32, ()>(&mut store, "frame").expect("frame export");
    let state = inst.get_typed_func::<(), u32>(&mut store, "state").expect("state export");
    let state_size = inst.get_typed_func::<(), u32>(&mut store, "state_size").expect("state_size export");
    let mem = inst.get_memory(&mut store, "memory").expect("memory");
    let t_init = now_us();
    out(format!("servitor: init {} us", t_init - t0));
    let dt = 1.0f32 / 60.0;
    let mut worst = 0u64;
    for n in 1..=FRAMES {
        store.data_mut().t += dt as f64;
        let a = now_us();
        frame.call(&mut store, dt).expect("frame");
        worst = worst.max(now_us() - a);
        if n % 120 == 0 {
            let (p, s) = (state.call(&mut store, ()).unwrap() as usize, state_size.call(&mut store, ()).unwrap() as usize);
            let mut h = 0xcbf29ce484222325u64;
            fnv(&mut h, &mem.data(&store)[p..p + s]);
            out(format!("servitor: frame {} draws {} drawhash {:016x} state {} bytes digest {:016x}", n, store.data().draws, store.data().hash, s, h));
        }
    }
    let total = now_us() - t_init;
    out(format!("servitor: {} frames in {} us, avg {} us, worst {} us", FRAMES, total, total / FRAMES as u64, worst));
}
