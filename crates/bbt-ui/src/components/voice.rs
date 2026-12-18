// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use bbt_ui_model::{
    draw::{Color, DrawList, PathCommand::*},
    layout::Rect,
};
// Adapted from bboxy450-term-mobile crates/bboxy450-term-mobile/src/mobile.rs.
// https://github.com/bboxy450/bboxy450-term-mobile/blob/main/ATTRIBUTION.md
/// A microphone in a 24-unit box: dictate into the draft.
const MICROPHONE: &[bbt_ui_model::draw::PathCommand] = &[
    // capsule
    Move([9., 6.]),
    Cubic([[9., 4.34], [10.34, 3.], [12., 3.]]),
    Cubic([[13.66, 3.], [15., 4.34], [15., 6.]]),
    Line([15., 11.5]),
    Cubic([[15., 13.16], [13.66, 14.5], [12., 14.5]]),
    Cubic([[10.34, 14.5], [9., 13.16], [9., 11.5]]),
    Line([9., 6.]),
    // cradle
    Move([5.5, 11.]),
    Cubic([[5.5, 14.87], [8.41, 18.], [12., 18.]]),
    Cubic([[15.59, 18.], [18.5, 14.87], [18.5, 11.]]),
    // stand
    Move([12., 18.]),
    Line([12., 21.]),
    Move([8.5, 21.]),
    Line([15.5, 21.]),
];
/// A paperclip in a 24-unit box: attach a photo or a file of any type.
const PAPERCLIP: &[bbt_ui_model::draw::PathCommand] = &[
    Move([16., 7.5]),
    Line([16., 16.5]),
    Cubic([[16., 18.71], [14.21, 20.5], [12., 20.5]]),
    Cubic([[9.79, 20.5], [8., 18.71], [8., 16.5]]),
    Line([8., 6.]),
    Cubic([[8., 4.62], [9.12, 3.5], [10.5, 3.5]]),
    Cubic([[11.88, 3.5], [13., 4.62], [13., 6.]]),
    Line([13., 16.]),
    Cubic([[13., 16.69], [12.44, 17.25], [11.75, 17.25]]),
    Cubic([[11.06, 17.25], [10.5, 16.69], [10.5, 16.]]),
    Line([10.5, 8.]),
];

/// The composer's attach button: a paperclip the size and colour of the idle microphone.
pub fn paint_clip(draw: &mut DrawList, slot: Rect) {
    let x = slot.x + slot.w / 2.;
    let y = slot.y + slot.h / 2.;
    bar_icon(draw, [x - 9., y - 9.], PAPERCLIP, Color::hex("#7789FA"));
}

/// Stroke a 24-unit icon into an 18-point box whose top-left is `at`.
fn bar_icon(
    draw: &mut DrawList,
    at: [f32; 2],
    icon: &[bbt_ui_model::draw::PathCommand],
    color: bbt_ui_model::draw::Color,
) {
    draw.push(bbt_ui_model::draw::Prim::Path {
        origin: at,
        scale: 0.75,
        points: icon.into(),
        stroke: bbt_ui_model::draw::PathStroke {
            width: 1.8,
            cap: bbt_ui_model::draw::LineCap::Round,
            join: bbt_ui_model::draw::LineJoin::Round,
            ..Default::default()
        },
        color,
        fill: None,
    });
}

#[derive(Default)]
pub struct Meter {
    levels: [f32; 9],
}
impl Meter {
    pub fn sample(&mut self, db: f32) {
        let level = if db.is_finite() {
            ((db + 60.) / 54.).clamp(0., 1.)
        } else {
            0.
        };
        self.levels.rotate_left(1);
        self.levels[8] = level.max(self.levels[7] * 0.72);
    }
    pub fn paint(&self, draw: &mut DrawList, slot: Rect, recording: bool, busy: bool) {
        let x = slot.x + slot.w / 2.;
        let y = slot.y + slot.h / 2.;
        if recording {
            draw.rect(
                Rect::new(x - 20., y - 14., 40., 28.),
                14.,
                Color::hex("#482039"),
            );
            for (i, v) in self.levels.iter().enumerate() {
                let h = 3. + v * 18.;
                let ink = Color::hex(if i < 3 {
                    "#C895FF"
                } else if i < 6 {
                    "#FF87BE"
                } else {
                    "#FFB491"
                });
                draw.rect(
                    Rect::new(x - 17. + i as f32 * 3., y - h * 0.5, 2., h),
                    1.,
                    ink,
                );
            }
            draw.rect(
                Rect::new(x + 10., y - 3., 6., 6.),
                1.5,
                Color::hex("#FFFFFF"),
            );
        } else if busy {
            for dx in [-6., 0., 6.] {
                draw.rect(
                    Rect::new(x + dx - 2., y - 2., 4., 4.),
                    2.,
                    Color::hex("#7988FF"),
                );
            }
        } else {
            bar_icon(draw, [x - 9., y - 9.], MICROPHONE, Color::hex("#7789FA"));
        }
    }
}
#[test]
fn meter_tracks_sound_and_recovers_from_silence() {
    let mut m = Meter::default();
    m.sample(-6.);
    assert_eq!(m.levels[8], 1.);
    m.sample(f32::NAN);
    assert!(m.levels[8] < 1. && m.levels[8] > 0.);
    for _ in 0..32 {
        m.sample(-160.);
    }
    assert!(m.levels.iter().all(|v| *v < 0.001));
}
