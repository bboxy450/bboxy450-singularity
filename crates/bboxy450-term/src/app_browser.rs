// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-Respectful-Slop-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The window presents Chromium in the ordinary pane layout.
use crate::{
    browser_surface::{Receiver, Surface},
    *,
};
use arc_swap::ArcSwap;
use bbt_mux::Ulid;
use bbt_proto::gui::{BrowserInput, BrowserWindow, browser_url};
use bbt_rt::DirtySource;
use bbt_ui_model::draw::{Color, DrawList, TextStyle};
use winit::{event::MouseScrollDelta, platform::scancode::PhysicalKeyExtScancode};

#[derive(Default)]
pub(super) struct Browser {
    receiver: Option<Frames>,
    views: BTreeMap<SeatId, View>,
    address_focus: Option<SeatId>,
    pointer: Option<SeatId>,
    pressed: Option<(SeatId, u8, u8)>,
    last_click: Option<(SeatId, u8, [f32; 2], Instant, u8)>,
}

type FrameSlot = Arc<Latest<(u64, Surface)>>;
type FrameSlots = Arc<ArcSwap<BTreeMap<Ulid, FrameSlot>>>;

struct Frames {
    name: String,
    receiver: Arc<Receiver>,
    slots: FrameSlots,
    dirty: DirtySource,
}

impl Frames {
    fn start(dirty: DirtySource) -> std::io::Result<Self> {
        let name = format!("bboxy.browser.{}", Ulid::new());
        let receiver = Arc::new(Receiver::register(&name)?);
        let slots = FrameSlots::default();
        let targets = slots.clone();
        let reader = receiver.clone();
        std::thread::Builder::new()
            .name("browser frames".into())
            .spawn(move || {
                let mut revision = 0;
                while let Ok(next) = reader.receive() {
                    if let Some((ticket, frame)) = next
                        && let Some(slot) = targets.load().get(&ticket)
                    {
                        revision += 1;
                        slot.publish((revision, frame));
                    }
                }
            })?;
        Ok(Self {
            name,
            receiver,
            slots,
            dirty,
        })
    }

    fn watch(&self, ticket: Ulid) {
        let slot = Arc::new(Latest::new(self.dirty.clone()));
        self.slots.rcu(|slots| {
            let mut next = (**slots).clone();
            next.insert(ticket, slot.clone());
            next
        });
    }

    fn forget(&self, ticket: Ulid) {
        self.slots.rcu(|slots| {
            let mut next = (**slots).clone();
            next.remove(&ticket);
            next
        });
    }

    fn take(&self, ticket: Ulid) -> Option<(u64, Surface)> {
        self.slots.load().get(&ticket)?.take()
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        self.receiver.close();
    }
}

#[derive(Default)]
struct View {
    chrome: Rect,
    page: Rect,
    viewport: Option<Viewport>,
    address: String,
    editor: bbt_ui::text_edit::Editor,
    address_error: bool,
    focused: bool,
    frame: Option<(u64, Surface)>,
}

#[derive(Clone, Copy)]
struct Viewport {
    host: Ulid,
    ticket: Ulid,
    size: [u32; 2],
    scale: f32,
}

pub(super) struct Frame {
    pub pane: SeatId,
    pub rect: Rect,
    pub revision: u64,
    pub(crate) surface: Surface,
}

const CHROME_HEIGHT: f32 = 34.;
const BUTTON: f32 = 32.;
const SOURCE: usize = 6;

fn inside(rect: Rect, point: [f32; 2]) -> bool {
    point[0] >= rect.x && point[0] < rect.right() && point[1] >= rect.y && point[1] < rect.bottom()
}

fn viewport(rect: Rect, scale: f32) -> ([u32; 2], f32) {
    let scale = scale.clamp(1., 4.);
    let extent = [rect.w.max(1.), rect.h.max(1.)];
    let fit = 1_f32
        .min(4088. / (extent[0].max(extent[1]) * scale))
        .min((7_950_000. / (extent[0] * extent[1] * scale * scale)).sqrt());
    (extent.map(|n| (n * fit).floor().max(1.) as u32), scale)
}

/// CEF's portable flags, from cef_event_flags_t.
fn modifiers(m: ModifiersState) -> u32 {
    u32::from(m.shift_key()) << 1
        | u32::from(m.control_key()) << 2
        | u32::from(m.alt_key()) << 3
        | u32::from(m.super_key()) << 7
}

fn character(key: &Key, text: Option<&str>) -> u16 {
    let named = match key {
        Key::Named(NamedKey::Enter) => 0x0d,
        Key::Named(NamedKey::Tab) => 0x09,
        Key::Named(NamedKey::Backspace) => 0x7f,
        Key::Named(NamedKey::Escape) => 0x1b,
        Key::Named(NamedKey::ArrowUp) => 0xf700,
        Key::Named(NamedKey::ArrowDown) => 0xf701,
        Key::Named(NamedKey::ArrowLeft) => 0xf702,
        Key::Named(NamedKey::ArrowRight) => 0xf703,
        Key::Named(NamedKey::Delete) => 0xf728,
        Key::Named(NamedKey::Home) => 0xf729,
        Key::Named(NamedKey::End) => 0xf72b,
        Key::Named(NamedKey::PageUp) => 0xf72c,
        Key::Named(NamedKey::PageDown) => 0xf72d,
        _ => 0,
    };
    match text {
        Some(text) if text.encode_utf16().count() == 1 => {
            text.encode_utf16().next().unwrap_or(named)
        }
        Some(_) => 0,
        None => named,
    }
}

impl App {
    fn browser_input_available(&self) -> bool {
        !self.app_overlays.open()
            && !self.document.open
            && self.local_tab.is_none()
            && self.launcher.is_none()
            && !self.startup.visible
    }

    pub(super) fn browser_target(&self) -> Option<SeatId> {
        if !self.browser_input_available() || self.composer.view.focus || self.reject_focus {
            return None;
        }
        let model = self.live_state.as_ref()?;
        let seat = self
            .focus
            .stage
            .as_ref()
            .unwrap_or(&model.ui.window.stage)
            .focused?;
        model.browser_panes.contains_key(&seat).then_some(seat)
    }

    fn browser_send(&mut self, seat: SeatId, input: BrowserInput) -> bool {
        let Some(pane) = self
            .live_state
            .as_ref()
            .and_then(|m| m.browser_panes.get(&seat))
        else {
            return false;
        };
        let Some(host) = pane.host else { return false };
        self.try_queue(live::UiMsg::BrowserWindow(BrowserWindow::Send {
            pane: pane.id,
            host,
            input,
        }))
    }

    pub(super) fn browser_capture_ready(&self) -> bool {
        self.browser
            .views
            .values()
            .all(|view| view.viewport.is_none() || view.frame.is_some())
    }

    pub(super) fn browser_regions(&self) -> impl Iterator<Item = (String, [f32; 4])> + '_ {
        self.browser.views.iter().flat_map(|(seat, view)| {
            [
                Some((format!("browser/{seat}/page"), rect_array(view.page))),
                view.frame
                    .as_ref()
                    .map(|_| (format!("browser/{seat}/frame"), rect_array(view.page))),
            ]
            .into_iter()
            .flatten()
        })
    }

    pub(super) fn browser_detach(&mut self) {
        let views = std::mem::take(&mut self.browser.views);
        for (pane, view) in views {
            if let Some(visible) = view.viewport {
                if let Some(receiver) = &self.browser.receiver {
                    receiver.forget(visible.ticket);
                }
                self.browser_send(
                    pane,
                    BrowserInput::Hide {
                        ticket: visible.ticket,
                    },
                );
            }
        }
        self.browser.pointer = None;
        self.browser.pressed = None;
        self.browser.address_focus = None;
    }

    pub(super) fn browser_present(
        &mut self,
        scale: f32,
    ) -> (Vec<bbt_ui::components::Paint>, Vec<Frame>) {
        if self.backend_lost {
            self.browser_detach();
            return (vec![], vec![]);
        }
        let Some(model) = self.live_state.clone() else {
            return (vec![], vec![]);
        };
        let visible: Vec<_> = self
            .pane_bounds
            .iter()
            .filter_map(|(id, rect)| model.browser_panes.get(id).map(|pane| (*id, *rect, pane)))
            .collect();
        if visible.is_empty() {
            self.browser_detach();
            return (vec![], vec![]);
        }
        if self.browser.receiver.is_none() {
            let dirty = self.inbox.dirty.source(SOURCE);
            match Frames::start(dirty) {
                Ok(receiver) => self.browser.receiver = Some(receiver),
                Err(error) => self
                    .logger
                    .write(format!("browser frames unavailable: {error}")),
            }
        }
        let focused = self.browser_target();
        if self.browser.address_focus != focused {
            self.browser.address_focus = None;
        }
        let focused_page = focused
            .filter(|seat| self.browser.address_focus != Some(*seat))
            .filter(|_| self.window.is_none() || self.frontmost);
        let mut forgotten = Vec::new();
        self.browser.views.retain(|id, view| {
            if visible.iter().any(|(seat, _, _)| seat == id) {
                true
            } else {
                if let Some(old) = view.viewport.take() {
                    forgotten.push((*id, old.ticket));
                }
                false
            }
        });
        for (id, ticket) in forgotten {
            if let Some(receiver) = &self.browser.receiver {
                receiver.forget(ticket);
            }
            self.browser_send(id, BrowserInput::Hide { ticket });
        }

        let palette = self.scene.ui_context().theme.palette();
        let foreground = Color::hex(palette.fg);
        let mut draw = DrawList::default();
        let mut frames = Vec::new();
        let mut commands = Vec::new();
        for (id, rect, pane) in visible {
            let view = self.browser.views.entry(id).or_default();
            let header = CHROME_HEIGHT.min(rect.h);
            view.chrome = Rect::new(rect.x, rect.y, rect.w, header);
            view.page = Rect::new(rect.x, rect.y + header, rect.w, (rect.h - header).max(0.));
            let editing = self.browser.address_focus == Some(id);
            if !editing && view.address != pane.url {
                view.address.clone_from(&pane.url);
                view.editor.reset(&view.address);
                view.address_error = false;
            }
            let (size, scale) = viewport(view.page, scale);
            if view
                .viewport
                .is_none_or(|v| Some(v.host) != pane.host || v.size != size || v.scale != scale)
                || view.viewport.is_some() && (view.page.w < 1. || view.page.h < 1.)
            {
                if let Some(old) = view.viewport.take() {
                    if let Some(receiver) = &self.browser.receiver {
                        receiver.forget(old.ticket);
                    }
                    commands.push((id, BrowserInput::Hide { ticket: old.ticket }));
                }
                view.frame = None;
                view.focused = false;
                if let Some(host) = pane.host
                    && let Some(receiver) = &self.browser.receiver
                    && view.page.w >= 1.
                    && view.page.h >= 1.
                {
                    let ticket = Ulid::new();
                    receiver.watch(ticket);
                    view.viewport = Some(Viewport {
                        host,
                        ticket,
                        size,
                        scale,
                    });
                    commands.push((
                        id,
                        BrowserInput::View {
                            stream: (receiver.name.clone(), ticket),
                            width: size[0],
                            height: size[1],
                            scale,
                        },
                    ));
                }
            }
            if let Some(viewport) = &view.viewport
                && let Some(receiver) = &self.browser.receiver
                && let Some(frame) = receiver.take(viewport.ticket)
            {
                view.frame = Some(frame);
            }
            let focus_now = focused_page == Some(id);
            if view.focused != focus_now {
                commands.push((id, BrowserInput::Focus { focused: focus_now }));
                view.focused = focus_now;
            }
            if let Some((revision, surface)) = &view.frame {
                frames.push(Frame {
                    pane: id,
                    rect: view.page,
                    revision: *revision,
                    surface: surface.clone(),
                });
            } else if view.page.h > 30. {
                let message = if pane.host.is_some() {
                    "Loading browser…"
                } else {
                    "Browser disconnected · Reload to reconnect"
                };
                draw.text(
                    Rect::new(
                        view.page.x + 14.,
                        view.page.y + 13.,
                        (view.page.w - 28.).max(1.),
                        23.,
                    ),
                    message,
                    TextStyle::default(),
                    foreground,
                );
            }
            draw.rect(view.chrome, 0., Color::hex(palette.bg));
            draw.clip(view.chrome, [0.; 4]);
            for (i, label) in ["‹", "›", "↻"].into_iter().enumerate() {
                draw.text(
                    Rect::new(
                        view.chrome.x + i as f32 * BUTTON + 10.,
                        view.chrome.y + 8.,
                        24.,
                        20.,
                    ),
                    label,
                    TextStyle::default(),
                    foreground,
                );
            }
            if view.chrome.w > 3. * BUTTON + 10. {
                let field = Rect::new(
                    view.chrome.x + 3. * BUTTON,
                    view.chrome.y + 4.,
                    view.chrome.w - 3. * BUTTON - 8.,
                    26.,
                );
                draw.rect(
                    field,
                    4.,
                    Color::hex(if editing { palette.fg_dim } else { palette.bg }),
                );
                draw.text(
                    Rect::new(field.x + 8., field.y + 5., (field.w - 16.).max(1.), 20.),
                    if view.address_error {
                        "Enter an HTTP(S), data:, or about:blank address"
                    } else {
                        &view.address
                    },
                    TextStyle::default(),
                    if editing {
                        Color::hex(palette.bg)
                    } else {
                        foreground
                    },
                );
            }
            draw.unclip();
        }
        for (seat, input) in commands {
            let attach = matches!(input, BrowserInput::View { .. });
            if !self.browser_send(seat, input)
                && attach
                && let Some(view) = self.browser.views.get_mut(&seat)
                && let Some(old) = view.viewport.take()
            {
                if let Some(receiver) = &self.browser.receiver {
                    receiver.forget(old.ticket);
                }
                self.request_redraw();
            }
        }
        (vec![bbt_ui::components::Paint::Draw(draw)], frames)
    }

    fn browser_hit(&self, at: [f32; 2]) -> Option<SeatId> {
        self.browser_input_available().then_some(())?;
        self.browser.views.iter().find_map(|(&id, view)| {
            (inside(view.chrome, at) || inside(view.page, at)).then_some(id)
        })
    }

    fn browser_point(&self, seat: SeatId, at: [f32; 2]) -> Option<[i32; 2]> {
        let view = self.browser.views.get(&seat)?;
        let viewport = view.viewport?;
        Some([
            ((at[0] - view.page.x) * viewport.size[0] as f32 / view.page.w) as i32,
            ((at[1] - view.page.y) * viewport.size[1] as f32 / view.page.h) as i32,
        ])
    }

    fn browser_pointer_modifiers(&self) -> u32 {
        modifiers(self.modifiers)
            | self
                .browser
                .pressed
                .map_or(0, |(_, button, _)| 1 << (4 + button))
    }

    pub(super) fn browser_move(&mut self, at: [f32; 2], leave: bool) {
        let target = if leave {
            None
        } else {
            self.browser.pressed.map(|(seat, _, _)| seat).or_else(|| {
                self.browser_hit(at)
                    .filter(|seat| inside(self.browser.views[seat].page, at))
            })
        };
        let old = std::mem::replace(&mut self.browser.pointer, target);
        for seat in [old.filter(|old| Some(*old) != target), target]
            .into_iter()
            .flatten()
        {
            if let Some([x, y]) = self.browser_point(seat, at) {
                self.browser_send(
                    seat,
                    BrowserInput::Move {
                        x,
                        y,
                        modifiers: self.browser_pointer_modifiers(),
                        leave: Some(seat) != target,
                    },
                );
            }
        }
    }

    pub(super) fn browser_click(&mut self, at: [f32; 2], button: u8, down: bool) -> bool {
        if !down {
            let Some((seat, pressed, count)) = self
                .browser
                .pressed
                .filter(|(_, pressed, _)| *pressed == button)
            else {
                return false;
            };
            self.browser.pressed = None;
            if let Some([x, y]) = self.browser_point(seat, at) {
                self.browser_send(
                    seat,
                    BrowserInput::Click {
                        x,
                        y,
                        modifiers: self.browser_pointer_modifiers(),
                        button: pressed,
                        down,
                        count,
                    },
                );
            }
            return true;
        }
        let Some(seat) = self.browser_hit(at) else {
            return false;
        };
        self.focus_action(FocusAction::Activate(seat, FocusOrigin::Row));
        if inside(self.browser.views[&seat].chrome, at) {
            if button != 0 {
                return true;
            }
            let index = ((at[0] - self.browser.views[&seat].chrome.x) / BUTTON) as u32;
            match index {
                0 => {
                    self.browser_send(seat, BrowserInput::Back);
                }
                1 => {
                    self.browser_send(seat, BrowserInput::Forward);
                }
                2 => self.browser_reload(seat),
                _ => self.browser_address_focus(seat),
            }
            return true;
        }
        self.browser.address_focus = None;
        self.browser_send(seat, BrowserInput::Focus { focused: true });
        if let Some([x, y]) = self.browser_point(seat, at) {
            let now = Instant::now();
            let count = self
                .browser
                .last_click
                .filter(|(id, b, old, time, n)| {
                    *id == seat
                        && *b == button
                        && *n < 3
                        && now.duration_since(*time) < Duration::from_millis(420)
                        && (old[0] - at[0]).abs().max((old[1] - at[1]).abs()) <= 4.
                })
                .map_or(1, |(_, _, _, _, count)| count + 1);
            self.browser.last_click = Some((seat, button, at, now, count));
            self.browser.pressed = Some((seat, button, count));
            self.browser_send(
                seat,
                BrowserInput::Click {
                    x,
                    y,
                    modifiers: self.browser_pointer_modifiers(),
                    button,
                    down,
                    count,
                },
            );
        }
        true
    }

    pub(super) fn browser_wheel(&mut self, delta: MouseScrollDelta) -> bool {
        let Some(seat) = self.browser_hit(self.pointer) else {
            return false;
        };
        if inside(self.browser.views[&seat].page, self.pointer)
            && let Some([x, y]) = self.browser_point(seat, self.pointer)
        {
            let (dx, dy) = match delta {
                MouseScrollDelta::LineDelta(x, y) => (x * 32., y * 32.),
                MouseScrollDelta::PixelDelta(p) => {
                    let scale = self.window.as_ref().map_or(1., |w| w.scale_factor() as f32);
                    (p.x as f32 / scale, p.y as f32 / scale)
                }
            };
            self.browser_send(
                seat,
                BrowserInput::Wheel {
                    x,
                    y,
                    modifiers: self.browser_pointer_modifiers(),
                    dx: dx.round() as i32,
                    dy: dy.round() as i32,
                },
            );
        }
        true
    }

    fn browser_address_focus(&mut self, seat: SeatId) {
        self.browser.address_focus = Some(seat);
        if let Some(view) = self.browser.views.get_mut(&seat) {
            view.address_error = false;
            view.editor
                .handle(&mut view.address, EditCommand::SelectAll);
        }
        self.browser_send(seat, BrowserInput::Focus { focused: false });
        self.request_redraw();
    }

    fn browser_reload(&mut self, seat: SeatId) {
        if !self.browser_send(seat, BrowserInput::Reload)
            && let Some(pane) = self
                .live_state
                .as_ref()
                .and_then(|model| model.browser_panes.get(&seat))
        {
            let request = BrowserWindow::Open {
                seat: pane.seat,
                generation: pane.generation,
                url: pane.url.clone(),
            };
            self.queue(live::UiMsg::BrowserWindow(request));
        }
    }

    fn browser_address_edit(&mut self, seat: SeatId, edit: EditCommand) {
        if let Some(view) = self.browser.views.get_mut(&seat) {
            view.address_error = false;
            view.editor.handle(&mut view.address, edit);
            self.request_redraw();
        }
    }

    pub(super) fn browser_key(&mut self, input: &keyboard::Input<'_>) -> bool {
        let Some(seat) = self.browser_target() else {
            return false;
        };
        if input.modifiers.state.super_key() {
            let shortcut = keyboard::shortcut_key(input);
            if matches!(shortcut, Some('w' | 'q' | 't')) {
                return false;
            }
            if matches!(shortcut, Some('c' | 'v' | 'l' | 'r')) {
                if input.state.is_pressed() && !input.repeat {
                    match shortcut {
                        Some('c') => {
                            self.browser_copy();
                        }
                        Some('v') => {
                            self.browser_paste();
                        }
                        Some('l') => self.browser_address_focus(seat),
                        Some('r') => self.browser_reload(seat),
                        _ => {}
                    }
                }
                return true;
            }
        }
        if self.browser.address_focus == Some(seat) {
            if input.state.is_pressed() {
                match input.logical_key {
                    Key::Named(NamedKey::Enter) if !input.repeat => {
                        let view = &mut self
                            .browser
                            .views
                            .get_mut(&seat)
                            .expect("editing a visible browser");
                        let url = view.address.trim().to_owned();
                        if browser_url(&url).is_ok() {
                            self.browser.address_focus = None;
                            if let Some(pane) = self
                                .live_state
                                .as_ref()
                                .and_then(|m| m.browser_panes.get(&seat))
                                && pane.host.is_none()
                            {
                                self.queue(live::UiMsg::BrowserWindow(BrowserWindow::Open {
                                    seat: pane.seat,
                                    generation: pane.generation,
                                    url,
                                }));
                            } else {
                                self.browser_send(seat, BrowserInput::Navigate { url });
                            }
                        } else {
                            view.address_error = true;
                        }
                        self.request_redraw();
                    }
                    Key::Named(NamedKey::Escape | NamedKey::Tab) => {
                        self.browser.address_focus = None;
                        self.request_redraw();
                    }
                    _ => {
                        if let RoutedKey::Composer(ComposeCommand::Edit(edit)) =
                            route_composer(input, 0, ComposeField::Address)
                        {
                            self.browser_address_edit(seat, edit);
                        }
                    }
                }
            }
            return true;
        }
        let key = character(&input.logical_key, input.text_all_modifiers.or(input.text));
        let unmodified = character(&input.unmodified_key, input.unmodified_key.to_text());
        self.browser_send(
            seat,
            BrowserInput::Key {
                down: input.state.is_pressed(),
                modifiers: modifiers(input.modifiers.state) | u32::from(input.repeat) << 13,
                native: input.physical_key.to_scancode().unwrap_or(0),
                character: key,
                unmodified,
            },
        );
        if input.state.is_pressed()
            && !input.modifiers.state.super_key()
            && !input.modifiers.state.control_key()
            && let Some(text) = input.text
            && text.encode_utf16().count() > 1
        {
            self.browser_send(seat, BrowserInput::Text { text: text.into() });
        }
        true
    }

    pub(super) fn browser_ime(&mut self, event: &Ime) -> bool {
        let Some(seat) = self.browser_target() else {
            return false;
        };
        if let Ime::Commit(text) = event {
            if self.browser.address_focus == Some(seat) {
                self.browser_address_edit(seat, EditCommand::Commit(text.clone()));
            } else {
                self.browser_send(seat, BrowserInput::Text { text: text.clone() });
            }
        }
        true
    }

    pub(super) fn browser_paste(&mut self) -> bool {
        let Some(seat) = self.browser_target() else {
            return false;
        };
        let address = self.browser.address_focus == Some(seat);
        if !address && !self.test_account {
            self.browser_send(seat, BrowserInput::Paste);
        } else if let Ok(Some(bboxy450_term_desktop::ClipboardContent::Text(text))) =
            self.clipboard_content()
        {
            if address {
                self.browser_address_edit(seat, EditCommand::Insert(text));
            } else {
                self.browser_send(seat, BrowserInput::Text { text });
            }
        }
        true
    }

    pub(super) fn browser_copy(&mut self) -> bool {
        let Some(seat) = self.browser_target() else {
            return false;
        };
        if self.browser.address_focus == Some(seat)
            && let Some(view) = self.browser.views.get(&seat)
        {
            let [a, b] = view.editor.selection();
            let text: String = std::char::decode_utf16(
                view.address
                    .encode_utf16()
                    .skip(a.min(b))
                    .take(a.abs_diff(b)),
            )
            .collect::<Result<_, _>>()
            .unwrap_or_default();
            if !text.is_empty() {
                self.copy_text(text);
            }
        } else if !self.test_account {
            self.browser_send(seat, BrowserInput::Copy);
        }
        true
    }
}
