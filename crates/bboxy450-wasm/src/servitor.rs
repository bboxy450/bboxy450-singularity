// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! A servitor is a cartridge with one named job that keeps working after its maker leaves.
//! This module runs one somewhere else and shows it at home.
//!
//! The machine that runs it is a [`Body`]: it steps the cartridge whether or not anyone
//! watches. Home holds the same artifact as a [`Replica`]. The body sends its **world**
//! (the state bytes, as changes since the last one it sent), never its picture; the replica
//! takes the world and draws it with the renderer home already has.
//!
//! | direction | message | meaning |
//! |---|---|---|
//! | home → body | [`ToBody::Load`] | run this artifact as this generation, from `init()` or from a world |
//! | home → body | [`ToBody::Input`] | pointer, size and keys; the body owns the clock |
//! | home → body | [`ToBody::Watch`] | credit: send this many more worlds. None left is headless |
//! | home → body | [`ToBody::Take`] | send the whole world now (to keep it, or to move it) |
//! | home → body | [`ToBody::Stop`] | dismiss the servitor |
//! | body → home | [`ToHome::Loaded`], [`ToHome::Failed`] | the load's outcome; a trap later |
//! | body → home | [`ToHome::World`] | the world at a tick, whole or as changes |
//! | body → home | [`ToHome::Taken`] | the whole world, answering `Take` |
//! | body → home | [`ToHome::Log`] | a line the cartridge logged |
//!
//! **A world has one writer.** Every load carries a generation. A body refuses a load that
//! is not newer than what it runs, and a replica ignores a world from another generation,
//! so an old body that is still computing changes nothing at home. Moving a servitor is
//! `Take` from one body and `Load` with that world, one generation up, on another.
//!
//! On the wire a message is `u32 length, u8 kind, body`, little-endian, over any byte
//! stream: a child's stdio, `ssh host bboxy450-servitor`, a TCP socket ([`serve`], [`Link`]).

use crate::{Cart, Draw, Error, Input, Limits};
use std::{
    io::{self, Read, Write},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

/// The largest message either side accepts: a cartridge or a whole world.
pub const MAX_MESSAGE: usize = 64 << 20;

/// Home to the machine running the servitor.
#[derive(Clone, Debug, PartialEq)]
pub enum ToBody {
    Load {
        generation: u64,
        wasm: Vec<u8>,
        /// Continue from this world instead of running `init()`.
        world: Option<Vec<u8>>,
    },
    Input(Input),
    Watch(u32),
    Take,
    Stop,
}

/// The machine running the servitor to home.
#[derive(Clone, Debug, PartialEq)]
pub enum ToHome {
    /// `state_size` 0: the cartridge keeps no world, so it runs but cannot be watched or moved.
    Loaded { generation: u64, state_size: u32 },
    Failed { generation: u64, error: String },
    World {
        generation: u64,
        tick: u64,
        t: f64,
        /// The whole world; otherwise [`delta`] against the last world this body sent.
        full: bool,
        bytes: Vec<u8>,
    },
    Taken {
        generation: u64,
        tick: u64,
        t: f64,
        world: Vec<u8>,
    },
    Log(String),
}

/// What changed from `old` to `new` (equal lengths): runs of `u32 skip, u32 len, bytes`.
/// Short gaps between changes are sent as changes, so a run costs its 8-byte header once.
pub fn delta(old: &[u8], new: &[u8]) -> Vec<u8> {
    const GAP: usize = 8;
    let mut out = vec![];
    let (mut at, mut done) = (0, 0);
    while at < new.len() {
        if old[at] == new[at] {
            at += 1;
            continue;
        }
        let (start, mut end, mut same) = (at, at + 1, 0);
        at += 1;
        while at < new.len() && same < GAP {
            if old[at] == new[at] {
                same += 1;
            } else {
                same = 0;
                end = at + 1;
            }
            at += 1;
        }
        out.extend(((start - done) as u32).to_le_bytes());
        out.extend(((end - start) as u32).to_le_bytes());
        out.extend(&new[start..end]);
        done = end;
        at = end;
    }
    out
}

/// Apply a [`delta`] to the world it was made against. False (world untouched past the
/// broken run) if it does not fit.
pub fn apply(world: &mut [u8], mut delta: &[u8]) -> bool {
    let mut at = 0usize;
    while !delta.is_empty() {
        let Some((skip, len)) = delta.get(..8).map(|h| {
            (
                u32::from_le_bytes(h[..4].try_into().unwrap()) as usize,
                u32::from_le_bytes(h[4..].try_into().unwrap()) as usize,
            )
        }) else {
            return false;
        };
        let start = at.saturating_add(skip);
        let (Some(bytes), Some(end)) = (delta.get(8..8 + len), start.checked_add(len)) else {
            return false;
        };
        let Some(target) = world.get_mut(start..end) else {
            return false;
        };
        target.copy_from_slice(bytes);
        at = end;
        delta = &delta[8 + len..];
    }
    true
}

struct Run {
    cart: Cart,
    generation: u64,
    tick: u64,
    t: f64,
    /// The last world sent to the current watcher: what the next delta is made against.
    sent: Option<Vec<u8>>,
}

/// The machine side: one servitor, stepped by [`Body::tick`], told what to do by [`Body::handle`].
/// It owns no thread and no socket, so a process, a test and a bootable image drive it alike.
#[derive(Default)]
pub struct Body {
    run: Option<Run>,
    /// The newest generation ever loaded here; a load must be newer.
    generation: u64,
    credit: u32,
    input: Input,
}

impl Body {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a servitor is running here.
    pub fn running(&self) -> bool {
        self.run.is_some()
    }

    /// Act on one message. False after `Stop`: the servitor is dismissed.
    pub fn handle(&mut self, message: ToBody, out: &mut Vec<ToHome>) -> bool {
        match message {
            ToBody::Load {
                generation,
                wasm,
                world,
            } => {
                let fail = |error: String| ToHome::Failed { generation, error };
                if generation <= self.generation {
                    out.push(fail(format!(
                        "stale generation {generation}: this body has run {}",
                        self.generation
                    )));
                    return true;
                }
                let loaded = Cart::new(&wasm, &[], Limits::default()).and_then(|mut cart| {
                    match &world {
                        Some(bytes) if !cart.set_state(bytes) => {
                            return Err(Error::Load("the world does not fit this code".into()));
                        }
                        Some(_) => {}
                        None => cart.init()?,
                    }
                    Ok(cart)
                });
                match loaded {
                    Ok(cart) => {
                        let state_size = cart.state().map_or(0, |s| s.len() as u32);
                        self.generation = generation;
                        self.run = Some(Run {
                            cart,
                            generation,
                            tick: 0,
                            t: 0.,
                            sent: None,
                        });
                        out.push(ToHome::Loaded {
                            generation,
                            state_size,
                        });
                    }
                    Err(error) => out.push(fail(error.to_string())),
                }
            }
            ToBody::Input(input) => {
                let tap = self.input.tap | input.tap;
                self.input = input;
                self.input.tap = tap;
            }
            ToBody::Watch(credit) => self.credit = credit,
            ToBody::Take => {
                if let Some(run) = &self.run
                    && let Some(world) = run.cart.state()
                {
                    out.push(ToHome::Taken {
                        generation: run.generation,
                        tick: run.tick,
                        t: run.t,
                        world,
                    });
                }
            }
            ToBody::Stop => {
                self.run = None;
                return false;
            }
        }
        true
    }

    /// Run one frame. With watch credit left, also send the world. A trap stops the servitor.
    pub fn tick(&mut self, dt: f32, out: &mut Vec<ToHome>) {
        let Some(run) = &mut self.run else { return };
        run.t += f64::from(dt);
        run.tick += 1;
        self.input.t = run.t;
        let result = run.cart.frame(dt, &self.input).map(|_| ());
        self.input.tap = false;
        out.extend(run.cart.take_log().into_iter().map(ToHome::Log));
        if let Err(error) = result {
            out.push(ToHome::Failed {
                generation: run.generation,
                error: error.to_string(),
            });
            self.run = None;
            return;
        }
        if self.credit == 0 {
            return;
        }
        let Some(world) = run.cart.state() else { return };
        self.credit -= 1;
        let (full, bytes) = match &run.sent {
            Some(sent) => (false, delta(sent, &world)),
            None => (true, world.clone()),
        };
        out.push(ToHome::World {
            generation: run.generation,
            tick: run.tick,
            t: run.t,
            full,
            bytes,
        });
        run.sent = Some(world);
    }

    /// The watcher left: the servitor keeps running, headless, and the next watcher gets a whole world.
    pub fn detach(&mut self) {
        self.credit = 0;
        self.input = Input::default();
        if let Some(run) = &mut self.run {
            run.sent = None;
        }
    }
}

/// The home side: the same artifact, fed worlds instead of time. It draws what the body computed.
pub struct Replica {
    cart: Cart,
    generation: u64,
    world: Option<Vec<u8>>,
    t: f64,
    /// The body's tick of the world held.
    pub tick: u64,
    /// Lines the servitor logged, oldest first; the caller drains them.
    pub log: Vec<String>,
    /// Why the servitor stopped, if it did.
    pub failed: Option<String>,
}

impl Replica {
    /// A replica of `wasm` that listens only to `generation`.
    pub fn new(wasm: &[u8], generation: u64) -> Result<Self, Error> {
        let mut cart = Cart::new(wasm, &[], Limits::default())?;
        cart.init()?;
        Ok(Replica {
            cart,
            generation,
            world: None,
            t: 0.,
            tick: 0,
            log: vec![],
            failed: None,
        })
    }

    /// Take one message from the body. False if it was ignored: another generation's, a change
    /// with no world to change, or one that does not fit.
    pub fn receive(&mut self, message: ToHome) -> bool {
        match message {
            ToHome::Log(line) => self.log.push(line),
            ToHome::Loaded { generation, .. } => return generation == self.generation,
            ToHome::Failed { generation, error } => {
                if generation != self.generation {
                    return false;
                }
                self.failed = Some(error);
            }
            ToHome::World {
                generation,
                tick,
                t,
                full,
                bytes,
            } => {
                if generation != self.generation {
                    return false;
                }
                if full {
                    self.world = Some(bytes);
                } else if !self.world.as_mut().is_some_and(|w| apply(w, &bytes)) {
                    return false;
                }
                (self.tick, self.t) = (tick, t);
            }
            ToHome::Taken {
                generation,
                tick,
                t,
                world,
            } => {
                if generation != self.generation {
                    return false;
                }
                self.world = Some(world);
                (self.tick, self.t) = (tick, t);
            }
        }
        true
    }

    /// The world held: what the body computed at [`Replica::tick`].
    pub fn world(&self) -> Option<&[u8]> {
        self.world.as_deref()
    }

    /// Draw the world held, with the viewer's own pointer and size. No time passes here.
    pub fn frame(&mut self, input: &Input) -> Result<&[Draw], Error> {
        if let Some(world) = &self.world
            && !self.cart.set_state(world)
        {
            return Err(Error::Load("the world does not fit this code".into()));
        }
        let mut input = input.clone();
        input.t = self.t;
        self.cart.frame(0., &input)
    }
}

pub(crate) fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend((bytes.len() as u32).to_le_bytes());
    out.extend(bytes);
}

pub(crate) struct Cursor<'a>(pub(crate) &'a [u8]);
impl<'a> Cursor<'a> {
    pub(crate) fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        if self.0.len() < n {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "short message"));
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }
    pub(crate) fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub(crate) fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub(crate) fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    pub(crate) fn f32(&mut self) -> io::Result<f32> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub(crate) fn f64(&mut self) -> io::Result<f64> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    pub(crate) fn limited_bytes(&mut self, limit: usize) -> io::Result<&'a [u8]> {
        let n = self.u32()? as usize;
        if n > limit {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "field too large"));
        }
        self.take(n)
    }
    pub(crate) fn bytes(&mut self) -> io::Result<Vec<u8>> {
        Ok(self.limited_bytes(MAX_MESSAGE)?.to_vec())
    }
    pub(crate) fn string(&mut self) -> io::Result<String> {
        Ok(String::from_utf8_lossy(&self.bytes()?).into_owned())
    }
}

fn unknown(kind: u8) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("unknown message kind {kind}"))
}

impl ToBody {
    fn encode(&self) -> (u8, Vec<u8>) {
        let mut b = vec![];
        let kind = match self {
            ToBody::Load {
                generation,
                wasm,
                world,
            } => {
                b.extend(generation.to_le_bytes());
                put(&mut b, wasm);
                b.push(u8::from(world.is_some()));
                put(&mut b, world.as_deref().unwrap_or(&[]));
                1
            }
            ToBody::Input(i) => {
                for v in [i.w, i.h, i.x, i.y] {
                    b.extend(v.to_le_bytes());
                }
                b.extend([u8::from(i.down), u8::from(i.tap)]);
                b.extend((i.keys.len() as u32).to_le_bytes());
                for key in &i.keys {
                    b.extend(key.to_le_bytes());
                }
                2
            }
            ToBody::Watch(credit) => {
                b.extend(credit.to_le_bytes());
                3
            }
            ToBody::Take => 4,
            ToBody::Stop => 5,
        };
        (kind, b)
    }

    fn decode(kind: u8, body: &[u8]) -> io::Result<Self> {
        let mut c = Cursor(body);
        Ok(match kind {
            1 => {
                let generation = c.u64()?;
                let wasm = c.bytes()?;
                let has_world = c.u8()? != 0;
                let world = c.bytes()?;
                ToBody::Load {
                    generation,
                    wasm,
                    world: has_world.then_some(world),
                }
            }
            2 => {
                let mut input = Input {
                    w: c.f32()?,
                    h: c.f32()?,
                    x: c.f32()?,
                    y: c.f32()?,
                    down: c.u8()? != 0,
                    tap: c.u8()? != 0,
                    ..Input::default()
                };
                for _ in 0..c.u32()? {
                    input.keys.insert(c.u32()?);
                }
                ToBody::Input(input)
            }
            3 => ToBody::Watch(c.u32()?),
            4 => ToBody::Take,
            5 => ToBody::Stop,
            other => return Err(unknown(other)),
        })
    }
}

impl ToHome {
    fn encode(&self) -> (u8, Vec<u8>) {
        let mut b = vec![];
        let kind = match self {
            ToHome::Loaded {
                generation,
                state_size,
            } => {
                b.extend(generation.to_le_bytes());
                b.extend(state_size.to_le_bytes());
                16
            }
            ToHome::Failed { generation, error } => {
                b.extend(generation.to_le_bytes());
                put(&mut b, error.as_bytes());
                17
            }
            ToHome::World {
                generation,
                tick,
                t,
                full,
                bytes,
            } => {
                b.extend(generation.to_le_bytes());
                b.extend(tick.to_le_bytes());
                b.extend(t.to_le_bytes());
                b.push(u8::from(*full));
                put(&mut b, bytes);
                18
            }
            ToHome::Taken {
                generation,
                tick,
                t,
                world,
            } => {
                b.extend(generation.to_le_bytes());
                b.extend(tick.to_le_bytes());
                b.extend(t.to_le_bytes());
                put(&mut b, world);
                19
            }
            ToHome::Log(line) => {
                put(&mut b, line.as_bytes());
                20
            }
        };
        (kind, b)
    }

    fn decode(kind: u8, body: &[u8]) -> io::Result<Self> {
        let mut c = Cursor(body);
        Ok(match kind {
            16 => ToHome::Loaded {
                generation: c.u64()?,
                state_size: c.u32()?,
            },
            17 => ToHome::Failed {
                generation: c.u64()?,
                error: c.string()?,
            },
            18 => ToHome::World {
                generation: c.u64()?,
                tick: c.u64()?,
                t: c.f64()?,
                full: c.u8()? != 0,
                bytes: c.bytes()?,
            },
            19 => ToHome::Taken {
                generation: c.u64()?,
                tick: c.u64()?,
                t: c.f64()?,
                world: c.bytes()?,
            },
            20 => ToHome::Log(c.string()?),
            other => return Err(unknown(other)),
        })
    }
}

pub(crate) fn write_message(to: &mut impl Write, (kind, body): (u8, Vec<u8>)) -> io::Result<()> {
    if body.len() > MAX_MESSAGE {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too large"));
    }
    to.write_all(&(body.len() as u32).to_le_bytes())?;
    to.write_all(&[kind])?;
    to.write_all(&body)
}

/// One message off the stream; `None` at a clean end.
pub(crate) fn read_message(from: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0u8; 5];
    match from.read_exact(&mut head) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_le_bytes(head[..4].try_into().unwrap()) as usize;
    if len > MAX_MESSAGE {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too large"));
    }
    let mut body = vec![0; len];
    from.read_exact(&mut body)?;
    Ok(Some((head[4], body)))
}

/// Decode a stream on its own thread, so the frame loop never waits on a read.
fn reader<T: Send + 'static>(
    mut from: impl Read + Send + 'static,
    decode: fn(u8, &[u8]) -> io::Result<T>,
) -> Receiver<T> {
    let (send, receive) = mpsc::channel();
    std::thread::Builder::new()
        .name("bboxy450-servitor link".into())
        .spawn(move || {
            while let Ok(Some((kind, body))) = read_message(&mut from) {
                let Ok(message) = decode(kind, &body) else { break };
                if send.send(message).is_err() {
                    break;
                }
            }
        })
        .expect("spawn link reader");
    receive
}

/// How a connection to a body ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// Home dismissed the servitor.
    Stopped,
    /// The link closed. The servitor is still running, headless.
    Detached,
}

const CADENCE: Duration = Duration::from_micros(16_667);

/// Sleep out the rest of a frame and return the time since the previous one, at most three frames.
fn pace(previous: &mut Option<Instant>) -> f32 {
    if let Some(at) = *previous {
        // The servitor's own frame loop, never a UI thread.
        #[allow(clippy::disallowed_methods)]
        std::thread::sleep(CADENCE.saturating_sub(at.elapsed()));
    }
    let now = Instant::now();
    let dt = previous.map_or(CADENCE, |at| now.duration_since(at).min(CADENCE * 3));
    *previous = Some(now);
    dt.as_secs_f32()
}

/// Step `body` at 60 Hz with nobody connected, until `until` says stop.
pub fn headless(body: &mut Body, mut until: impl FnMut() -> bool) {
    let mut previous = None;
    let mut out = vec![];
    while !until() {
        let dt = pace(&mut previous);
        body.tick(dt, &mut out);
        out.clear();
    }
}

/// Run `body` at 60 Hz for one connection: messages in from `from`, worlds out to `to`.
pub fn serve(body: &mut Body, from: impl Read + Send + 'static, mut to: impl Write) -> End {
    let messages = reader(from, ToBody::decode);
    let mut previous = None;
    let mut out = vec![];
    loop {
        let mut open = true;
        loop {
            match messages.try_recv() {
                Ok(message) => {
                    if !body.handle(message, &mut out) {
                        return End::Stopped;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    open = false;
                    break;
                }
            }
        }
        body.tick(pace(&mut previous), &mut out);
        let sent = out
            .drain(..)
            .try_for_each(|message| write_message(&mut to, message.encode()))
            .and_then(|()| to.flush());
        if !open || sent.is_err() {
            body.detach();
            return End::Detached;
        }
    }
}

/// Home's end of a connection to a body.
pub struct Link<W: Write> {
    to: W,
    from: Receiver<ToHome>,
}

impl<W: Write> Link<W> {
    /// Over any byte stream: a child's stdout and stdin, or the two halves of a socket.
    pub fn new(from: impl Read + Send + 'static, to: W) -> Self {
        Link {
            to,
            from: reader(from, ToHome::decode),
        }
    }

    pub fn send(&mut self, message: &ToBody) -> io::Result<()> {
        write_message(&mut self.to, message.encode())?;
        self.to.flush()
    }

    /// The next message already here, if any. It never waits: a frame loop calls it each frame.
    pub fn poll(&mut self) -> Option<ToHome> {
        self.from.try_recv().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delta_carries_exactly_the_change() {
        let old: Vec<u8> = (0..200u32).map(|i| i as u8).collect();
        let mut new = old.clone();
        for at in [0, 3, 40, 41, 60, 199] {
            new[at] ^= 0xff;
        }
        let d = delta(&old, &new);
        assert!(d.len() < 60, "{} bytes for six changed bytes", d.len());
        let mut world = old.clone();
        assert!(apply(&mut world, &d));
        assert_eq!(world, new);
        assert!(delta(&new, &new).is_empty());
        assert!(!apply(&mut world[..10], &d), "a change past the end is refused");
        assert!(!apply(&mut world, &d[..d.len() - 1]), "a cut change is refused");
    }

    #[test]
    fn every_message_survives_the_wire() {
        let mut input = Input {
            w: 960.,
            h: 600.,
            x: 4.5,
            y: -1.,
            down: true,
            tap: true,
            ..Input::default()
        };
        input.keys.extend([13, 257]);
        for message in [
            ToBody::Load {
                generation: 7,
                wasm: vec![1, 2, 3],
                world: None,
            },
            ToBody::Load {
                generation: 8,
                wasm: vec![],
                world: Some(vec![9; 5]),
            },
            ToBody::Input(input),
            ToBody::Watch(3),
            ToBody::Take,
            ToBody::Stop,
        ] {
            let (kind, body) = message.encode();
            assert_eq!(ToBody::decode(kind, &body).unwrap(), message);
        }
        for message in [
            ToHome::Loaded {
                generation: 7,
                state_size: 8,
            },
            ToHome::Failed {
                generation: 7,
                error: "trapped".into(),
            },
            ToHome::World {
                generation: 7,
                tick: 2,
                t: 0.5,
                full: false,
                bytes: vec![0, 1],
            },
            ToHome::Taken {
                generation: 7,
                tick: 2,
                t: 0.5,
                world: vec![4; 8],
            },
            ToHome::Log("hello".into()),
        ] {
            let (kind, body) = message.encode();
            assert_eq!(ToHome::decode(kind, &body).unwrap(), message);
        }
        assert!(ToBody::decode(99, &[]).is_err());
        assert!(ToHome::decode(18, &[1, 2]).is_err());
    }
}
