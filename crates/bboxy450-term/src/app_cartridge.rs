// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Demand-driven native WASM frames. Each visible pane drives its own sandbox.
mod floating;
use super::*;
use bboxy450_term::artifact_pane::Picture;
use bbt_mux::cartridge::{
    Draw, Input,
    stage::{CloseStage, HELPER_LIMIT, Stage},
};
use bbt_ui::floating_window::Control;
use bbt_ui_model::layout::Rect;
use floating::Floating;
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
    _close: CloseStage,
    send: SyncSender<Step>,
    receive: Receiver<Reply>,
    pending: bool,
    stopped: Option<u64>,
    active_revision: u64,
    viewport: usize,
    input: Input,
    pressed: BTreeSet<u32>,
    pub frame: Option<Arc<Frame>>,
    pub error: Option<String>,
}

impl Player {
    fn new(proxy: UiProxy) -> Self {
        let (send, work) = sync_channel::<Step>(1);
        let (done, receive) = sync_channel(1);
        let (close, stage) = Stage::for_pane();
        std::thread::spawn(move || play(stage, work, done, proxy));
        Self {
            _close: close,
            send,
            receive,
            pending: false,
            stopped: None,
            active_revision: 0,
            viewport: 0,
            input: Input::default(),
            pressed: BTreeSet::new(),
            frame: None,
            error: None,
        }
    }

    fn size(&self, picture: &Picture) -> [f32; 2] {
        self.frame.as_ref().map_or_else(|| picture.asset.size(), |frame| frame.size)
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
        [input.w, input.h] = VIEWPORTS[self.viewport];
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
fn play(mut stage: Stage, work: Receiver<Step>, done: SyncSender<Reply>, proxy: UiProxy) {
    if bbt_mux::cartridge::engine_name() == "pulley"
        && let Ok(app) = std::env::current_exe()
    {
        stage = stage.start_helper(&app.with_file_name("bboxy450-servitor"), HELPER_LIMIT);
    }
    let measure = std::env::var_os("BBOXY_SERVITOR_TIMING").is_some();
    let mut elapsed = 0.;
    let mut previous = None;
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
        let wasm = picture.wasm.as_deref().expect("only WASM reaches a player");
        let shown = stage.step(
            picture.revision,
            wasm,
            picture.asset.size(),
            dt.as_secs_f32(),
            input,
        );
        if measure && shown.draws.is_some() {
            let engine = if stage.in_helper() { "helper" } else { bbt_mux::cartridge::engine_name() };
            eprintln!("servitor frame {engine} {} us", now.elapsed().as_micros());
        }
        if let Some(note) = stage.note.take() {
            eprintln!("bboxy450-term: {note}");
        }
        let size = shown.size;
        if done
            .send(Reply {
                frame: shown.draws.map(|draws| Arc::new(Frame { size, draws })),
                error: shown.error,
                stopped: shown.stopped,
            })
            .is_err()
            || proxy.send_event(UiEvent::ArtifactFrame).is_err()
        {
            break;
        }
    }
}

// Every view of a player shares its preview. The first entry lets Stage use the cartridge's own dimensions.
const VIEWPORTS: &[[f32; 2]] = &[
    [0., 0.],
    [320., 568.],
    [568., 320.],
    [390., 844.],
    [844., 390.],
];

fn next_viewport(index: usize, forward: bool) -> usize {
    (index + if forward { 1 } else { VIEWPORTS.len() - 1 }) % VIEWPORTS.len()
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
                let size = player.size(picture);
                let (area, scale) = fit(*rect, size);
                // Keep a queued tap at its press position while a slow frame completes.
                if !player.input.tap {
                    if focused == Some(*id) && scale > 0. && self.pointer_inside {
                        player.input.x = (self.pointer[0] - area.x) / scale;
                        player.input.y = (self.pointer[1] - area.y) / scale;
                    } else {
                        player.input.x = -1.;
                        player.input.y = -1.;
                    }
                }
                player.advance(picture.clone());
                Some((*id, *rect, player.frame.clone()?))
            })
            .collect()
    }

    fn cartridge_input_enabled(&self) -> bool {
        self.spatial.is_none()
            && !self.document.open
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
        let handled = player.key(input);
        if handled {
            self.request_redraw();
        }
        handled
    }
}

impl Player {
    fn key(&mut self, input: &keyboard::Input<'_>) -> bool {
        if let Some(forward) = keyboard::cartridge_page_forward(input) {
            if input.state.is_pressed() && !input.repeat {
                self.viewport = next_viewport(self.viewport, forward);
                self.input.tap = false;
                self.release_pointer();
                self.input.x = -1.;
                self.input.y = -1.;
            }
            return true;
        }
        let Some(code) = keyboard::cartridge_key_code(input) else {
            return false;
        };
        if input.state.is_pressed() {
            self.input.keys.insert(code);
            self.pressed.insert(code);
        } else {
            self.input.keys.remove(&code);
        }
        true
    }
}

impl App {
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
        let (area, scale) = fit(*rect, frame.size);
        if at[0] < area.x || at[0] >= area.right() || at[1] < area.y || at[1] >= area.bottom() {
            return false;
        }
        player.input.x = (at[0] - area.x) / scale;
        player.input.y = (at[1] - area.y) / scale;
        player.input.down = true;
        player.input.tap = true;
        self.request_redraw();
        true
    }
}

/// One presentation path for artifact previews and running cartridges in Markdown.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Host {
    Transcript(SeatId),
    Document(String),
}
type Site = (Host, String, usize);
struct Embed {
    player: Option<Player>,
    texture: gpu::InlineTexture,
    bounds: Rect,
    visible: Rect,
    seen: bool,
    owner: std::sync::Weak<Picture>,
    toolbar: Rect,
    window: Option<Floating>,
}
#[derive(Default)]
pub(super) struct Embeds {
    sites: BTreeMap<Site, Embed>,
    focus: Option<Site>,
    zoom: Option<Site>,
    detach: Option<Site>,
}
impl Embeds {
    pub fn begin(&mut self) {
        for entry in self.sites.values_mut() {
            entry.seen = false;
        }
    }
    pub fn finish(&mut self) {
        self.sites
            .retain(|_, e| e.window.is_some() || e.seen || e.owner.strong_count() > 0);
        if self
            .zoom
            .as_ref()
            .is_some_and(|site| !self.sites.get(site).is_some_and(|e| e.seen))
        {
            self.zoom = None;
        }
        if self
            .focus
            .as_ref()
            .is_some_and(|k| !self.sites.get(k).is_some_and(|e| e.seen))
        {
            self.blur();
        }
    }
    pub fn blur(&mut self) {
        if let Some(site) = self.focus.take()
            && let Some(player) = self.sites.get_mut(&site).and_then(|e| e.player.as_mut())
        {
            player.clear_input();
        }
    }
    pub fn release(&mut self) {
        for e in self.sites.values_mut() {
            if e.window.is_none() && let Some(player) = &mut e.player {
                player.release_pointer();
            }
        }
    }

    pub fn paint(
        &mut self,
        host: Host,
        ops: &mut Vec<bbt_ui::components::Paint>,
        viewport: Rect,
        proxy: &UiProxy,
        pointer: [f32; 2],
        display_scale: f32,
    ) {
        use bbt_ui_model::draw::{Color, DrawList, Prim};
        let mut counts = BTreeMap::new();
        let mut chrome = DrawList::default();
        let mut expanded = DrawList::default();
        visit_images(ops, viewport, &mut |destination, clip, image| {
            let rect = *destination;
            let Some((retained, opacity)) = image.picture() else {
                return;
            };
            let Some(source) =
                retained.payload::<bboxy450_term::documents::images::InlineArtifact>()
            else {
                return;
            };
            let count = counts.entry(source.address.clone()).or_insert(0);
            let site = (host.clone(), source.address.clone(), *count);
            *count += 1;
            let zoom = self.zoom.as_ref() == Some(&site);
            let panel = if zoom { viewport } else { rect };
            let clip = if zoom { viewport } else { clip };
            let visible = intersection(panel, clip);
            let picture = source.picture.clone();
            *image = picture.asset.source().with_opacity(opacity);
            if visible.w <= 0.
                || visible.h <= 0.
                || self
                    .zoom
                    .as_ref()
                    .is_some_and(|other| other.0 == site.0 && other != &site)
            {
                return;
            }
            let focused = self.focus.as_ref() == Some(&site);
            let embed = self.sites.entry(site).or_insert_with(|| Embed {
                player: None,
                texture: Default::default(),
                bounds: rect,
                visible,
                seen: true,
                owner: Arc::downgrade(&picture),
                toolbar: Rect::default(),
                window: None,
            });
            embed.owner = Arc::downgrade(&picture);
            if picture.wasm.is_some() {
                embed.player.get_or_insert_with(|| Player::new(proxy.clone()));
            } else {
                embed.player = None;
            }
            // The expanded image is painted after the document's clip stack has closed.
            let content = if zoom {
                Rect::new(panel.x, panel.y + BAR, panel.w, (panel.h - BAR).max(1.))
            } else {
                rect
            };
            let bounds = |size| {
                if zoom || size != picture.asset.size() {
                    fit_image(content, size, display_scale)
                } else {
                    content
                }
            };
            let mut rect = bounds(picture.asset.size());
            embed.visible = visible;
            embed.seen = true;
            let button_width = BUTTON.min(panel.w / 2.);
            let toolbar = Rect::new(
                panel.right() - 2. * button_width,
                panel.y,
                2. * button_width,
                BAR,
            );
            embed.toolbar = toolbar;
            let draw = if zoom { &mut expanded } else { &mut chrome };
            if zoom {
                draw.rect(panel, 0., Color::hex("#15171d"));
            }
            if let Some(window) = &mut embed.window {
                window.picture = picture.clone();
            } else if let Some(player) = &mut embed.player {
                if focused {
                    let size = player.size(&picture);
                    [player.input.x, player.input.y] = local_point(bounds(size), size, pointer);
                } else {
                    player.clear_input();
                    player.input.x = -1.;
                    player.input.y = -1.;
                }
                player.advance(picture.clone());
                if let Some(frame) = &player.frame {
                    rect = bounds(frame.size);
                    if !zoom {
                        *destination = rect;
                    }
                    let mut asset = picture.asset.clone();
                    asset.retained = Some(embed.texture.picture(frame.clone()));
                    *image = asset.source().with_opacity(opacity);
                }
            }
            embed.bounds = rect;
            if zoom {
                draw.push(Prim::Image {
                    rect,
                    image: std::mem::replace(image, picture.asset.source().with_opacity(opacity)),
                    radius: 0.,
                });
            }
            draw.clip(visible, [0.; 4]);
            for (control, button) in embed.controls(zoom) {
                control.paint(draw, button, inside(button, pointer));
            }
            draw.unclip();
        });
        for list in [chrome, expanded] {
            if !list.primitives.is_empty() {
                ops.push(bbt_ui::components::Paint::Draw(list));
            }
        }
    }
}
impl Embed {
    fn controls(&self, zoom: bool) -> [(Control, Rect); 2] {
        let controls = if self.window.is_some() {
            [Control::Dock, Control::Show]
        } else if zoom {
            [Control::Restore, Control::Float]
        } else {
            [Control::Zoom, Control::Float]
        };
        let r = self.toolbar;
        let button = |index: usize| Rect::new(r.x + index as f32 * r.w / 2., r.y, r.w / 2., r.h);
        [(controls[0], button(0)), (controls[1], button(1))]
    }
}
fn fit_image(panel: Rect, size: [f32; 2], display_scale: f32) -> Rect {
    let (fitted, _) = fit(panel, size);
    if fitted.w <= 0. || fitted.h <= 0. {
        return fitted;
    }
    let physical = [fitted.w * display_scale, fitted.h * display_scale];
    let shrink = (1998. / (physical[0] * physical[1]).sqrt())
        .min(4094. / physical[0].max(physical[1]))
        .min(1.);
    let (w, h) = (fitted.w * shrink, fitted.h * shrink);
    Rect::new(panel.x + (panel.w - w) / 2., panel.y + (panel.h - h) / 2., w, h)
}

const BUTTON: f32 = 32.;
const BAR: f32 = 32.;
fn local_point(rect: Rect, size: [f32; 2], at: [f32; 2]) -> [f32; 2] {
    if inside(rect, at) {
        [(at[0] - rect.x) * size[0] / rect.w, (at[1] - rect.y) * size[1] / rect.h]
    } else {
        [-1.; 2]
    }
}

fn inside(rect: Rect, at: [f32; 2]) -> bool {
    at[0] >= rect.x && at[0] < rect.right() && at[1] >= rect.y && at[1] < rect.bottom()
}
fn intersection(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    Rect::new(
        x,
        y,
        (a.right().min(b.right()) - x).max(0.),
        (a.bottom().min(b.bottom()) - y).max(0.),
    )
}
fn visit_images(
    ops: &mut [bbt_ui::components::Paint],
    viewport: Rect,
    visit: &mut impl FnMut(&mut Rect, Rect, &mut bbt_ui_model::draw::ImageSource),
) {
    use bbt_ui::components::Paint;
    use bbt_ui_model::draw::Prim;
    fn list(
        ops: &mut [Prim],
        viewport: Rect,
        visit: &mut impl FnMut(&mut Rect, Rect, &mut bbt_ui_model::draw::ImageSource),
    ) {
        let mut clips = vec![viewport];
        for op in ops {
            let clip = *clips.last().unwrap_or(&viewport);
            match op {
                Prim::Group { primitives, .. } => list(primitives, clip, visit),
                Prim::Clip { rect, .. } => clips.push(intersection(clip, *rect)),
                Prim::Unclip => {
                    clips.pop();
                }
                Prim::Image { rect, image, .. } => visit(rect, clip, image),
                _ => {}
            }
        }
    }
    for op in ops {
        match op {
            Paint::Group { ops, .. } => visit_images(ops, viewport, visit),
            Paint::Draw(draw) | Paint::Underlay(draw) => {
                list(&mut draw.primitives, viewport, visit)
            }
            _ => {}
        }
    }
}

impl App {
    pub(super) fn over_zoomed_artifact(&self, at: [f32; 2]) -> bool {
        self.embeds.zoom.as_ref().is_some_and(|site| {
            self.active_embed_host(&site.0)
                && self
                    .embeds
                    .sites
                    .get(site)
                    .is_some_and(|e| e.seen && inside(e.visible, at))
        })
    }
    pub(super) fn over_artifact_control(&self, at: [f32; 2]) -> bool {
        self.embeds.sites.iter().any(|(site, embed)| {
            embed.seen && self.active_embed_host(&site.0)
                && self.embeds.zoom.as_ref().is_none_or(|zoom| zoom.0 != site.0 || zoom == site)
                && inside(embed.visible, at) && inside(embed.toolbar, at)
        })
    }

    pub(super) fn artifact_control_regions(&self, regions: &mut BTreeMap<String, [f32; 4]>) {
        for (index, (site, embed)) in self.embeds.sites.iter().enumerate() {
            if !embed.seen || !self.active_embed_host(&site.0) {
                continue;
            }
            let zoom = self.embeds.zoom.as_ref() == Some(site);
            if !zoom
                && self
                    .embeds
                    .zoom
                    .as_ref()
                    .is_some_and(|other| other.0 == site.0)
            {
                continue;
            }
            for (control, rect) in embed.controls(zoom) {
                let r = intersection(rect, embed.visible);
                if r.w > 0. && r.h > 0. {
                    regions.insert(format!("artifact-{}:{index}", control.label()), rect_array(r));
                }
            }
        }
    }

    fn active_embed_host(&self, host: &Host) -> bool {
        if self.app_overlays.open() || self.launcher.is_some() || self.local_tab.is_some() {
            return false;
        }
        match host {
            Host::Document(id) => {
                self.document.open
                    && self
                        .document
                        .prepared
                        .as_ref()
                        .is_some_and(|doc| &doc.reference.id == id)
            }
            Host::Transcript(id) => !self.document.open && self.rich_face(*id),
        }
    }
    pub(super) fn inline_pointer(&mut self, at: [f32; 2]) -> bool {
        self.embeds.blur();
        let Some(site) = self.embeds.sites.iter().find_map(|(site, e)| {
            (self
                .embeds
                .zoom
                .as_ref()
                .is_none_or(|z| z.0 != site.0 || z == site)
                && e.seen
                && self.active_embed_host(&site.0)
                && at[0] >= e.visible.x
                && at[0] < e.visible.right()
                && at[1] >= e.visible.y
                && at[1] < e.visible.bottom())
            .then(|| site.clone())
        }) else {
            return false;
        };
        if let Host::Transcript(id) = &site.0 {
            self.focus_action(FocusAction::Activate(*id, FocusOrigin::Pane));
        }
        let embed = &self.embeds.sites[&site];
        if let Some(window) = &embed.window {
            if inside(embed.toolbar, at) && at[0] < embed.toolbar.x + embed.toolbar.w / 2. {
                let embed = self.embeds.sites.get_mut(&site).unwrap();
                if let Some(player) = &mut embed.player { player.clear_input(); }
                embed.window = None;
                self.embeds.focus = Some(site);
                self.request_redraw();
                return true;
            }
            window.window.focus_window();
            return true;
        }
        if inside(embed.toolbar, at) {
            if at[0] >= embed.toolbar.x + embed.toolbar.w / 2. {
                self.embeds.detach = Some(site);
                let _ = self.proxy.send_event(UiEvent::FloatArtifact);
            } else {
                self.embeds.zoom = (self.embeds.zoom.as_ref() != Some(&site)).then(|| site.clone());
                self.embeds.focus = Some(site);
            }
            self.request_redraw();
            return true;
        }
        if !inside(embed.bounds, at) {
            return true;
        }
        let Some(player) = self.embeds.sites.get_mut(&site).and_then(|embed| embed.player.as_mut()) else {
            return self.embeds.zoom.as_ref() == Some(&site);
        };
        player.input.down = true;
        player.input.tap = true;
        self.embeds.focus = Some(site);
        self.request_redraw();
        true
    }
    pub(super) fn inline_focused(&self) -> bool {
        self.embeds.focus.as_ref().is_some_and(|site| {
            self.active_embed_host(&site.0)
                && !matches!(site.0, Host::Transcript(id) if self.rich_target()!=Some(id))
        })
    }

    pub(super) fn inline_key(&mut self, input: &keyboard::Input<'_>) -> bool {
        let Some(site) = self.embeds.focus.as_ref() else {
            return false;
        };
        if !self.active_embed_host(&site.0)
            || matches!(site.0,Host::Transcript(id) if self.rich_target()!=Some(id))
        {
            self.embeds.blur();
            return false;
        }
        if input.modifiers.state.super_key() {
            return false;
        }
        let handled = self.embeds
            .sites
            .get_mut(site)
            .and_then(|embed| embed.player.as_mut())
            .is_some_and(|player| player.key(input));
        if handled {
            self.request_redraw();
        }
        handled
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;

    #[test]
    fn preview_cycles_both_ways_back_to_declared_size() {
        for i in 0..VIEWPORTS.len() {
            assert_eq!(next_viewport(next_viewport(i, true), false), i);
        }
        assert_eq!(VIEWPORTS[next_viewport(0, false)], [844., 390.]);
        assert_eq!(VIEWPORTS[next_viewport(4, true)], [0., 0.]);
    }

    #[test]
    fn preview_hits_use_the_visible_frame_and_ignore_letterboxing() {
        let panel = Rect::new(20., 30., 600., 400.);
        for &size in &VIEWPORTS[1..] {
            for scale in [1., 2., 8.] {
                let r = fit_image(panel, size, scale);
                let point = [r.x + r.w / 4., r.y + r.h * 0.75];
                let [x, y] = local_point(r, size, point);
                assert!((x - size[0] / 4.).abs() < 0.001);
                assert!((y - size[1] * 0.75).abs() < 0.001);
                assert_eq!(local_point(r, size, [panel.x, panel.y]), [-1.; 2]);
                assert_eq!(local_point(r, size, [r.right(), r.bottom()]), [-1.; 2]);
            }
        }
    }
}
