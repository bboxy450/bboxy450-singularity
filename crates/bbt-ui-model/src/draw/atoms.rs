// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use super::*;
use crate::{Role, STYLE, TOKENS, Where, layout::Rect};

pub trait Draw {
    fn draw(&self, rect: Rect, ctx: &DrawCtx, out: &mut DrawList);
}
pub struct IconTile<'a> {
    pub icon: &'a str,
    pub color: Color,
}
impl Draw for IconTile<'_> {
    fn draw(&self, rect: Rect, ctx: &DrawCtx, out: &mut DrawList) {
        out.rect(
            rect,
            (rect.h * 0.25).min(STYLE.radius.tile as f32),
            ctx.color(self.color),
        );
        let p = rect.h * 0.18;
        out.push(Prim::Icon {
            rect: Rect::new(rect.x + p, rect.y + p, rect.w - p * 2.0, rect.h - p * 2.0),
            icon: self.icon.into(),
            color: ctx.color(Color::WHITE),
        });
    }
}
pub struct Badge<'a> {
    pub label: &'a str,
    pub selected: bool,
    pub mono: bool,
}
impl Draw for Badge<'_> {
    fn draw(&self, rect: Rect, ctx: &DrawCtx, out: &mut DrawList) {
        let alpha = if self.selected {
            STYLE.tint.badge_selected_alpha
        } else {
            STYLE.tint.badge_alpha
        } as f32;
        out.rect(
            rect,
            STYLE.radius.badge as f32,
            ctx.color(Color::hex(ctx.theme.palette().fg_dim).alpha(alpha)),
        );
        out.text(
            Rect::new(
                rect.x + 4.0,
                rect.y + (rect.h - 12.0) * 0.5,
                rect.w - 6.0,
                14.0,
            ),
            self.label,
            TextStyle {
                scale: TypeScale::Badge,
                mono: self.mono,
                ..Default::default()
            },
            ctx.muted(),
        );
    }
}
pub struct RoleMark<'a>(pub &'a Role);
impl Draw for RoleMark<'_> {
    fn draw(&self, r: Rect, ctx: &DrawCtx, out: &mut DrawList) {
        let (mark, color) = match self.0.name.as_str() {
            "oracle" => ("♔", TOKENS.color.role.oracle),
            "solo" => ("♚", TOKENS.color.role.oracle),
            "sudo" => ("♛", TOKENS.color.role.oracle),
            "researcher" => ("♗", TOKENS.color.role.executor),
            "creativity" => ("♝", TOKENS.color.role.creativity),
            "qa" => ("♞", TOKENS.color.role.executor),
            _ => ("♟", TOKENS.color.role.executor),
        };
        out.text(
            r,
            mark,
            TextStyle {
                scale: TypeScale::Custom(r.h.min(12.0)),
                ..Default::default()
            },
            ctx.color(Color::hex(color)),
        );
    }
}
pub struct WhereMark<'a>(pub &'a Where);
impl Draw for WhereMark<'_> {
    fn draw(&self, r: Rect, ctx: &DrawCtx, out: &mut DrawList) {
        let icon = match self.0 {
            Where::Local => return,
            Where::Ssh { .. } => "ssh",
            Where::Cloud { .. } => "cloud",
        };
        out.push(Prim::Icon {
            rect: r,
            icon: icon.into(),
            color: ctx.muted(),
        });
    }
}
pub struct Swatch(pub Color);
impl Draw for Swatch {
    fn draw(&self, r: Rect, ctx: &DrawCtx, out: &mut DrawList) {
        out.push(Prim::Rect {
            rect: r,
            radii: [r.h; 4],
            fill: ctx.color(self.0),
            stroke: Some((1.5, ctx.color(Color::WHITE.alpha(0.85)))),
            inner_highlight: None,
            shadow: None,
        });
    }
}
pub struct Chevron;
impl Draw for Chevron {
    fn draw(&self, r: Rect, ctx: &DrawCtx, out: &mut DrawList) {
        out.line(
            [r.x + r.w * 0.35, r.y + r.h * 0.25],
            [r.x + r.w * 0.65, r.y + r.h * 0.5],
            1.3,
            ctx.muted(),
        );
        out.line(
            [r.x + r.w * 0.65, r.y + r.h * 0.5],
            [r.x + r.w * 0.35, r.y + r.h * 0.75],
            1.3,
            ctx.muted(),
        );
    }
}
pub struct Pill<'a>(pub &'a [(&'a str, &'a str)]);
impl Draw for Pill<'_> {
    fn draw(&self, r: Rect, ctx: &DrawCtx, out: &mut DrawList) {
        out.push(Prim::Rect {
            rect: r,
            radii: [STYLE.radius.pill as f32; 4],
            fill: ctx.color(
                Color::hex(ctx.theme.palette().surface).alpha(STYLE.material.panel_alpha as f32),
            ),
            stroke: Some((1.0, ctx.hairline())),
            inner_highlight: Some(Color::WHITE.alpha(STYLE.material.inner_highlight_alpha as f32)),
            shadow: Some((6.0, 10.0, Color::BLACK.alpha(0.18))),
        });
        let w = r.w / self.0.len().max(1) as f32;
        for (i, (label, key)) in self.0.iter().enumerate() {
            let x = r.x + i as f32 * w;
            if i > 0 {
                out.line([x, r.y + 6.0], [x, r.bottom() - 6.0], 1.0, ctx.hairline());
            }
            out.text(
                Rect::new(x + 10.0, r.y + 8.0, w - 14.0, 16.0),
                format!("{label}  {key}"),
                TextStyle {
                    scale: TypeScale::Caption,
                    ..Default::default()
                },
                ctx.fg(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // keeps: spec gui-components §7.4 — dim colour transform preserves identity
    #[test]
    fn dim_desaturates_content_and_preserves_identity() {
        let ctx = DrawCtx::new(crate::Theme::Dark, crate::Density::Cozy).dimmed();
        for color in [
            Color::hex("#FF4FA3"),
            Color::hex("#2EE6A8"),
            Color::hex("#FFC53D"),
        ] {
            let dim = ctx.color(color);
            assert!(dim.to_hsl()[1] <= 0.10001);
            assert_eq!(dim.0[3], 0.45);
            assert_eq!(ctx.identity(color), color);
            assert_ne!(ctx.ground(color), color);
        }
    }
}
