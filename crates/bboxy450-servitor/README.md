# bboxy450-servitor

Write a servitor: a WASM program with one named job that a bboxy host runs frame by frame.

This crate is the whole guest side: one `no_std` file, no dependencies. It holds the drawing,
input and port calls, the `state!` macro that hands the host your world, and `IMPORTS`, the one
table of everything a host provides. The host is `bboxy450-wasm`.

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
bboxy450-servitor = "0.2"
```

```rust
#![no_std]
use bboxy450_servitor::*;

#[repr(C)]
#[derive(Clone, Copy)]
struct World { x: f32 }
static mut WORLD: World = World { x: 0. };
bboxy450_servitor::state!(WORLD);

#[unsafe(no_mangle)]
pub extern "C" fn frame(dt: f32) {
    let w = unsafe { &mut *core::ptr::addr_of_mut!(WORLD) };
    w.x += dt;
    sky(0x101020);
    box3([w.x, 0., 0.], [1., 1., 1.], 0xff8a3a, 0.);
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }
```

Build with `cargo build --release --target wasm32-unknown-unknown`, or let
`bboxy450-servitor-kit` scaffold, build and check it.

Rules a servitor keeps: one job; its whole world in the state block, with no pointers in it;
the outside reached only through granted ports.

License: bboxy450 Software License (see `LICENSE`).
