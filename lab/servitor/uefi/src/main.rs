// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// Spike: a bootable servitor body. UEFI firmware gives memory, a clock and a console;
// this file gives wasmtime its two TLS slots, a clock and a way to make code executable,
// then runs the shared host loop twice: on Pulley bytecode and on Cranelift machine code.
#![no_std]
#![no_main]
extern crate alloc;
use alloc::sync::Arc;
use core::cell::Cell;
use uefi::prelude::*;
use uefi::println;
use wasmtime::{CustomCodeMemory, Engine, Module};

#[path = "../../host.rs"]
mod host;

static PULLEY: &[u8] = include_bytes!(env!("SERVITOR_CWASM"));
static NATIVE: &[u8] = include_bytes!(env!("SERVITOR_NATIVE_CWASM"));

// wasmtime's no_std platform hook. Boot services run one thread, so a plain static is the TLS.
struct Tls([Cell<*mut u8>; 2]);
unsafe impl Sync for Tls {}
static TLS: Tls = Tls([Cell::new(core::ptr::null_mut()), Cell::new(core::ptr::null_mut())]);
#[unsafe(no_mangle)] extern "C" fn wasmtime_tls_get(slot: usize) -> *mut u8 { TLS.0[slot].get() }
#[unsafe(no_mangle)] extern "C" fn wasmtime_tls_set(slot: usize, p: *mut u8) { TLS.0[slot].set(p) }

/// What firmware says about the pages a module's code was loaded into.
#[derive(Clone, Copy)]
enum Pages {
    /// The QEMU edk2 fixture maps loader memory executable without the protocol.
    NoProtocol,
    Executable,
    /// Execute-protect is set; firmware can be asked to clear it.
    Protected,
    /// The protocol is there and could not describe the pages.
    Unknown,
}

/// Whether code in such pages may be run, and why. `clear` asks firmware to clear
/// execute-protect and is called only for protected pages. Code is refused, never run,
/// unless its pages are known to be executable.
fn admit(pages: Pages, clear: impl FnOnce() -> bool) -> Result<&'static str, &'static str> {
    match pages {
        Pages::NoProtocol => Ok("no memory attribute protocol; loader memory is executable"),
        Pages::Executable => Ok("firmware reports code pages executable"),
        Pages::Protected if clear() => Ok("code pages were execute-protected; firmware cleared it"),
        Pages::Protected => Err("firmware refused to make code pages executable"),
        Pages::Unknown => Err("firmware cannot say how code pages are mapped"),
    }
}

/// The firmware under QEMU has no memory attribute protocol, so its answers are played
/// here: every answer firmware can give, and that only protected pages are ever changed.
fn admit_self_test() {
    let asked = Cell::new(0);
    let clear = |works: bool| { let asked = &asked; move || { asked.set(asked.get() + 1); works } };
    assert!(admit(Pages::NoProtocol, clear(false)).is_ok());
    assert!(admit(Pages::Executable, clear(false)).is_ok());
    assert!(admit(Pages::Unknown, clear(true)).is_err());
    assert_eq!(asked.get(), 0, "only protected pages are changed");
    assert!(admit(Pages::Protected, clear(true)).is_ok());
    assert!(admit(Pages::Protected, clear(false)).is_err());
    assert_eq!(asked.get(), 2);
    println!("servitor: code-page policy, 5 firmware answers ok");
}

/// Cranelift code without an OS. Publishing code is two steps. First its pages must be
/// executable ([`admit`]). Then cache maintenance: clean the data cache to the point of
/// unification, invalidate the instruction cache over the same lines, synchronise.
struct FirmwareCode;
impl CustomCodeMemory for FirmwareCode {
    fn required_alignment(&self) -> usize { 4096 }
    fn publish_executable(&self, ptr: *const u8, len: usize) -> wasmtime::Result<()> {
        use uefi::boot::MemoryAttribute;
        use uefi::proto::security::MemoryProtection;
        let range = (ptr as u64 & !4095)..((ptr as u64 + len as u64 + 4095) & !4095);
        let mut protection = match uefi::boot::get_handle_for_protocol::<MemoryProtection>() {
            Ok(handle) => Some(uefi::boot::open_protocol_exclusive::<MemoryProtection>(handle)
                .map_err(|e| wasmtime::format_err!("cannot open memory attribute protocol: {e}"))?),
            // Only the lab image opts in to the known QEMU edk2 memory map.
            Err(e) if e.status() == Status::NOT_FOUND && option_env!("SERVITOR_QEMU_EDK2") == Some("1") => None,
            Err(e) => return Err(wasmtime::format_err!("cannot locate memory attribute protocol: {e}")),
        };
        let pages = match &protection {
            None => Pages::NoProtocol,
            Some(protection) => match protection.get_memory_attributes(range.clone()) {
                Ok(attributes) if attributes.contains(MemoryAttribute::EXECUTE_PROTECT) => Pages::Protected,
                Ok(_) => Pages::Executable,
                Err(_) => Pages::Unknown,
            },
        };
        let why = admit(pages, || {
            let protection = protection.as_mut().expect("protected pages come from the protocol");
            // SAFETY: these pages hold only this module's code, which nothing runs yet.
            unsafe { protection.clear_memory_attributes(range.clone(), MemoryAttribute::EXECUTE_PROTECT) }.is_ok()
        })
        .map_err(|why| wasmtime::format_err!("{why}"))?;
        println!("servitor: {why}");
        let ctr: u64;
        unsafe { core::arch::asm!("mrs {}, ctr_el0", out(reg) ctr) };
        let dline = 4usize << ((ctr >> 16) & 0xf);
        let iline = 4usize << (ctr & 0xf);
        let (start, end) = (ptr as usize, ptr as usize + len);
        unsafe {
            let mut a = start & !(dline - 1);
            while a < end { core::arch::asm!("dc cvau, {}", in(reg) a); a += dline; }
            core::arch::asm!("dsb ish");
            let mut a = start & !(iline - 1);
            while a < end { core::arch::asm!("ic ivau, {}", in(reg) a); a += iline; }
            core::arch::asm!("dsb ish", "isb");
        }
        Ok(())
    }
    fn unpublish_executable(&self, _ptr: *const u8, _len: usize) -> wasmtime::Result<()> { Ok(()) }
}

fn now_us() -> u64 {
    let (cnt, frq): (u64, u64);
    unsafe {
        core::arch::asm!("mrs {}, cntvct_el0", out(reg) cnt);
        core::arch::asm!("mrs {}, cntfrq_el0", out(reg) frq);
    }
    (u128::from(cnt) * 1_000_000 / u128::from(frq)) as u64
}

fn body(name: &str, target: &str, cart: &[u8]) {
    let t0 = now_us();
    let mut config = host::config(target);
    config.with_custom_code_memory(Some(Arc::new(FirmwareCode)));
    let engine = Engine::new(&config).expect("engine");
    let module = unsafe { Module::deserialize(&engine, cart) }.expect("deserialize");
    println!("{name} servitor: body {name}, load {} us", now_us() - t0);
    host::run(&engine, &module, now_us, |line| println!("{name} {line}"));
}

#[entry]
fn main() -> Status {
    admit_self_test();
    body("uefi-pulley", "pulley64", PULLEY);
    body("uefi-cranelift", "aarch64-unknown-uefi", NATIVE);
    println!("servitor: done");
    uefi::runtime::reset(uefi::runtime::ResetType::SHUTDOWN, Status::SUCCESS, None);
    #[allow(unreachable_code)]
    Status::SUCCESS
}
