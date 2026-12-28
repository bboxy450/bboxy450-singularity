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
    pub(super) fn back(
        start: Instant,
        from: f32,
        pick: Pick,
        bounds: &[(SeatId, Rect)],
        size: Point,
    ) -> Self {
        let source = match pick {
            Pick::Go(id) if !bounds.iter().any(|(seat, _)| *seat == id) => {
                vec![(id, Rect::new(0., 0., size[0], size[1]))]
            }
            _ => bounds.to_vec(),
        };
        Self {
            start,
            source,
            finish: Some(pick),
            from,
        }
    }
    pub(super) fn progress(&self, now: Instant) -> f32 {
        let t = (now.saturating_duration_since(self.start).as_secs_f32() / 0.32).min(1.);
        let ease = t * t * (3. - 2. * t);
        if self.finish.is_some() {
            self.from * (1. - ease)
        } else {
            ease
        }
    }
    pub(super) fn project(&self, id: SeatId, to: Rect, t: f32) -> Rect {
        // Land the old splits before revealing neighbours so terminal surfaces never
        // slide through the window we came from.
        let Some((_, from)) = self.source.iter().find(|(seat, _)| *seat == id) else {
            let scale = ((t - 0.58) / 0.42).clamp(0., 1.);
            return Rect::new(
                to.x + to.w * (1. - scale) / 2.,
                to.y + to.h * (1. - scale) / 2.,
                to.w * scale,
                to.h * scale,
            );
        };
        let t = (t / 0.70).min(1.);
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
    pub(crate) fn open_spatial(&mut self) {
        self.embeds.blur();
        self.spatial = Some(Composer {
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
    let flight = Flight {
        start,
        source: vec![(id, source)],
        finish: None,
        from: 0.,
    };
    let mid = start + std::time::Duration::from_millis(160);
    let end = mid + std::time::Duration::from_millis(160);
    assert_eq!(flight.project(id, target, flight.progress(start)).w, 900.);
    let t = flight.progress(mid);
    assert!((400.0..650.0).contains(&flight.project(id, target, t).w));
    assert_eq!(flight.progress(end), 1.);
    let back = Flight::back(mid, t, Pick::Close, &flight.source, [1200., 800.]);
    assert_eq!(back.progress(mid), t);
    assert_eq!(
        back.progress(end + std::time::Duration::from_millis(160)),
        0.
    );
}
