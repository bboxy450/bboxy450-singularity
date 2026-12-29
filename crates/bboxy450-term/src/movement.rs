// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

use bbt_mux::activity::{Activity, DAY, MarkKind, RUNGS, STEPS, Step, Trailer, WEEK};
use bbt_proto::gui::Movement;
use bbt_ui_model::{
    TOKENS, Theme,
    draw::{Color, DrawList, TextStyle, TypeScale},
    layout::Rect,
};
use std::collections::BTreeMap;

pub type Rows = Result<Movement, String>;
pub type Work = Result<Activity, String>;

#[derive(Default)]
pub struct Page {
    pub rows: Option<Rows>,
    pub activity: Option<Work>,
    /// The one view filling the window; none shows all six.
    pub view: Option<usize>,
    scroll: f32,
}

const HOUR: u64 = 3_600_000;
const NAMES: [&str; 6] = ["Field", "Chains", "Provenance", "Code", "Sessions", "Score"];
const ABOUT: [&str; 6] = [
    "Who recorded what in the last day. A lane per seat, ten minutes a cell, coloured by the strongest record in it.",
    "Every task this week as a row of seven steps. Filled is recorded, hollow is only claimed, red failed, blank has no record.",
    "Artifacts stored per day for 45 days, then the last day hour by hour beside commits, reports and record writes.",
    "Commits on main this week, a row per area. Width is lines changed; colour is whether the commit names its task.",
    "A row per agent session in birth order. Ten minutes a cell: brighter is more tool calls, red failed, amber waits on a person.",
    "Message delivery this week. Each receipt climbs a staff: sent, stored, queued, hinted, acknowledged. A cell per seat below.",
];
const WORDS: [&str; 10] = [
    "task",
    "claim",
    "report",
    "accept",
    "done",
    "rejected",
    "commit",
    "record write",
    "message",
    "spawn",
];
const TABS: f32 = 32.;
const TAB: f32 = 104.;
const STEP_NAMES: [&str; STEPS] = [
    "Brief", "Claim", "Report", "Exit 0", "Main", "Artifact", "Accept",
];
const RUNG_NAMES: [&str; 5] = ["sent", "stored", "queued", "hinted", "acked"];

fn clock(ms: u64) -> String {
    format!("{:02}:{:02}", ms / HOUR % 24, ms / 60_000 % 60)
}

fn day(ms: u64) -> String {
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = (ms / DAY) as i64 + 719_468;
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    format!(
        "{:02}-{:02}",
        if mp < 10 { mp + 3 } else { mp - 9 },
        doy - (153 * mp + 2) / 5 + 1
    )
}

fn ago(ms: u64) -> String {
    match ms / 1000 {
        s @ 0..60 => format!("{s}s"),
        s @ 60..3600 => format!("{}m", s / 60),
        s @ 3600..172_800 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86_400),
    }
}

/// The last four characters name a seat: the head of an id is its clock.
fn tail(seat: &str) -> String {
    if seat.is_empty() || seat == "~" {
        return if seat.is_empty() { "none" } else { "quiet" }.into();
    }
    let n = seat.chars().count();
    seat.chars().skip(n.saturating_sub(4)).collect()
}

#[derive(Clone, Copy)]
struct Ink {
    fg: Color,
    dim: Color,
    bg: Color,
    well: Color,
    accent: Color,
    soft: Color,
    ok: Color,
    bad: Color,
    wait: Color,
    blue: Color,
    violet: Color,
    cyan: Color,
}

impl Ink {
    fn new(theme: Theme) -> Self {
        let p = theme.palette();
        let bg = Color::hex(p.bg);
        let fg = Color::hex(p.fg);
        Self {
            fg,
            dim: Color::hex(p.fg_dim),
            bg,
            well: bg.mix(fg, 0.07),
            accent: Color::hex(p.accent),
            soft: Color::hex(p.accent_soft),
            ok: Color::hex(TOKENS.color.ui.ok),
            bad: Color::hex(TOKENS.color.state.errored),
            wait: Color::hex(TOKENS.color.state.waiting),
            blue: Color::hex("#3b8eff"),
            violet: Color::hex("#b07cff"),
            cyan: Color::hex("#38c8f0"),
        }
    }
    fn kind(self, kind: MarkKind) -> Color {
        match kind {
            MarkKind::Task => self.blue,
            MarkKind::Claim => self.wait,
            MarkKind::Report => self.violet,
            MarkKind::Accept | MarkKind::Done => self.ok,
            MarkKind::Rejected => self.bad,
            MarkKind::Commit => self.cyan,
            MarkKind::Doc => self.bg.mix(self.fg, 0.38),
            MarkKind::Message => self.bg.mix(self.fg, 0.22),
            MarkKind::Spawn => self.fg,
        }
    }
    fn step(self, i: usize) -> Color {
        [
            self.dim,
            self.blue,
            self.violet,
            self.ok,
            self.wait,
            self.cyan,
            self.fg,
        ][i]
    }
    fn rung(self, i: usize) -> Color {
        [
            self.bg.mix(self.fg, 0.3),
            self.bg.mix(self.fg, 0.55),
            self.blue,
            self.cyan,
            self.ok,
        ][i]
    }
    fn trailer(self, t: Trailer) -> Color {
        match t {
            Trailer::Task => self.ok,
            Trailer::Asked => self.wait,
            Trailer::None => self.bad,
        }
    }
}

fn text(d: &mut DrawList, x: f32, y: f32, w: f32, s: impl Into<String>, color: Color) {
    d.text(
        Rect::new(x, y, w.max(1.), 18.),
        s.into(),
        TextStyle {
            scale: TypeScale::Caption,
            mono: true,
            ..Default::default()
        },
        color,
    );
}

fn big(d: &mut DrawList, x: f32, y: f32, w: f32, s: String, color: Color) {
    d.text(
        Rect::new(x, y, w.max(1.), 24.),
        s,
        TextStyle {
            scale: TypeScale::Custom(17.),
            weight: 600,
            mono: true,
            ..Default::default()
        },
        color,
    );
}

/// Right-aligned in mono: Caption glyphs advance about 6.7 px.
fn right(d: &mut DrawList, x: f32, y: f32, s: String, color: Color) {
    let w = s.chars().count() as f32 * 6.7;
    text(d, x - w, y, w + 4., s, color);
}

/// A legend: a square and a word per entry, left to right.
fn legend(d: &mut DrawList, x: f32, y: f32, limit: f32, items: &[(Color, String)], ink: Ink) {
    let mut at = x;
    for (color, word) in items {
        let w = word.chars().count() as f32 * 6.7 + 22.;
        if at + w > limit {
            break;
        }
        d.rect(Rect::new(at, y + 4., 7., 7.), 0., *color);
        text(d, at + 11., y, w, word.clone(), ink.dim);
        at += w;
    }
}

/// A card at the pointer: the first field is its title, the rest one a line.
/// Views hand over one string with fields three spaces apart.
fn tip(d: &mut DrawList, within: Rect, pointer: [f32; 2], fields: &str, ink: Ink) {
    let lines: Vec<&str> = fields
        .split("   ")
        .map(str::trim_start)
        .filter(|l| !l.trim().is_empty())
        .collect();
    let chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f32;
    let (w, h) = (
        (chars * 6.9 + 28.).min(within.w - 8.),
        lines.len() as f32 * 17. + 16.,
    );
    let mut x = pointer[0] + 16.;
    let mut y = pointer[1] + 16.;
    if x + w > within.x + within.w - 4. {
        x = pointer[0] - 16. - w;
    }
    if y + h > within.y + within.h - 4. {
        y = pointer[1] - 16. - h;
    }
    let (x, y) = (x.max(within.x + 4.).round(), y.max(within.y + 4.).round());
    d.rect(
        Rect::new(x - 1., y - 1., w + 2., h + 2.),
        8.,
        ink.accent.alpha(0.45),
    );
    d.rect(Rect::new(x, y, w, h), 7., ink.bg.mix(ink.accent, 0.13));
    for (i, line) in lines.iter().enumerate() {
        let at = y + 7. + i as f32 * 17.;
        if i == 0 {
            d.text(
                Rect::new(x + 13., at, w - 20., 18.),
                line.to_string(),
                TextStyle {
                    scale: TypeScale::Caption,
                    weight: 700,
                    mono: true,
                    ..Default::default()
                },
                ink.fg,
            );
        } else {
            text(d, x + 13., at, w - 20., *line, ink.fg.mix(ink.dim, 0.7));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Wait,
}

/// Tasks closed within `span` that were worked here, not imported.
fn done(a: &Activity, span: u64) -> usize {
    a.tasks
        .iter()
        .filter(|t| !t.imported && t.done_ms + span > a.now_ms)
        .count()
}

/// Reported, not yet accepted or closed: these wait on a person.
fn need(a: &Activity) -> usize {
    a.tasks
        .iter()
        .filter(|t| t.done_ms == 0 && t.steps[2] == Step::Recorded && t.steps[6] == Step::Missing)
        .count()
}

/// The status line in parts, so the title bar can colour them.
pub fn status_parts(a: &Activity) -> Vec<(String, Tone)> {
    let last = a.marks.last().map_or(0, |m| m.ts_ms);
    let quiet = a.now_ms.saturating_sub(last) / 60_000;
    let need = need(a);
    vec![
        match quiet {
            0..2 => ("Moving now".into(), Tone::Good),
            2..60 => (format!("Moving {quiet} min"), Tone::Good),
            _ => (format!("Quiet {} h", quiet / 60), Tone::Wait),
        },
        (format!("· {} done/24h", done(a, DAY)), Tone::Plain),
        (format!("· {} done/7d", done(a, WEEK)), Tone::Plain),
        (
            format!("· {need} need you"),
            if need > 0 { Tone::Wait } else { Tone::Plain },
        ),
    ]
}

pub fn tone(theme: Theme, tone: Tone) -> Option<[f32; 4]> {
    let ink = Ink::new(theme);
    match tone {
        Tone::Plain => None,
        Tone::Good => Some(ink.ok.0),
        Tone::Wait => Some(ink.wait.0),
    }
}

/// Height of the sidebar panel above the swarms.
pub const PANEL: f32 = 84.;
const RANK: [MarkKind; 10] = [
    MarkKind::Rejected,
    MarkKind::Done,
    MarkKind::Accept,
    MarkKind::Report,
    MarkKind::Commit,
    MarkKind::Claim,
    MarkKind::Task,
    MarkKind::Spawn,
    MarkKind::Message,
    MarkKind::Doc,
];

/// The sidebar panel: who is moving, what got done today and what waits on a
/// person, over the day's busiest seats at half an hour a cell.
pub fn panel(r: Rect, theme: Theme, a: &Activity) -> DrawList {
    const BINS: usize = 48;
    const LANES: usize = 6;
    let ink = Ink::new(theme);
    let mut d = DrawList::default();
    // The panel is part of the sidebar: same ground, no frame.
    let ground = Color::hex(theme.palette().sidebar);
    d.clip(r, [0.; 4]);
    d.rect(r, 0., ground);
    let start = a.now_ms.saturating_sub(DAY);
    let mut lanes: BTreeMap<&str, [[u16; 10]; BINS]> = BTreeMap::new();
    let mut moving = std::collections::BTreeSet::new();
    for m in a
        .marks
        .iter()
        .filter(|m| m.ts_ms > start && !m.seat.is_empty())
    {
        let bin = (((m.ts_ms - start) * BINS as u64 / DAY) as usize).min(BINS - 1);
        let lane = lanes.entry(m.seat.as_str()).or_insert([[0; 10]; BINS]);
        lane[bin][m.kind as usize] = lane[bin][m.kind as usize].saturating_add(1);
        if m.ts_ms + 600_000 > a.now_ms {
            moving.insert(m.seat.as_str());
        }
    }
    let need = need(a);
    let (x, w) = (r.x + 10., (r.w - 20.).max(1.));
    text(
        &mut d,
        x,
        r.y + 7.,
        w,
        format!("{} moving", moving.len()),
        ink.ok,
    );
    let middle = format!("{} done 24h", done(a, DAY));
    text(
        &mut d,
        x + (w - middle.chars().count() as f32 * 6.7) / 2.,
        r.y + 7.,
        w,
        middle,
        ink.fg,
    );
    right(
        &mut d,
        x + w,
        r.y + 7.,
        format!("{need} need you"),
        if need > 0 { ink.wait } else { ink.dim },
    );
    let mut keep: Vec<(&str, u32)> = lanes
        .iter()
        .map(|(seat, bins)| (*seat, bins.iter().flatten().map(|n| u32::from(*n)).sum()))
        .collect();
    keep.sort_by_key(|x| std::cmp::Reverse(x.1));
    keep.truncate(LANES);
    keep.sort();
    let step = w / BINS as f32;
    for n in 0..LANES {
        let y = r.y + 30. + n as f32 * 8.;
        d.rect(Rect::new(x, y, w, 6.), 1.5, ground.mix(ink.fg, 0.05));
        let Some((seat, _)) = keep.get(n) else {
            continue;
        };
        for (i, bin) in lanes[seat].iter().enumerate() {
            if let Some(kind) = RANK.iter().find(|k| bin[**k as usize] > 0) {
                d.rect(
                    Rect::new(x + i as f32 * step, y, (step - 1.).max(1.), 6.),
                    0.,
                    ink.kind(*kind),
                );
            }
        }
    }
    d.unclip();
    d
}

/// One reader thread for the app: a week of records every fifteen seconds.
/// One thread, one read at a time; a slow read delays the next, never overlaps it.
#[allow(
    clippy::disallowed_methods,
    reason = "the reader sleeps and reads on its own thread"
)]
pub fn start(proxy: crate::UiProxy) {
    let _ = std::thread::Builder::new()
        .name("movement".into())
        .spawn(move || {
            loop {
                let read = (bbt_mux::movement::snapshot(), bbt_mux::activity::snapshot());
                let _ = proxy.send_event(crate::UiEvent::Movement(Box::new(read)));
                std::thread::sleep(Duration::from_secs(15));
            }
        });
}

fn inside(r: Rect, p: [f32; 2]) -> bool {
    (r.x..r.x + r.w).contains(&p[0]) && (r.y..r.y + r.h).contains(&p[1])
}

impl Page {
    /// A press on the tab strip picks a view; a press on a pane's name opens it.
    pub fn click(&mut self, r: Rect, p: [f32; 2]) -> bool {
        let old = self.view;
        if p[1] < r.y + TABS {
            let i = ((p[0] - r.x - 8.) / TAB).floor();
            if (0. ..7.).contains(&i) {
                self.view = (i as usize).checked_sub(1);
            }
        } else if self.view.is_none() {
            let cols = if r.w >= 1500. {
                3
            } else if r.w >= 760. {
                2
            } else {
                1
            };
            let (w, h) = (r.w / cols as f32, (r.h - TABS) / (6 / cols) as f32);
            let (col, row) = (
                ((p[0] - r.x) / w) as usize,
                ((p[1] - r.y - TABS) / h) as usize,
            );
            if (p[1] - r.y - TABS) % h < 30. && col < cols && row * cols + col < 6 {
                self.view = Some(row * cols + col);
            }
        }
        self.view != old
    }

    pub fn scroll_by(&mut self, delta: f32, max: f32) -> bool {
        let old = self.scroll;
        self.scroll = (old + delta).clamp(0., max);
        self.scroll != old
    }

    /// The title-bar line: are we moving, how far, and what waits on a person.
    pub fn status(&self) -> String {
        let Some(Ok(a)) = &self.activity else {
            return "Movement".into();
        };
        let parts: Vec<String> = status_parts(a).into_iter().map(|(text, _)| text).collect();
        parts.join(" ")
    }

    /// All six views at once: three across when wide, two, or one.
    pub fn draw(&self, r: Rect, theme: Theme, pointer: [f32; 2]) -> (DrawList, f32) {
        let ink = Ink::new(theme);
        let mut d = DrawList::default();
        d.clip(r, [0.; 4]);
        d.rect(r, 0., ink.bg.mix(ink.fg, 0.16));
        // Tabs: all six, then each alone. The status line sits at their right.
        d.rect(Rect::new(r.x, r.y, r.w, TABS - 1.), 0., ink.bg);
        for i in 0..7 {
            let on = self.view.map_or(0, |v| v + 1) == i;
            let x = r.x + 8. + i as f32 * TAB;
            let over = inside(Rect::new(x, r.y, TAB, TABS), pointer);
            if on || over {
                d.rect(
                    Rect::new(x, r.y + 4., TAB - 6., TABS - 9.),
                    6.,
                    ink.bg.mix(ink.accent, if on { 0.28 } else { 0.12 }),
                );
            }
            text(
                &mut d,
                x + 12.,
                r.y + 8.,
                TAB - 16.,
                if i == 0 { "All" } else { NAMES[i - 1] },
                if on { ink.fg } else { ink.dim },
            );
        }
        right(&mut d, r.x + r.w - 12., r.y + 8., self.status(), ink.fg);
        let r = Rect::new(r.x, r.y + TABS, r.w, r.h - TABS);
        let cols = if self.view.is_some() {
            1
        } else if r.w >= 1500. {
            3
        } else if r.w >= 760. {
            2
        } else {
            1
        };
        let rows = if self.view.is_some() { 1 } else { 6 / cols };
        let (w, h) = (r.w / cols as f32, r.h / rows as f32);
        let mut max = 0.;
        for (i, name) in NAMES.iter().enumerate() {
            if self.view.is_some_and(|v| v != i) {
                continue;
            }
            let at = if self.view.is_some() { 0 } else { i };
            let cell = Rect::new(
                r.x + (at % cols) as f32 * w,
                r.y + (at / cols) as f32 * h,
                w - 1.,
                h - 1.,
            );
            d.clip(cell, [0.; 4]);
            d.rect(cell, 0., ink.bg);
            // The tab already names a view shown alone.
            if self.view.is_none() {
                text(&mut d, cell.x + 12., cell.y + 7., 100., *name, ink.fg);
                d.rect(
                    Rect::new(cell.x + 12., cell.y + 26., 60., 2.),
                    1.,
                    ink.accent,
                );
            }
            let body = Rect::new(cell.x + 12., cell.y + 36., cell.w - 24., cell.h - 60.);
            let head = Rect::new(cell.x + 90., cell.y + 7., cell.w - 102., 18.);
            if self.view.is_some() && cell.w > 1300. {
                text(
                    &mut d,
                    cell.x + 12.,
                    cell.y + 7.,
                    cell.w - 380.,
                    ABOUT[i],
                    ink.dim,
                );
            }
            let mut hover = String::new();
            let waiting = |d: &mut DrawList, missing: bool, error: Option<&String>| {
                let word = match (missing, error) {
                    (true, _) => "Loading".to_string(),
                    (_, Some(error)) => format!("Unavailable: {error}"),
                    _ => String::new(),
                };
                text(d, body.x, body.y, body.w, word, ink.dim);
            };
            if i == 4 {
                match &self.rows {
                    Some(Ok(data)) => {
                        max = sessions(
                            &mut d,
                            body,
                            head,
                            ink,
                            data,
                            self.scroll,
                            pointer,
                            &mut hover,
                        )
                    }
                    other => waiting(
                        &mut d,
                        other.is_none(),
                        other.as_ref().and_then(|r| r.as_ref().err()),
                    ),
                }
            } else {
                match &self.activity {
                    Some(Ok(a)) => match i {
                        0 => field(&mut d, body, head, ink, a, pointer, &mut hover),
                        1 => chains(&mut d, body, head, ink, a, pointer, &mut hover),
                        2 => provenance(&mut d, body, head, ink, a, pointer, &mut hover),
                        3 => code(&mut d, body, head, ink, a, pointer, &mut hover),
                        _ => score(&mut d, body, head, ink, a, pointer, &mut hover),
                    },
                    other => waiting(
                        &mut d,
                        other.is_none(),
                        other.as_ref().and_then(|r| r.as_ref().err()),
                    ),
                }
            }
            if inside(Rect::new(body.x, body.y, body.w, body.h + 20.), pointer) {
                // Crosshair: a soft band and a hairline through the pointer, both ways.
                let (x, y) = (pointer[0].round(), pointer[1].round());
                d.rect(
                    Rect::new(x - 5., cell.y + 30., 11., cell.h - 30.),
                    0.,
                    ink.fg.alpha(0.07),
                );
                d.rect(
                    Rect::new(cell.x, y - 5., cell.w, 11.),
                    0.,
                    ink.fg.alpha(0.07),
                );
                d.rect(
                    Rect::new(x, cell.y + 30., 1., cell.h - 30.),
                    0.,
                    ink.fg.alpha(0.28),
                );
                d.rect(Rect::new(cell.x, y, cell.w, 1.), 0., ink.fg.alpha(0.28));
            }
            if !hover.is_empty() {
                tip(&mut d, cell, pointer, &hover, ink);
            }
            d.unclip();
        }
        d.unclip();
        (d, max)
    }
}

/// Field: one lane per seat over the last day, ten minutes a cell.
fn field(
    d: &mut DrawList,
    r: Rect,
    head: Rect,
    ink: Ink,
    a: &Activity,
    pointer: [f32; 2],
    hover: &mut String,
) {
    const BINS: usize = 144;
    let start = a.now_ms.saturating_sub(DAY);
    let mut lanes: BTreeMap<&str, Vec<[u16; 10]>> = BTreeMap::new();
    let mut total = [0u32; BINS];
    let mut kinds = [0u32; 10];
    // A seat with under four records gets no lane of its own: the quiet share one.
    let mut worked: BTreeMap<&str, u32> = BTreeMap::new();
    for m in a
        .marks
        .iter()
        .filter(|m| m.ts_ms > start && m.kind != MarkKind::Spawn)
    {
        *worked.entry(m.seat.as_str()).or_default() += 1;
    }
    for m in a.marks.iter().filter(|m| m.ts_ms > start) {
        let bin = (((m.ts_ms - start) * BINS as u64 / DAY) as usize).min(BINS - 1);
        let seat = if m.seat.is_empty() || worked.get(m.seat.as_str()).is_some_and(|n| *n >= 4) {
            m.seat.as_str()
        } else {
            "~"
        };
        let lane = lanes.entry(seat).or_insert_with(|| vec![[0; 10]; BINS]);
        lane[bin][m.kind as usize] = lane[bin][m.kind as usize].saturating_add(1);
        total[bin] += 1;
        kinds[m.kind as usize] += 1;
    }
    let all: u32 = total.iter().sum();
    right(
        d,
        head.x + head.w,
        head.y,
        format!("24h   {} seats   {all} events", lanes.len()),
        ink.dim,
    );
    let left = r.x + 44.;
    let step = (r.x + r.w - left) / BINS as f32;
    let peak = total.iter().copied().max().unwrap_or(0).max(1) as f32;
    for (i, n) in total.iter().enumerate().filter(|(_, n)| **n > 0) {
        let h = (2. + 22. * ((*n as f32).ln_1p() / peak.ln_1p())).min(24.);
        d.rect(
            Rect::new(
                left + i as f32 * step,
                r.y + 24. - h,
                (step - 0.5).max(1.),
                h,
            ),
            0.,
            ink.fg.alpha(0.8),
        );
    }
    text(d, r.x, r.y + 8., 44., peak.to_string(), ink.dim);
    for hours in [18u64, 12, 6] {
        let x = left + (24 - hours) as f32 * 6. * step;
        text(d, x + 3., r.y + 26., 40., format!("-{hours}h"), ink.dim);
        d.rect(Rect::new(x, r.y + 28., 1., r.h - 48.), 0., ink.well);
    }
    let top = r.y + 44.;
    let room = (r.h - 64.).max(1.);
    // Busiest seats first when they do not all fit, then back in birth order.
    let row = (room / lanes.len().max(1) as f32).clamp(7., 28.).floor();
    let fit = (room / row) as usize;
    let mut keep: Vec<(&str, u32)> = lanes
        .iter()
        .map(|(seat, bins)| (*seat, bins.iter().flatten().map(|n| u32::from(*n)).sum()))
        .collect();
    keep.sort_by_key(|x| std::cmp::Reverse(x.1));
    keep.truncate(fit);
    keep.sort();
    const ORDER: [MarkKind; 10] = [
        MarkKind::Rejected,
        MarkKind::Done,
        MarkKind::Accept,
        MarkKind::Report,
        MarkKind::Commit,
        MarkKind::Claim,
        MarkKind::Task,
        MarkKind::Spawn,
        MarkKind::Message,
        MarkKind::Doc,
    ];
    for (n, (seat, count)) in keep.iter().enumerate() {
        let y = top + n as f32 * row;
        let whose = match *seat {
            "" => "records that name no seat",
            "~" => "every seat with under four records today",
            id => id,
        };
        text(
            d,
            r.x,
            y - 3.,
            42.,
            tail(seat),
            if seat.is_empty() { ink.dim } else { ink.fg },
        );
        d.rect(
            Rect::new(left, y, step * BINS as f32, row - 2.),
            0.,
            ink.well,
        );
        for (i, bin) in lanes[seat].iter().enumerate() {
            let Some(kind) = ORDER.iter().find(|k| bin[**k as usize] > 0) else {
                continue;
            };
            let cell = Rect::new(left + i as f32 * step, y, (step - 0.5).max(1.), row - 2.);
            d.rect(cell, 0., ink.kind(*kind));
            if inside(Rect::new(cell.x, y, step, row), pointer) {
                let parts: Vec<String> = ORDER
                    .iter()
                    .filter(|k| bin[**k as usize] > 0)
                    .map(|k| format!("{} {}", bin[*k as usize], WORDS[*k as usize]))
                    .collect();
                let at = start + i as u64 * 600_000;
                *hover = format!(
                    "seat {}   {whose}   {}–{} UTC   {}   {count} records in this lane today",
                    tail(seat),
                    clock(at),
                    clock(at + 600_000),
                    parts.join(", ")
                );
            }
        }
        if hover.is_empty() && inside(Rect::new(left, y, step * BINS as f32, row), pointer) {
            let at = start + ((pointer[0] - left) / step) as u64 * 600_000;
            *hover = format!(
                "seat {}   {whose}   {} UTC   nothing recorded here   {count} records in this lane today",
                tail(seat),
                clock(at)
            );
        }
    }
    let items: Vec<(Color, String)> = [
        (MarkKind::Task, "task"),
        (MarkKind::Claim, "claim"),
        (MarkKind::Report, "report"),
        (MarkKind::Done, "done"),
        (MarkKind::Rejected, "rejected"),
        (MarkKind::Commit, "commit"),
        (MarkKind::Doc, "doc"),
        (MarkKind::Message, "msg"),
        (MarkKind::Spawn, "spawn"),
    ]
    .iter()
    .map(|(k, word)| {
        (
            ink.kind(*k),
            format!(
                "{word} {}",
                kinds[*k as usize]
                    + if *k == MarkKind::Done {
                        kinds[MarkKind::Accept as usize]
                    } else {
                        0
                    }
            ),
        )
    })
    .collect();
    legend(d, r.x, r.y + r.h + 2., r.x + r.w, &items, ink);
}

/// Chains: every task a row of seven steps; a blank is a step with no record.
fn chains(
    d: &mut DrawList,
    r: Rect,
    head: Rect,
    ink: Ink,
    a: &Activity,
    pointer: [f32; 2],
    hover: &mut String,
) {
    let imports = a.tasks.iter().filter(|t| t.imported).count();
    let done = a
        .tasks
        .iter()
        .filter(|t| !t.imported && t.done_ms > 0)
        .count();
    right(
        d,
        head.x + head.w,
        head.y,
        format!("7d   {} paths   {done} done", a.tasks.len()),
        ink.dim,
    );
    let col = r.w / STEPS as f32;
    for i in 0..STEPS {
        let n = a
            .tasks
            .iter()
            .filter(|t| !t.imported && t.steps[i] == Step::Recorded)
            .count();
        let x = r.x + i as f32 * col;
        text(d, x, r.y, col, STEP_NAMES[i], ink.step(i));
        big(d, x, r.y + 14., col, n.to_string(), ink.step(i));
        d.rect(Rect::new(x - 6., r.y + 2., 1., 34.), 0., ink.well);
    }
    // As many banks as the width holds; rows grow until the tasks fill them.
    let top = r.y + 46.;
    let room = (r.h - 66.).max(9.);
    let most = ((r.w / 104.) as usize).max(1);
    let row = (room / a.tasks.len().div_ceil(most).max(1) as f32)
        .clamp(9., 16.)
        .floor();
    let per = ((room / row) as usize).max(1);
    let banks = a.tasks.len().div_ceil(per).clamp(1, most);
    let pitch = r.w / banks as f32;
    let wide = ((pitch - 24.) / STEPS as f32).min(30.);
    let skip = a.tasks.len().saturating_sub(per * banks);
    for (n, t) in a.tasks.iter().skip(skip).enumerate() {
        let x = r.x + (n / per) as f32 * pitch;
        let y = top + (n % per) as f32 * row;
        if (n % per).is_multiple_of(2) {
            d.rect(
                Rect::new(x, y, wide * STEPS as f32 + 4., row - 1.),
                0.,
                ink.well.alpha(0.5),
            );
        }
        for (i, step) in t.steps.iter().enumerate() {
            let cell = Rect::new(
                x + 4. + i as f32 * wide,
                y + 1.,
                (wide - 5.).clamp(7., 16.),
                row - 3.,
            );
            let color = if t.imported {
                ink.step(i).alpha(0.35)
            } else {
                ink.step(i)
            };
            match step {
                Step::Missing => {}
                Step::Recorded => d.rect(cell, 0., color),
                Step::Failed => d.rect(cell, 0., ink.bad),
                Step::Claimed => {
                    d.rect(cell, 0., color);
                    d.rect(
                        Rect::new(cell.x + 1., cell.y + 1., cell.w - 2., cell.h - 2.),
                        0.,
                        ink.bg,
                    );
                }
            }
        }
        if inside(Rect::new(x, y, pitch, row), pointer) {
            let steps: Vec<String> = (0..STEPS)
                .map(|i| {
                    format!(
                        "{} · {}",
                        STEP_NAMES[i],
                        match t.steps[i] {
                            Step::Recorded => "recorded",
                            Step::Claimed => "claimed, no record",
                            Step::Failed => "failed",
                            Step::Missing => "no record",
                        }
                    )
                })
                .collect();
            *hover = format!(
                "{}   last record {} ago{}   {}",
                t.path.rsplit('/').next().unwrap_or(""),
                ago(a.now_ms.saturating_sub(t.time_ms)),
                if t.imported {
                    " · imported, not worked here"
                } else {
                    ""
                },
                steps.join("   ")
            );
        }
    }
    legend(
        d,
        r.x,
        r.y + r.h + 2.,
        r.x + r.w,
        &[
            (ink.fg, "recorded".into()),
            (ink.well, "claimed (hollow)".into()),
            (ink.bad, "failed".into()),
            (ink.bg, "blank: missing".into()),
            (ink.dim.alpha(0.35), format!("imports {imports}")),
        ],
        ink,
    );
}

#[allow(clippy::needless_range_loop)] // The hour index is also the clock.
/// Provenance: artifacts by day for 45 days, then the last day hour by hour.
fn provenance(
    d: &mut DrawList,
    r: Rect,
    head: Rect,
    ink: Ink,
    a: &Activity,
    pointer: [f32; 2],
    hover: &mut String,
) {
    let last = a
        .artifacts
        .last()
        .map(|x| x.ts_ms)
        .or(a.artifact_days.last().map(|(day, _)| day * DAY));
    right(
        d,
        head.x + head.w,
        head.y,
        last.map_or("No artifacts".into(), |t| {
            format!(
                "Last artifact {} {} UTC · {} ago",
                day(t),
                clock(t),
                ago(a.now_ms.saturating_sub(t))
            )
        }),
        if last.is_some_and(|t| t + 6 * HOUR > a.now_ms) {
            ink.dim
        } else {
            ink.wait
        },
    );
    let reported = a.artifacts.iter().filter(|x| x.reported).count();
    let claimed = a.artifacts.iter().filter(|x| x.claimed).count();
    legend(
        d,
        r.x,
        r.y,
        r.x + r.w,
        &[
            (ink.fg, format!("{} artifacts", a.artifact_total)),
            (ink.cyan, format!("{} this week", a.artifacts.len())),
            (ink.violet, format!("{reported} reported")),
            (ink.wait, format!("{claimed} claimed")),
        ],
        ink,
    );
    let today = a.now_ms / DAY;
    let left = r.x + 44.;
    let step = (r.x + r.w - left) / 45.;
    let chart = (r.h * 0.28).clamp(40., 110.);
    let base = r.y + 26. + chart;
    let peak = a
        .artifact_days
        .iter()
        .map(|(_, n)| *n)
        .max()
        .unwrap_or(0)
        .max(1);
    text(d, r.x, r.y + 22., 44., "Daily", ink.dim);
    text(d, r.x, r.y + 36., 44., peak.to_string(), ink.dim);
    d.rect(Rect::new(left, base, step * 45., 1.), 0., ink.well);
    for (at, n) in &a.artifact_days {
        let Some(i) = (at + 44).checked_sub(today).filter(|i| *i < 45) else {
            continue;
        };
        let h = (chart * (*n as f32).sqrt() / (peak as f32).sqrt()).max(2.);
        let bar = Rect::new(left + i as f32 * step, base - h, (step - 2.).max(1.), h);
        d.rect(
            bar,
            0.,
            if *at == today {
                ink.accent
            } else {
                ink.cyan.alpha(0.75)
            },
        );
        if inside(Rect::new(bar.x, base - chart, step, chart), pointer) {
            *hover = format!("{}   {n} artifacts", day(at * DAY));
        }
    }
    for i in (0..45u64).step_by(7) {
        text(
            d,
            left + i as f32 * step,
            base + 2.,
            44.,
            day((today + i - 44) * DAY),
            ink.dim,
        );
    }
    // The last day, an hour a row: what was written into the record.
    let top = base + 42.;
    let rows = 24usize;
    let row = ((r.y + r.h - top) / rows as f32).clamp(6., 13.).floor();
    let shown = (((r.y + r.h - top) / row) as usize).min(rows);
    let names = ["Artifacts", "Commits", "Reports", "Writes"];
    let colors = [ink.cyan, ink.blue, ink.violet, ink.ok];
    let mut counts = vec![[0u32; 4]; rows];
    let start = (a.now_ms / HOUR + 1) * HOUR - DAY;
    let slot = |ts: u64| {
        (ts >= start)
            .then(|| ((ts - start) / HOUR) as usize)
            .filter(|i| *i < rows)
    };
    for x in &a.artifacts {
        if let Some(i) = slot(x.ts_ms) {
            counts[i][0] += 1;
        }
    }
    for m in &a.marks {
        let column = match m.kind {
            MarkKind::Commit => 1,
            MarkKind::Report => 2,
            MarkKind::Doc => 3,
            _ => continue,
        };
        if let Some(i) = slot(m.ts_ms) {
            counts[i][column] += 1;
        }
    }
    let width = (r.x + r.w - left) / 4.;
    for (c, name) in names.iter().enumerate() {
        let x = left + c as f32 * width;
        text(d, x, top - 18., width, *name, colors[c]);
        right(
            d,
            x + width - 10.,
            top - 18.,
            counts.iter().map(|n| n[c]).sum::<u32>().to_string(),
            ink.dim,
        );
    }
    for i in rows - shown..rows {
        let y = top + (i - (rows - shown)) as f32 * row;
        let at = start + i as u64 * HOUR;
        if row >= 11. || i % 3 == 0 {
            text(d, r.x, y - 4., 44., clock(at), ink.dim);
        }
        for c in 0..4 {
            let x = left + c as f32 * width;
            d.rect(
                Rect::new(x, y, width - 8., row - 1.),
                0.,
                ink.well.alpha(0.6),
            );
            let n = counts[i][c];
            let fit = ((width - 8.) / 7.) as u32;
            for k in 0..n.min(fit) {
                d.rect(
                    Rect::new(x + k as f32 * 7., y + 1., 6., (row - 3.).max(2.)),
                    0.,
                    colors[c],
                );
            }
            if n > fit {
                d.rect(
                    Rect::new(x + width - 10., y + 1., 2., (row - 3.).max(2.)),
                    0.,
                    ink.fg,
                );
            }
        }
        if inside(Rect::new(r.x, y, r.w, row), pointer) {
            let n = counts[i];
            *hover = format!(
                "{} {}   {} artifacts   {} commits   {} reports   {} writes",
                day(at),
                clock(at),
                n[0],
                n[1],
                n[2],
                n[3]
            );
        }
    }
}

/// Code: commits on main for a week, a row per area, sized by lines changed.
fn code(
    d: &mut DrawList,
    r: Rect,
    head: Rect,
    ink: Ink,
    a: &Activity,
    pointer: [f32; 2],
    hover: &mut String,
) {
    right(
        d,
        head.x + head.w,
        head.y,
        format!("origin/main   7d   {} commits", a.commits.len()),
        ink.dim,
    );
    let count = |t: Trailer| a.commits.iter().filter(|c| c.trailer == t).count();
    legend(
        d,
        r.x,
        r.y,
        r.x + r.w,
        &[
            (ink.ok, format!("Task {}", count(Trailer::Task))),
            (ink.wait, format!("Asked {}", count(Trailer::Asked))),
            (ink.bad, format!("None {}", count(Trailer::None))),
        ],
        ink,
    );
    let start = a.now_ms.saturating_sub(WEEK);
    let left = r.x + 124.;
    let end = r.x + r.w - 104.;
    let span = (end - left).max(1.);
    let at = |ts: u64| left + span * (ts.saturating_sub(start)) as f32 / WEEK as f32;
    let mut hours = [0u32; 168];
    for c in &a.commits {
        hours[(((c.ts_ms.saturating_sub(start)) / HOUR) as usize).min(167)] += 1;
    }
    let peak = hours.iter().copied().max().unwrap_or(0).max(1) as f32;
    right(d, left - 8., r.y + 30., "Commits/h".into(), ink.dim);
    for (i, n) in hours.iter().enumerate().filter(|(_, n)| **n > 0) {
        let h = 28. * (*n as f32 / peak).sqrt();
        d.rect(
            Rect::new(
                left + span * i as f32 / 168.,
                r.y + 50. - h,
                (span / 168. - 0.5).max(1.),
                h,
            ),
            0.,
            ink.fg,
        );
    }
    let (added, removed) = a
        .commits
        .iter()
        .fold((0, 0), |s, c| (s.0 + c.added, s.1 + c.removed));
    right(d, end + 54., r.y + 30., format!("+{added}"), ink.ok);
    right(d, r.x + r.w, r.y + 30., format!("-{removed}"), ink.bad);
    for days in 1..7u64 {
        let x = at(a.now_ms - days * DAY);
        d.rect(Rect::new(x, r.y + 22., 1., r.h - 22.), 0., ink.well);
        text(d, x + 3., r.y + 52., 30., format!("-{days}d"), ink.dim);
    }
    // Rows: each repo, then its areas by commit count.
    let mut groups: BTreeMap<(u8, &str), BTreeMap<&str, Vec<usize>>> = BTreeMap::new();
    for (i, c) in a.commits.iter().enumerate() {
        groups
            .entry((u8::from(c.repo != "singularity"), c.repo.as_str()))
            .or_default()
            .entry(c.area.as_str())
            .or_default()
            .push(i);
    }
    let lines: usize = groups.values().map(|g| g.len() + 1).sum();
    let top = r.y + 70.;
    let row = ((r.y + r.h - top) / lines.max(1) as f32)
        .clamp(9., 19.)
        .floor();
    let mut y = top;
    let sum = |list: &[usize]| {
        list.iter().fold((0, 0), |s, i| {
            (s.0 + a.commits[*i].added, s.1 + a.commits[*i].removed)
        })
    };
    for ((_, repo), areas) in &groups {
        if y + row > r.y + r.h {
            break;
        }
        let all: Vec<usize> = areas.values().flatten().copied().collect();
        right(
            d,
            left - 8.,
            y - 2.,
            format!("{repo} {}", all.len()),
            ink.fg,
        );
        let (p, m) = sum(&all);
        right(d, end + 54., y - 2., format!("+{p}"), ink.ok);
        right(d, r.x + r.w, y - 2., format!("-{m}"), ink.bad);
        d.rect(Rect::new(left, y + row - 2., span, 1.), 0., ink.well);
        y += row;
        let mut order: Vec<(&&str, &Vec<usize>)> = areas.iter().collect();
        order.sort_by_key(|x| std::cmp::Reverse(x.1.len()));
        for (area, list) in order {
            if y + row > r.y + r.h {
                break;
            }
            let name: String = area.chars().take(15).collect();
            right(d, left - 8., y - 2., name, ink.dim);
            d.rect(
                Rect::new(left, y + 1., span, row - 3.),
                0.,
                ink.well.alpha(0.6),
            );
            for i in list {
                let c = &a.commits[*i];
                let size = (3. + ((c.added + c.removed) as f32).ln_1p() * 1.5).min(14.);
                let mark = Rect::new(at(c.ts_ms) - size / 2., y + 2., size, (row - 5.).max(3.));
                d.rect(mark, 0., ink.trailer(c.trailer));
                if inside(Rect::new(mark.x - 1., y, size + 2., row), pointer) {
                    *hover = format!(
                        "{repo} / {area}   {} {} UTC   +{} -{} lines   {}",
                        day(c.ts_ms),
                        clock(c.ts_ms),
                        c.added,
                        c.removed,
                        match c.trailer {
                            Trailer::Task => c.task.as_str(),
                            Trailer::Asked => "asked by the operator",
                            Trailer::None => "no trailer",
                        }
                    );
                }
            }
            let (p, m) = sum(list);
            right(d, end + 54., y - 2., format!("+{p}"), ink.ok.alpha(0.75));
            right(d, r.x + r.w, y - 2., format!("-{m}"), ink.bad.alpha(0.75));
            y += row;
        }
    }
}

#[allow(clippy::needless_range_loop)] // The rung index is also the height.
/// Score: delivery receipts on a five-line staff, the week above, a cell per seat below.
fn score(
    d: &mut DrawList,
    r: Rect,
    head: Rect,
    ink: Ink,
    a: &Activity,
    pointer: [f32; 2],
    hover: &mut String,
) {
    right(
        d,
        head.x + head.w,
        head.y,
        format!("7d   {} receipts", a.receipts.len()),
        ink.dim,
    );
    let mut totals = [0u32; 5];
    let mut seats: BTreeMap<&str, [u32; 6]> = BTreeMap::new();
    for x in &a.receipts {
        totals[x.rung as usize] += 1;
        let seat = seats.entry(x.seat.as_str()).or_default();
        seat[x.rung as usize] += 1;
        seat[5] += u32::from(x.wake);
    }
    let mut items: Vec<(Color, String)> = (0..5)
        .map(|i| (ink.rung(i), format!("{} {}", totals[i], RUNG_NAMES[i])))
        .collect();
    items.push((
        ink.wait,
        format!("{} wake", a.receipts.iter().filter(|x| x.wake).count()),
    ));
    legend(d, r.x, r.y, r.x + r.w, &items, ink);
    let start = a.now_ms.saturating_sub(WEEK);
    let left = r.x + 44.;
    let span = (r.x + r.w - left).max(1.);
    let staff = r.y + 26.;
    text(d, r.x, staff + 12., 40., "all", ink.dim);
    for line in 0..5 {
        d.rect(
            Rect::new(left, staff + 44. - line as f32 * 10., span, 1.),
            0.,
            ink.well,
        );
    }
    for days in 0..7u64 {
        let x = left + span * (6 - days) as f32 / 7.;
        text(
            d,
            x + 3.,
            staff + 50.,
            40.,
            day(a.now_ms - days * DAY),
            ink.dim,
        );
        d.rect(Rect::new(x, staff, 1., 50.), 0., ink.well);
    }
    for x in &a.receipts {
        let at = left + span * (x.ts_ms.saturating_sub(start)) as f32 / WEEK as f32;
        let y = staff + 44. - f32::from(x.rung) * 10.;
        d.rect(
            Rect::new(
                at,
                y - if x.wake { 6. } else { 3. },
                1.5,
                if x.wake { 7. } else { 4. },
            ),
            0.,
            if x.wake {
                ink.wait
            } else {
                ink.rung(x.rung as usize)
            },
        );
    }
    // A cell per seat, busiest first when they do not all fit, in birth order.
    const W: f32 = 94.;
    const H: f32 = 48.;
    let top = staff + 74.;
    let across = ((r.w / W) as usize).max(1);
    let down = (((r.y + r.h - top) / H) as usize).max(1);
    let mut keep: Vec<(&str, [u32; 6])> = seats.into_iter().collect();
    keep.sort_by(|x, y| y.1[..5].iter().sum::<u32>().cmp(&x.1[..5].iter().sum()));
    let hidden = keep.len().saturating_sub(across * down);
    keep.truncate(across * down);
    keep.sort_by(|x, y| x.0.cmp(y.0));
    let pitch = r.w / across as f32;
    for (n, (seat, c)) in keep.iter().enumerate() {
        let x = r.x + (n % across) as f32 * pitch;
        let y = top + (n / across) as f32 * H;
        let sum: u32 = c[..5].iter().sum();
        text(d, x, y - 2., 40., tail(seat), ink.fg);
        text(d, x + 34., y - 2., 50., sum.to_string(), ink.dim);
        d.rect(
            Rect::new(x, y + 14., 2., 27.),
            0.,
            if c[5] > 0 { ink.wait } else { ink.dim },
        );
        for rung in 0..5 {
            let yy = y + 36. - rung as f32 * 5.5;
            d.rect(
                Rect::new(x + 5., yy, pitch - 18., 4.),
                0.,
                ink.well.alpha(0.6),
            );
            if c[rung] > 0 {
                let w = (4. + (pitch - 22.) * (c[rung] as f32).ln_1p() / 7.).min(pitch - 18.);
                d.rect(Rect::new(x + 5., yy, w, 4.), 0., ink.rung(rung));
            }
        }
        if inside(Rect::new(x, y, pitch, H), pointer) {
            *hover = format!(
                "seat {}   sent {}   stored {}   queued {}   hinted {}   acked {}   wakes {}",
                tail(seat),
                c[0],
                c[1],
                c[2],
                c[3],
                c[4],
                c[5]
            );
        }
    }
    if hidden > 0 {
        right(
            d,
            r.x + r.w,
            r.y + r.h + 2.,
            format!("{hidden} quieter seats not shown"),
            ink.dim,
        );
    }
    let _ = RUNGS;
}

/// Sessions: a row per session in birth order, ten minutes a cell.
#[allow(clippy::too_many_arguments)]
fn sessions(
    d: &mut DrawList,
    r: Rect,
    head: Rect,
    ink: Ink,
    data: &Movement,
    scroll: f32,
    pointer: [f32; 2],
    hover: &mut String,
) -> f32 {
    let now = data.now_ms;
    let (mut calls, mut failed, mut waiting) = (0, 0, 0);
    let mut hours = [0u32; 24];
    for b in data.sessions.iter().flat_map(|s| &s.bins) {
        calls += b.calls;
        failed += b.failed;
        waiting += b.questions;
        hours[(usize::from(b.index) / 6).min(23)] += b.calls;
    }
    right(
        d,
        head.x + head.w,
        head.y,
        format!("{} UTC", clock(now)),
        ink.dim,
    );
    legend(
        d,
        r.x,
        r.y,
        r.x + r.w,
        &[
            (ink.fg, format!("{} sessions", data.sessions.len())),
            (ink.accent, format!("{calls} calls")),
            (ink.bad, format!("{failed} failed")),
            (ink.wait, format!("{waiting} waiting")),
            (ink.soft, "messages".into()),
        ],
        ink,
    );
    let left = r.x + if r.w >= 620. { 144. } else { 76. };
    let end = r.x + r.w - 96.;
    let step = (end - left).max(1.) / 144.;
    let start = now.saturating_sub(DAY);
    let peak = hours.iter().copied().max().unwrap_or(0).max(1) as f32;
    text(d, r.x, r.y + 28., 70., "Calls / h", ink.dim);
    for (i, n) in hours.iter().enumerate() {
        let h = (26. * *n as f32 / peak).max(1.);
        d.rect(
            Rect::new(
                left + i as f32 * 6. * step,
                r.y + 48. - h,
                6. * step - 1.,
                h,
            ),
            0.,
            ink.bg.mix(ink.fg, 0.55),
        );
    }
    let labels = r.y + 50.;
    text(d, r.x, labels, 70., "Session", ink.dim);
    for i in (0..144).step_by(if step >= 3. { 24 } else { 48 }) {
        text(
            d,
            left + i as f32 * step,
            labels,
            48.,
            clock(start + i * 600_000),
            ink.dim,
        );
    }
    text(d, end + 8., labels, 44., "Calls", ink.dim);
    text(d, end + 56., labels, 40., "Last", ink.dim);
    const ROW: f32 = 18.;
    let top = labels + 20.;
    let height = (r.y + r.h + 20. - top).max(1.);
    let live: Vec<_> = data
        .sessions
        .iter()
        .filter(|s| !s.bins.is_empty())
        .collect();
    let max = (ROW * live.len() as f32 - height).max(0.);
    d.clip(Rect::new(r.x - 12., top, r.w + 24., height), [0.; 4]);
    for (i, s) in live.iter().enumerate() {
        let y = top + i as f32 * ROW - scroll.min(max);
        if y + ROW <= top || y >= top + height {
            continue;
        }
        let age = now.saturating_sub(s.last_ms);
        if age < 60_000 {
            d.rect(Rect::new(r.x - 8., y + 2., 4., 12.), 2., ink.ok);
        }
        let id: String = s
            .session
            .chars()
            .take(if left - r.x > 100. { 17 } else { 9 })
            .collect();
        text(d, r.x, y, left - r.x - 4., id, ink.fg);
        let n: u32 = s.bins.iter().map(|b| b.calls).sum();
        text(d, end + 8., y, 46., n.to_string(), ink.fg);
        text(d, end + 56., y, 40., ago(age), ink.dim);
        d.rect(Rect::new(left, y + 2., step * 144., 12.), 1., ink.well);
        for b in &s.bins {
            let x = left + step * f32::from(b.index);
            let cell = |dy, h| Rect::new(x, y + dy, (step - 0.5).max(1.), h);
            if b.calls > 0 {
                d.rect(
                    cell(2., 12.),
                    0.,
                    ink.bg
                        .mix(ink.accent, (0.45 + 0.12 * (b.calls as f32).log2()).min(1.)),
                );
            }
            if b.messages > 0 {
                d.rect(cell(11., 3.), 0., ink.soft);
            }
            if b.failed > 0 {
                d.rect(cell(2., 4.), 0., ink.bad);
            }
            if b.questions > 0 {
                d.rect(cell(6., 5.), 0., ink.wait);
            }
            if inside(Rect::new(x, y, step, ROW), pointer) {
                *hover = format!(
                    "{}   {} UTC · last active {} ago   {} tool calls   {} messages   {} failed   {} questions to a person",
                    s.session,
                    clock(start + u64::from(b.index) * 600_000),
                    ago(age),
                    b.calls,
                    b.messages,
                    b.failed,
                    b.questions
                );
            }
        }
    }
    d.unclip();
    max
}

#[allow(clippy::disallowed_methods)] // Capture writer for the shot flag and the test; never on the UI path.
fn save(
    path: &std::path::Path,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let mut png = png::Encoder::new(std::fs::File::create(path)?, width, height);
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()?.write_image_data(pixels)?;
    Ok(())
}

/// Draw the live records once into a PNG, with no window: the same page the
/// preview shows, for a capture nobody has to take by hand.
pub fn shot(
    path: &str,
    view: Option<&str>,
    pointer: [f32; 2],
) -> Result<(), Box<dyn std::error::Error>> {
    let page = Page {
        rows: Some(bbt_mux::movement::snapshot()),
        activity: Some(bbt_mux::activity::snapshot()),
        view: view.and_then(|name| NAMES.iter().position(|n| n.eq_ignore_ascii_case(name))),
        scroll: 0.,
    };
    let (width, height) = (1720, 1000);
    let (draw, _) = page.draw(
        Rect::new(0., 0., width as f32, height as f32),
        Theme::Dark,
        pointer,
    );
    let mut renderer = bbt_render::chrome::ChromeRenderer::new(crate::assets::images()?)
        .map_err(|e| format!("{e:?}"))?;
    let pixels = renderer
        .render_to_rgba(&draw, width * 2, height * 2, 2.)
        .map_err(|e| format!("{e:?}"))?;
    println!("{}", page.status());
    save(std::path::Path::new(path), width * 2, height * 2, &pixels)
}

use crate::gpu::Gpu;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::{MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    window::{Window, WindowId},
};

/// One read: the sessions every second, the heavier week of records every fifth.
type Read = (Rows, Option<Work>);

// This entry runs before desktop bootstrap. No supervisor, socket, journal
// or account is opened. The mux reader runs in-process on an IO worker.
pub fn preview(check: bool) -> Result<(), Box<dyn std::error::Error>> {
    let events = EventLoop::<Read>::with_user_event().build()?;
    let mut app = Preview {
        check,
        proxy: events.create_proxy(),
        view: None,
        page: Page::default(),
        pointer: [0.; 2],
        max: 0.,
        next: Some(Instant::now()),
        tick: 0,
        error: None,
    };
    events.run_app(&mut app)?;
    if let Some(error) = app.error {
        return Err(error.into());
    }
    Ok(())
}

struct Preview {
    check: bool,
    proxy: EventLoopProxy<Read>,
    view: Option<(Arc<Window>, Gpu)>,
    page: Page,
    pointer: [f32; 2],
    max: f32,
    next: Option<Instant>,
    tick: u32,
    error: Option<String>,
}

#[allow(clippy::disallowed_methods)] // The preview owns its event loop before the desktop app exists.
fn create(
    events: &ActiveEventLoop,
    check: bool,
) -> Result<(Arc<Window>, Gpu), Box<dyn std::error::Error>> {
    let window = Arc::new(
        events.create_window(
            Window::default_attributes()
                .with_visible(!check)
                .with_title("Movement")
                .with_cursor(winit::window::CursorIcon::Crosshair)
                .with_inner_size(winit::dpi::LogicalSize::new(1720., 1000.)),
        )?,
    );
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let surface = instance.create_surface(window.clone())?;
    let size = window.inner_size();
    let mut gpu =
        bbt_rt::handle().block_on(Gpu::new(instance, surface, [size.width, size.height]))?;
    // Gpu::new leaves the surface unconfigured; the first redraw can arrive before any Resized.
    gpu.configure();
    Ok((window, gpu))
}

impl ApplicationHandler<Read> for Preview {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.view.is_none() {
            match create(events, self.check) {
                // Exercise the real surface before winit can deliver a resize.
                Ok((_window, mut gpu)) if self.check => {
                    // An unconfigured surface panics here. A hidden window may be
                    // occluded and yield no frame; that is not the fault this guards.
                    self.error = gpu.acquire(None).err();
                    events.exit();
                }
                Ok(view) => self.view = Some(view),
                Err(error) => {
                    self.error = Some(error.to_string());
                    events.exit();
                }
            }
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if let Some(next) = self.next {
            if next > Instant::now() {
                events.set_control_flow(ControlFlow::WaitUntil(next));
                return;
            }
            self.next = None;
            let proxy = self.proxy.clone();
            let week = self.tick.is_multiple_of(5);
            self.tick += 1;
            bbt_rt::handle().spawn_blocking(move || {
                let _ = proxy.send_event((
                    bbt_mux::movement::snapshot(),
                    week.then(bbt_mux::activity::snapshot),
                ));
            });
        }
        events.set_control_flow(ControlFlow::Wait);
    }

    fn user_event(&mut self, _: &ActiveEventLoop, (rows, activity): Read) {
        self.next = Some(Instant::now() + Duration::from_secs(1));
        self.page.rows = Some(rows);
        if activity.is_some() {
            self.page.activity = activity;
        }
        if let Some((window, _)) = &self.view {
            window.set_title(&self.page.status());
            window.request_redraw();
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some((window, gpu)) = &mut self.view else {
            return;
        };
        let scale = window.scale_factor() as f32;
        match event {
            WindowEvent::CloseRequested => {
                events.exit();
                return;
            }
            WindowEvent::Resized(size) => gpu.resize(size.width, size.height),
            WindowEvent::ThemeChanged(_) => {}
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = [position.x as f32 / scale, position.y as f32 / scale];
                // The crosshair reads the charts; the tabs get the ordinary pointer.
                window.set_cursor(if self.pointer[1] < TABS {
                    winit::window::CursorIcon::Default
                } else {
                    winit::window::CursorIcon::Crosshair
                });
            }
            WindowEvent::CursorLeft { .. } => self.pointer = [0.; 2],
            WindowEvent::MouseInput {
                state: winit::event::ElementState::Pressed,
                button: winit::event::MouseButton::Left,
                ..
            } => {
                let size = window.inner_size().to_logical::<f32>(window.scale_factor());
                self.page
                    .click(Rect::new(0., 0., size.width, size.height), self.pointer);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.page.scroll_by(
                    match delta {
                        MouseScrollDelta::LineDelta(_, y) => -y * 18.,
                        MouseScrollDelta::PixelDelta(pos) => -pos.y as f32 / scale,
                    },
                    self.max,
                );
            }
            WindowEvent::RedrawRequested => {
                let size = window.inner_size().to_logical::<f32>(window.scale_factor());
                if size.width < 1. || size.height < 1. {
                    return;
                }
                let theme = if window.theme() == Some(winit::window::Theme::Light) {
                    Theme::Light
                } else {
                    Theme::Dark
                };
                let (draw, max) = self.page.draw(
                    Rect::new(0., 0., size.width, size.height),
                    theme,
                    self.pointer,
                );
                self.max = max;
                let result = gpu.acquire(None).and_then(|frame| {
                    if let Some(frame) = frame {
                        gpu.draw(
                            vec![bbt_ui::components::Paint::Draw(draw)],
                            scale,
                            0.,
                            frame,
                            0,
                            None,
                        )?;
                    }
                    Ok(())
                });
                if let Err(error) = result {
                    self.error = Some(error);
                    events.exit();
                }
                return;
            }
            _ => return,
        }
        window.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bbt_proto::gui::{MovementBin, MovementSession};
    #[test]
    #[allow(clippy::disallowed_methods)] // A test writes its captures directly.
    fn movement_native_capture() {
        let root = std::env::var_os("MOVEMENT_CAPTURE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/movement")
            });
        std::fs::create_dir_all(&root).unwrap();
        let mut renderer =
            bbt_render::chrome::ChromeRenderer::new(crate::assets::images().unwrap()).unwrap();
        // Day 60, so the 45-day and 7-day windows fit before it.
        let now_ms: u64 = 60 * DAY + 35_000_000;
        let sessions = (0..32u8)
            .map(|i| MovementSession {
                session: format!("01MAZH{i:03}"),
                last_ms: now_ms - u64::from(i) * 1_200_000,
                bins: (0..=143 - 2 * i)
                    .filter(|j| (*j / 8 + i) % 4 == 0)
                    .map(|index| MovementBin {
                        index,
                        calls: u32::from(index % 9),
                        failed: u32::from(index % 17 == 0),
                        messages: u32::from(index % 3 == 0),
                        questions: u32::from(index % 19 == 0),
                    })
                    .collect(),
            })
            .collect();
        let seat = |i: u64| format!("01MAZH{:04}", i * 37 % 10_000);
        let mut a = Activity {
            now_ms,
            artifact_total: 1438,
            artifact_days: (0..45)
                .map(|i| (now_ms / DAY - 44 + i, (i * 7 % 23) as u32))
                .collect(),
            ..Default::default()
        };
        for i in 0..900u64 {
            let ts_ms = now_ms - i * 600_000 % WEEK;
            a.marks.push(bbt_mux::activity::Mark {
                ts_ms,
                seat: if i % 9 == 0 {
                    String::new()
                } else {
                    seat(i % 14)
                },
                kind: [
                    MarkKind::Task,
                    MarkKind::Claim,
                    MarkKind::Report,
                    MarkKind::Done,
                    MarkKind::Commit,
                    MarkKind::Doc,
                    MarkKind::Rejected,
                ][(i % 7) as usize],
            });
            a.receipts.push(bbt_mux::activity::Receipt {
                ts_ms,
                seat: seat(i % 40),
                rung: (i % 5) as u8,
                wake: i % 11 == 0,
            });
            if i % 4 == 0 {
                a.commits.push(bbt_mux::activity::Commit {
                    ts_ms,
                    repo: if i % 24 == 0 {
                        "harness"
                    } else {
                        "singularity"
                    }
                    .into(),
                    area: ["mux", "term", "site", "build", "proto"][(i % 5) as usize].into(),
                    added: (i * 13 % 400) as u32,
                    removed: (i * 5 % 90) as u32,
                    trailer: [Trailer::Task, Trailer::Asked, Trailer::None][(i % 3) as usize],
                    task: "tasks/example".into(),
                });
                a.artifacts.push(bbt_mux::activity::Artifact {
                    ts_ms,
                    reported: i % 8 == 0,
                    claimed: i % 12 == 0,
                });
            }
            if i < 240 {
                let mut steps = [Step::Missing; STEPS];
                for (n, step) in steps.iter_mut().enumerate() {
                    *step = [
                        Step::Recorded,
                        Step::Recorded,
                        Step::Claimed,
                        Step::Recorded,
                        Step::Failed,
                        Step::Missing,
                    ][((i + n as u64 * 5) % 6) as usize];
                }
                a.tasks.push(bbt_mux::activity::TaskRow {
                    path: format!("tasks/t{i}"),
                    time_ms: ts_ms,
                    done_ms: if i % 3 == 0 { ts_ms } else { 0 },
                    imported: i % 10 == 0,
                    steps,
                });
            }
        }
        a.marks.sort_by_key(|m| m.ts_ms);
        let page = Page {
            rows: Some(Ok(Movement { now_ms, sessions })),
            activity: Some(Ok(a)),
            view: None,
            scroll: 0.,
        };
        assert!(page.status().contains("done/24h"));
        if let Some(Ok(a)) = &page.activity {
            assert_eq!(status_parts(a).len(), 4);
            assert_eq!(
                status_parts(a)[0].1,
                Tone::Good,
                "a record this minute is moving"
            );
            let bar = panel(Rect::new(0., 40., 300., PANEL), Theme::Dark, a);
            bar.validate().unwrap();
            let pixels = renderer.render_to_rgba(&bar, 300, 140, 1.).unwrap();
            save(&root.join("movement-panel.png"), 300, 140, &pixels).unwrap();
        }
        let mut tabs = Page::default();
        let window = Rect::new(0., 0., 1720., 1000.);
        assert!(tabs.click(window, [8. + TAB * 2.5, 10.]));
        assert_eq!(tabs.view, Some(1), "the third tab is Chains");
        assert!(tabs.click(window, [20., 10.]));
        assert_eq!(tabs.view, None, "the first tab shows all six");
        assert!(tabs.click(window, [1720. / 3. * 2.5, TABS + 484. + 10.]));
        assert_eq!(tabs.view, Some(5), "a pane's name opens it");
        for (width, height) in [(1720, 1000), (1140, 1200), (560, 2400)] {
            for theme in [Theme::Light, Theme::Dark] {
                let (draw, _) = page.draw(
                    Rect::new(0., 0., width as f32, height as f32),
                    theme,
                    [width as f32 * 0.5, height as f32 * 0.25],
                );
                draw.validate().unwrap();
                let pixels = renderer.render_to_rgba(&draw, width, height, 1.).unwrap();
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|p| p[2].saturating_sub(p[0]) > 90)
                        .count()
                        > 500
                );
                save(
                    &root.join(format!("movement-{theme:?}-{width}.png")),
                    width,
                    height,
                    &pixels,
                )
                .unwrap();
            }
        }
    }
}
