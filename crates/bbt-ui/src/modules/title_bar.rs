// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Window chrome composed from retained L6 elements. The app owns all actions.
use super::{seat_row::named, strip::plain};
use crate::{self as ui, components as c};
use bbt_ui_model::usage::{UsageMetric, UsageStrip};
use bbt_ui_model::{
    STYLE,
    draw::{LineCap, PathCommand, PathStroke},
    layout::Axis,
};

#[derive(Debug, Clone)]
pub struct TitleBar {
    pub title: String,
    pub crumb: String,
    pub sidebar_open: bool,
    pub blurred: bool,
    /// Saved appearance theme: "auto", "light" or "dark". The button cycles it.
    pub theme: String,
}

/// The update button's states, like Discord's: green arrow when a release is
/// waiting, dimmed while it installs, green restart when it is ready, red on failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    Available(String),
    Installing(String),
    Ready(String),
    Failed(String),
}
impl Default for TitleBar {
    fn default() -> Self {
        Self {
            title: "Singularity".into(),
            crumb: String::new(),
            sidebar_open: true,
            blurred: false,
            theme: "auto".into(),
        }
    }
}

/// Discord's update green.
const UPDATE_GREEN: &str = "#3BA55D";

fn update_button(update: &Update) -> c::Element {
    let rgba = |hex: &str| ui::Color::Rgba(bbt_ui_model::draw::Color::hex(hex).0);
    let (icon, paint) = match update {
        Update::Available(_) => ("update", ui::Paint::solid(rgba(UPDATE_GREEN))),
        Update::Installing(_) => (
            "update",
            ui::Paint {
                color: ui::Color::Muted,
                alpha: ui::Alpha::Value(0.5),
            },
        ),
        Update::Ready(_) => ("relaunch", ui::Paint::solid(rgba(UPDATE_GREEN))),
        Update::Failed(_) => (
            "update",
            ui::Paint::solid(rgba(bbt_ui_model::TOKENS.color.state.errored)),
        ),
    };
    let style = plain(
        None,
        [STYLE.spacing.s2 as f32; 4],
        STYLE.radius.badge as f32,
    );
    named(
        "bar/update",
        c::Element::Box(c::Box::new(
            style,
            vec![
                named(
                    "bar/update/hicon",
                    c::Element::Icon {
                        name: icon.into(),
                        paint,
                        size: ui::Length::Px(18.),
                    },
                )
                .into(),
            ],
        )),
    )
}
fn flexible(element: c::Element) -> c::Item {
    c::Item {
        element,
        extent: c::Extent::Content {
            grow: 0.,
            shrink: 1.,
            min: 0.,
            max: None,
            max_fraction: None,
        },
    }
}
fn label(key: &str, value: &str, weight: u16, muted: bool, wrap: bool) -> c::Element {
    let mut text = c::Text::new(
        value,
        ui::Text {
            weight,
            paint: ui::Paint::solid(if muted {
                ui::Color::Muted
            } else {
                ui::Color::Foreground
            }),
            // .titlebar.app-bar inherits the lab's 1.4 line height.
            line_height: 1.4,
            ..Default::default()
        },
    );
    text.wrap = wrap;
    text.ellipsis = !wrap;
    named(key, c::Element::Text(text))
}
fn toggle(key: &str, icon: &str, selected: bool) -> c::Element {
    let mut style = plain(
        None,
        [STYLE.spacing.s2 as f32; 4],
        STYLE.radius.badge as f32,
    );
    if selected {
        style.overrides.fill = Some(ui::Paint {
            color: ui::Color::Foreground,
            alpha: ui::Alpha::Selection,
        });
    }
    named(
        key,
        c::Element::Box(c::Box::new(
            style,
            vec![
                named(
                    format!("{key}/hicon"),
                    c::Element::Icon {
                        name: icon.into(),
                        paint: ui::Paint::solid(if selected {
                            ui::Color::Foreground
                        } else {
                            ui::Color::Muted
                        }),
                        // .tbtn --icon in lab.css; fixed independently of density.
                        size: ui::Length::Px(18.),
                    },
                )
                .into(),
            ],
        )),
    )
}
impl TitleBar {
    /// Snapshot-only rendering. The app uses accessible_label for the hover description.
    pub fn usage_element(&self, usage: &UsageStrip) -> c::Element {
        let mut children = Vec::new();
        for (provider, metrics) in [(false, &usage.machine), (true, &usage.providers)] {
            // Edge spaces in a label are trimmed, so spacing comes from the stack gap.
            if !children.is_empty() && !metrics.is_empty() {
                children.push(label("bar/usage/divider", "│", 400, true, false).into());
            }
            for (index, metric) in metrics.iter().enumerate() {
                if index != 0 {
                    children.push(label("bar/usage/dot", "·", 400, true, false).into());
                }
                children.push(usage_metric(metric, provider).into());
            }
        }
        let stack = c::Element::Stack(c::Stack {
            direction: Axis::Row,
            gap: ui::Length::Px(6.),
            align: c::Alignment::Center,
            children,
        });
        let mut container = c::Box::new(plain(None, [0.; 4], 0.), vec![stack.into()]);
        container.clip = true;
        named("bar/usage", c::Element::Box(container))
    }

    pub fn element(&self, ctx: ui::Context) -> c::Element {
        self.element_with_usage(ctx, &UsageStrip::default())
    }

    pub fn element_with_usage(&self, ctx: ui::Context, usage: &UsageStrip) -> c::Element {
        self.element_with_update(ctx, usage, None)
    }

    /// The bar with the top-right update button when a release is waiting.
    pub fn element_with_update(
        &self,
        ctx: ui::Context,
        usage: &UsageStrip,
        update: Option<&Update>,
    ) -> c::Element {
        self.element_with_status(ctx, usage, update, &[])
    }

    /// The bar with a status group before the crumb. Each part is its text
    /// and colour; a part with no colour is muted.
    pub fn element_with_status(
        &self,
        ctx: ui::Context,
        usage: &UsageStrip,
        update: Option<&Update>,
        status: &[(String, Option<[f32; 4]>)],
    ) -> c::Element {
        let dots = (0..3)
            .map(|i| {
                // .win i: 10px circles, with 6px gaps; no OS-native chrome.
                let mut dot = plain(Some(10.), [0.; 4], 5.);
                dot.overrides.width = Some(ui::Length::Px(10.));
                dot.overrides.fill = Some(ui::Paint {
                    color: ui::Color::Line,
                    alpha: ui::Alpha::Value(if self.blurred { 0.6 } else { 1. }),
                });
                named(
                    if i == 0 {
                        "bar/win/i".into()
                    } else {
                        format!("bar/win/i{i}")
                    },
                    c::Element::Box(c::Box::new(dot, vec![])),
                )
                .into()
            })
            .collect();
        let mut logo = c::Element::Image {
            asset: "bboxy".into(),
            size: ui::Length::Px(18.),
            radius: ui::Length::Px(9.),
        };
        if self.blurred {
            logo = c::Element::Filter {
                content: Box::new(logo),
                saturation: 0.4,
                opacity: 0.8,
            };
        }
        // Reuse the frosted panel's Style (including its inset highlight),
        // replacing its geometry with the app-bar's tokenised dimensions.
        let mut style = ui::Style::new(ui::Preset::Modal);
        style.overrides.height = Some(ui::Length::Px(STYLE.spacing.title_bar as f32));
        style.overrides.padding = Some([
            ui::Length::Px(0.),
            ui::Length::Spacing(7),
            ui::Length::Px(0.),
            ui::Length::Spacing(7),
        ]);
        style.overrides.radii = Some([ui::Length::Px(0.); 4]);
        style.overrides.shadow = Some(ui::Shadow::None);
        style.overrides.border_sides = Some([false, false, true, false]);
        style.overrides.border = Some(ui::Border {
            width: ui::Length::Hairline,
            paint: ui::Paint {
                color: ui::Color::Line,
                alpha: ui::Alpha::Hairline,
            },
            outside: false,
        });
        let mut bar = c::Box::new(
            style,
            vec![
                named(
                    "bar/win",
                    c::Element::Stack(c::Stack {
                        direction: Axis::Row,
                        gap: ui::Length::Spacing(3),
                        align: c::Alignment::Center,
                        children: dots,
                    }),
                )
                .into(),
                toggle(
                    "bar/tbtn",
                    if self.sidebar_open {
                        "sidebarfoxopen"
                    } else {
                        "sidebarfox"
                    },
                    self.sidebar_open,
                )
                .into(),
                named("bar/logo", logo).into(),
                flexible(label(
                    "bar/ttl",
                    &self.title,
                    STYLE.r#type.weight_title as u16,
                    false,
                    true,
                )),
                flexible(label("bar/crumb", &self.crumb, 400, true, false)),
                c::Item {
                    element: named("bar/spacer", c::Element::Spacer),
                    extent: c::Extent::Fill,
                },
                toggle(
                    "bar/tbtn1",
                    // The icon shows the theme in effect; an explicit light or dark choice
                    // is highlighted, auto (follow the system) is not.
                    if ctx.theme == ui::Theme::Dark {
                        "moon"
                    } else {
                        "sun"
                    },
                    self.theme != "auto",
                )
                .into(),
            ],
        );
        if !status.is_empty() {
            let children = status
                .iter()
                .enumerate()
                .map(|(i, (text, color))| {
                    let mut text = c::Text::new(
                        text.as_str(),
                        ui::Text {
                            weight: 400,
                            paint: ui::Paint::solid(
                                color.map_or(ui::Color::Muted, ui::Color::Rgba),
                            ),
                            line_height: 1.4,
                            ..Default::default()
                        },
                    );
                    text.wrap = false;
                    text.ellipsis = true;
                    named(format!("bar/status/{i}"), c::Element::Text(text)).into()
                })
                .collect();
            // After the title, before the crumb.
            bar.children.insert(
                4,
                named(
                    "bar/status",
                    c::Element::Stack(c::Stack {
                        direction: Axis::Row,
                        gap: ui::Length::Px(6.),
                        align: c::Alignment::Center,
                        children,
                    }),
                )
                .into(),
            );
        }
        if let Some(update) = update {
            let at = bar.children.len() - 1;
            bar.children.insert(at, update_button(update).into());
        }
        if !usage.machine.is_empty() || !usage.providers.is_empty() {
            let at = bar.children.len() - 1 - usize::from(update.is_some());
            bar.children.insert(at, flexible(self.usage_element(usage)));
            bar.children
                .insert(at + 1, label("bar/usage/end", "│", 400, true, false).into());
        }
        bar.gap = ui::Length::Spacing(5);
        bar.cross_overflow = true;
        named("bar", c::Element::Box(bar))
    }
}

/// Tachyon's bands, half-open: [0,50) green · [50,70) yellow · [70,90) orange ·
/// [90,100] red, judged on `band_percent` (lifted one band when on pace to run out).
pub fn band_color(metric: &UsageMetric) -> Option<ui::Color> {
    let hex = match metric.band_percent()? {
        p if p < 50 => "#30D158",
        p if p < 70 => "#FFD60A",
        p if p < 90 => "#FF9F0A",
        _ => "#FF453A",
    };
    Some(ui::Color::Rgba(bbt_ui_model::draw::Color::hex(hex).0))
}

fn usage_metric(metric: &UsageMetric, provider: bool) -> c::Element {
    let color = match metric.percent {
        _ if provider => ui::Color::Foreground,
        Some(used) if used >= 95 => ui::Color::Rgba(
            bbt_ui_model::draw::Color::hex(bbt_ui_model::TOKENS.color.state.errored).0,
        ),
        Some(used) if used >= 80 => ui::Color::Rgba(
            bbt_ui_model::draw::Color::hex(bbt_ui_model::TOKENS.color.state.waiting).0,
        ),
        _ => ui::Color::Muted,
    };
    // Providers show a Tachyon ring with the harness icon; the number sits beside it.
    let value = if provider {
        metric.percent.map_or("—".into(), |p| format!("{p}%"))
    } else {
        metric.text(false)
    };
    let mut text = c::Text::new(
        value,
        ui::Text {
            paint: ui::Paint::solid(color),
            step: ui::TypeStep::Caption,
            weight: if provider { 600 } else { 400 },
            line_height: 1.4,
            ..Default::default()
        },
    );
    text.wrap = false;
    let text = c::Element::Text(text);
    let content = if provider {
        // A small, tight harness name after the number says whose ring it is.
        let mut name = metric.label.clone();
        if let Some(first) = name.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        let mut tag = c::Text::new(
            name,
            ui::Text {
                paint: ui::Paint::solid(ui::Color::Muted),
                step: ui::TypeStep::Tiny,
                weight: 500,
                line_height: 1.2,
                ..Default::default()
            },
        );
        tag.wrap = false;
        c::Element::Stack(c::Stack {
            direction: Axis::Row,
            gap: ui::Length::Px(3.),
            align: c::Alignment::Center,
            children: vec![
                named(
                    format!("bar/usage/{}/ring", metric.label),
                    ring(metric, 16.),
                )
                .into(),
                text.into(),
                named(
                    format!("bar/usage/{}/name", metric.label),
                    c::Element::Text(tag),
                )
                .into(),
            ],
        })
    } else {
        text
    };
    // Description is retained alongside the metric's geometry for hover/accessibility consumers.
    named(
        format!("bar/usage/{}", metric.label),
        named(
            format!("usage-label:{}", metric.description(provider)),
            content,
        ),
    )
}

/// Clockwise circular arc from 12 o'clock as cubic segments (at most 90° each).
fn arc(center: f32, radius: f32, fraction: f32) -> Vec<PathCommand> {
    let total = fraction.clamp(0., 1.) * std::f32::consts::TAU;
    let segments = (total / std::f32::consts::FRAC_PI_2).ceil().max(1.) as usize;
    let step = total / segments as f32;
    let k = 4. / 3. * (step / 4.).tan() * radius;
    let at = |a: f32| [center + radius * a.sin(), center - radius * a.cos()];
    let mut out = vec![PathCommand::Move(at(0.))];
    for i in 0..segments {
        let (a0, a1) = (i as f32 * step, (i + 1) as f32 * step);
        let (p0, p3) = (at(a0), at(a1));
        out.push(PathCommand::Cubic([
            [p0[0] + k * a0.cos(), p0[1] + k * a0.sin()],
            [p3[0] - k * a1.cos(), p3[1] - k * a1.sin()],
            p3,
        ]));
    }
    out
}

fn stroked(
    size: [f32; 2],
    points: Vec<PathCommand>,
    width: f32,
    paint: ui::Paint,
    opacity: f32,
) -> c::Element {
    c::Element::Path(c::Path {
        size,
        points: points.into(),
        stroke: PathStroke {
            width,
            cap: LineCap::Round,
            ..Default::default()
        },
        paint,
        fill: None,
        opacity,
    })
}

/// Tachyon ring: a faint track, a band-colored arc for percent used, the harness
/// icon in the middle (a letter when the harness has no baked icon).
pub fn ring(metric: &UsageMetric, size: f32) -> c::Element {
    let width = (size * 0.14).max(1.5);
    let (center, radius) = (size / 2., (size - width) / 2.);
    let track = stroked(
        [size; 2],
        arc(center, radius, 1.),
        width,
        ui::Paint::solid(ui::Color::Muted),
        0.3,
    );
    let mut overlays = Vec::new();
    if let (Some(p), Some(color)) = (metric.percent.filter(|p| *p > 0), band_color(metric)) {
        overlays.push(c::Placed {
            content: stroked(
                [size; 2],
                arc(center, radius, p as f32 / 100.),
                width,
                ui::Paint::solid(color),
                1.,
            ),
            left: 0.,
            bottom: 0.,
        });
    }
    let glyph = size * 0.58;
    let (icon, left, bottom) = match metric.label.as_str() {
        "claude" | "codex" | "grok" | "antigravity" | "omp" => (
            c::Element::Icon {
                name: metric.label.clone(),
                paint: ui::Paint::solid(ui::Color::Foreground),
                size: ui::Length::Px(glyph),
            },
            (size - glyph) / 2.,
            (size - glyph) / 2.,
        ),
        other => {
            // A capital at this size is about 0.65 em wide in a 1.2 em line box.
            let mut letter = c::Text::new(
                other.get(..1).unwrap_or("?").to_ascii_uppercase(),
                ui::Text {
                    weight: 700,
                    size: Some(glyph),
                    line_height: 1.2,
                    paint: ui::Paint::solid(ui::Color::Foreground),
                    ..Default::default()
                },
            );
            letter.wrap = false;
            (
                c::Element::Text(letter),
                (size - glyph * 0.65) / 2.,
                (size - glyph * 1.2) / 2.,
            )
        }
    };
    overlays.push(c::Placed {
        content: icon,
        left,
        bottom,
    });
    c::Element::Layers {
        base: std::boxed::Box::new(track),
        overlays,
    }
}

/// Tachyon progress bar: a thin rounded track, a band-colored fill with a soft
/// halo of the same band, and the pace as a ghost out to where the window lands.
pub fn progress_bar(metric: &UsageMetric, width: f32) -> c::Element {
    // The element is taller than the bar so the halo has room; the bar sits mid-height.
    let (height, thick) = (8., 4.);
    let mid = height / 2.;
    let line = |from: f32, to: f32| {
        vec![
            PathCommand::Move([from, mid]),
            PathCommand::Line([to.max(from + 0.01), mid]),
        ]
    };
    let size = [width, height];
    let at = |p: f32| thick / 2. + (width - thick) * p.min(100.) / 100.;
    let track = stroked(
        size,
        line(thick / 2., width - thick / 2.),
        thick,
        ui::Paint::solid(ui::Color::Muted),
        0.22,
    );
    let mut overlays = Vec::new();
    let mut layer = |points, stroke, color, opacity| {
        overlays.push(c::Placed {
            content: stroked(size, points, stroke, ui::Paint::solid(color), opacity),
            left: 0.,
            bottom: 0.,
        });
    };
    if let (Some(p), Some(color)) = (metric.percent, band_color(metric)) {
        // Pace as a ghost of the same band, so the bar itself answers "will I make it".
        if let Some(projected) = metric
            .projected
            .filter(|projected| *projected > u16::from(p))
        {
            layer(
                line(thick / 2., at(f32::from(projected))),
                thick,
                color,
                0.3,
            );
        }
        if p > 0 {
            let end = at(f32::from(p));
            if end > mid {
                layer(line(mid, end), height, color, 0.2);
            }
            layer(line(thick / 2., end), thick, color, 1.);
        }
    }
    c::Element::Layers {
        base: std::boxed::Box::new(track),
        overlays,
    }
}

/// Popover text at Tachyon's point sizes; `alpha` dims the foreground like its `fg(0.5)`.
fn caption(
    value: impl Into<String>,
    size: f32,
    weight: u16,
    color: ui::Color,
    alpha: f32,
) -> c::Element {
    let mut text = c::Text::new(
        value.into(),
        ui::Text {
            weight,
            size: Some(size),
            paint: ui::Paint {
                color,
                alpha: ui::Alpha::Value(alpha),
            },
            line_height: 1.3,
            ..Default::default()
        },
    );
    text.wrap = false;
    c::Element::Text(text)
}

fn spread(left: c::Element, right: Option<c::Element>) -> c::Element {
    let mut children = vec![left.into()];
    children.push(c::Item {
        element: c::Element::Spacer,
        extent: c::Extent::Fill,
    });
    children.extend(right.map(Into::into));
    c::Element::Stack(c::Stack {
        direction: Axis::Row,
        gap: ui::Length::Px(8.),
        align: c::Alignment::Center,
        children,
    })
}

fn column(gap: f32, children: Vec<c::Item>) -> c::Element {
    // Stretch, so each "label · · · resets" row spans the width and its right side
    // sits flush right, as in Tachyon's popover.
    c::Element::Stack(c::Stack {
        direction: Axis::Column,
        gap: ui::Length::Px(gap),
        align: c::Alignment::Stretch,
        children,
    })
}

/// A hairline between the popover's sections.
fn rule(width: f32) -> c::Element {
    stroked(
        [width, 1.],
        vec![
            PathCommand::Move([0., 0.5]),
            PathCommand::Line([width, 0.5]),
        ],
        1.,
        ui::Paint::solid(ui::Color::Line),
        1.,
    )
}

/// The hover breakdown, laid out like Tachyon's popover: the machine meters, then
/// per account a header with its headline percent, and each window with its reset,
/// a progress bar, percent used and pace. Hairlines separate the sections.
pub fn usage_breakdown(usage: &UsageStrip, width: f32) -> c::Element {
    let mut sections = usage_sections(usage, width);
    if !sections.is_empty() {
        sections.push(rule(width).into());
    }
    sections.push(
        caption(
            "Click to refresh accounts",
            10.,
            400,
            ui::Color::Foreground,
            0.4,
        )
        .into(),
    );
    named("usage/breakdown", column(9., sections))
}

/// The breakdown without its desktop footer, for a face with nothing to click
/// (the phone's machine card).
pub fn usage_card(usage: &UsageStrip, width: f32) -> c::Element {
    named("usage/breakdown", column(9., usage_sections(usage, width)))
}

fn usage_sections(usage: &UsageStrip, width: f32) -> Vec<c::Item> {
    let fg = ui::Color::Foreground;
    let mut sections: Vec<c::Item> = Vec::new();
    if !usage.machine.is_empty() {
        // CPU, memory and disk as three small meters on one row, in the same bands.
        let gap = 12.;
        let n = usage.machine.len() as f32;
        let each = ((width - gap * (n - 1.)) / n).max(24.);
        let meters = usage
            .machine
            .iter()
            .map(|m| {
                let value = m.percent.map_or("—".to_string(), |p| format!("{p}%"));
                let tone = band_color(m).unwrap_or(fg);
                c::Item {
                    element: column(
                        0.,
                        vec![
                            spread(
                                caption(m.label.clone(), 10., 500, fg, 0.55),
                                Some(caption(value, 10., 650, tone, 1.)),
                            )
                            .into(),
                            progress_bar(m, each).into(),
                        ],
                    ),
                    extent: c::Extent::Fixed(each),
                }
            })
            .collect();
        sections.push(
            c::Element::Stack(c::Stack {
                direction: Axis::Row,
                gap: ui::Length::Px(gap),
                align: c::Alignment::Start,
                children: meters,
            })
            .into(),
        );
    }
    for provider in &usage.providers {
        let mut name = provider.label.clone();
        if let Some(first) = name.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        let mut header: Vec<c::Item> = vec![
            ring(provider, 18.).into(),
            caption(name, 13., 650, fg, 1.).into(),
            c::Item {
                element: c::Element::Spacer,
                extent: c::Extent::Fill,
            },
        ];
        // The headline, in its band: the one number to read without opening the rows.
        if let Some(p) = provider.percent {
            let tone = band_color(provider).unwrap_or(fg);
            header.push(caption(format!("{p}%"), 13., 700, tone, 1.).into());
        }
        let mut rows: Vec<c::Item> = vec![
            c::Element::Stack(c::Stack {
                direction: Axis::Row,
                gap: ui::Length::Px(7.),
                align: c::Alignment::Center,
                children: header,
            })
            .into(),
        ];
        let windows: Vec<(String, Option<String>, UsageMetric)> = if provider.windows.is_empty() {
            vec![("Usage".into(), None, provider.clone())]
        } else {
            provider
                .windows
                .iter()
                .map(|w| (w.label.clone(), w.resets.clone(), w.metric()))
                .collect()
        };
        for (title, resets, window) in windows {
            let resets = resets.map(|r| caption(r, 11., 400, fg, 0.5));
            let used = window
                .percent
                .map_or("—".to_string(), |p| format!("{p}% Used"));
            let tone = band_color(&window).unwrap_or(fg);
            let hot = window.pace_hot();
            let pace = window.pace_caption().map(|mut c| {
                if let Some(first) = c.get_mut(..1) {
                    first.make_ascii_uppercase();
                }
                caption(
                    c,
                    10.,
                    400,
                    if hot { tone } else { fg },
                    if hot { 1. } else { 0.5 },
                )
            });
            rows.push(
                column(
                    1.,
                    vec![
                        spread(caption(title, 11., 500, fg, 0.9), resets).into(),
                        progress_bar(&window, width).into(),
                        spread(caption(used, 10., 600, tone, 1.), pace).into(),
                    ],
                )
                .into(),
            );
        }
        // Routine refresh states are not news; a historical or failed reading is.
        if let Some(reason) = provider
            .reason
            .as_ref()
            .filter(|r| !r.starts_with("Refresh"))
        {
            rows.push(caption(reason.clone(), 10., 400, fg, 0.5).into());
        }
        if !sections.is_empty() {
            sections.push(rule(width).into());
        }
        sections.push(column(6., rows).into());
    }
    // Wallets: one row each, name left, balances right. Every pixel matters.
    if !usage.wallets.is_empty() {
        if !sections.is_empty() {
            sections.push(rule(width).into());
        }
        let rows = usage
            .wallets
            .iter()
            .map(|(name, balance)| {
                spread(
                    caption(name.clone(), 11., 600, fg, 0.9),
                    Some(caption(balance.clone(), 11., 500, fg, 0.7)),
                )
                .into()
            })
            .collect();
        sections.push(named("usage/wallets", column(3., rows)).into());
    }
    sections
}
