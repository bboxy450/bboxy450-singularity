// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Singularity chrome for a detached surface. The host owns the native window.
use crate::Theme;
use bbt_ui_model::{
    STYLE,
    draw::{Color, DrawList, TextStyle},
    layout::Rect,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Close,
    Minimize,
    Fullscreen,
    Move,
    Resize { x: i8, y: i8 },
}

/// One logical-pixel layout drives painting, hit testing and content placement.
pub struct Frame {
    bounds: Rect,
    title: Rect,
    buttons: [Rect; 3],
    pub content: Rect,
}

impl Frame {
    pub const TITLE_HEIGHT: f32 = STYLE.spacing.title_bar as f32;

    pub fn new(width: f32, height: f32) -> Self {
        let title = Rect::new(1., 1., (width - 2.).max(0.), Self::TITLE_HEIGHT.min(height));
        Self {
            bounds: Rect::new(0., 0., width, height),
            title,
            buttons: std::array::from_fn(|i| {
                Rect::new(
                    8. + i as f32 * 16.,
                    title.y + (title.h - 16.) / 2.,
                    16.,
                    16.,
                )
            }),
            content: Rect::new(
                1.,
                title.bottom(),
                title.w,
                (height - title.bottom() - 1.).max(0.),
            ),
        }
    }

    pub fn hit(&self, at: [f32; 2], fullscreen: bool) -> Option<Action> {
        if !contains(self.bounds, at) {
            return None;
        }
        if !fullscreen {
            let edge = |v: f32, end: f32| {
                if v < 4. {
                    -1
                } else if v >= end - 4. {
                    1
                } else {
                    0
                }
            };
            let (x, y) = (edge(at[0], self.bounds.w), edge(at[1], self.bounds.h));
            if x != 0 || y != 0 {
                return Some(Action::Resize { x, y });
            }
        }
        if !contains(self.title, at) {
            return None;
        }
        [Action::Close, Action::Minimize, Action::Fullscreen]
            .into_iter()
            .zip(self.buttons)
            .find_map(|(action, rect)| contains(rect, at).then_some(action))
            .or(Some(Action::Move))
    }

    pub fn paint(&self, draw: &mut DrawList, theme: Theme, caption: &str, pointer: [f32; 2]) {
        let palette = theme.palette();
        draw.rect(self.bounds, 0., Color::hex(palette.line));
        draw.rect(self.title, 0., Color::hex(palette.bg));
        draw.rect(self.content, 0., Color::hex(palette.bg));
        for rect in self.buttons {
            let [x, y] = center(rect);
            let color = if contains(rect, pointer) {
                palette.fg
            } else {
                palette.line
            };
            draw.rect(Rect::new(x - 5., y - 5., 10., 10.), 5., Color::hex(color));
        }
        draw.text(
            Rect::new(
                65.,
                self.title.y + 9.,
                (self.title.w - 72.).max(0.),
                self.title.h,
            ),
            caption,
            TextStyle::default(),
            Color::hex(palette.fg),
        );
    }
}

fn contains(rect: Rect, [x, y]: [f32; 2]) -> bool {
    x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom()
}

fn center(rect: Rect) -> [f32; 2] {
    [rect.x + rect.w / 2., rect.y + rect.h / 2.]
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Zoom,
    Restore,
    Float,
    Dock,
    Show,
}

impl Control {
    pub fn label(self) -> &'static str {
        match self {
            Self::Zoom => "Zoom",
            Self::Restore => "Restore",
            Self::Float => "Float",
            Self::Dock => "Dock",
            Self::Show => "Show",
        }
    }

    /// Corner arrows adapted from the mobile player's expand/restore treatment.
    /// https://github.com/bboxy450/bboxy450-term-mobile/blob/a3f35357c5ea83a4806f07dfd2b918c4472f6244/apps/ios/TaskDocument.h
    /// Origin and credit: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
    pub fn paint(self, draw: &mut DrawList, bounds: Rect, hovered: bool) {
        let [x, y] = center(bounds);
        let radius = (bounds.w.min(bounds.h) / 2. - 2.).max(0.);
        if radius < 4. {
            return;
        }
        draw.rect(
            Rect::new(x - radius, y - radius, radius * 2., radius * 2.),
            radius,
            Color([1., 1., 1., 0.40]),
        );
        let inner = radius - 1.;
        draw.rect(
            Rect::new(x - inner, y - inner, inner * 2., inner * 2.),
            inner,
            Color([0.06, 0.06, 0.06, if hovered { 0.95 } else { 0.80 }]),
        );
        let unit = (radius / 13.).min(1.);
        let mut line = |a: [f32; 2], b: [f32; 2]| {
            let at = |[dx, dy]: [f32; 2]| [x + dx * unit, y + dy * unit];
            draw.line(at(a), at(b), 1.5 * unit, Color::hex("#f2f3f6"));
        };
        match self {
            Self::Zoom | Self::Restore => {
                for side in [-1., 1.] {
                    let (tip, tail) = if self == Self::Zoom {
                        (6., 2.)
                    } else {
                        (2., 6.)
                    };
                    line([tail * side; 2], [tip * side; 2]);
                    line([tail * side, tip * side], [tip * side; 2]);
                    line([tip * side; 2], [tip * side, tail * side]);
                }
            }
            Self::Float | Self::Dock => {
                line([-6., -3.], [-6., 6.]);
                line([-6., 6.], [3., 6.]);
                line([-6., -3.], [-1., -3.]);
                line([3., 6.], [3., 1.]);
                let (tip, tail) = if self == Self::Float {
                    ([6., -6.], [0., 0.])
                } else {
                    ([0., 0.], [6., -6.])
                };
                line(tail, tip);
                line([tail[0], tip[1]], tip);
                line(tip, [tip[0], tail[1]]);
            }
            Self::Show => {
                line([-4., -4.], [6., -4.]);
                line([6., -4.], [6., 3.]);
                line([-6., -1.], [3., -1.]);
                line([3., -1.], [3., 6.]);
                line([3., 6.], [-6., 6.]);
                line([-6., 6.], [-6., -1.]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_actions_and_resize_stay_outside_content() {
        let frame = Frame::new(400., 300.);
        assert!(frame.hit([1., 1.], false) == Some(Action::Resize { x: -1, y: -1 }));
        assert!(frame.hit([16., 16.], false) == Some(Action::Close));
        assert!(frame.hit([32., 16.], false) == Some(Action::Minimize));
        assert!(frame.hit([48., 16.], false) == Some(Action::Fullscreen));
        assert!(frame.hit([130., 16.], false) == Some(Action::Move));
        assert!(frame.hit([200., frame.content.y + 1.], false).is_none());
        assert!(frame.hit([399., 299.], true).is_none());
        let mut draw = DrawList::default();
        frame.paint(&mut draw, Theme::Dark, "Detached artifact", [0., 0.]);
        for control in [
            Control::Zoom,
            Control::Restore,
            Control::Float,
            Control::Dock,
            Control::Show,
        ] {
            control.paint(&mut draw, Rect::new(0., 0., 30., 30.), false);
        }
        assert!(draw.validate().is_ok());
    }
}
