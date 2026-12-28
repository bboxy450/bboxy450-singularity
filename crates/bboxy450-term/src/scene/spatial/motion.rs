// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Only visual rectangles move. Terminal grids and split ownership stay put.
use super::*;
pub(super) struct Flight {
    start: Instant,
    source: Vec<(SeatId, Rect)>,
    finish: Option<Pick>,
    from: f32,
}
impl Flight {
    fn phase(&self, now: Instant) -> f32 {
        let delta = now.saturating_duration_since(self.start).as_secs_f32() / 0.48;
        if self.finish.is_some() {
            (self.from - delta).max(0.)
        } else {
            (self.from + delta).min(1.)
        }
    }
    pub(super) fn reverse(&mut self, now: Instant, finish: Option<Pick>) {
        self.from = self.phase(now);
        self.start = now;
        self.finish = finish;
    }
    pub(super) fn progress(&self, now: Instant) -> f32 {
        let t = self.phase(now);
        t * t * (3. - 2. * t)
    }
    pub(super) fn returning(&self) -> bool {
        self.finish.is_some()
    }
    pub(super) fn back(now: Instant, pick: Pick, source: Vec<(SeatId, Rect)>) -> Self {
        Self {
            start: now,
            source,
            finish: Some(pick),
            from: 1.,
        }
    }
    pub(super) fn project(&self, id: SeatId, to: Rect, t: f32) -> Rect {
        // The workspace panes travel continuously. Inactive panes unfold in
        // their own cells as the stage clears, in reverse order on the way back.
        let Some((_, from)) = self.source.iter().find(|(seat, _)| *seat == id) else {
            let k = ((t - 0.57) / 0.43).clamp(0., 1.);
            let scale = k * k * (3. - 2. * k);
            return Rect::new(
                to.x + to.w * (1. - scale) * 0.5,
                to.y + to.h * (1. - scale) * 0.5,
                to.w * scale,
                to.h * scale,
            );
        };
        // A side-by-side pair can become a stack (and vice versa). Move
        // across the open axis first so the two windows never swap through
        // each other. The same curve runs backwards on return.
        if let [(_, a), (_, b)] = self.source.as_slice() {
            let side_by_side = (a.y - b.y).abs() < 1.;
            let ease = |v: f32| {
                let v = v.clamp(0., 1.);
                v * v * (3. - 2. * v)
            };
            let early = ease(t / 0.57);
            let late = ease((t - 0.41) / 0.57);
            let (tx, ty) = if side_by_side {
                (late, early)
            } else {
                (early, late)
            };
            let axis = |pos: f32, len: f32, dest: f32, end: f32, k: f32| {
                let width = len + (end - len) * k;
                let inset = width * 0.10 * (std::f32::consts::PI * t).sin().max(0.);
                (pos + (dest - pos) * k + inset, width - 2. * inset)
            };
            let (x, w) = axis(from.x, from.w, to.x, to.w, tx);
            let (y, h) = axis(from.y, from.h, to.y, to.h, ty);
            return Rect::new(x, y, w, h);
        }
        let t = t * (2. - t);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Rect::new(
            mix(from.x, to.x),
            mix(from.y, to.y),
            mix(from.w, to.w),
            mix(from.h, to.h),
        )
    }
}
impl App {
    pub(crate) fn toggle_spatial(&mut self) {
        if let Some(view) = &mut self.spatial {
            if let Some(flight) = view.flight.as_mut().filter(|f| f.returning()) {
                flight.reverse(self.clock.now(), None);
                self.request_redraw();
            } else {
                self.spatial_action(Some(Pick::Close));
            }
        } else {
            self.open_spatial()
        }
    }
    pub(crate) fn open_spatial(&mut self) {
        self.embeds.blur();
        self.spatial = Some(Composer {
            snapshot: self
                .gpu
                .as_ref()
                .filter(|_| !self.clock.is_frozen())
                .map(|gpu| gpu.window_snapshot()),
            captured: self.focus_bounds.clone(),
            flight: (!self.clock.is_frozen()).then(|| Flight {
                start: self.clock.now(),
                source: self.focus_bounds.clone(),
                finish: None,
                from: 0.,
            }),
            ..Default::default()
        });
        self.request_redraw();
    }
    pub(crate) fn advance_spatial(&mut self, now: Instant) {
        let Some(view) = &mut self.spatial else {
            return;
        };
        let Some(f) = &view.flight else { return };
        let p = f.progress(now);
        if (f.finish.is_some() && p <= 0.)
            || (f.finish.is_none() && p >= 1.)
            || self.clock.is_frozen()
        {
            let action = f.finish;
            view.flight = None;
            view.snapshot = None;
            view.captured.clear();
            view.moves.clear();
            if action.is_some() {
                self.finish_spatial(action)
            }
        }
    }
    pub(crate) fn spatial_moving(&self) -> bool {
        self.spatial.as_ref().is_some_and(|v| v.flight.is_some())
    }
}
#[test]
fn native_zoom_interpolates_and_reverses_without_jumping() {
    let start = Instant::now();
    let id = SeatId::from_u128(0);
    let source = Rect::new(240., 40., 900., 700.);
    let target = Rect::new(10., 160., 400., 300.);
    let mut flight = Flight {
        start,
        source: vec![(id, source)],
        finish: None,
        from: 0.,
    };
    let mid = start + std::time::Duration::from_millis(240);
    let end = mid + std::time::Duration::from_millis(240);
    assert_eq!(flight.project(id, target, flight.progress(start)).w, 900.);
    let t = flight.progress(mid);
    assert!((400.0..650.0).contains(&flight.project(id, target, t).w));
    assert_eq!(flight.progress(end), 1.);
    flight.reverse(mid, Some(Pick::Close));
    assert_eq!(flight.progress(mid), t);
    let again = mid + std::time::Duration::from_millis(90);
    let partial = flight.project(id, target, flight.progress(again));
    assert!(partial.w > flight.project(id, target, t).w);
    flight.reverse(again, None);
    assert_eq!(flight.project(id, target, flight.progress(again)), partial);
    assert_eq!(flight.progress(end + std::time::Duration::from_secs(1)), 1.);
}

#[test]
fn side_by_side_to_stack_keeps_both_windows_clear() {
    let a = SeatId::from_u128(0);
    let b = SeatId::from_u128(1);
    let flight = Flight::back(
        Instant::now(),
        Pick::Close,
        vec![
            (a, Rect::new(260., 40., 345., 670.)),
            (b, Rect::new(609., 40., 345., 670.)),
        ],
    );
    for step in 0..=100 {
        let t = step as f32 / 100.;
        let left = flight.project(a, Rect::new(10., 160., 300., 190.), t);
        let right = flight.project(b, Rect::new(10., 430., 300., 190.), t);
        assert!(left.right() <= right.x || left.bottom() <= right.y);
    }
}
