// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! A stage plays one pane's cartridge, one frame for each request.
//!
//! The signed macOS app may not make memory executable, so a cartridge in its own process
//! is interpreted. A [`Stage`] started with a helper runs the cartridge in a child
//! `bboxy450-servitor --stage` instead: that process is signed to run machine code, so the
//! frame is computed by Cranelift and its draw list comes back over the child's stdio.
//!
//! **The helper is never trusted to answer.** It proves it can run machine code before it
//! says hello, every round trip has a time limit after which the helper is killed, and the
//! stage keeps the last cartridge the helper accepted with a recent copy of its world. When
//! there is no helper, or it fails, the stage plays that cartridge on from that world in
//! this process and says so in [`Stage::note`]. The helper ends when its stdin closes.
//!
//! On the wire a message is `u32 length, u8 kind, body`, as in [`crate::servitor`]:
//! HELLO carries the engine name. A trailing STEP_DELTA advertises support for
//! numbered replies. Plain STEP always gets the original full SHOWN.

#![allow(
    clippy::disallowed_methods,
    reason = "a stage starts, locks, waits on and reaps its helper on the cartridge worker, never a UI thread"
)]

use crate::{
    Cart, Draw, Error, Input, Limits, Look,
    servitor::{Cursor, put, read_message, write_message},
};
use std::{
    io::{self, BufReader, BufWriter, Read, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

const STEP: u8 = 32;
const HELLO: u8 = 48;
const SHOWN: u8 = 49;
const STEP_DELTA: u8 = 33;
const FULL: u8 = 50;
const PATCH: u8 = 51;

// One ordered pipe, one outstanding request. Both endpoints count replies from
// zero on this connection only. A load (even a rejected swap) forces a full base.
// Keep at most 4 MiB per endpoint and skip small frames where a scan buys little.
// Adapted from bboxy450-term servitor::delta. Keep origin and credit reuse:
// https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
#[derive(Default)]
struct Replies {
    serial: u64,
    base: Vec<u8>,
}

impl Replies {
    const CACHEABLE: std::ops::RangeInclusive<usize> = 1024..=4 << 20;

    fn encode(&mut self, body: Vec<u8>, load: bool) -> (u8, Vec<u8>) {
        let patch = if !load && !self.base.is_empty() && self.base.len() == body.len() {
            Some(crate::servitor::delta(&self.base, &body))
        } else {
            None
        };
        let (kind, mut bytes) = if !Self::CACHEABLE.contains(&body.len()) {
            self.base = Vec::new();
            (FULL, body)
        } else {
            self.base = body;
            self.base.shrink_to_fit();
            match patch {
                Some(bytes) if bytes.len() + 64 <= self.base.len() => (PATCH, bytes),
                _ => (FULL, self.base.clone()),
            }
        };
        bytes.extend(self.serial.to_le_bytes());
        self.serial += 1;
        (kind, bytes)
    }

    fn decode(&mut self, kind: u8, mut bytes: Vec<u8>, load: bool) -> io::Result<Answer> {
        let end = bytes
            .len()
            .checked_sub(8)
            .ok_or_else(|| refused("short stage serial"))?;
        if bytes[end..] != self.serial.to_le_bytes() {
            return Err(refused("out of order stage reply"));
        }
        bytes.truncate(end);
        let body = match kind {
            FULL => bytes,
            PATCH if !load && !self.base.is_empty() && bytes.len() < self.base.len() => {
                // This buffer is disposable. Stage keeps its last decoded checkpoint
                // separately and drops the entire helper on any error.
                let mut base = std::mem::take(&mut self.base);
                if !crate::servitor::apply(&mut base, &bytes) {
                    return Err(refused("invalid stage patch"));
                }
                base
            }
            _ => return Err(refused("unexpected stage reply")),
        };
        let answer = decode_answer(&body)?;
        self.base = if Self::CACHEABLE.contains(&body.len()) {
            body
        } else {
            Vec::new()
        };
        self.serial += 1;
        Ok(answer)
    }
}

/// The most draws one frame may hold, here or over the wire.
// Even if every draw is a Look (85 bytes), leave room in MAX_MESSAGE for
// the text, checkpoint and diagnostics.
pub const MAX_DRAWS: usize = 1 << 19;
/// The most text, in bytes, one frame's draws may carry over the wire.
pub(crate) const MAX_TEXT: usize = 4 << 20;
/// The most held keys a step carries.
const MAX_KEYS: usize = 1024;
/// The largest world the helper sends home as a checkpoint.
const MAX_WORLD: usize = 4 << 20;
/// How long the helper may take to say hello or to answer one step before it is killed.
/// A step is at most a load, an `init` and a frame, each within [`Limits::display_worker`].
pub const HELPER_LIMIT: Duration = Duration::from_secs(10);

/// What one step showed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// The frame's draw list; none when no cartridge could run.
    pub draws: Option<Vec<Draw>>,
    /// Logical size used to draw this frame, including any simulator override.
    pub size: [f32; 2],
    pub error: Option<String>,
    /// Nothing is running, or the cartridge trapped: stepping again changes nothing.
    pub stopped: bool,
}

/// The cartridge itself, in whichever process runs it.
#[derive(Default)]
struct Play {
    cart: Option<Cart>,
    size: [f32; 2],
    failure: Option<String>,
}

impl Play {
    /// `load` replaces the cartridge, keeping its world when the new code fits it. A
    /// replacement that fails to load or to draw its first frame leaves the old one playing.
    /// Also returns whether `load` was accepted.
    fn step(
        &mut self,
        load: Option<(&[u8], [f32; 2])>,
        dt: f32,
        mut input: Input,
    ) -> (Shown, bool) {
        // A pane may simulate another viewport without reloading code or changing
        // the accepted cartridge's own dimensions. Zero restores its declared size.
        let viewport = [input.w, input.h];
        let preview = viewport
            .iter()
            .all(|n| (1.0..=4096.0).contains(n))
            .then_some(viewport);
        let mut draws = None;
        let mut accepted = false;
        if let Some((wasm, size)) = load {
            let next = match &self.cart {
                Some(current) => current.replacement(wasm).map(|(next, _)| next),
                None => Cart::new(wasm, &[], Limits::display_worker()).and_then(|mut next| {
                    next.init()?;
                    Ok(next)
                }),
            };
            [input.w, input.h] = preview.unwrap_or(size);
            match next.and_then(|mut next| {
                let draws = next.frame(dt, &input)?.to_vec();
                Ok::<_, Error>((next, draws))
            }) {
                Ok((next, first)) => {
                    self.cart = Some(next);
                    self.size = size;
                    self.failure = None;
                    draws = Some(first);
                    accepted = true;
                }
                Err(error) => self.failure = Some(error.to_string()),
            }
        }
        let mut stopped = self.cart.is_none();
        if draws.is_none()
            && let Some(cart) = &mut self.cart
        {
            [input.w, input.h] = preview.unwrap_or(self.size);
            match cart.frame(dt, &input) {
                Ok(frame) => draws = Some(frame.to_vec()),
                Err(error) => {
                    self.failure = Some(error.to_string());
                    stopped = true;
                }
            }
        }
        let shown = Shown {
            draws,
            size: preview.unwrap_or(self.size),
            error: self.failure.clone(),
            stopped,
        };
        (shown, accepted)
    }

    /// Start `wasm` without drawing, from `world` when it fits and from `init()` otherwise.
    fn resume(&mut self, wasm: &[u8], size: [f32; 2], world: Option<&[u8]>) {
        let started = Cart::new(wasm, &[], Limits::display_worker()).and_then(|mut cart| {
            if !world.is_some_and(|world| cart.set_state(world)) {
                cart.init()?;
            }
            Ok(cart)
        });
        match started {
            Ok(cart) => (self.cart, self.size, self.failure) = (Some(cart), size, None),
            Err(error) => self.failure = Some(error.to_string()),
        }
    }

    /// The world, when the cartridge keeps one small enough to send home.
    fn world(&self) -> Option<Vec<u8>> {
        self.cart
            .as_ref()?
            .state_bytes()
            .filter(|b| b.len() <= MAX_WORLD)
            .map(<[u8]>::to_vec)
    }
}

/// The helper's answer to one step.
struct Answer {
    shown: Shown,
    accepted: bool,
    world: Option<Vec<u8>>,
}

/// One owner for the process, including when spawning the watchdog fails.
struct Reap(Child);

impl Drop for Reap {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[derive(Default)]
struct Watch {
    state: Mutex<WatchState>,
    changed: Condvar,
}

#[derive(Default)]
struct WatchState {
    deadline: Option<Instant>,
    cancelled: bool,
    finished: bool,
}

impl Watch {
    fn update(&self, change: impl FnOnce(&mut WatchState)) {
        change(&mut self.state.lock().expect("stage watch"));
        self.changed.notify_one();
    }

    fn cancelled(&self) -> bool {
        self.state.lock().expect("stage watch").cancelled
    }

    fn run(&self, _child: Reap) {
        let mut state = self.state.lock().expect("stage watch");
        while !state.cancelled && !state.finished {
            state = match state.deadline {
                None => self.changed.wait(state).expect("stage watch"),
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break;
                    }
                    self.changed
                        .wait_timeout(state, left)
                        .expect("stage watch")
                        .0
                }
            };
        }
        // Release the lock before Reap kills and waits. The pane never waits on the child.
        drop(state);
    }
}

/// Held by the pane. Dropping it interrupts startup or a blocked frame on the worker.
pub struct CloseStage(Arc<Watch>);

impl Drop for CloseStage {
    fn drop(&mut self) {
        self.0.update(|state| state.cancelled = true);
    }
}

struct Helper {
    replies: Option<Replies>,
    watcher: Option<std::thread::JoinHandle<()>>,
    to: BufWriter<ChildStdin>,
    from: BufReader<ChildStdout>,
    watch: Arc<Watch>,
    limit: Duration,
}

impl Helper {
    fn start(binary: &Path, limit: Duration, watch: Arc<Watch>) -> io::Result<(Self, String)> {
        let mut child = Command::new(binary)
            .arg("--stage")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let to = BufWriter::new(child.stdin.take().expect("piped stdin"));
        let from = BufReader::new(child.stdout.take().expect("piped stdout"));
        let child = Reap(child);
        let watching = watch.clone();
        let watcher = std::thread::Builder::new()
            .name("bboxy450-stage watch".into())
            .spawn(move || watching.run(child))?;
        let mut helper = Helper {
            replies: None,
            watcher: Some(watcher),
            to,
            from,
            watch,
            limit,
        };
        let engine = helper.within(|helper| match read_message(&mut helper.from)? {
            Some((HELLO, body)) => {
                let mut hello = Cursor(&body);
                let engine = hello.string()?;
                if hello.0 == [STEP_DELTA] {
                    helper.replies = Some(Replies::default());
                }
                Ok(engine)
            }
            _ => Err(refused("the helper did not say hello")),
        })?;
        Ok((helper, engine))
    }

    fn within<T>(&mut self, trip: impl FnOnce(&mut Self) -> io::Result<T>) -> io::Result<T> {
        let deadline = Instant::now() + self.limit;
        self.watch.update(|state| state.deadline = Some(deadline));
        let result = trip(self);
        self.watch.update(|state| state.deadline = None);
        result
    }

    fn step(
        &mut self,
        load: Option<(&[u8], [f32; 2])>,
        dt: f32,
        input: &Input,
    ) -> io::Result<Answer> {
        self.within(|helper| {
            let request = if helper.replies.is_some() {
                STEP_DELTA
            } else {
                STEP
            };
            write_message(&mut helper.to, (request, encode_step(load, dt, input)))?;
            helper.to.flush()?;
            match (read_message(&mut helper.from)?, &mut helper.replies) {
                (Some((kind, body)), Some(replies)) => replies.decode(kind, body, load.is_some()),
                (Some((SHOWN, body)), None) => decode_answer(&body),
                _ => Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the helper stopped",
                )),
            }
        })
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.watch.update(|state| state.finished = true);
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
    }
}

/// What the helper last accepted: enough to play on without it.
struct Kept {
    wasm: Vec<u8>,
    size: [f32; 2],
    world: Option<Vec<u8>>,
}

/// One pane's cartridge: in a helper process when one is given and works, else in this process.
#[derive(Default)]
pub struct Stage {
    watch: Arc<Watch>,
    helper: Option<Helper>,
    play: Play,
    attempted: Option<u64>,
    kept: Option<Kept>,
    /// Why the helper refused the newest revision, while an older one plays on.
    rejection: Option<String>,
    /// Where the cartridge runs and why, for the log: set when that is decided or changes.
    pub note: Option<String>,
}

impl Stage {
    /// Play in this process.
    pub fn new() -> Self {
        Self::default()
    }

    /// Play in `binary --stage`; in this process when it cannot start. Starts a process:
    /// call it on the worker that will step the stage.
    pub fn with_helper(binary: &Path) -> Self {
        Self::with_helper_within(binary, HELPER_LIMIT)
    }

    /// [`Stage::with_helper`] with another time limit for the helper's hello and each step.
    pub fn with_helper_within(binary: &Path, limit: Duration) -> Self {
        Self::new().start_helper(binary, limit)
    }

    /// Create the pane and worker ends before the worker starts its helper.
    pub fn for_pane() -> (CloseStage, Self) {
        let stage = Self::new();
        (CloseStage(stage.watch.clone()), stage)
    }

    pub fn start_helper(mut self, binary: &Path, limit: Duration) -> Self {
        if self.watch.cancelled() || self.helper.is_some() || self.attempted.is_some() {
            return self;
        }
        match Helper::start(binary, limit, self.watch.clone()) {
            Ok((helper, engine)) => {
                self.note = Some(format!(
                    "cartridge helper {} started: {engine}",
                    binary.display()
                ));
                self.helper = Some(helper);
            }
            Err(error) => {
                self.note = Some(format!(
                    "cartridge helper {} failed to start ({error}): playing in this process on {}",
                    binary.display(),
                    crate::engine_name()
                ));
            }
        }
        self
    }

    /// Whether the cartridge runs in the helper.
    pub fn in_helper(&self) -> bool {
        self.helper.is_some()
    }

    /// Step one frame. A new `revision` loads `wasm` at `size`, once; see [`Play::step`].
    /// Set both input dimensions to 1..=4096 to preview another logical viewport
    /// for this frame. Otherwise use the last accepted cartridge's declared size.
    /// A helper that fails or outlives its limit is dropped, and the last cartridge it
    /// accepted plays on in this process from the last world it sent.
    pub fn step(
        &mut self,
        revision: u64,
        wasm: &[u8],
        size: [f32; 2],
        dt: f32,
        input: Input,
    ) -> Shown {
        if self.watch.cancelled() {
            return Shown {
                stopped: true,
                ..Shown::default()
            };
        }
        if input.keys.len() > MAX_KEYS {
            return Shown {
                error: Some("more keys than a step carries".into()),
                ..Shown::default()
            };
        }
        let fresh = self.attempted != Some(revision);
        self.attempted = Some(revision);
        let load = fresh.then_some((wasm, size));
        let Some(helper) = &mut self.helper else {
            return self.play.step(load, dt, input).0;
        };
        match helper.step(load, dt, &input) {
            Ok(answer) => {
                if answer.accepted {
                    self.kept = Some(Kept {
                        wasm: wasm.to_vec(),
                        size,
                        world: answer.world,
                    });
                    self.rejection = None;
                } else {
                    if fresh {
                        self.rejection = answer.shown.error.clone();
                    }
                    if let (Some(world), Some(kept)) = (answer.world, &mut self.kept) {
                        kept.world = Some(world);
                    }
                }
                answer.shown
            }
            Err(error) => {
                self.helper = None;
                if self.watch.cancelled() {
                    return Shown {
                        stopped: true,
                        ..Shown::default()
                    };
                }
                self.note = Some(format!(
                    "cartridge helper failed ({error}): playing in this process on {}",
                    crate::engine_name()
                ));
                if let Some(kept) = self.kept.take() {
                    self.play
                        .resume(&kept.wasm, kept.size, kept.world.as_deref());
                }
                // A revision the helper never accepted is tried here only when it is new
                // or nothing else can play.
                let load = (fresh || self.play.cart.is_none()).then_some((wasm, size));
                if !fresh && self.play.cart.is_some() {
                    self.play.failure = self.rejection.take();
                }
                self.play.step(load, dt, input).0
            }
        }
    }
}

/// The helper's whole job: prove it can run cartridges, then answer each step until the
/// stream ends. It says hello only after [`crate::engine_ready`], so a helper that may not
/// run machine code never reaches a pane.
pub fn serve(mut from: impl Read, to: impl Write) -> io::Result<()> {
    crate::engine_ready().map_err(io::Error::other)?;
    let mut to = BufWriter::new(to);
    let mut hello = vec![];
    put(&mut hello, crate::engine_name().as_bytes());
    hello.push(STEP_DELTA);
    write_message(&mut to, (HELLO, hello))?;
    let mut replies = Replies::default();
    to.flush()?;
    let mut play = Play::default();
    while let Some((kind, body)) = read_message(&mut from)? {
        if kind != STEP && kind != STEP_DELTA {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unknown stage message",
            ));
        }
        let (load, dt, input) = decode_step(&body)?;
        let (shown, accepted) = play.step(
            load.as_ref().map(|(wasm, size)| (&wasm[..], *size)),
            dt,
            input,
        );
        // Publish state with the frame it produced. A lost reply cannot rewind a shown frame.
        let world = if shown.stopped { None } else { play.world() };
        let bytes = encode_answer(&Answer {
            shown,
            accepted,
            world,
        });
        let reply = if kind == STEP_DELTA {
            replies.encode(bytes, load.is_some())
        } else {
            replies = Replies::default();
            (SHOWN, bytes)
        };
        write_message(&mut to, reply)?;
        to.flush()?;
    }
    Ok(())
}

/// The requests that play `wasm` for `frames` frames at a fixed clock, as the helper reads
/// them: the same bytes into any body's `--stage` must give the same bytes out.
pub fn script(wasm: &[u8], size: [f32; 2], frames: u32) -> Vec<u8> {
    let mut out = vec![];
    let dt = 1. / 60.;
    for frame in 0..frames {
        let input = Input {
            t: f64::from(frame + 1) * f64::from(dt),
            ..Input::default()
        };
        let load = (frame == 0).then_some((wasm, size));
        write_message(&mut out, (STEP, encode_step(load, dt, &input)))
            .expect("a Vec takes any write");
    }
    out
}

fn floats(b: &mut Vec<u8>, values: &[f32]) {
    for v in values {
        b.extend(v.to_le_bytes());
    }
}

fn encode_step(load: Option<(&[u8], [f32; 2])>, dt: f32, input: &Input) -> Vec<u8> {
    let mut b = vec![u8::from(load.is_some())];
    let (wasm, size) = load.unwrap_or((&[], [0.; 2]));
    put(&mut b, wasm);
    floats(&mut b, &size);
    floats(&mut b, &[dt]);
    b.extend(input.t.to_le_bytes());
    floats(&mut b, &[input.w, input.h, input.x, input.y]);
    b.extend([u8::from(input.down), u8::from(input.tap)]);
    b.extend((input.keys.len() as u32).to_le_bytes());
    for key in &input.keys {
        b.extend(key.to_le_bytes());
    }
    b
}

type Step = (Option<(Vec<u8>, [f32; 2])>, f32, Input);

fn refused(why: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

fn decode_step(body: &[u8]) -> io::Result<Step> {
    let mut c = Cursor(body);
    let has_load = c.u8()? != 0;
    let wasm = c.bytes()?;
    let size = [c.f32()?, c.f32()?];
    let dt = c.f32()?;
    let mut input = Input {
        t: c.f64()?,
        w: c.f32()?,
        h: c.f32()?,
        x: c.f32()?,
        y: c.f32()?,
        down: c.u8()? != 0,
        tap: c.u8()? != 0,
        ..Input::default()
    };
    let keys = c.u32()? as usize;
    if keys > MAX_KEYS {
        return Err(refused("more keys than a step carries"));
    }
    for _ in 0..keys {
        input.keys.insert(c.u32()?);
    }
    if !c.0.is_empty() || (!has_load && !wasm.is_empty()) {
        return Err(refused("inconsistent stage step"));
    }
    Ok((has_load.then_some((wasm, size)), dt, input))
}

fn encode_answer(answer: &Answer) -> Vec<u8> {
    let shown = &answer.shown;
    let mut b = vec![u8::from(shown.draws.is_some())];
    let draws = shown.draws.as_deref().unwrap_or(&[]);
    b.reserve(draws.len() * 40);
    b.extend((draws.len() as u32).to_le_bytes());
    for draw in draws {
        match draw {
            Draw::Box {
                pos,
                size,
                rgb,
                glow,
                yaw,
            } => {
                b.push(0);
                floats(&mut b, pos);
                floats(&mut b, size);
                b.extend(rgb.to_le_bytes());
                floats(&mut b, &[*glow, *yaw]);
            }
            Draw::Light {
                pos,
                rgb,
                power,
                range,
                decay,
            } => {
                b.push(1);
                floats(&mut b, pos);
                b.extend(rgb.to_le_bytes());
                floats(&mut b, &[*power, *range, *decay]);
            }
            Draw::Look(look) => {
                b.push(2);
                floats(&mut b, &look.floats());
            }
            Draw::Rect {
                x,
                y,
                w,
                h,
                rgb,
                alpha,
            } => {
                b.push(3);
                floats(&mut b, &[*x, *y, *w, *h]);
                b.extend(rgb.to_le_bytes());
                floats(&mut b, &[*alpha]);
            }
            Draw::Text {
                x,
                y,
                text,
                size,
                rgb,
                alpha,
            } => {
                b.push(4);
                floats(&mut b, &[*x, *y, *size]);
                b.extend(rgb.to_le_bytes());
                floats(&mut b, &[*alpha]);
                put(&mut b, text.as_bytes());
            }
            Draw::Camera {
                target,
                yaw,
                pitch,
                dist,
                fov,
            } => {
                b.push(5);
                floats(&mut b, target);
                floats(&mut b, &[*yaw, *pitch, *dist, *fov]);
            }
            Draw::Sky { rgb } => {
                b.push(6);
                b.extend(rgb.to_le_bytes());
            }
        }
    }
    floats(&mut b, &shown.size);
    b.push(u8::from(shown.error.is_some()));
    put(&mut b, shown.error.as_deref().unwrap_or("").as_bytes());
    b.push(u8::from(shown.stopped));
    b.push(u8::from(answer.accepted));
    b.push(u8::from(answer.world.is_some()));
    put(&mut b, answer.world.as_deref().unwrap_or(&[]));
    b
}

fn decode_answer(body: &[u8]) -> io::Result<Answer> {
    let mut c = Cursor(body);
    let has_draws = c.u8()? != 0;
    let count = c.u32()? as usize;
    // Refused before allocating: more draws than a frame holds, or than the body can hold
    // (a draw is at least five bytes).
    if count > MAX_DRAWS || count > body.len() / 5 {
        return Err(refused("more draws than a frame holds"));
    }
    let mut draws = Vec::with_capacity(count);
    let mut text_left = MAX_TEXT;
    let three = |c: &mut Cursor<'_>| -> io::Result<[f32; 3]> { Ok([c.f32()?, c.f32()?, c.f32()?]) };
    for _ in 0..count {
        draws.push(match c.u8()? {
            0 => Draw::Box {
                pos: three(&mut c)?,
                size: three(&mut c)?,
                rgb: c.u32()?,
                glow: c.f32()?,
                yaw: c.f32()?,
            },
            1 => Draw::Light {
                pos: three(&mut c)?,
                rgb: c.u32()?,
                power: c.f32()?,
                range: c.f32()?,
                decay: c.f32()?,
            },
            2 => {
                let mut f = Look::default().floats();
                for v in &mut f {
                    *v = c.f32()?;
                }
                Draw::Look(Look::from_floats(f))
            }
            3 => Draw::Rect {
                x: c.f32()?,
                y: c.f32()?,
                w: c.f32()?,
                h: c.f32()?,
                rgb: c.u32()?,
                alpha: c.f32()?,
            },
            4 => {
                let (x, y, size, rgb, alpha) = (c.f32()?, c.f32()?, c.f32()?, c.u32()?, c.f32()?);
                let text = std::str::from_utf8(c.limited_bytes(text_left)?)
                    .map_err(|_| refused("invalid stage text"))?
                    .to_owned();
                text_left -= text.len();
                Draw::Text {
                    x,
                    y,
                    text,
                    size,
                    rgb,
                    alpha,
                }
            }
            5 => Draw::Camera {
                target: three(&mut c)?,
                yaw: c.f32()?,
                pitch: c.f32()?,
                dist: c.f32()?,
                fov: c.f32()?,
            },
            6 => Draw::Sky { rgb: c.u32()? },
            _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "unknown draw")),
        });
    }
    let size = [c.f32()?, c.f32()?];
    let has_error = c.u8()? != 0;
    let error = std::str::from_utf8(c.limited_bytes(MAX_TEXT)?)
        .map_err(|_| refused("invalid stage error"))?
        .to_owned();
    let shown = Shown {
        draws: has_draws.then_some(draws),
        size,
        error: has_error.then_some(error),
        stopped: c.u8()? != 0,
    };
    let accepted = c.u8()? != 0;
    let has_world = c.u8()? != 0;
    let world = c.limited_bytes(MAX_WORLD)?.to_vec();
    if !c.0.is_empty() || (!has_world && !world.is_empty()) || (!has_draws && count != 0) {
        return Err(refused("inconsistent stage answer"));
    }
    Ok(Answer {
        shown,
        accepted,
        world: has_world.then_some(world),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_draw_and_step_survives_the_wire() {
        let look = Look {
            lines: 180.,
            bloom: 0.5,
            sun_dir: [0.1, 0.9, -0.3],
            ..Look::default()
        };
        let shown = Shown {
            draws: Some(vec![
                Draw::Sky { rgb: 0x102030 },
                Draw::Camera {
                    target: [1., 2., 3.],
                    yaw: 0.5,
                    pitch: 0.25,
                    dist: 9.,
                    fov: 0.,
                },
                Draw::Look(look),
                Draw::Light {
                    pos: [4., 5., 6.],
                    rgb: 0xffeecc,
                    power: 2.,
                    range: 8.,
                    decay: 1.5,
                },
                Draw::Box {
                    pos: [1., 0., -1.],
                    size: [2., 3., 4.],
                    rgb: 0xabcdef,
                    glow: -1.,
                    yaw: 0.7,
                },
                Draw::Rect {
                    x: 1.,
                    y: 2.,
                    w: 3.,
                    h: 4.,
                    rgb: 7,
                    alpha: 0.5,
                },
                Draw::Text {
                    x: 9.,
                    y: 8.,
                    text: "héllo".into(),
                    size: 2.,
                    rgb: 0xffffff,
                    alpha: 1.,
                },
            ]),
            size: [960., 600.],
            error: Some("trapped".into()),
            stopped: true,
        };
        let answer = Answer {
            shown: shown.clone(),
            accepted: true,
            world: Some(vec![7; 9]),
        };
        let wire = encode_answer(&answer);
        let back = decode_answer(&wire).unwrap();
        assert_eq!(
            (back.shown, back.accepted, back.world),
            (shown, true, Some(vec![7; 9]))
        );
        let empty = Answer {
            shown: Shown::default(),
            accepted: false,
            world: None,
        };
        let back = decode_answer(&encode_answer(&empty)).unwrap();
        assert_eq!(
            (back.shown, back.accepted, back.world),
            (Shown::default(), false, None)
        );
        assert!(decode_answer(&wire[..wire.len() - 3]).is_err());

        let mut input = Input {
            t: 12.5,
            w: 1.,
            h: 2.,
            x: 3.,
            y: 4.,
            down: true,
            tap: true,
            ..Input::default()
        };
        input.keys.extend([13, 257]);
        let (load, dt, back) = decode_step(&encode_step(
            Some((&[1, 2, 3], [960., 600.])),
            0.016,
            &input,
        ))
        .unwrap();
        assert_eq!(load, Some((vec![1, 2, 3], [960., 600.])));
        assert_eq!((dt, &back), (0.016, &input));
        assert_eq!(
            decode_step(&encode_step(None, 0.5, &input)).unwrap().0,
            None
        );
    }

    #[test]
    fn numbered_replies_preserve_frames_and_checkpoints() {
        let (mut tx, mut rx) = (Replies::default(), Replies::default());
        let mut answer = Answer {
            shown: Shown {
                draws: Some(vec![Draw::Sky { rgb: 7 }]),
                ..Shown::default()
            },
            accepted: true,
            world: Some(vec![1; 4096]),
        };
        for (load, expected, len, fill) in [
            (true, FULL, 4096, 1),
            (false, PATCH, 4096, 1),
            (false, PATCH, 4096, 1),
            (true, FULL, 4096, 1),
            (false, FULL, 4096, 2),
            (false, FULL, 2048, 2),
            (false, FULL, 8, 2),
            (false, FULL, 8, 2),
        ] {
            answer.accepted = load;
            answer.world = Some(vec![fill; len]);
            answer.world.as_mut().unwrap()[0] = tx.serial as u8;
            answer.shown.size[0] += 1.;
            let raw = encode_answer(&answer);
            let (kind, bytes) = tx.encode(raw.clone(), load);
            assert_eq!(kind, expected);
            if kind == PATCH {
                assert!(bytes.len() < 64);
            }
            let restored = rx.decode(kind, bytes.clone(), load).unwrap();
            assert_eq!(encode_answer(&restored), raw);
            assert!(rx.decode(kind, bytes, load).is_err(), "duplicate");
        }
        assert!(tx.base.is_empty() && rx.base.is_empty());
    }

    #[test]
    fn patches_require_an_intact_base_on_the_same_connection() {
        let empty = 0_u64.to_le_bytes().to_vec();
        assert!(
            Replies::default()
                .decode(PATCH, empty.clone(), false)
                .is_err()
        );
        let mut rx = Replies {
            serial: 0,
            base: vec![0; 1024],
        };
        assert!(rx.decode(PATCH, empty.clone(), true).is_err());
        assert!(rx.decode(PATCH, vec![0; 7], false).is_err());
        let mut broken = vec![0, 0, 0, 0, 1, 0, 0, 0, 42, 1];
        broken.extend(empty);
        assert!(rx.decode(PATCH, broken, false).is_err());
        assert_eq!(rx.serial, 0);
        assert!(rx.base.is_empty(), "never reuse a partially patched buffer");
    }

    #[test]
    fn counts_a_frame_cannot_hold_are_refused_before_allocating() {
        // 2^32 - 1 draws in a five-byte body.
        assert!(decode_answer(&[1, 255, 255, 255, 255]).is_err());
        // More draws than a frame holds, in a body long enough to hold them.
        let mut many = vec![1];
        many.extend(((MAX_DRAWS + 1) as u32).to_le_bytes());
        many.resize(5 + (MAX_DRAWS + 1) * 5, 6);
        assert!(decode_answer(&many).is_err());
        // More keys than a step carries.
        let mut step = encode_step(None, 0., &Input::default());
        let at = step.len() - 4;
        step[at..].copy_from_slice(&((MAX_KEYS + 1) as u32).to_le_bytes());
        assert!(decode_step(&step).is_err());
        // The length is checked before copying even if the payload is truncated.
        let long = ((MAX_TEXT + 1) as u32).to_le_bytes();
        assert_eq!(
            Cursor(&long)
                .limited_bytes(MAX_TEXT)
                .unwrap_err()
                .to_string(),
            "field too large"
        );
    }

    #[test]
    fn this_build_can_run_a_cartridge() {
        crate::engine_ready().unwrap();
    }
}
