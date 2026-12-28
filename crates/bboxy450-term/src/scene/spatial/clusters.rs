// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Task clips for Mission Control. Inspired by Ableton Live's Session and
//! Arrangement views (https://www.ableton.com/en/live/).
use super::*;
use bbt_ui::modules::seat_row::TaskRow;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Session,
    Arrange,
    Orbit,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Group {
    #[default]
    Seat,
    Outcome,
    Day,
}
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Id(pub SeatId, pub String);
pub(super) struct Clip {
    pub id: Id,
    pub row: TaskRow,
    pub exit: Option<i32>,
    pub day: String,
}
#[derive(Default)]
pub(super) struct Deck {
    pub mode: Mode,
    pub group: Group,
    pub clips: Vec<Clip>,
    pub selected: Option<Id>,
    pins: std::collections::HashSet<Id>,
    pub pinned: bool,
    pub scroll: f32,
    pub reveal: bool,
}
impl Clip {
    fn color(&self) -> Color {
        Color::hex(match self.row.state.as_str() {
            "claimed" | "in_progress" => "#FFCA62",
            "reported" => "#95B7FF",
            "rejected" | "failed" => "#FF8290",
            "done" | "accepted" => "#70DFBE",
            _ => "#ABAAC6",
        })
    }
}
impl Deck {
    pub fn collect(&mut self, mut clips: Vec<Clip>, focus: Option<SeatId>) {
        if self.pinned {
            clips.retain(|c| self.pins.contains(&c.id))
        }
        if !clips.iter().any(|c| Some(&c.id) == self.selected.as_ref()) {
            self.selected = clips
                .iter()
                .find(|c| Some(c.id.0) == focus)
                .or(clips.first())
                .map(|c| c.id.clone());
        }
        self.clips = clips;
    }
    pub fn current(&self) -> Option<usize> {
        self.clips
            .iter()
            .position(|c| Some(&c.id) == self.selected.as_ref())
    }
    pub fn step(&self, forward: bool) -> Option<Pick> {
        let i = self.current()?;
        let n = self.clips.len();
        Some(Pick::Task((i + if forward { 1 } else { n - 1 }) % n))
    }
    pub fn apply(&mut self, pick: Pick) {
        match pick {
            Pick::Mode(m) => self.mode = m,
            Pick::Group(g) => self.group = g,
            Pick::Task(i) => self.selected = self.clips.get(i).map(|c| c.id.clone()),
            Pick::Pin => {
                if let Some(id) = &self.selected {
                    if !self.pins.insert(id.clone()) {
                        self.pins.remove(id);
                    }
                    if self.pins.is_empty() {
                        self.pinned = false
                    }
                }
            }
            Pick::Pinned => self.pinned = !self.pinned && !self.pins.is_empty(),
            _ => return,
        }
        self.reveal |= !matches!(pick, Pick::Task(_) | Pick::Pin);
    }
}
impl Composer {
    pub(super) fn controls(&mut self, scene: &Scene, width: f32, height: f32, bar: f32) {
        let arranging = self.deck.mode == Mode::Arrange;
        let count = if arranging { 8. } else { 5. };
        let step = ((width - 12.) / count).clamp(1., 108.);
        let mut x = (width - step * count) / 2.;
        self.strip
            .rect(Rect::new(0., bar, width, 36.), 0., Color::hex("#11172B"));
        let mut button = |label: &str, active: bool, pick| {
            let r = Rect::new(x, bar + 4., (step - 4.).max(1.), 27.);
            self.strip.rect(
                r,
                7.,
                Color::hex(if active { "#485586" } else { "#202942" }),
            );
            caption(&mut self.strip, r, label, active);
            self.hits.push((r, pick));
            x += step;
        };
        for (name, m) in [
            ("Session", Mode::Session),
            ("Arrange", Mode::Arrange),
            ("Orbit", Mode::Orbit),
        ] {
            button(name, self.deck.mode == m, Pick::Mode(m));
        }
        if arranging {
            for (name, g) in [
                ("Seat", Group::Seat),
                ("Outcome", Group::Outcome),
                ("Day", Group::Day),
            ] {
                button(name, self.deck.group == g, Pick::Group(g))
            }
        }
        let pinned = self
            .deck
            .selected
            .as_ref()
            .is_some_and(|s| self.deck.pins.contains(s));
        button(if pinned { "Unpin" } else { "Pin  P" }, pinned, Pick::Pin);
        button(
            &format!("Pinned {}", self.deck.pins.len()),
            self.deck.pinned,
            Pick::Pinned,
        );
        let r = Rect::new(0., height - 40., width, 40.);
        self.strip.rect(r, 0., Color::hex("#141C36"));
        if let Some(i) = self.deck.current() {
            let c = &self.deck.clips[i];
            let id = c.id.0;
            let name = &scene.seats[scene.seat_index[&id]].name;
            let exit = c.exit.map(|e| format!("  ·  exit {e}")).unwrap_or_default();
            self.strip
                .rect(Rect::new(10., r.y + 9., 4., 22.), 2., c.color());
            caption(
                &mut self.strip,
                Rect::new(18., r.y, width - 24., 40.),
                &format!("{name}   /   {}{exit}   ·   {}", c.row.state, c.row.title),
                true,
            );
            self.hits.push((r, Pick::Go(id)));
        } else {
            caption(
                &mut self.strip,
                r,
                "Space switches views   ·   Arrows select a task   ·   P pins",
                false,
            )
        }
    }
    pub(super) fn clip(&mut self, draw: &mut DrawList, i: usize, r: Rect, round: bool) {
        let c = &self.deck.clips[i];
        let selected = Some(&c.id) == self.deck.selected.as_ref();
        let radius = if round { r.w / 2. } else { 4. };
        if selected {
            draw.rect(
                Rect::new(r.x - 2., r.y - 2., r.w + 4., r.h + 4.),
                radius + 2.,
                Color::hex("#FFFFFF"),
            )
        }
        draw.rect(r, radius, c.color().alpha(if selected { 1. } else { 0.77 }));
        if self.deck.pins.contains(&c.id) {
            draw.rect(
                Rect::new(r.x + r.w / 2. - 2., r.y + r.h / 2. - 2., 4., 4.),
                2.,
                Color::hex("#15182C"),
            )
        }
        self.hits.push((r, Pick::Task(i)));
    }
    pub(super) fn arrangement(
        &mut self,
        scene: &Scene,
        draw: &mut DrawList,
        width: f32,
        top: f32,
        height: f32,
    ) -> Result<(), String> {
        let mut lanes: Vec<(String, Vec<usize>)> = vec![];
        for (i, c) in self.deck.clips.iter().enumerate() {
            let name = match self.deck.group {
                Group::Seat => scene.seats[scene.seat_index[&c.id.0]].name.clone(),
                Group::Outcome => c.row.state.clone(),
                Group::Day => c.day.clone(),
            };
            if let Some((_, items)) =
                lanes
                    .iter_mut()
                    .find(|(label, items)| match self.deck.group {
                        Group::Seat => self.deck.clips[items[0]].id.0 == c.id.0,
                        _ => label == &name,
                    })
            {
                items.push(i)
            } else {
                lanes.push((name, vec![i]))
            }
        }
        if lanes.is_empty() {
            caption(
                draw,
                Rect::new(0., top, width, 60.),
                "No matching tasks",
                false,
            );
            return Ok(());
        }
        let left = (width * 0.2).min(175.);
        let cols = ((width - left) / 190.).max(1.) as usize;
        let step = (width - left - 10.).max(1.) / cols as f32;
        let mut y = top + 10.;
        let mut boxes = vec![];
        let bottom = height - 40.;
        for (name, items) in &lanes {
            for (j, &i) in items.iter().enumerate() {
                let r = Rect::new(
                    left + step * (j % cols) as f32,
                    y + 84. * (j / cols) as f32,
                    (step - 8.).max(1.),
                    76.,
                );
                if self.deck.reveal && Some(&self.deck.clips[i].id) == self.deck.selected.as_ref() {
                    if r.y - self.deck.scroll < top || r.bottom() - self.deck.scroll > bottom {
                        self.deck.scroll = (r.y - top - 10.).max(0.);
                    }
                }
                boxes.push((i, r, j == 0, name));
            }
            y += items.len().div_ceil(cols) as f32 * 84. + 12.;
        }
        self.deck.reveal = false;
        self.deck.scroll = self.deck.scroll.clamp(0., (y - bottom).max(0.));
        for (i, mut r, label, name) in boxes {
            r.y -= self.deck.scroll;
            if r.bottom() < top || r.y > bottom {
                continue;
            }
            if label {
                caption(draw, Rect::new(0., r.y, left, r.h), name, true)
            }
            let c = &self.deck.clips[i];
            let selected = Some(&c.id) == self.deck.selected.as_ref();
            surface(
                draw,
                r,
                c.color().mix(Color::hex("#101626"), 0.83),
                if selected {
                    Color::hex("#FFFFFF")
                } else {
                    c.color().alpha(0.6)
                },
                selected,
            );
            let seat = &scene.seats[scene.seat_index[&c.id.0]].name;
            let marker = if self.deck.pins.contains(&c.id) {
                "◆ "
            } else {
                ""
            };
            caption(
                draw,
                Rect::new(r.x, r.y + 2., r.w, 21.),
                &format!("{marker}{} · {seat}", c.row.state),
                selected,
            );
            paint_text(
                scene,
                &mut self.canvas,
                Rect::new(r.x + 9., r.y + 25., (r.w - 18.).max(1.), 44.),
                mc::assignment(&c.row.title, true, 2),
            )?;
            self.hits.push((r, Pick::Task(i)));
        }
        Ok(())
    }
}

#[test]
fn selection_survives_reorder_filter_and_view_changes() {
    let mut scene = Scene::new();
    for i in 0..20 {
        scene.tasks.push((
            SeatId::from_u128(0),
            i.to_string(),
            TaskRow {
                title: "repeated".into(),
                state: if i == 3 { "rejected" } else { "done" }.into(),
                bug: false,
                violates: None,
                constrains: None,
                waits: None,
                may_accept: false,
            },
            Some(0),
        ));
    }
    let mut v = Composer::default();
    let layout = |v: &mut Composer, scene: &Scene| {
        v.layout(scene, [1280., 800.], Instant::now()).unwrap();
    };
    layout(&mut v, &scene);
    assert_eq!(v.deck.clips[0].row.state, "rejected");
    assert_eq!(v.deck.clips[0].exit, Some(0));
    let step = v.deck.step(true).unwrap();
    v.deck.apply(step);
    v.deck.apply(Pick::Pin);
    let selected = v.deck.selected.clone();
    scene.tasks.reverse();
    for m in [Mode::Arrange, Mode::Orbit, Mode::Session] {
        v.deck.apply(Pick::Mode(m));
        layout(&mut v, &scene);
        assert!(v.deck.selected == selected);
        assert_eq!(
            v.hits
                .iter()
                .filter(|(_, p)| matches!(p, Pick::Task(_)))
                .count(),
            20
        );
    }
    v.deck.apply(Pick::Pinned);
    layout(&mut v, &scene);
    assert_eq!(v.deck.clips.len(), 1);
    assert!(v.deck.selected == selected);
    v.deck.apply(Pick::Pin);
    layout(&mut v, &scene);
    assert_eq!(v.deck.clips.len(), 20);
}
