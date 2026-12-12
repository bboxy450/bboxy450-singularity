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
//! the helper sends [`HELLO`] once with its engine's name, then one [`SHOWN`] for each [`STEP`].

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

/// The most draws one frame may hold, here or over the wire.
pub const MAX_DRAWS: usize = 1 << 20;
/// The most text, in bytes, one frame's draws may carry over the wire.
const MAX_TEXT: usize = 4 << 20;
/// The most held keys a step carries.
const MAX_KEYS: usize = 1024;
/// The largest world the helper sends home as a checkpoint.
const MAX_WORLD: usize = 4 << 20;
/// The helper sends its world home on every accepted load and then every this many steps.
const CHECKPOINT_STEPS: u64 = 60;
/// How long the helper may take to say hello or to answer one step before it is killed.
/// A step is at most a load, an `init` and a frame, each within [`Limits::display_worker`].
pub const HELPER_LIMIT: Duration = Duration::from_secs(10);

/// What one step showed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// The frame's draw list; none when no cartridge could run.
    pub draws: Option<Vec<Draw>>,
    /// The size the running cartridge was loaded at.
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
            [input.w, input.h] = size;
            match next.and_then(|mut next| {
                let draws = bounded(next.frame(dt, &input)?)?;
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
            [input.w, input.h] = self.size;
            match cart.frame(dt, &input).and_then(bounded) {
                Ok(frame) => draws = Some(frame),
                Err(error) => {
                    self.failure = Some(error.to_string());
                    stopped = true;
                }
            }
        }
        let shown = Shown {
            draws,
            size: self.size,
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
            .state()
            .filter(|world| world.len() <= MAX_WORLD)
    }
}

fn bounded(draws: &[Draw]) -> Result<Vec<Draw>, Error> {
    if draws.len() > MAX_DRAWS {
        return Err(Error::Load(format!(
            "a frame of {} draws is more than the {MAX_DRAWS} a stage shows",
            draws.len()
        )));
    }
    Ok(draws.to_vec())
}

/// The helper's answer to one step.
struct Answer {
    shown: Shown,
    accepted: bool,
    world: Option<Vec<u8>>,
}

/// Kills the helper when a round trip outlives its limit, which ends a blocked read or write.
struct Watch {
    /// The deadline of the round trip under way, and whether the helper is gone.
    state: Mutex<(Option<Instant>, bool)>,
    changed: Condvar,
}

struct Helper {
    child: Arc<Mutex<Child>>,
    to: BufWriter<ChildStdin>,
    from: BufReader<ChildStdout>,
    watch: Arc<Watch>,
    limit: Duration,
}

impl Helper {
    fn start(binary: &Path, limit: Duration) -> io::Result<(Self, String)> {
        let mut child = Command::new(binary)
            .arg("--stage")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let to = BufWriter::new(child.stdin.take().expect("piped stdin"));
        let from = BufReader::new(child.stdout.take().expect("piped stdout"));
        let child = Arc::new(Mutex::new(child));
        let watch = Arc::new(Watch {
            state: Mutex::new((None, false)),
            changed: Condvar::new(),
        });
        let (watched, watching) = (child.clone(), watch.clone());
        std::thread::Builder::new()
            .name("bboxy450-stage watch".into())
            .spawn(move || {
                let mut state = watching.state.lock().expect("stage watch");
                while !state.1 {
                    state = match state.0 {
                        None => watching.changed.wait(state).expect("stage watch"),
                        Some(deadline) => match deadline.checked_duration_since(Instant::now()) {
                            Some(left) if !left.is_zero() => {
                                watching
                                    .changed
                                    .wait_timeout(state, left)
                                    .expect("stage watch")
                                    .0
                            }
                            _ => {
                                let _ = watched.lock().expect("stage helper").kill();
                                state.0 = None;
                                state
                            }
                        },
                    };
                }
            })?;
        let mut helper = Helper {
            child,
            to,
            from,
            watch,
            limit,
        };
        let engine = helper.within(|helper| match read_message(&mut helper.from)? {
            Some((HELLO, body)) => Cursor(&body).string(),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the helper did not say hello",
            )),
        })?;
        Ok((helper, engine))
    }

    /// Run one round trip under the time limit.
    fn within<T>(&mut self, trip: impl FnOnce(&mut Self) -> io::Result<T>) -> io::Result<T> {
        let watch = self.watch.clone();
        let deadline = |at| {
            watch.state.lock().expect("stage watch").0 = at;
            watch.changed.notify_one();
        };
        deadline(Some(Instant::now() + self.limit));
        let result = trip(self);
        deadline(None);
        result
    }

    fn step(
        &mut self,
        load: Option<(&[u8], [f32; 2])>,
        dt: f32,
        input: &Input,
    ) -> io::Result<Answer> {
        self.within(|helper| {
            write_message(&mut helper.to, (STEP, encode_step(load, dt, input)))?;
            helper.to.flush()?;
            match read_message(&mut helper.from)? {
                Some((SHOWN, body)) => decode_answer(&body),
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
        self.watch.state.lock().expect("stage watch").1 = true;
        self.watch.changed.notify_one();
        let mut child = self.child.lock().expect("stage helper");
        let _ = child.kill();
        let _ = child.wait();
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
        let mut stage = Self::default();
        match Helper::start(binary, limit) {
            Ok((helper, engine)) => {
                stage.note = Some(format!(
                    "cartridge helper {} started: {engine}",
                    binary.display()
                ));
                stage.helper = Some(helper);
            }
            Err(error) => {
                stage.note = Some(format!(
                    "cartridge helper {} failed to start ({error}): playing in this process on {}",
                    binary.display(),
                    crate::engine_name()
                ));
            }
        }
        stage
    }

    /// Whether the cartridge runs in the helper.
    pub fn in_helper(&self) -> bool {
        self.helper.is_some()
    }

    /// Step one frame. A new `revision` loads `wasm` at `size`, once; see [`Play::step`].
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
                let mut shown = self.play.step(load, dt, input).0;
                if !fresh && shown.error.is_none() {
                    shown.error = self.rejection.clone();
                }
                shown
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
    write_message(&mut to, (HELLO, hello))?;
    to.flush()?;
    let mut play = Play::default();
    let mut steps = 0u64;
    while let Some((kind, body)) = read_message(&mut from)? {
        if kind != STEP {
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
        steps += 1;
        let world = (accepted || steps.is_multiple_of(CHECKPOINT_STEPS))
            .then(|| play.world())
            .flatten();
        write_message(
            &mut to,
            (
                SHOWN,
                encode_answer(&Answer {
                    shown,
                    accepted,
                    world,
                }),
            ),
        )?;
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
                let text = c.string()?;
                text_left = text_left
                    .checked_sub(text.len())
                    .ok_or_else(|| refused("more text than a frame holds"))?;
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
    let error = c.string()?;
    let shown = Shown {
        draws: has_draws.then_some(draws),
        size,
        error: has_error.then_some(error),
        stopped: c.u8()? != 0,
    };
    let accepted = c.u8()? != 0;
    let has_world = c.u8()? != 0;
    let world = c.bytes()?;
    if world.len() > MAX_WORLD {
        return Err(refused("a larger world than a checkpoint holds"));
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
        assert!(bounded(&vec![Draw::Sky { rgb: 0 }; MAX_DRAWS + 1]).is_err());
    }

    #[test]
    fn this_build_can_run_a_cartridge() {
        crate::engine_ready().unwrap();
    }
}
