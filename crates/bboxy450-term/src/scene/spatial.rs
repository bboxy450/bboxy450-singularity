// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Mission Control for Singularity. Each window is a real split tree, projected
//! with the normal pane layout. This view owns no sessions or terminal sizes.
use super::{Scene, Slot, SplitNode, c, pane_body};
use crate::{
    App, ElementState, Key, KeyCode, MouseButton, MouseScrollDelta, NamedKey, PhysicalKey, Rect,
    SeatId, WindowEvent,
};
use bbt_ui::modules::mini_grid::MiniGrid;
use bbt_ui::modules::mission_control as mc;
use bbt_ui_model::draw::Prim;
use bbt_ui_model::{
    SwarmId,
    draw::{Color, DrawList, TextStyle, TypeScale},
};
use std::time::Instant;
mod assignments;
mod clusters;
use assignments::paint_text;
use clusters::{Clip, Deck, Group, Id, Mode};
mod motion;
mod spaces;
use motion::Flight;
type Point = [f32; 2];

#[derive(Clone, Copy)]
enum Pick {
    Mode(Mode),
    Group(Group),
    Task(usize),
    Pin,
    Pinned,
    Go(SeatId),
    Host(usize),
    Filter(Option<SwarmId>),
    Home,
    Close,
}

#[derive(Clone, Copy)]
struct Camera {
    origin: Point,
    scale: f32,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            origin: [0.; 2],
            scale: 1.,
        }
    }
}
impl Camera {
    fn zoom(&mut self, p: Point, factor: f32) {
        let next = (self.scale * factor).clamp(0.4, 4.);
        for (o, v) in self.origin.iter_mut().zip(p) {
            *o = v + (*o - v) * next / self.scale
        }
        self.scale = next;
    }
}

#[derive(Default)]
pub(crate) struct Composer {
    deck: Deck,
    camera: Camera,
    reader: Option<crate::app_inbox::wormhole::Overview>,
    remote: Vec<(String, String, Vec<String>)>,
    locations: std::collections::HashMap<SeatId, String>,
    hosts: Vec<String>,
    only: Option<SwarmId>,
    drag: Option<(Point, Point)>,
    hits: Vec<(Rect, Pick)>,
    canvas: Vec<c::Paint>,
    strip: DrawList,
    miniatures: Vec<c::Paint>,
    flight: Option<Flight>,
    snapshot: Option<wgpu::Texture>,
    captured: Vec<(SeatId, Rect)>,
    tiles: Vec<(SeatId, Rect)>,
    moves: Vec<(Rect, Rect)>,
    records: std::collections::HashMap<SwarmId, crate::messaging::Records>,
}
struct Window<'a> {
    swarm: SwarmId,
    name: String,
    tree: &'a SplitNode,
}

fn windows(scene: &Scene) -> Vec<Window<'_>> {
    if !scene.live
        && let Some(SplitNode::Split { a, b, .. }) = &scene.tree
        && let SplitNode::Split {
            a: top, b: bottom, ..
        } = b.as_ref()
        && let SplitNode::Split {
            a: left, b: right, ..
        } = bottom.as_ref()
    {
        // Expose the four existing subtrees of the renderer's fifteen-seat fixture.
        return [
            (1, "Control", a.as_ref()),
            (2, "Render", top.as_ref()),
            (3, "Shell", left.as_ref()),
            (3, "Workers", right.as_ref()),
        ]
        .into_iter()
        .map(|(id, name, tree)| Window {
            swarm: SwarmId::from_u128(id),
            name: format!(
                "{}  /  {name}",
                ["Singularity", "Graphics", "Runtime"][id as usize - 1]
            ),
            tree,
        })
        .collect();
    }
    scene
        .swarms
        .iter()
        .flat_map(|s| {
            s.tabs.iter().map(move |tab| Window {
                swarm: s.id,
                name: if tab.name.is_empty() || tab.name == s.name {
                    s.name.clone()
                } else {
                    format!("{}  /  {}", s.name, tab.name)
                },
                tree: &tab.tree,
            })
        })
        .collect()
}

fn swarm_accent(scene: &Scene, id: SwarmId) -> &'static str {
    let index = scene
        .swarms
        .iter()
        .position(|s| s.id == id)
        .unwrap_or_else(|| id.0.0.saturating_sub(1) as usize);
    const HUES: [&str; 6] = [
        "#FFC375", "#56E4D0", "#BFADFF", "#7FC8FF", "#FF91B7", "#C3EF87",
    ];
    HUES[index % HUES.len()]
}

fn surface(draw: &mut DrawList, rect: Rect, fill: Color, stroke: Color, selected: bool) {
    draw.push(Prim::Rect {
        rect,
        radii: [9.; 4],
        fill,
        stroke: Some((if selected { 2. } else { 1. }, stroke)),
        inner_highlight: Some(Color::hex("#FFFFFF").alpha(0.10)),
        shadow: Some((5., 14., Color::hex("#030718").alpha(0.55))),
    });
}

fn seat_grid(n: usize, w: f32, h: f32) -> (usize, f32, f32) {
    (1..=n)
        .map(|cols| (cols, w / cols as f32, h / n.div_ceil(cols) as f32))
        .max_by(|a, b| a.1.min(a.2 * 1.35).total_cmp(&b.1.min(b.2 * 1.35)))
        .unwrap()
}

fn caption(draw: &mut DrawList, rect: Rect, name: &str, selected: bool) {
    let size = 13.;
    let count = ((rect.w - 8.).max(0.) / 7.8) as usize;
    if count == 0 {
        return;
    }
    let mut text: String = name.chars().take(count).collect();
    if name.chars().count() > count {
        text.pop();
        text.push('…')
    }
    let x = rect.x + ((rect.w - text.chars().count() as f32 * 7.2) * 0.5).max(0.);
    draw.clip(rect, [0.; 4]);
    draw.text(
        Rect::new(x, rect.y + (rect.h - 17.) / 2., rect.right() - x, 17.),
        text,
        TextStyle {
            scale: TypeScale::Custom(size),
            weight: if selected { 650 } else { 500 },
            ..Default::default()
        },
        Color::hex(if selected { "#FFFFFF" } else { "#C5CDE3" }),
    );
    draw.unclip();
}

// Only the isolated renderer fixture has no backing terminal.
fn sample_output(draw: &mut DrawList, b: Rect, title: &str, index: usize) {
    let size = (b.w / 31.).min(b.h / 8.).min(12.);
    if size < 2. {
        return;
    }
    draw.clip(b, [0.; 4]);
    let samples = [
        [
            "$ make test",
            "running 4 tests",
            "  layout ... ok",
            "  focus ... ok",
            "  paint ... ok",
            "  input ... ok",
        ],
        [
            "$ git diff --stat",
            "  src/model.rs   | +12",
            "  src/view.rs    | +32",
            "  2 files changed",
            "$ git status -sb",
            "## main",
        ],
        [
            "$ make build",
            "  Compiling bbt-ui",
            "  Compiling bbt-mux",
            "  Linking",
            "  Finished dev",
            "$ _",
        ],
    ];
    for (i, text) in std::iter::once(title).chain(samples[index % 3]).enumerate() {
        draw.text(
            Rect::new(
                b.x + size,
                b.y + size * (0.3 + 1.08 * i as f32),
                b.w - size,
                size * 1.15,
            ),
            text.to_string(),
            TextStyle {
                scale: TypeScale::Custom(size),
                ..Default::default()
            },
            Color::hex(if i == 0 {
                "#8BA6DB"
            } else if text.starts_with('$') {
                "#6DD8BA"
            } else {
                "#AAB6CB"
            }),
        );
    }
    draw.unclip();
}

fn remote_windows(value: &serde_json::Value) -> Vec<(String, String, Vec<String>)> {
    let mut windows = vec![];
    for host in value.as_array().into_iter().flatten() {
        let Some(machine) = host["machine"].as_str() else {
            continue;
        };
        let mut groups = std::collections::BTreeMap::new();
        for seat in host["seats"].as_array().into_iter().flatten() {
            let id = seat["swarm"].as_str().unwrap_or_default();
            let name = seat["swarm_name"]
                .as_str()
                .filter(|v| !v.is_empty())
                .unwrap_or(id);
            let rows = groups.entry((id, name)).or_insert_with(Vec::new);
            let activity = if seat["stale"] == true {
                "stale"
            } else {
                seat["activity"].as_str().unwrap_or("unknown")
            };
            rows.push(format!(
                "{} · {} · {}",
                seat["name"].as_str().unwrap_or("Seat"),
                seat["harness"].as_str().unwrap_or(""),
                activity
            ));
            rows.extend(
                seat["tasks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|t| t.as_str().map(str::to_owned)),
            );
        }
        if groups.is_empty() {
            groups.insert(
                ("", ""),
                vec![host["status"].as_str().unwrap_or("No seats").to_owned()],
            );
        }
        for ((_, name), mut rows) in groups {
            if !host["next"].is_null() {
                rows.insert(0, "Partial snapshot".into());
            }
            windows.push((
                machine.into(),
                if name.is_empty() {
                    format!("Wormhole · {machine}")
                } else {
                    format!("Wormhole · {machine}  /  {name}")
                },
                rows,
            ));
        }
    }
    windows
}

impl Composer {
    pub(crate) fn observe_hosts(
        &mut self,
        model: &bboxy450_term::model::Model,
        wake: impl Fn() + Send + 'static,
    ) {
        use bbt_proto::{HostState, Where};
        let reader = self
            .reader
            .get_or_insert_with(|| crate::app_inbox::wormhole::Overview::open(wake));
        if let Some(value) = reader.latest() {
            self.remote = remote_windows(&value);
        }
        self.locations.clear();
        for (id, seat) in &model.ui.seats {
            let label = match &seat.where_ {
                Where::Local => continue,
                Where::Ssh { host } => host.clone(),
                Where::Cloud { provider, host } => format!("{provider}/{host}"),
            };
            self.locations.insert(*id, label);
        }
        self.hosts = model
            .hosts
            .iter()
            .filter(|h| h.location != Where::Local)
            .map(|h| {
                let state = match &h.state {
                    HostState::Offline => "offline",
                    HostState::Connecting => "connecting",
                    HostState::Connected { .. } => "connected",
                    HostState::Degraded { .. } => "degraded",
                    HostState::Disconnected { .. } => "disconnected",
                };
                format!("{} · {state}", h.label)
            })
            .collect();
    }
    pub(crate) fn refresh_tasks(&mut self) {
        for records in self.records.values_mut() {
            records.refresh_tasks_now();
        }
    }
    pub(crate) fn task_reads(
        &mut self,
        model: &bboxy450_term::model::Model,
        scene: &Scene,
    ) -> Vec<crate::live::UiMsg> {
        self.records.retain(|id, _| {
            scene
                .swarms
                .iter()
                .any(|s| s.id == *id && !s.tabs.is_empty())
        });
        let mut reads = Vec::new();
        for swarm in scene.swarms.iter().filter(|s| !s.tabs.is_empty()) {
            let records = self.records.entry(swarm.id).or_default();
            records.select(swarm.id);
            records.bind_workspace(model.swarm_scope(swarm.id));
            if records.replies(&model.operation_results) {
                records.more_tasks();
            }
            reads.extend(records.commands_with_messaging(false));
        }
        reads
    }
    fn assignments(&self, scene: &Scene, swarm: SwarmId, seat: SeatId) -> Vec<Clip> {
        let mut rows: Vec<_> =
            if let Some(records) = self.records.get(&swarm).filter(|r| !r.tasks().is_empty()) {
                records
                    .tasks()
                    .iter()
                    .filter(|card| {
                        card.assignee
                            .as_deref()
                            .and_then(crate::messaging::assignee_seat)
                            == Some(seat)
                    })
                    .map(|card| {
                        let (row, exit) = crate::messaging::task_row(card);
                        Clip {
                            id: Id(seat, card.id.to_string()),
                            row,
                            exit,
                            day: card
                                .updated
                                .as_deref()
                                .and_then(|s| s.get(..10))
                                .unwrap_or("Undated")
                                .to_owned(),
                        }
                    })
                    .collect()
            } else {
                scene
                    .tasks
                    .iter()
                    .filter(|(id, ..)| *id == seat)
                    .map(|(_, id, row, exit)| Clip {
                        id: Id(seat, id.clone()),
                        row: row.clone(),
                        exit: *exit,
                        day: "Undated".into(),
                    })
                    .collect()
            };
        rows.sort_by_key(|clip| match clip.row.state.as_str() {
            "claimed" | "in_progress" => 0,
            "reported" => 1,
            "rejected" => 2,
            _ => 3,
        });
        rows
    }
    fn key(&mut self, logical_key: &Key, state: ElementState, pointer: Point) -> Option<Pick> {
        if !state.is_pressed() {
            return None;
        }
        match logical_key.as_ref() {
            Key::Named(NamedKey::Space) | Key::Character(" ") => {
                return Some(Pick::Mode(if self.deck.mode == Mode::Arrange {
                    Mode::Session
                } else {
                    Mode::Arrange
                }));
            }
            Key::Character("p" | "P") => return Some(Pick::Pin),
            Key::Named(NamedKey::ArrowRight) => {
                self.deck.reveal = true;
                return self.deck.step(true);
            }
            Key::Named(NamedKey::ArrowLeft) => {
                self.deck.reveal = true;
                return self.deck.step(false);
            }
            Key::Named(NamedKey::Enter) => {
                return self.deck.selected.as_ref().map(|id| Pick::Go(id.0));
            }
            Key::Named(NamedKey::Escape) if self.only.is_some() || self.deck.pinned => {
                return Some(Pick::Home);
            }
            Key::Named(NamedKey::Escape) => return Some(Pick::Close),
            Key::Character("0") => return Some(Pick::Home),
            Key::Character("+" | "=") => self.camera.zoom(pointer, 1.25),
            Key::Character("-") => self.camera.zoom(pointer, 0.8),
            _ => {}
        }
        None
    }
    fn pick(&self, [x, y]: Point) -> Option<Pick> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| x >= r.x && x < r.right() && y >= r.y && y < r.bottom())
            .map(|(_, p)| *p)
    }
    pub(crate) fn moving_windows(&self) -> Option<(&wgpu::Texture, &[(Rect, Rect)])> {
        self.snapshot
            .as_ref()
            .map(|texture| (texture, self.moves.as_slice()))
    }
    pub(crate) fn bar(&self) -> Vec<c::Paint> {
        let mut ops = vec![c::Paint::Draw(self.strip.clone())];
        ops.extend(self.miniatures.iter().cloned());
        ops
    }
    pub(crate) fn layout(
        &mut self,
        scene: &Scene,
        [width, height]: Point,
        now: Instant,
    ) -> Result<Vec<(SeatId, Rect)>, String> {
        let mut tabs = windows(scene);
        self.canvas.clear();
        self.moves.clear();
        self.tiles.clear();
        let progress = self
            .flight
            .as_ref()
            .map_or(1., |flight| flight.progress(now));
        let bar = self.spaces(
            scene,
            &tabs,
            [width, height],
            ((progress - 0.24) / 0.76).clamp(0., 1.),
        )?;

        tabs.retain(|w| self.only.is_none_or(|id| id == w.swarm));
        let mut clips = vec![];
        for window in &tabs {
            for id in window.tree.leaves() {
                if scene.seat_index.contains_key(&id) {
                    clips.extend(self.assignments(scene, window.swarm, id));
                }
            }
        }
        self.deck.collect(clips, scene.focused());
        if self.deck.pinned {
            tabs.retain(|w| {
                w.tree
                    .leaves()
                    .iter()
                    .any(|id| self.deck.clips.iter().any(|c| c.id.0 == *id))
            });
        }
        if progress > 0.92 {
            self.controls(scene, width, height, bar)
        }
        let buttons = std::mem::take(&mut self.hits);
        let bar = bar + 36.;
        let mut bg = DrawList::default();
        let desktop = Rect::new(0., 0., width, height);
        bg.rect(desktop, 0., Color::hex("#0C1124"));
        bg.push(Prim::Gloss {
            rect: desktop,
            radii: [0.; 4],
            color: Color::hex("#5465AF").alpha(0.36),
        });
        if self.deck.mode == Mode::Arrange && self.flight.is_none() {
            self.arrangement(scene, &mut bg, width, bar, height)?;
            self.hits.extend(buttons);
            self.canvas.insert(0, c::Paint::Draw(bg));
            return Ok(vec![]);
        }
        let total = tabs.len()
            + if self.only.is_none() && !self.deck.pinned {
                self.remote.len()
            } else {
                0
            };
        let n = total.max(1);
        let area = (height - bar - 58.).max(1.);
        // Optimize for readable seats, including the last, incomplete row of tabs.
        let largest = tabs
            .iter()
            .map(|w| w.tree.leaves().len())
            .max()
            .unwrap_or(1)
            .max(1);
        let (cols, cell_w, cell_h) = (1..=n)
            .map(|cols| {
                let w = width / cols as f32;
                let h = area / n.div_ceil(cols) as f32;
                let (_, sw, sh) = seat_grid(largest, w, h);
                (cols, w, h, sw.min(sh * 1.35))
            })
            .max_by(|a, b| a.3.total_cmp(&b.3))
            .map(|(c, w, h, _)| (c, w, h))
            .unwrap();
        let camera = self.camera;
        let mut bounds = vec![];
        let ctx = scene.ui_context();
        if total == 0 {
            caption(
                &mut bg,
                Rect::new(0., height / 2., width, 32.),
                "No open windows",
                false,
            )
        }
        for i in 0..total {
            let row = i / cols;
            let count = cols.min(n - row * cols);
            let center = (width - count as f32 * cell_w) * 0.5 + cell_w * ((i % cols) as f32 + 0.5);
            let cx = camera.origin[0] + center * camera.scale;
            let cy = camera.origin[1] + (bar + 9. + (row as f32 + 0.5) * cell_h) * camera.scale;
            let w = cell_w * camera.scale * 0.96;
            let h = cell_h * camera.scale * 0.96;
            let x = cx - w / 2.;
            let y = cy - h / 2.;
            let header = (h * 0.14).min(38.);
            let Some(window) = tabs.get(i) else {
                let index = i - tabs.len();
                let (_, name, rows) = &self.remote[index];
                let region = Rect::new(x, y, w, h);
                self.hits.push((region, Pick::Host(index)));
                bg.rect(region, 10., Color::hex("#131D35"));
                bg.line(
                    [x + 10., y + header],
                    [x + w - 10., y + header],
                    1.,
                    Color::hex("#355282"),
                );
                caption(&mut bg, Rect::new(x, y, w, header), name, true);
                let count = ((h - header) / 20.).floor().max(0.) as usize;
                for (j, row) in rows.iter().take(count).enumerate() {
                    let more;
                    let text = if j + 1 == count && rows.len() > count {
                        more = format!("+{} more · zoom in", rows.len() - j);
                        &more
                    } else {
                        row
                    };
                    caption(
                        &mut bg,
                        Rect::new(x, y + header + j as f32 * 20., w, 20.),
                        text,
                        row.contains(" · "),
                    );
                }
                continue;
            };
            let tint = swarm_accent(scene, window.swarm);
            if progress > 0.7 && header >= 21. {
                paint_text(
                    scene,
                    &mut self.canvas,
                    Rect::new(x, y, w, header),
                    mc::swarm(&window.name, tint),
                )?;
            }
            let mut leaves = window.tree.leaves();
            if self.deck.pinned {
                leaves.retain(|id| self.deck.clips.iter().any(|c| c.id.0 == *id));
            }
            // Keep split order, but give even a narrow split a legible caption.
            let n = leaves.len().max(1);
            let (cols, sw, sh) = seat_grid(n, w, h - header);
            for (i, id) in leaves.into_iter().enumerate() {
                let Some(&index) = scene.seat_index.get(&id) else {
                    continue;
                };
                let seat = &scene.seats[index];
                let pad = (sw * 0.04).min(7.);
                let tile = Rect::new(
                    x + (i % cols) as f32 * sw + pad,
                    y + header + (i / cols) as f32 * sh,
                    sw - 2. * pad,
                    sh,
                );
                if self.flight.is_none()
                    && (tile.right() < 0.
                        || tile.bottom() < bar
                        || tile.x > width
                        || tile.y > height)
                {
                    continue;
                }
                // Each seat in the row owns the same caption space, independent of history.
                let work: Vec<_> = self
                    .deck
                    .clips
                    .iter()
                    .enumerate()
                    .filter_map(|(i, c)| (c.id.0 == id).then_some(i))
                    .collect();
                let orbit =
                    self.deck.mode == Mode::Orbit && !work.is_empty() && tile.w > 130. && sh > 125.;
                let footer = (sh * 0.46).min(if tile.w < 400. { 84. } else { 94. });
                let ph = sh - footer;
                let target = if orbit {
                    Rect::new(
                        tile.x + tile.w * 0.18,
                        tile.y + ph * 0.17,
                        tile.w * 0.64,
                        ph * 0.66,
                    )
                } else {
                    Rect::new(tile.x, tile.y, tile.w, ph)
                };
                let outer = tile;
                self.tiles.push((id, target));
                let tile = self
                    .flight
                    .as_ref()
                    .map_or(target, |flight| flight.project(id, target, progress));
                if tile.w < 1. || tile.h < 1. {
                    continue;
                }
                self.hits.push((
                    Rect::new(tile.x, tile.y, tile.w, tile.h + (sh - ph) * progress),
                    Pick::Go(id),
                ));
                let ph = tile.h;
                if progress > 0.70 {
                    let focused = self
                        .deck
                        .selected
                        .as_ref()
                        .map(|key| key.0)
                        .or_else(|| scene.focused())
                        == Some(id);
                    surface(
                        &mut bg,
                        tile,
                        Color::hex("#101426"),
                        if focused {
                            Color::hex("#79BFFF")
                        } else {
                            Color::hex(tint).alpha(0.34)
                        },
                        focused,
                    );
                }
                if footer >= 18. && progress > 0.92 {
                    let base = Rect::new(outer.x, outer.y, outer.w, sh - footer);
                    self.paint_assignments(
                        scene,
                        base,
                        id,
                        &work,
                        footer - if orbit || work.is_empty() { 0. } else { 18. },
                    )?;
                    let n = work.len() as f32;
                    for (j, &index) in work.iter().enumerate() {
                        let rect = if orbit {
                            let a = std::f32::consts::TAU * j as f32 / n;
                            // A rounded rectangle keeps the track clear of the pane corners.
                            let radius = (a.sin().powi(6) + a.cos().powi(6)).powf(-1. / 6.);

                            let size = (base.h * 0.125)
                                .min(base.w * 0.09)
                                .min(22.)
                                .min(base.h.min(base.w) * 2.45 / n);
                            Rect::new(
                                base.x + base.w * (0.5 + 0.45 * radius * a.sin()) - size / 2.,
                                base.y + base.h * (0.5 - 0.43 * radius * a.cos()) - size / 2.,
                                size,
                                size,
                            )
                        } else {
                            let step = (base.w / n).min(62.);
                            Rect::new(
                                base.x + j as f32 * step,
                                outer.bottom() - 20.,
                                step * 0.83,
                                12.,
                            )
                        };
                        if outer.h > 50. {
                            self.clip(&mut bg, index, rect, orbit)
                        }
                    }
                }
                if self.snapshot.is_some()
                    && let Some((_, from)) = self.captured.iter().find(|(key, _)| *key == id)
                    && from.x >= 0.
                    && from.y >= 0.
                    && from.right() <= width
                    && from.bottom() <= height
                {
                    self.moves.push((*from, tile));
                    bounds.push((id, tile));
                    continue;
                }
                let zoom = (tile.w / 520.).min(ph / 180.).clamp(0.001, 1.);
                let zoom = if self.flight.is_some() && progress < 0.42 {
                    1. + (zoom - 1.) * progress / 0.42
                } else {
                    zoom
                };
                let rect = Rect::new(0., 0., tile.w / zoom, ph / zoom);
                let layout = scene
                    .pane_layout(
                        Slot::Seat(id),
                        rect,
                        &scene.seats,
                        now,
                        false,
                        Some(Color::hex(tint).mix(Color::hex("#151D36"), 0.36)),
                    )?
                    .scaled_at([tile.x, tile.y], zoom)
                    .ok_or("invalid overview scale")?;
                let mut labels = DrawList::default();
                if let Some(b) = pane_body(&layout)
                    && b.w > 0.
                    && b.h > 0.
                {
                    bounds.push((id, b));
                    if !scene.live {
                        sample_output(&mut labels, b, &seat.title, index);
                    }
                }
                self.canvas.extend(c::paint(&layout, ctx));
                self.canvas.push(c::Paint::Draw(labels));
            }
        }
        self.hits.extend(buttons);
        self.canvas.insert(0, c::Paint::Draw(bg));
        Ok(bounds)
    }
}

impl App {
    pub(crate) fn paint_workspace(
        &mut self,
        layouts: &[c::Layout],
        size: Point,
    ) -> (Vec<c::Paint>, Vec<c::Paint>) {
        c::split_rims(match &mut self.spatial {
            Some(view) => {
                let mut ops = std::mem::take(&mut view.canvas);
                if let Some(f) = &view.flight {
                    let p = (f.progress(self.clock_frame.now) * 2.).min(1.);
                    if p < 1. {
                        for (i, l) in layouts.iter().take(2).enumerate() {
                            let r = l.rect;
                            let at = if i == 0 {
                                [r.x, r.y - r.h * p]
                            } else {
                                [r.x - r.w * p, r.y]
                            };
                            if let Some(slide) = l.scaled_at(at, 1.) {
                                ops.extend(c::paint(&slide, self.scene.ui_context()))
                            }
                        }
                    }
                }
                ops
            }
            None => self.scene.paint(layouts, size, None, None),
        })
    }
    pub(crate) fn spatial_event(&mut self, event: &WindowEvent) -> bool {
        let Some(view) = &mut self.spatial else {
            return false;
        };
        let mut action = None;
        match event {
            WindowEvent::KeyboardInput { event: key, .. } => {
                if self.modifiers.super_key()
                    && matches!(
                        key.physical_key,
                        PhysicalKey::Code(KeyCode::KeyQ | KeyCode::KeyW)
                    )
                {
                    return false;
                }
                action = if key.state.is_pressed()
                    && !key.repeat
                    && key.physical_key == PhysicalKey::Code(KeyCode::KeyM)
                    && self.modifiers == crate::ModifiersState::SUPER | crate::ModifiersState::SHIFT
                {
                    self.keyboard.consumed(key.physical_key, key.state);
                    self.toggle_spatial();
                    return true;
                } else {
                    if key.repeat
                        && !matches!(
                            key.logical_key,
                            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight)
                        )
                    {
                        None
                    } else {
                        view.key(&key.logical_key, key.state, self.pointer)
                    }
                };
                self.keyboard.consumed(key.physical_key, key.state);
            }
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self.window.as_ref().map_or(1., |w| w.scale_factor() as f32);
                self.pointer = [position.x as f32 / scale, position.y as f32 / scale];
                if let Some((start, origin)) = view.drag {
                    view.camera.origin =
                        std::array::from_fn(|i| origin[i] + self.pointer[i] - start[i]);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y * 0.14,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 * 0.003,
                };
                if view.deck.mode == Mode::Arrange {
                    view.deck.scroll -= dy * 280.;
                } else {
                    view.camera.zoom(self.pointer, dy.clamp(-1., 1.).exp());
                }
            }
            WindowEvent::PinchGesture { delta, .. } => {
                view.camera.zoom(self.pointer, (*delta as f32).exp());
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if state.is_pressed() {
                    view.drag = Some((self.pointer, view.camera.origin))
                } else if let Some(([x, y], _)) = view.drag.take()
                    && (x - self.pointer[0]).hypot(y - self.pointer[1]) < 4.
                {
                    let [x, y] = self.pointer;
                    action = view.pick([x, y]);
                }
            }
            WindowEvent::Focused(false) => {
                view.drag = None;
                return false;
            }
            WindowEvent::MouseInput { .. } | WindowEvent::Ime(_) => return true,
            _ => return false,
        }
        self.spatial_action(action);
        true
    }

    fn spatial_action(&mut self, action: Option<Pick>) {
        let Some(view) = &mut self.spatial else {
            return;
        };
        if let Some(pick @ (Pick::Close | Pick::Go(_))) = action
            && !self.clock.is_frozen()
        {
            let now = self.clock.now();
            if let Some(flight) = &mut view.flight {
                flight.reverse(now, Some(pick));
            } else {
                let mut source = self.focus_bounds.clone();
                if let Pick::Go(id) = pick
                    && !source.iter().any(|(seat, _)| *seat == id)
                    && let Some(window) = windows(&self.scene)
                        .into_iter()
                        .find(|w| w.tree.contains(id))
                {
                    let size = self.solved_size;
                    let left = self.scene.sidebar_width_for(size);
                    let top = bbt_ui_model::STYLE.spacing.title_bar as f32;
                    let region =
                        Rect::new(left, top, (size[0] - left).max(1.), (size[1] - top).max(1.));
                    source = bbt_ui_model::layout::stage_split(window.tree, region, self.scene.rim)
                        .panes;
                }
                view.snapshot = self.gpu.as_ref().map(|gpu| gpu.window_snapshot());
                view.captured = view.tiles.clone();
                view.flight = Some(Flight::back(now, pick, source));
            }
            self.request_redraw();
            return;
        }
        self.finish_spatial(action);
    }
    fn finish_spatial(&mut self, action: Option<Pick>) {
        let Some(view) = &mut self.spatial else {
            return;
        };
        match action {
            Some(
                pick @ (Pick::Mode(_) | Pick::Group(_) | Pick::Task(_) | Pick::Pin | Pick::Pinned),
            ) => {
                if matches!(pick, Pick::Pinned) {
                    view.only = None;
                    view.camera = Camera::default();
                }
                view.deck.apply(pick);
            }
            Some(Pick::Home) => {
                view.deck.pinned = false;
                view.only = None;
                view.camera = Camera::default();
            }
            Some(Pick::Close) => self.spatial = None,
            Some(Pick::Filter(swarm)) => {
                view.deck.pinned = false;
                view.only = swarm;
                view.camera = Camera::default();
            }
            Some(Pick::Host(index)) => {
                if let Some((machine, _, _)) = view.remote.get(index) {
                    let machine = machine.clone();
                    self.spatial = None;
                    self.open_wormhole(Some(machine));
                }
            }
            Some(Pick::Go(id)) => {
                self.spatial = None;
                if !self.fake {
                    self.navigate_to(&format!("seat:{id}"))
                }
            }
            None => {}
        }
        self.request_redraw();
    }

    pub(crate) fn spatial_input(
        &mut self,
        input: &bbt_proto::gui::UiInput,
    ) -> Result<bool, String> {
        use bbt_proto::gui::UiInput;
        let Some(view) = &mut self.spatial else {
            return Ok(false);
        };
        let action = match input {
            UiInput::Key { .. } => {
                let key = self.keyboard.structured(input)?;
                if key.physical_key == PhysicalKey::Code(KeyCode::KeyM)
                    && key.modifiers.state
                        == crate::ModifiersState::SUPER | crate::ModifiersState::SHIFT
                {
                    self.keyboard.consumed(key.physical_key, key.state);
                    if key.state.is_pressed() && !key.repeat {
                        self.toggle_spatial()
                    }
                    return Ok(true);
                }
                let action = if key.repeat
                    && !matches!(
                        key.logical_key,
                        Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight)
                    ) {
                    None
                } else {
                    view.key(&key.logical_key, key.state, self.pointer)
                };
                self.keyboard.consumed(key.physical_key, key.state);
                action
            }
            UiInput::Click { x, y, .. } => view.pick([*x as f32, *y as f32]),
            UiInput::Wheel { x, y, dy } => {
                if view.deck.mode == Mode::Arrange {
                    view.deck.scroll -= *dy as f32;
                } else {
                    view.camera.zoom(
                        [*x as f32, *y as f32],
                        (*dy as f32 * 0.003).clamp(-1., 1.).exp(),
                    );
                }
                None
            }
            _ => None,
        };
        self.spatial_action(action);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bbt_ui_model::{Swarm, Tab, TabId};
    #[test]
    fn swarm_strip_filters_and_escape_restores_the_original_view() {
        if crate::lazy_projection_tests::isolated_ui_case(
            "scene::spatial::tests::swarm_strip_filters_and_escape_restores_the_original_view",
        ) {
            return;
        }
        let (mut app, _) = crate::lazy_projection_tests::fixture();
        app.scene = Scene::new();
        let original = app.scene.focused();
        app.startup.visible = false;
        app.key_input(&crate::chrome_input("cmd-shift-m").unwrap());
        assert!(app.spatial.is_some());
        let later = app.clock.now() + std::time::Duration::from_secs(1);
        app.advance_spatial(later);
        app.key_input(&crate::chrome_input("cmd-shift-m").unwrap());
        app.advance_spatial(later);
        assert!(app.spatial.is_none());
        app.key_input(&crate::chrome_input("cmd-shift-m").unwrap());
        app.advance_spatial(app.clock.now() + std::time::Duration::from_secs(1));
        assert!(!app.spatial_moving());
        let view = app.spatial.as_mut().unwrap();
        view.layout(&app.scene, [960., 720.], Instant::now())
            .unwrap();
        let pick = view.pick([710., 22.]);
        assert!(matches!(pick,Some(Pick::Filter(Some(id))) if id==SwarmId::from_u128(3)));
        app.spatial_action(pick);
        let view = app.spatial.as_mut().unwrap();
        assert_eq!(
            view.layout(&app.scene, [960., 720.], Instant::now())
                .unwrap()
                .len(),
            8
        );
        let reset = view.key(
            &Key::Named(NamedKey::Escape),
            ElementState::Pressed,
            [0.; 2],
        );
        app.spatial_action(reset);
        assert!(app.spatial.as_ref().unwrap().only.is_none());
        let close = app.spatial.as_mut().unwrap().key(
            &Key::Named(NamedKey::Escape),
            ElementState::Pressed,
            [0.; 2],
        );
        app.spatial_action(close);
        app.advance_spatial(app.clock.now() + std::time::Duration::from_secs(1));
        assert!(app.spatial.is_none());
        assert_eq!(original, app.scene.focused());
    }
    #[test]
    fn work_is_scoped_to_the_assignee_and_caption_selects_the_same_seat() {
        let mut scene = Scene::new();
        let seat = SeatId::from_u128(0);
        for (n, state) in ["claimed", "reported", "accepted", "done", "claimed"]
            .into_iter()
            .enumerate()
        {
            scene.tasks.push((
                SeatId::from_u128(if n == 4 { 1 } else { 0 }),
                n.to_string(),
                bbt_ui::modules::seat_row::TaskRow {
                    title: format!("job {n}"),
                    state: state.into(),
                    bug: false,
                    violates: None,
                    constrains: None,
                    waits: None,
                    may_accept: false,
                },
                None,
            ));
        }
        let mut view = Composer::default();
        let rows = view.assignments(&scene, SwarmId::from_u128(1), seat);
        assert_eq!(
            rows.iter()
                .map(|t| t.row.title.as_str())
                .collect::<Vec<_>>(),
            ["job 0", "job 1", "job 2", "job 3"]
        );
        let bounds = view.layout(&scene, [960., 720.], Instant::now()).unwrap();
        let r = bounds.iter().find(|(id, _)| *id == seat).unwrap().1;
        assert!(matches!(view.pick([r.x+r.w/2.,r.bottom()+26.]),Some(Pick::Go(id)) if id==seat));
    }
    #[test]
    fn scoped_replies_never_leak_between_swarms_or_assignees() {
        use crate::messaging::{Reply, Results};
        use bbt_proto::messaging::{TaskCard, TaskResponse};
        let mut view = Composer::default();
        let scene = Scene::new();
        let seat = SeatId::from_u128(2);
        let mut results = Results::default();
        for n in 1..=2 {
            let swarm = SwarmId::from_u128(n);
            let records = view.records.entry(swarm).or_default();
            records.select(swarm);
            for cmd in records.commands_with_messaging(false) {
                if let crate::live::UiMsg::Task { id, .. } = cmd {
                    results.push(
                        id,
                        Reply::Task(TaskResponse::Items {
                            items: vec![TaskCard {
                                id,
                                path: format!("tasks/{n}.den"),
                                title: format!("work {n}"),
                                status: "claimed".into(),
                                assignee: Some(format!("seat:{seat}")),
                                delegated_by: None,
                                updated: None,
                                verify: None,
                                touches: vec![],
                            }],
                            next: None,
                        }),
                    );
                }
            }
        }
        for records in view.records.values_mut() {
            records.replies(&results);
        }
        for n in 1..=2 {
            let swarm = SwarmId::from_u128(n);
            assert_eq!(
                view.assignments(&scene, swarm, seat)[0].row.title,
                format!("work {n}")
            );
            assert!(
                view.assignments(&scene, swarm, SeatId::from_u128(3))
                    .is_empty()
            );
        }
    }
    #[test]
    fn machines_do_not_merge_identical_remote_swarms_or_route_to_local_seats() {
        use serde_json::json;
        let seat = json!({"swarm":"same","name":"Nyx","swarm_name":"build","activity":"running","tasks":["Compile"]});
        let remote = remote_windows(
            &json!([{"machine":"East","seats":[seat]},{"machine":"West","seats":[seat]},{"machine":"North","status":"Disconnected"}]),
        );
        assert_eq!(remote.len(), 3);
        assert_eq!(remote[0].2[1], "Compile");
        assert_eq!(remote[2].2[0], "Disconnected");
        let mut scene = Scene::new();
        scene.live = true;
        scene.swarms.clear();
        let mut view = Composer {
            remote,
            ..Default::default()
        };
        assert!(
            view.layout(&scene, [1200., 800.], Instant::now())
                .unwrap()
                .is_empty()
        );
        for (i, (rect, pick)) in view.hits.iter().take(3).enumerate() {
            assert!(matches!(pick,Pick::Host(j) if *j==i));
            assert!(matches!(view.pick([rect.x+5.,rect.y+5.]),Some(Pick::Host(j)) if j==i));
        }
    }
    #[test]
    fn every_native_window_is_visible_and_selectable() {
        let mut scene = Scene::new();
        let mut view = Composer::default();
        for size in [[960., 720.], [1728., 1117.], [800., 600.]] {
            let bounds = view.layout(&scene, size, Instant::now()).unwrap();
            assert_eq!(bounds.len(), 15);
            for (id, r) in &bounds {
                assert!(r.x >= 0. && r.y >= 52. && r.right() <= size[0] && r.bottom() <= size[1]);
                assert!(
                    matches!(view.pick([r.x+r.w/2.,r.y+r.h/2.]),Some(Pick::Go(hit)) if hit==*id)
                );
            }
        }
        view.only = Some(SwarmId::from_u128(3));
        assert_eq!(
            view.layout(&scene, [960., 720.], Instant::now())
                .unwrap()
                .len(),
            8
        );
        scene.live = true;
        scene.swarms = vec![];
        assert!(
            view.layout(&scene, [960., 720.], Instant::now())
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn inactive_tabs_and_collapsed_swarms_are_included_without_changing_focus() {
        let mut scene = Scene::new();
        scene.live = true;
        let tab = |n| {
            Tab::new(
                TabId::from_u128(n),
                "window",
                SplitNode::Leaf(SeatId::from_u128(n)),
            )
        };
        scene.swarms = vec![
            Swarm::new(SwarmId::from_u128(1), "one", vec![tab(0), tab(1)]),
            Swarm::new(SwarmId::from_u128(2), "two", vec![tab(2)]),
        ];
        scene.tree = Some(scene.swarms[0].tabs[0].tree.clone());
        let mut view = Composer::default();
        let ids = |v: &mut Composer| {
            v.layout(&scene, [1300., 800.], Instant::now())
                .unwrap()
                .into_iter()
                .map(|(id, _)| id)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&mut view),
            (0..3).map(SeatId::from_u128).collect::<Vec<_>>()
        );
        view.only = Some(SwarmId::from_u128(2));
        assert_eq!(ids(&mut view), vec![SeatId::from_u128(2)]);
        assert_eq!(scene.focused(), Some(SeatId::from_u128(0)));
        assert!(scene.open_swarms.is_empty());
    }
    #[test]
    fn zoom_and_reset_preserve_the_point_under_the_cursor() {
        let mut view = Composer::default();
        view.layout(&Scene::new(), [960., 720.], Instant::now())
            .unwrap();
        let point = [120., 300.];
        view.key(&Key::Character("-".into()), ElementState::Pressed, point);
        let cam = view.camera;
        for (i, v) in point.iter().enumerate() {
            assert!((cam.origin[i] + cam.scale * v - v).abs() < 0.01);
        }
        assert!(matches!(
            view.key(&Key::Character("0".into()), ElementState::Pressed, point),
            Some(Pick::Home)
        ));
    }
}
