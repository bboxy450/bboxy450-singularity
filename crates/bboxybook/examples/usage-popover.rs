// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Draw the title-bar usage popover to PNG in both themes, with no app or accounts:
//! `cargo run -p bboxy450-book --example usage-popover -- OUT_DIR`.
use bboxybook::{components, gallery};
use bbt_render::chrome::ChromeRenderer;
use bbt_ui::{self as ui, components as c};
use bbt_ui_model::{
    draw::{Color, DrawList},
    layout::Rect,
    usage::{UsageMetric, UsageStrip, UsageWindow},
};

fn metric(
    label: &str,
    percent: u8,
    projected: Option<u16>,
    windows: Vec<UsageWindow>,
    reason: Option<&str>,
) -> UsageMetric {
    UsageMetric {
        label: label.into(),
        percent: Some(percent),
        projected,
        windows,
        stale: false,
        reason: reason.map(Into::into),
    }
}
fn window(label: &str, percent: u8, projected: Option<u16>, resets: &str) -> UsageWindow {
    UsageWindow {
        label: label.into(),
        percent,
        projected,
        resets: Some(resets.into()),
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "a command-line preview writes its own output directory"
)]
fn main() -> bboxybook::Result<()> {
    let out = std::path::PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/bboxybook/usage-popover".into()),
    );
    std::fs::create_dir_all(&out)?;
    let usage = UsageStrip {
        wallets: vec![
            ("ops".into(), "0.042 ETH · 12.5 USDC".into()),
            ("market · base-sepolia".into(), "1.2 ETH".into()),
        ],
        machine: vec![
            metric("CPU", 68, None, vec![], None),
            metric("MEM", 75, None, vec![], None),
            metric("DISK", 98, None, vec![], None),
        ],
        providers: vec![
            metric(
                "antigravity",
                100,
                None,
                vec![
                    window("Gemini 5-hour", 100, None, "Resets 2:10 PM"),
                    window("Claude / GPT Weekly", 62, Some(118), "Resets Mon 9:00 AM"),
                ],
                None,
            ),
            metric(
                "claude",
                1,
                None,
                vec![
                    window("Weekly (Fable)", 1, None, "Resets Fri 7:59 AM"),
                    window("Weekly", 0, None, "Resets Fri 7:59 AM"),
                ],
                None,
            ),
            metric(
                "codex",
                11,
                Some(55),
                vec![window("Weekly", 11, Some(55), "Resets Wed 11:28 PM")],
                Some("52624 credits"),
            ),
            metric(
                "grok",
                74,
                Some(91),
                vec![window("Monthly", 74, Some(91), "Resets Jan 1 12:00 AM")],
                None,
            ),
        ],
    };
    let mut renderer = ChromeRenderer::new(bboxybook::images()?)?;
    let (width, canvas) = (320., [360u32, 560u32]);
    for theme in gallery::THEMES {
        let ctx = ui::Context::new(theme, gallery::DENSITIES[2]);
        let mut style = ui::Style::new(ui::Preset::Modal);
        style.overrides.padding = Some([ui::Length::Px(14.); 4]);
        let layout = c::Element::Box(c::Box::new(
            style,
            vec![ui::modules::title_bar::usage_breakdown(&usage, width - 28.).into()],
        ))
        .layout(Rect::new(20., 20., width, 0.), ctx, &components::Metrics)?;
        let mut background = DrawList::default();
        background.rect(
            Rect::new(0., 0., canvas[0] as f32, canvas[1] as f32),
            0.,
            Color::hex(theme.palette().bg),
        );
        let pixels = renderer.render_to_rgba(&background, canvas[0], canvas[1], 1.)?;
        let pixels =
            components::execute(&mut renderer, c::paint(&layout, ctx), pixels, canvas, ctx)?;
        let path = out.join(format!("usage-popover-{}.png", gallery::theme_name(theme)));
        bbt_render::headless::write_png(&path, &pixels, canvas[0], canvas[1])?;
        println!(
            "{} ({}x{}, card height {})",
            path.display(),
            canvas[0],
            canvas[1],
            layout.rect.h
        );
    }
    Ok(())
}
