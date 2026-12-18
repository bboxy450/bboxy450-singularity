// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use super::{DrawList, Frame, HarnessView, Identity, Rect, c, hit, ui};
use std::sync::mpsc::{self, Receiver, Sender};
use ui::modules::composer::{Regions, voice::Meter};

#[derive(Default)]
pub(super) struct Voice {
    active: Option<Session>,
    meter: Meter,
}
struct Session {
    owner: Identity,
    stop: Option<Sender<()>>,
    events: Receiver<Event>,
}
enum Event {
    Level(f32),
    Done(Result<String, String>),
}
fn slot(frame: &Frame) -> Option<Rect> {
    Regions::new(frame.layout.as_ref()?).ok()?.mic
}
impl Voice {
    pub(super) fn active(&self) -> bool {
        self.active.is_some()
    }
    pub(super) fn paint(&self, frame: &Frame, rect: Rect) -> Vec<c::Paint> {
        let mut paints = super::paints(frame, rect);
        if cfg!(target_os = "macos")
            && let Some(mut r) = slot(frame)
        {
            super::shift_rect(&mut r, [rect.x, rect.y]);
            let mut draw = DrawList::default();
            draw.clip(rect, [0.; 4]);
            self.meter.paint(
                &mut draw,
                r,
                self.active.as_ref().is_some_and(|s| s.stop.is_some()),
                self.active(),
            );
            draw.unclip();
            paints.push(c::Paint::Draw(draw));
        }
        paints
    }
    pub(super) fn click(
        &mut self,
        view: &mut HarnessView,
        at: [f32; 2],
        owner: Option<Identity>,
    ) -> bool {
        if !slot(&view.frame).is_some_and(|r| hit(r, at)) {
            return false;
        }
        if let Some(session) = &mut self.active {
            if let Some(stop) = session.stop.take() {
                let _ = stop.send(());
            }
        } else if let Some(owner) = owner {
            let (stop, rx) = mpsc::channel();
            let (tx, events) = mpsc::channel();
            self.meter = Meter::default();
            match std::thread::Builder::new()
                .name("draft-voice".into())
                .spawn(move || {
                    let result = record(rx, &tx);
                    let _ = tx.send(Event::Done(result));
                }) {
                Ok(_) => {
                    self.active = Some(Session {
                        owner,
                        stop: Some(stop),
                        events,
                    })
                }
                Err(e) => view.notice = Some(e.to_string()),
            }
        }
        view.invalidate();
        true
    }
    pub(super) fn update(&mut self, view: &mut HarnessView, owner: Option<Identity>) {
        let Some(session) = &self.active else { return };
        if Some(session.owner) != owner {
            self.active = None;
            return;
        }
        loop {
            match session.events.try_recv() {
                Ok(Event::Level(db)) => self.meter.sample(db),
                Err(mpsc::TryRecvError::Empty) => return,
                other => {
                    self.active = None;
                    match other {
                        Ok(Event::Done(Ok(text))) if !text.trim().is_empty() => {
                            view.edit(ui::text_edit::Command::Insert(text))
                        }
                        Ok(Event::Done(Ok(_))) => view.notice = Some("No speech heard".into()),
                        Ok(Event::Done(Err(e))) => view.notice = Some(e),
                        _ => view.notice = Some("Recording interrupted".into()),
                    }
                    view.invalidate();
                    return;
                }
            }
        }
    }
}
#[cfg(not(target_os = "macos"))]
fn record(_: Receiver<()>, _: &Sender<Event>) -> Result<String, String> {
    Err("Recording requires macOS".into())
}

#[cfg(target_os = "macos")]
fn record(stop: Receiver<()>, events: &Sender<Event>) -> Result<String, String> {
    use std::ffi::{CString, c_char, c_void};
    unsafe extern "C" {
        fn bboxy_record(path: *const c_char) -> *mut c_void;
        fn bboxy_level(rec: *mut c_void) -> f32;
        fn bboxy_finish(rec: *mut c_void);
    }
    let run = crate::restart::run_dir().ok_or("No local model directory")?;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let wav = dir.path().join("draft.wav");
    let path =
        CString::new(wav.to_str().ok_or("Invalid recording path")?).map_err(|e| e.to_string())?;
    // SAFETY: path is live until return. The retained recorder stays on this
    // thread and is consumed exactly once before the temporary file is read.
    let rec = unsafe { bboxy_record(path.as_ptr()) };
    if rec.is_null() {
        return Err("Check microphone access in System Settings".into());
    }
    let submit = loop {
        match stop.try_recv() {
            Ok(()) => break true,
            Err(mpsc::TryRecvError::Disconnected) => break false,
            Err(mpsc::TryRecvError::Empty) => {}
        }
        // SAFETY: the worker still owns rec.
        let db = unsafe { bboxy_level(rec) };
        if db > 0. {
            break true;
        }
        if events.send(Event::Level(db)).is_err() {
            break false;
        }
        // Pace only the dedicated draft-voice thread, never the pane.
        std::thread::park_timeout(std::time::Duration::from_millis(45));
    };
    // SAFETY: balances the successful bboxy_record above.
    unsafe { bboxy_finish(rec) };
    if !submit {
        return Err("Cancelled".into());
    }
    bbt_mux::phone_door::transcribe_recording(&run, &wav)
}
