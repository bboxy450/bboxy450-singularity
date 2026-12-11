// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Demand-driven native WASM frames. Each visible pane drives its own sandbox.
use super::*;
use bboxy450_term::artifact_pane::Picture;
use bbt_mux::cartridge::{Cart, Draw, Input, Limits, key};
use bbt_ui_model::layout::Rect;
use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

pub struct Frame {
    pub size: [f32; 2],
    pub draws: Vec<Draw>,
}

pub type Placement = (SeatId, Rect, Arc<Frame>);

struct Step {
    picture: Arc<Picture>,
    input: Input,
}

struct Reply {
    frame: Option<Arc<Frame>>,
    error: Option<String>,
    stopped: bool,
}

pub(super) struct Player {
    send: SyncSender<Step>,
    receive: Receiver<Reply>,
    pending: bool,
    stopped: Option<u64>,
    active_revision: u64,
    input: Input,
    pressed: BTreeSet<u32>,
    pub frame: Option<Arc<Frame>>,
    pub error: Option<String>,
}

impl Player {
    fn new(proxy: UiProxy) -> Self {
        let (send, work) = sync_channel::<Step>(1);
        let (done, receive) = sync_channel(1);
        std::thread::spawn(move || play(work, done, proxy));
        Self {
            send,
            receive,
            pending: false,
            stopped: None,
            active_revision: 0,
            input: Input::default(),
            pressed: BTreeSet::new(),
            frame: None,
            error: None,
        }
    }

    pub fn clear_input(&mut self) {
        self.input = Input::default();
        self.pressed.clear();
    }

    pub fn release_pointer(&mut self) {
        self.input.down = false;
    }

    fn advance(&mut self, picture: Arc<Picture>) {
        if let Ok(reply) = self.receive.try_recv() {
            self.pending = false;
            if self.active_revision == picture.revision {
                if let Some(frame) = reply.frame {
                    self.frame = Some(frame);
                }
                self.error = reply.error;
                self.stopped = reply.stopped.then_some(self.active_revision);
            }
        }
        if self.pending || self.stopped == Some(picture.revision) {
            return;
        }
        let mut input = self.input.clone();
        input.keys.extend(self.pressed.iter().copied());
        self.active_revision = picture.revision;
        if self.send.try_send(Step { picture, input }).is_ok() {
            self.pending = true;
            self.input.tap = false;
            self.pressed.clear();
        }
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "frame pacing sleeps only on the cartridge worker"
)]
fn play(work: Receiver<Step>, done: SyncSender<Reply>, proxy: UiProxy) {
    let mut attempted = None;
    let mut cart: Option<Cart> = None;
    let mut size = [0.; 2];
    let mut elapsed = 0.;
    let mut previous = None;
    let mut failure = None;
    let cadence = Duration::from_secs_f64(1. / 60.);
    while let Ok(Step { picture, mut input }) = work.recv() {
        if let Some(at) = previous {
            std::thread::sleep(cadence.saturating_sub(Instant::now().duration_since(at)));
        }
        let now = Instant::now();
        let dt = previous.map_or(cadence, |at| now.duration_since(at).min(cadence * 3));
        previous = Some(now);
        elapsed += dt.as_secs_f64();
        input.t = elapsed;
        let candidate_size = picture.asset.size();
        let mut frame = None;
        if attempted != Some(picture.revision) {
            attempted = Some(picture.revision);
            let wasm = picture.wasm.as_deref().expect("only WASM reaches a player");
            let next = match &cart {
                Some(current) => current.replacement(wasm).map(|(next, _)| next),
                None => Cart::new(wasm, &[], Limits::default()).and_then(|mut next| {
                    next.init()?;
                    Ok(next)
                }),
            };
            [input.w, input.h] = candidate_size;
            match next.and_then(|mut next| {
                let draws = next.frame(dt.as_secs_f32(), &input)?;
                Ok((next, draws))
            }) {
                Ok((next, draws)) => {
                    cart = Some(next);
                    size = candidate_size;
                    frame = Some(Arc::new(Frame { size, draws }));
                    failure = None;
                }
                Err(error) => failure = Some(error.to_string()),
            }
        }
        let mut stopped = cart.is_none();
        if frame.is_none()
            && let Some(cart) = &mut cart
        {
            [input.w, input.h] = size;
            match cart.frame(dt.as_secs_f32(), &input) {
                Ok(draws) => frame = Some(Arc::new(Frame { size, draws })),
                Err(error) => {
                    failure = Some(error.to_string());
                    stopped = true;
                }
            }
        }
        if done
            .send(Reply {
                frame,
                error: failure.clone(),
                stopped,
            })
            .is_err()
            || proxy.send_event(UiEvent::ArtifactFrame).is_err()
        {
            break;
        }
    }
}

pub(super) fn fit(rect: Rect, [width, height]: [f32; 2]) -> (Rect, f32) {
    let scale = (rect.w / width).min(rect.h / height);
    let (w, h) = (width * scale, height * scale);
    (
        Rect::new(rect.x + (rect.w - w) / 2., rect.y + (rect.h - h) / 2., w, h),
        scale,
    )
}

impl App {
    pub(super) fn cartridge_frames(&mut self) -> Vec<Placement> {
        let Some(model) = &self.live_state else {
            self.cartridges.clear();
            return Vec::new();
        };
        let picture = |id: &SeatId| {
            let pane = model.artifact_panes.get(id)?;
            let swarm = bbt_ui_model::SwarmId::from_u128(pane.source.scope.swarm.0);
            (model.swarm_scope(swarm) == Ok(pane.source.scope))
                .then_some(pane.view.picture.as_ref())
                .flatten()
                .filter(|picture| picture.wasm.is_some())
        };
        let focused = self
            .scene
            .focused()
            .filter(|_| self.cartridge_input_enabled());
        self.cartridges.retain(|id, player| {
            if focused != Some(*id) {
                player.clear_input();
            }
            picture(id).is_some()
        });
        if self.document.open || self.local_tab.is_some() {
            return Vec::new();
        }
        self.pane_bounds
            .iter()
            .filter_map(|(id, rect)| {
                let picture = picture(id)?;
                let player = self
                    .cartridges
                    .entry(*id)
                    .or_insert_with(|| Player::new(self.proxy.clone()));
                let size = player
                    .frame
                    .as_ref()
                    .map_or_else(|| picture.asset.size(), |frame| frame.size);
                let (area, scale) = fit(*rect, size);
                if focused == Some(*id) && scale > 0. && (self.pointer_inside || player.input.tap) {
                    player.input.x = (self.pointer[0] - area.x) / scale;
                    player.input.y = (self.pointer[1] - area.y) / scale;
                } else {
                    player.input.x = -1.;
                    player.input.y = -1.;
                }
                player.advance(picture.clone());
                Some((*id, *rect, player.frame.clone()?))
            })
            .collect()
    }

    fn cartridge_input_enabled(&self) -> bool {
        !self.document.open
            && self.launcher.is_none()
            && self.local_tab.is_none()
            && !self.app_overlays.open()
            && !self.composer.view.focus
            && !self.reject_focus
    }

    pub(super) fn cartridge_key(&mut self, input: &keyboard::Input<'_>) -> bool {
        if !self.cartridge_input_enabled() || input.modifiers.state.super_key() {
            return false;
        }
        let Some(player) = self
            .scene
            .focused()
            .and_then(|id| self.cartridges.get_mut(&id))
        else {
            return false;
        };
        let code = match &input.logical_key {
            Key::Named(NamedKey::Enter) => key::ENTER,
            Key::Named(NamedKey::Escape) => key::ESCAPE,
            Key::Named(NamedKey::Space) => key::SPACE,
            Key::Named(NamedKey::ArrowLeft) => key::LEFT,
            Key::Named(NamedKey::ArrowRight) => key::RIGHT,
            Key::Named(NamedKey::ArrowUp) => key::UP,
            Key::Named(NamedKey::ArrowDown) => key::DOWN,
            Key::Named(NamedKey::Shift) => key::SHIFT,
            Key::Named(NamedKey::Backspace) => key::BACKSPACE,
            Key::Named(NamedKey::Tab) => key::TAB,
            Key::Character(text) if text.len() == 1 && text.is_ascii() => {
                u32::from(text.as_bytes()[0].to_ascii_lowercase())
            }
            _ => return false,
        };
        if input.state.is_pressed() {
            player.input.keys.insert(code);
            player.pressed.insert(code);
        } else {
            player.input.keys.remove(&code);
        }
        self.request_redraw();
        true
    }

    pub(super) fn cartridge_pointer(&mut self, id: SeatId, at: [f32; 2]) -> bool {
        let Some(player) = self.cartridges.get_mut(&id) else {
            return false;
        };
        let Some(frame) = &player.frame else {
            return false;
        };
        let Some((_, rect)) = self.pane_bounds.iter().find(|(pane, _)| *pane == id) else {
            return false;
        };
        let (area, _) = fit(*rect, frame.size);
        if at[0] < area.x || at[0] >= area.right() || at[1] < area.y || at[1] >= area.bottom() {
            return false;
        }
        player.input.down = true;
        player.input.tap = true;
        self.request_redraw();
        true
    }
}
