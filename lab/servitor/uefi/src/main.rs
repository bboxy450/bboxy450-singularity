// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// Spike: a bootable servitor body. UEFI firmware gives memory, a clock and a console;
// this file gives wasmtime its two TLS slots and a clock, then runs the shared host loop.
#![no_std]
#![no_main]
extern crate alloc;
use core::cell::Cell;
use uefi::prelude::*;
use uefi::println;
use wasmtime::{Engine, Module};

#[path = "../../host.rs"]
mod host;

static CART: &[u8] = include_bytes!(env!("SERVITOR_CWASM"));

// wasmtime's no_std platform hook. Boot services run one thread, so a plain static is the TLS.
struct Tls([Cell<*mut u8>; 2]);
unsafe impl Sync for Tls {}
static TLS: Tls = Tls([Cell::new(core::ptr::null_mut()), Cell::new(core::ptr::null_mut())]);
#[unsafe(no_mangle)] extern "C" fn wasmtime_tls_get(slot: usize) -> *mut u8 { TLS.0[slot].get() }
#[unsafe(no_mangle)] extern "C" fn wasmtime_tls_set(slot: usize, p: *mut u8) { TLS.0[slot].set(p) }

fn now_us() -> u64 {
    let (cnt, frq): (u64, u64);
    unsafe {
        core::arch::asm!("mrs {}, cntvct_el0", out(reg) cnt);
        core::arch::asm!("mrs {}, cntfrq_el0", out(reg) frq);
    }
    cnt / (frq / 1_000_000)
}

#[entry]
fn main() -> Status {
    let t0 = now_us();
    let engine = Engine::new(&host::config()).expect("engine");
    let module = unsafe { Module::deserialize(&engine, CART) }.expect("deserialize");
    println!("servitor: body uefi-aarch64, load {} us", now_us() - t0);
    host::run(&engine, &module, now_us, |line| println!("{}", line));
    uefi::runtime::reset(uefi::runtime::ResetType::SHUTDOWN, Status::SUCCESS, None);
    #[allow(unreachable_code)]
    Status::SUCCESS
}
