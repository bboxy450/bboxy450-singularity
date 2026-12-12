// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
// Adapted from bboxy450-wasm: https://github.com/bboxy450/bboxy450-wasm/blob/641fdadfc52e69be8355a1bd021d3b2b7d6cba17/src/host.rs
//! The host side: one [`Cart`] is one running artifact in its own wasmtime store.
//! On macOS wasmtime compiles the artifact to machine code (Cranelift); on iOS, where an app may
//! not make memory executable, it compiles to Pulley bytecode and interprets it.

use crate::{Draw, Input, RawInput};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::OnceLock,
    time::{Duration, Instant},
};
use wasmtime::{
    Caller, Config, Engine, Instance, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder,
};

/// What a cartridge may use.
#[derive(Clone, Debug)]
pub struct Limits {
    /// The most linear memory it may grow to.
    pub memory: usize,
    /// The longest one call (`init`, `frame`) may run before it is stopped.
    pub call: Duration,
    /// The most messages a port holds in each direction; a full outbox refuses `send`.
    pub queue: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Limits {
            memory: 64 << 20,
            call: Duration::from_millis(250),
            queue: 256,
        }
    }
}

impl Limits {
    /// A game builds a scene on its own worker. Startup and scene transitions
    /// may take longer than a normal tick, including under the Pulley interpreter.
    pub fn display_worker() -> Self {
        Self {
            call: Duration::from_secs(2),
            ..Self::default()
        }
    }
}

/// A port: byte messages in both directions. The host drains `outbox` and fills `inbox`.
#[derive(Clone, Debug, Default)]
pub struct Port {
    pub inbox: VecDeque<Vec<u8>>,
    pub outbox: VecDeque<Vec<u8>>,
}

/// Why a cartridge did not load or a call did not finish.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The bytes are not a module this host can run (bad wasm, an import nobody provides).
    Load(String),
    /// A call trapped: a bug in the cartridge, or memory it may not have.
    Trap(String),
    /// A call ran longer than [`Limits::call`].
    Timeout,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Load(e) => write!(f, "cannot load: {e}"),
            Error::Trap(e) => write!(f, "trapped: {e}"),
            Error::Timeout => write!(f, "stopped: one call ran too long"),
        }
    }
}
impl std::error::Error for Error {}

/// What happened to the world in a [`Cart::swap`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Swap {
    /// The new code took the old state bytes: the world goes on.
    Kept,
    /// The state's size or tag changed (or there is no state): the new code started fresh.
    Fresh,
}

struct Host {
    call_started: Instant,
    draws: Vec<Draw>,
    text_left: usize,
    input: Input,
    ports: BTreeMap<String, Port>,
    log: Vec<String>,
    limits: StoreLimits,
    queue: usize,
}

impl Host {
    fn draw(&mut self, draw: Draw) -> wasmtime::Result<()> {
        if self.draws.len() >= crate::stage::MAX_DRAWS {
            return Err(wasmtime::Error::msg("too many draws in one frame"));
        }
        self.draws.push(draw);
        Ok(())
    }
}

/// One running artifact.
pub struct Cart {
    store: Store<Host>,
    instance: Instance,
    memory: Option<Memory>,
    state: Option<(usize, usize)>,
    tag: Option<i64>,
    limits: Limits,
}

const TICK: Duration = Duration::from_millis(5);
const MAX_PORT_MESSAGE: u32 = 64 * 1024;
const MAX_PORT_NAME: u32 = 64;

/// The engine cartridges run on in this process: "cranelift" compiles them to machine code,
/// "pulley" interprets them where memory may not be made executable.
pub fn engine_name() -> &'static str {
    if cfg!(any(target_os = "ios", feature = "pulley")) {
        "pulley"
    } else {
        "cranelift"
    }
}

/// Whether this process can run a cartridge at all: load and call the smallest one. Where
/// machine code is forbidden (a hardened runtime without the entitlement) a Cranelift
/// build fails here, or dies here, before anything depends on it.
pub fn engine_ready() -> Result<(), Error> {
    // (module (memory (export "memory") 1) (func (export "frame") (param f32)))
    const SMALLEST: &[u8] = &[
        0, 0x61, 0x73, 0x6d, 1, 0, 0, 0, // magic, version
        1, 5, 1, 0x60, 1, 0x7d, 0, // type: (f32) -> ()
        3, 2, 1, 0, // one function of that type
        5, 3, 1, 0, 1, // one memory of one page
        7, 18, 2, 6, b'm', b'e', b'm', b'o', b'r', b'y', 2, 0, 5, b'f', b'r', b'a', b'm', b'e', 0,
        0, 10, 4, 1, 2, 0, 0x0b, // its body: nothing
    ];
    Cart::new(SMALLEST, &[], Limits::default())?
        .frame(0., &Input::default())
        .map(|_| ())
}

/// One shared ticker lets running cartridges check their own wall-clock budget.
fn engine() -> &'static Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    ENGINE.get_or_init(|| {
        let mut c = Config::new();
        c.epoch_interruption(true);
        #[cfg(any(target_os = "ios", feature = "pulley"))]
        {
            c.target("pulley64").expect("pulley64 is built in");
            c.signals_based_traps(false);
            c.memory_reservation(0);
            c.memory_guard_size(0);
        }
        let engine = Engine::new(&c).expect("wasmtime engine");
        let ticker = engine.clone();
        std::thread::Builder::new()
            .name("bboxy450-wasm epoch".into())
            // Its own thread, never the UI's: sleeping is all it does between ticks.
            .spawn(move || {
                loop {
                    #[allow(clippy::disallowed_methods)]
                    std::thread::sleep(TICK);
                    ticker.increment_epoch();
                }
            })
            .expect("epoch thread");
        engine
    })
}

fn text(caller: &mut Caller<'_, Host>, ptr: u32, len: u32) -> Option<String> {
    let mem = caller.get_export("memory")?.into_memory()?;
    let bytes = mem
        .data(&caller)
        .get(ptr as usize..(ptr as usize).checked_add(len as usize)?)?;
    Some(String::from_utf8_lossy(bytes).into_owned())
}

/// A [`Look`] from the cartridge's memory: as many of its f32 fields as `len` covers, the rest default.
fn look(caller: &mut Caller<'_, Host>, ptr: u32, len: u32) -> Option<crate::Look> {
    let mem = caller.get_export("memory")?.into_memory()?;
    let n = (len as usize).min(size_of::<crate::Look>()) / 4;
    let bytes = mem
        .data(&caller)
        .get(ptr as usize..(ptr as usize).checked_add(n * 4)?)?;
    let mut f = crate::Look::default().floats();
    for (k, c) in bytes.as_chunks::<4>().0.iter().enumerate() {
        f[k] = f32::from_le_bytes(*c);
    }
    Some(crate::Look::from_floats(f))
}

fn linker() -> Linker<Host> {
    let mut l = Linker::new(engine());
    let ok = "bboxy imports are well-typed";
    l.func_wrap(
        "bboxy",
        "box",
        |mut c: Caller<'_, Host>,
         x: f32,
         y: f32,
         z: f32,
         w: f32,
         h: f32,
         d: f32,
         rgb: u32,
         glow: f32| {
            c.data_mut().draw(Draw::Box {
                pos: [x, y, z],
                size: [w, h, d],
                rgb,
                glow,
                yaw: 0.,
            })
        },
    )
    .expect(ok);
    l.func_wrap(
        "bboxy",
        "box_yaw",
        |mut c: Caller<'_, Host>,
         x: f32,
         y: f32,
         z: f32,
         w: f32,
         h: f32,
         d: f32,
         rgb: u32,
         glow: f32,
         yaw: f32| {
            c.data_mut().draw(Draw::Box {
                pos: [x, y, z],
                size: [w, h, d],
                rgb,
                glow,
                yaw,
            })
        },
    )
    .expect(ok);
    l.func_wrap(
        "bboxy",
        "light",
        |mut c: Caller<'_, Host>,
         x: f32,
         y: f32,
         z: f32,
         rgb: u32,
         power: f32,
         range: f32,
         decay: f32| {
            c.data_mut().draw(Draw::Light {
                pos: [x, y, z],
                rgb,
                power,
                range,
                decay,
            })
        },
    )
    .expect(ok);
    l.func_wrap(
        "bboxy",
        "look",
        |mut c: Caller<'_, Host>, ptr: u32, len: u32| {
            if let Some(l) = look(&mut c, ptr, len) {
                c.data_mut().draw(Draw::Look(l))?;
            }
            Ok::<_, wasmtime::Error>(())
        },
    )
    .expect(ok);
    l.func_wrap(
        "bboxy",
        "rect",
        |mut c: Caller<'_, Host>, x: f32, y: f32, w: f32, h: f32, rgb: u32, alpha: f32| {
            c.data_mut().draw(Draw::Rect {
                x,
                y,
                w,
                h,
                rgb,
                alpha,
            })
        },
    )
    .expect(ok);
    l.func_wrap(
        "bboxy",
        "text",
        |mut c: Caller<'_, Host>,
         x: f32,
         y: f32,
         ptr: u32,
         len: u32,
         size: f32,
         rgb: u32,
         alpha: f32| {
            if len as usize > c.data().text_left {
                return Err(wasmtime::Error::msg("too much text in one frame"));
            }
            if let Some(text) = text(&mut c, ptr, len) {
                // Lossy UTF-8 conversion may expand the guest bytes.
                c.data_mut().text_left = c.data().text_left.checked_sub(text.len())
                    .ok_or_else(|| wasmtime::Error::msg("too much text in one frame"))?;
                c.data_mut().draw(Draw::Text {
                    x,
                    y,
                    text,
                    size,
                    rgb,
                    alpha,
                })?;
            }
            Ok(())
        },
    )
    .expect(ok);
    l.func_wrap(
        "bboxy",
        "camera",
        |mut c: Caller<'_, Host>,
         x: f32,
         y: f32,
         z: f32,
         yaw: f32,
         pitch: f32,
         dist: f32,
         fov: f32| {
            c.data_mut().draw(Draw::Camera {
                target: [x, y, z],
                yaw,
                pitch,
                dist,
                fov,
            })
        },
    )
    .expect(ok);
    l.func_wrap("bboxy", "sky", |mut c: Caller<'_, Host>, rgb: u32| {
        c.data_mut().draw(Draw::Sky { rgb })
    })
    .expect(ok);
    l.func_wrap(
        "bboxy",
        "log",
        |mut c: Caller<'_, Host>, ptr: u32, len: u32| {
            if let Some(t) = text(&mut c, ptr, len) {
                c.data_mut().log.push(t);
            }
        },
    )
    .expect(ok);
    l.func_wrap("bboxy", "input", |mut c: Caller<'_, Host>, ptr: u32| {
        let i = &c.data().input;
        let raw = RawInput {
            t: i.t,
            w: i.w,
            h: i.h,
            x: i.x,
            y: i.y,
            down: i.down as u32,
            tap: i.tap as u32,
        };
        let mut bytes = [0u8; 32];
        bytes[0..8].copy_from_slice(&raw.t.to_le_bytes());
        for (n, v) in [raw.w, raw.h, raw.x, raw.y].iter().enumerate() {
            bytes[8 + n * 4..12 + n * 4].copy_from_slice(&v.to_le_bytes());
        }
        bytes[24..28].copy_from_slice(&raw.down.to_le_bytes());
        bytes[28..32].copy_from_slice(&raw.tap.to_le_bytes());
        if let Some(mem) = c.get_export("memory").and_then(|e| e.into_memory()) {
            let _ = mem.write(&mut c, ptr as usize, &bytes);
        }
    })
    .expect(ok);
    l.func_wrap("bboxy", "key", |c: Caller<'_, Host>, code: u32| -> u32 {
        c.data().input.keys.contains(&code) as u32
    })
    .expect(ok);
    // send(port, msg) -> 0 sent, -1 invalid or ungranted, -2 full, -3 message too large
    l.func_wrap(
        "bboxy",
        "send",
        |mut c: Caller<'_, Host>, pp: u32, pl: u32, mp: u32, ml: u32| -> i32 {
            if pl > MAX_PORT_NAME {
                return -1;
            }
            let Some(name) = text(&mut c, pp, pl) else {
                return -1;
            };
            let Some(port) = c.data().ports.get(&name) else {
                return -1;
            };
            if port.outbox.len() >= c.data().queue {
                return -2;
            }
            if ml > MAX_PORT_MESSAGE {
                return -3;
            }
            let Some(mem) = c.get_export("memory").and_then(|e| e.into_memory()) else {
                return -1;
            };
            let Some(msg) = mem
                .data(&c)
                .get(mp as usize..(mp as usize).saturating_add(ml as usize))
                .map(<[u8]>::to_vec)
            else {
                return -1;
            };
            c.data_mut()
                .ports
                .get_mut(&name)
                .expect("grant checked")
                .outbox
                .push_back(msg);
            0
        },
    )
    .expect(ok);
    // recv(port, buf, cap) -> length taken, -1 port not granted, -2 nothing waiting, -3-n: needs n bytes (kept)
    l.func_wrap(
        "bboxy",
        "recv",
        |mut c: Caller<'_, Host>, pp: u32, pl: u32, bp: u32, cap: u32| -> i32 {
            if pl > MAX_PORT_NAME {
                return -1;
            }
            let (Some(name), Some(mem)) = (
                text(&mut c, pp, pl),
                c.get_export("memory").and_then(|e| e.into_memory()),
            ) else {
                return -1;
            };
            let Some(port) = c.data_mut().ports.get_mut(&name) else {
                return -1;
            };
            let Some(msg) = port.inbox.front() else {
                return -2;
            };
            if msg.len() > cap as usize {
                return -3 - msg.len().min(i32::MAX as usize - 3) as i32;
            }
            let msg = port.inbox.pop_front().expect("message checked");
            if mem.write(&mut c, bp as usize, &msg).is_err() {
                c.data_mut()
                    .ports
                    .get_mut(&name)
                    .expect("grant checked")
                    .inbox
                    .push_front(msg);
                return -1;
            }
            msg.len() as i32
        },
    )
    .expect(ok);
    l
}

fn trap(e: wasmtime::Error) -> Error {
    if matches!(
        e.downcast_ref::<wasmtime::Trap>(),
        Some(wasmtime::Trap::Interrupt)
    ) {
        Error::Timeout
    } else {
        Error::Trap(format!("{e:#}"))
    }
}

impl Cart {
    /// Load and start an artifact. Only the ports named in `grants` exist for it.
    pub fn new(wasm: &[u8], grants: &[&str], limits: Limits) -> Result<Cart, Error> {
        let ports = grants
            .iter()
            .map(|g| (g.to_string(), Port::default()))
            .collect();
        let host = Host {
            call_started: Instant::now(),
            draws: vec![],
            text_left: crate::stage::MAX_TEXT,
            input: Input::default(),
            ports,
            log: vec![],
            limits: StoreLimitsBuilder::new()
                .memory_size(limits.memory)
                .instances(1)
                .build(),
            queue: limits.queue,
        };
        Cart::start(wasm, host, limits)
    }

    fn start(wasm: &[u8], host: Host, limits: Limits) -> Result<Cart, Error> {
        let module = Module::new(engine(), wasm).map_err(|e| Error::Load(format!("{e:#}")))?;
        let mut store = Store::new(engine(), host);
        store.limiter(|h| &mut h.limits);
        let budget = limits.call;
        store.epoch_deadline_callback(move |state| {
            Ok(if state.data().call_started.elapsed() >= budget {
                wasmtime::UpdateDeadline::Interrupt
            } else {
                wasmtime::UpdateDeadline::Continue(1)
            })
        });
        begin_call(&mut store);
        let instance = linker()
            .instantiate(&mut store, &module)
            .map_err(|e| match trap(e) {
                Error::Trap(t) => Error::Load(t),
                other => other,
            })?;
        let memory = instance.get_memory(&mut store, "memory");
        let mut cart = Cart {
            store,
            instance,
            memory,
            state: None,
            tag: None,
            limits,
        };
        cart.state = cart.locate()?;
        cart.tag = cart.call_i64("state_tag")?;
        Ok(cart)
    }

    /// Where the state bytes are, if the cartridge exports `state` and `state_size` and they fit its memory.
    fn locate(&mut self) -> Result<Option<(usize, usize)>, Error> {
        let (Some(at), Some(len)) = (self.call_i64("state")?, self.call_i64("state_size")?) else {
            return Ok(None);
        };
        let (at, len) = (at as u32 as usize, len as u32 as usize);
        let size = self.memory.map_or(0, |m| m.data_size(&self.store));
        Ok((at.checked_add(len).is_some_and(|e| e <= size) && len > 0).then_some((at, len)))
    }

    fn call_i64(&mut self, name: &str) -> Result<Option<i64>, Error> {
        begin_call(&mut self.store);
        if let Ok(f) = self
            .instance
            .get_typed_func::<(), i32>(&mut self.store, name)
        {
            return f
                .call(&mut self.store, ())
                .map(|v| Some(v as i64))
                .map_err(trap);
        }
        if let Ok(f) = self
            .instance
            .get_typed_func::<(), i64>(&mut self.store, name)
        {
            return f.call(&mut self.store, ()).map(Some).map_err(trap);
        }
        Ok(None)
    }

    /// Run `init()`, if the cartridge has one. Call once after [`Cart::new`] unless you are about
    /// to hand it saved state with [`Cart::set_state`].
    pub fn init(&mut self) -> Result<(), Error> {
        begin_call(&mut self.store);
        match self
            .instance
            .get_typed_func::<(), ()>(&mut self.store, "init")
        {
            Ok(f) => f.call(&mut self.store, ()).map_err(trap),
            Err(_) => Ok(()),
        }
    }

    /// Run one frame and return what it drew. On an error the cartridge is still there, and the
    /// next frame runs it again.
    pub fn frame(&mut self, dt: f32, input: &Input) -> Result<&[Draw], Error> {
        self.store.data_mut().draws.clear();
        self.store.data_mut().text_left = crate::stage::MAX_TEXT;
        self.store.data_mut().input = input.clone();
        begin_call(&mut self.store);
        let f = self
            .instance
            .get_typed_func::<f32, ()>(&mut self.store, "frame")
            .map_err(|e| Error::Load(format!("no frame(dt: f32): {e:#}")))?;
        let r = f.call(&mut self.store, dt).map_err(trap);
        self.store.data_mut().input.tap = false;
        r.map(|_| self.store.data().draws.as_slice())
    }

    /// A copy of the world: the state bytes. None if the cartridge keeps no state.
    pub fn state(&self) -> Option<Vec<u8>> {
        self.state_bytes().map(<[u8]>::to_vec)
    }

    pub(crate) fn state_bytes(&self) -> Option<&[u8]> {
        let (at, len) = self.state?;
        self.memory?.data(&self.store).get(at..at + len)
    }

    /// Put a world back. Refused (false) unless the bytes are exactly the state's size.
    pub fn set_state(&mut self, bytes: &[u8]) -> bool {
        let (Some((at, len)), Some(mem)) = (self.state, self.memory) else {
            return false;
        };
        bytes.len() == len && mem.write(&mut self.store, at, bytes).is_ok()
    }

    /// Replace the code under a running world. The new code keeps the ports, their queues and
    /// the log; it takes the old state when the size and tag match, and otherwise runs `init()`.
    /// If the new code does not load, the old one keeps running and the error comes back.
    pub fn swap(&mut self, wasm: &[u8]) -> Result<Swap, Error> {
        let (next, result) = self.replacement(wasm)?;
        *self = next;
        Ok(result)
    }

    /// Build a candidate without disturbing the running cartridge. A host can
    /// check its first frame before it installs the candidate.
    pub fn replacement(&self, wasm: &[u8]) -> Result<(Self, Swap), Error> {
        let world = self.state();
        let h = self.store.data();
        let host = Host {
            call_started: Instant::now(),
            draws: vec![],
            text_left: crate::stage::MAX_TEXT,
            input: h.input.clone(),
            ports: h.ports.clone(),
            log: vec![],
            limits: StoreLimitsBuilder::new()
                .memory_size(self.limits.memory)
                .instances(1)
                .build(),
            queue: h.queue,
        };
        let mut next = Cart::start(wasm, host, self.limits.clone())?;
        let kept = matches!(&world, Some(bytes) if self.tag == next.tag && next.set_state(bytes));
        if !kept {
            next.init()?;
        }
        let mut log = h.log.clone();
        log.append(&mut next.store.data_mut().log);
        next.store.data_mut().log = log;
        Ok((next, if kept { Swap::Kept } else { Swap::Fresh }))
    }

    /// Whether this granted port can take one more reply from its host.
    pub fn can_receive(&self, name: &str) -> bool {
        let host = self.store.data();
        host.ports
            .get(name)
            .is_some_and(|port| port.inbox.len() < host.queue)
    }

    /// A granted port, to plumb: drain its outbox, fill its inbox.
    pub fn port(&mut self, name: &str) -> Option<&mut Port> {
        self.store.data_mut().ports.get_mut(name)
    }

    /// Lines the cartridge logged since the last call.
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.store.data_mut().log)
    }
}

fn begin_call(store: &mut Store<Host>) {
    store.data_mut().call_started = Instant::now();
    store.set_epoch_deadline(1);
}

/// The last `cap` worlds, oldest first: push one every frame (or every few) and step back through them.
#[derive(Clone, Debug)]
pub struct Rewind {
    worlds: VecDeque<Vec<u8>>,
    cap: usize,
}
impl Rewind {
    pub fn new(cap: usize) -> Self {
        Rewind {
            worlds: VecDeque::new(),
            cap: cap.max(1),
        }
    }
    pub fn push(&mut self, world: Vec<u8>) {
        if self.worlds.len() == self.cap {
            self.worlds.pop_front();
        }
        self.worlds.push_back(world);
    }
    /// Take the newest world off, going back one step. None when there is nothing left.
    pub fn back(&mut self) -> Option<Vec<u8>> {
        self.worlds.pop_back()
    }
    pub fn len(&self) -> usize {
        self.worlds.len()
    }
    pub fn is_empty(&self) -> bool {
        self.worlds.is_empty()
    }
}
