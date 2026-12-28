// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Mission Control typography for the Spaces strip, swarm headers and window captions.
//! Inspired by macOS Mission Control and the project's By swarm HTML study.
use crate::{self as ui, components as c};
use bbt_ui_model::draw::Color;

fn style(size: f32, weight: u16, ink: &str) -> ui::Text {
    ui::Text {
        size: Some(size),
        weight,
        line_height: 1.22,
        paint: ui::Paint::solid(ui::Color::Rgba(Color::hex(ink).0)),
        ..Default::default()
    }
}

fn centered(mut text: c::Text, lines: usize) -> c::Element {
    text.align = c::Alignment::Center;
    text.wrap = lines > 1;
    text.max_lines = Some(lines);
    text.ellipsis = true;
    text.selectable = false;
    c::Element::Text(text)
}

pub fn space(name: &str, selected: bool) -> c::Element {
    centered(
        c::Text::new(
            name,
            style(
                13.,
                if selected { 700 } else { 500 },
                if selected { "#FFFFFF" } else { "#D1DCF8" },
            ),
        ),
        1,
    )
}

pub fn swarm(name: &str, accent: &str) -> c::Element {
    let mut text = c::Text::new("●  ", style(12., 600, accent));
    text.runs.push(c::TextRun {
        value: name.into(),
        style: style(17., 650, "#FAFBFF"),
    });
    centered(text, 1)
}

/// Outcome and command exit are independent. Only the task state contributes here.
pub fn seat(name: &str, states: &[&str], compact: bool) -> c::Element {
    let mut text = c::Text::new(name, style(if compact { 13. } else { 15. }, 650, "#FFFFFF"));
    let mut counts = Vec::<(&str, usize)>::new();
    for &state in states {
        if let Some((_, count)) = counts.iter_mut().find(|(s, _)| *s == state) {
            *count += 1
        } else {
            counts.push((state, 1))
        }
    }
    for (state, n) in counts {
        let ink = match state {
            "claimed" | "in_progress" => "#FFCF70",
            "rejected" => "#FF8FAD",
            "done" | "accepted" => "#68EDD0",
            _ => "#ACCAFF",
        };
        text.runs.push(c::TextRun {
            value: format!("   {n} {state}"),
            style: style(if compact { 11. } else { 12. }, 600, ink),
        });
    }
    centered(text, 1)
}

pub fn miniature(title: &str, lines: usize) -> c::Element {
    let mut text = c::Text::new(title, style(6.5, 500, "#CAD8F2"));
    text.max_lines = Some(lines);
    text.ellipsis = true;
    c::Element::Text(text)
}

pub fn assignment(title: &str, compact: bool, lines: usize) -> c::Element {
    centered(
        c::Text::new(
            title,
            style(if compact { 13. } else { 15. }, 500, "#DCE6FF"),
        ),
        lines,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn centered_wrap_does_not_ellipsize_a_fitting_word() {
        use bbt_ui_model::layout::{Rect, TextMeasure, TextStyle};
        struct Metrics;
        impl TextMeasure for Metrics {
            fn width(&self, text: &str, _: &TextStyle) -> f32 {
                text.chars().count() as f32 * 8.
            }
        }
        impl c::Measure for Metrics {
            fn font_metrics(&self, _: &TextStyle) -> [f32; 2] {
                [10., 3.]
            }
        }
        let ctx = ui::Context::new(ui::Theme::Dark, ui::Density::Cozy);
        let layout = assignment("and run", true, 2)
            .layout(Rect::new(0., 0., 25., 40.), ctx, &Metrics)
            .unwrap();
        let c::LayoutKind::Text { runs, .. } = layout.kind else {
            panic!()
        };
        assert_eq!(runs[0].text.trim_end(), "and");
        assert!(runs[0].rect.right() <= 25.001);
    }
    #[test]
    fn summary_keeps_distinct_outcomes() {
        let c::Element::Text(t) = seat(
            "Oracle",
            &["claimed", "rejected", "rejected", "done"],
            false,
        ) else {
            panic!()
        };
        assert_eq!(
            t.runs.iter().map(|r| r.value.trim()).collect::<Vec<_>>(),
            ["Oracle", "1 claimed", "2 rejected", "1 done"]
        );
    }
}
