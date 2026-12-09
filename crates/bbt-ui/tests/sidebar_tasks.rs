// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use bbt_ui::{
    self as ui, components as c,
    modules::{
        composer::{
            Attachment, Composer, Conversation, Feed, Regions as ComposerRegions, Report,
            Verification,
        },
        stream_dock::{Action, Entry, Line, Message, Regions, StreamDock, WorkItem},
    },
};
use bbt_ui_model::layout::{Rect, TextMeasure, TextStyle};
struct Metrics;
impl TextMeasure for Metrics {
    fn width(&self, text: &str, style: &TextStyle) -> f32 {
        text.chars().count() as f32 * style.size * 0.5
    }
}
impl c::Measure for Metrics {
    fn font_metrics(&self, style: &TextStyle) -> [f32; 2] {
        [style.size * 0.8, style.size * 0.2]
    }
}
fn named<'a>(tree: &'a c::Layout, key: &str) -> &'a c::Layout {
    fn find<'a>(tree: &'a c::Layout, key: &str) -> Option<&'a c::Layout> {
        if matches!(&tree.kind, c::LayoutKind::Named(name) if name == key) {
            Some(tree)
        } else {
            tree.children.iter().find_map(|child| find(child, key))
        }
    }
    find(tree, key).unwrap_or_else(|| panic!("missing {key}"))
}
fn view() -> Conversation {
    Conversation {
        stream: StreamDock {
            dock: true,
            framed: false,
            entries: (0..12)
                .map(|i| Entry::Message {
                    data: Box::new(Message {
                        text: format!("Chat message {i}"),
                        attach: if i == 0 {
                            vec![Attachment {
                                kind: "document".into(),
                                title: "Context".into(),
                                path: "context.md".into(),
                                ..Default::default()
                            }]
                        } else {
                            vec![]
                        },
                        ..Default::default()
                    }),
                    show_channel: Some(false),
                })
                .collect(),
        },
        tasks: Some(StreamDock {
            dock: true,
            framed: false,
            entries: vec![
                Entry::Task {
                    data: WorkItem {
                        id: "short-task".into(),
                        title: "A short task".into(),
                        state: "open".into(),
                        ..Default::default()
                    },
                    delegate: true,
                },
                Entry::Report {
                    id: "long-report".into(),
                    data: Report {
                        task: "A measured report".into(),
                        status: "reported".into(),
                        summary: "Report summary with variable wrapped content. ".repeat(35),
                        verify_result: Some(Verification {
                            exit_code: 0,
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    review: true,
                },
            ],
        }),
        composer: Composer {
            text: "Editable draft\n".repeat(80),
            ..Default::default()
        },
        ..Default::default()
    }
}
fn solve(view: &Conversation, size: [f32; 2], tasks: Option<f32>) -> c::Layout {
    let ctx = ui::Context::new(ui::Theme::Dark, ui::Density::Cozy);
    view.element_sidebar(ctx, size, &Metrics, Some(80.), tasks)
        .unwrap()
        .layout(Rect::new(0., 0., size[0], size[1]), ctx, &Metrics)
        .unwrap()
}
fn regions(tree: &c::Layout, view: &Conversation) -> Regions {
    let mut out = Regions::dock_from(tree, &view.stream, 0);
    out.extend(Regions::dock_from(
        tree,
        view.tasks.as_ref().unwrap(),
        view.stream.entries.len(),
    ));
    out
}
fn center(rect: Rect) -> [f32; 2] {
    [rect.x + rect.w / 2., rect.y + rect.h / 2.]
}
#[test]
fn bounded_chat_and_tasks_keep_composer_controls_and_expose_fitted_sections() {
    let view = view();
    for width in [160., 300., 520.] {
        for height in [300., 500., 800.] {
            for requested in [None, Some(0.), Some(96.), Some(4096.)] {
                let tree = solve(&view, [width, height], requested);
                let chat = named(&tree, "conversation/chat-section").rect;
                let tasks = named(&tree, "conversation/task-section").rect;
                assert!((tree.rect.h - height).abs() < 0.01);
                assert!(
                    (tasks.bottom() + bbt_ui_model::TOKENS.layout.cohort_gap as f32 - chat.y).abs()
                        < 0.01
                );
                assert!((chat.bottom() - height).abs() < 0.01);
                assert!(tasks.h >= 32. && tasks.h <= height);
                for key in [
                    "composer/address",
                    "composer/send",
                    "composer/foot",
                    "conversation/rows",
                ] {
                    let rect = named(&tree, key).rect;
                    assert!(
                        rect.y >= chat.y && rect.bottom() <= chat.bottom() + 0.01,
                        "{width}/{height}/{requested:?}/{key}: {rect:?}, chat={chat:?}"
                    );
                }
                let tasks_rows = named(&tree, "conversation/tasks").rect;
                assert!(tasks_rows.y >= tasks.y && tasks_rows.bottom() <= tasks.bottom() + 0.01);
                assert!(ComposerRegions::new(&tree).unwrap().body.h <= 80.);
            }
        }
    }
    for height in [0., 32., 96.] {
        let tree = solve(&view, [300., height], Some(4096.));
        assert!((tree.rect.h - height).abs() < 0.01);
        for key in [
            "conversation/chat-section",
            "conversation/task-section",
            "conversation/rows",
            "conversation/tasks",
        ] {
            let rect = named(&tree, key).rect;
            assert!(rect.h >= 0. && rect.w >= 0., "{height}/{key}: {rect:?}");
        }
    }
}
#[test]
fn task_and_report_actions_use_disjoint_ids_and_their_own_scroll_clip() {
    let mut view = view();
    let initial = solve(&view, [320., 680.], Some(200.));
    let start = view.stream.entries.len();
    let task_key = format!("e{start}");
    let report_key = format!("e{}/accept", start + 1);
    assert_eq!(
        regions(&initial, &view).hit(center(named(&initial, &task_key).rect)),
        Some(Action::Task("short-task".into()))
    );
    let accept = named(&initial, &report_key).rect;
    assert_eq!(
        regions(&initial, &view).hit(center(accept)),
        None,
        "offscreen report action must not escape Tasks clip"
    );
    let chat = named(&initial, "e0").rect;
    let attachment = named(&initial, "e0/body/attach/a0").rect;
    assert_eq!(
        regions(&initial, &view).hit(center(attachment)),
        Some(Action::OpenRecord("context.md".into()))
    );
    let max = Regions::scroll_extent(&initial, "conversation/tasks").unwrap()[1];
    assert!(max > 0.);
    view.task_scroll = max;
    let task_scrolled = solve(&view, [320., 680.], Some(200.));
    assert_eq!(
        named(&task_scrolled, "e0").rect,
        chat,
        "Tasks scrolling must leave Chat fixed"
    );
    let accept = named(&task_scrolled, &report_key).rect;
    assert_eq!(
        regions(&task_scrolled, &view).hit(center(accept)),
        Some(Action::Accept("long-report".into()))
    );
    let tasks_at = named(&task_scrolled, "conversation/tasks").rect;
    assert!(accept.y >= tasks_at.y && accept.bottom() <= tasks_at.bottom() + 0.01);
    view.scroll = Regions::scroll_extent(&task_scrolled, "conversation/rows").unwrap()[1];
    assert!(view.scroll > 0.);
    let chat_scrolled = solve(&view, [320., 680.], Some(200.));
    assert_eq!(
        named(&chat_scrolled, &report_key).rect,
        accept,
        "Chat scrolling must leave Tasks fixed"
    );
    assert_eq!(
        regions(&chat_scrolled, &view).hit(center(accept)),
        Some(Action::Accept("long-report".into()))
    );
    let hidden_attachment = named(&chat_scrolled, "e0/body/attach/a0").rect;
    assert!(
        !matches!(
            regions(&chat_scrolled, &view).hit(center(hidden_attachment)),
            Some(Action::OpenRecord(_))
        ),
        "scrolled-out Chat links cannot steal clicks from Tasks above it"
    );
}
#[test]
fn legacy_sidebar_tree_stays_identical_until_tasks_are_requested() {
    let ctx = ui::Context::new(ui::Theme::Dark, ui::Density::Cozy);
    let view = Conversation::default();
    let rect = Rect::new(0., 0., 300., 420.);
    let legacy = view
        .element_bounded(ctx, [300., 420.], &Metrics, Some(80.))
        .unwrap()
        .layout(rect, ctx, &Metrics)
        .unwrap();
    let sidebar = view
        .element_sidebar(ctx, [300., 420.], &Metrics, Some(80.), Some(200.))
        .unwrap()
        .layout(rect, ctx, &Metrics)
        .unwrap();
    assert_eq!(format!("{legacy:?}"), format!("{sidebar:?}"));
}

#[test]
fn tasks_and_chat_fold_independently_without_discarding_draft_or_actions() {
    let view = view();
    let draft = view.composer.text.clone();
    let ctx = ui::Context::new(ui::Theme::Dark, ui::Density::Cozy);
    fn contains(n: &c::Layout, key: &str) -> bool {
        matches!(&n.kind,c::LayoutKind::Named(s) if s==key)
            || n.children.iter().any(|c| contains(c, key))
    }
    for open in [[false, false], [false, true], [true, false], [true, true]] {
        let element = view
            .element_sidebar_open(ctx, [300., 500.], &Metrics, [Some(80.), Some(160.)], open)
            .unwrap();
        let tree = element
            .layout(Rect::new(0., 0., 300., 500.), ctx, &Metrics)
            .unwrap();
        assert!(contains(&tree, "conversation/task-section/head"));
        assert!(contains(&tree, "conversation/chat-section/head"));
        assert_eq!(contains(&tree, "conversation/tasks"), open[0]);
        assert_eq!(contains(&tree, "conversation/rows"), open[1]);
        assert_eq!(contains(&tree, "composer"), open[1]);
        assert_eq!(view.composer.text, draft);
    }
}

#[test]
fn sidebar_disclosure_uses_intermediate_clipped_card_bounds_with_natural_rows() {
    use ui::modules::{sidebar::Sidebar, swarm_card::SwarmCard};
    fn card_rect(node: &c::Layout, key: &str) -> Option<Rect> {
        if matches!(&node.kind,c::LayoutKind::Named(name) if name==key) {
            Some(node.rect)
        } else {
            node.children.iter().find_map(|n| card_rect(n, key))
        }
    }
    for key in ["swarm-one", "providers/Hosts", "providers/Cloud"] {
        let card = SwarmCard {
            key: key.into(),
            name: "Disclosure".into(),
            color: [0.2, 0.4, 1., 1.],
            seats: vec![],
            expanded: true,
            closed: false,
            unfocused: false,
            tabs: vec![],
            body: true,
            new_seat: true,
            new_seat_key: true,
            extra: vec![],
            shadows: vec![],
        };
        let mut sidebar = Sidebar {
            cards: vec![card],
            size: [400., 700.],
            scroll: 0.,
            phone: false,
            new_swarm: false,
        };
        let ctx = ui::Context::new(ui::Theme::Dark, ui::Density::Compact);
        let bounds = Rect::new(0., 0., 400., 700.);
        let full = sidebar.element(ctx).layout(bounds, ctx, &Metrics).unwrap();
        let name = "swarm0/card";
        let high = card_rect(&full, name).unwrap().h;
        sidebar.cards[0].closed = true;
        sidebar.cards[0].body = false;
        sidebar.cards[0].expanded = false;
        let folded = sidebar.element(ctx).layout(bounds, ctx, &Metrics).unwrap();
        let low = card_rect(&folded, name).unwrap().h;
        let map = std::collections::BTreeMap::from([(key.into(), 0.5)]);
        let middle = sidebar
            .element_with_reveals(ctx, None, &map, &Metrics)
            .layout(bounds, ctx, &Metrics)
            .unwrap();
        let displayed = card_rect(&middle, name).unwrap();
        assert!(
            low < displayed.h && displayed.h < high,
            "{key}: {low} {} {high}",
            displayed.h
        );
        assert!((displayed.h - (low + high) / 2.).abs() < 0.1);
    }
}

fn text(tree: &c::Layout) -> String {
    let mut out = match &tree.kind {
        c::LayoutKind::Text { runs, .. } => runs.iter().map(|run| run.text.as_str()).collect(),
        _ => String::new(),
    };
    for child in &tree.children {
        out.push_str(&text(child));
    }
    out
}
// The feed's pinned rows keep their whole-stream keys and actions while the
// list scrolls under them; the header count is the host's `shown / total`.
#[test]
fn feed_pins_leading_lines_above_the_scrolling_list_and_labels_the_header() {
    let mut view = view();
    let plain = solve(&view, [300., 700.], Some(96.));
    assert_eq!(
        text(named(&plain, "conversation/chat-section/head/count")),
        "12"
    );
    let full = named(&plain, "conversation/rows").rect;
    view.stream.entries.splice(
        0..0,
        [
            Entry::Line {
                data: Line {
                    who: "Lumen".into(),
                    verb: "waiting".into(),
                    object: "permission".into(),
                    seat: "seat-1".into(),
                    needs: true,
                    ..Default::default()
                },
            },
            Entry::Line {
                data: Line {
                    time: "14:02".into(),
                    who: "Vex".into(),
                    verb: "reported".into(),
                    object: "A measured report".into(),
                    task: "task-1".into(),
                    needs: true,
                    ..Default::default()
                },
            },
            Entry::Line {
                data: Line {
                    object: "+3 more".into(),
                    ..Default::default()
                },
            },
        ],
    );
    view.feed = Some(Feed {
        all: false,
        shown: 4,
        total: 128,
        pinned: 3,
    });
    view.scroll = 10_000.;
    let tree = solve(&view, [300., 700.], Some(96.));
    assert_eq!(
        text(named(&tree, "conversation/chat-section/head/count")),
        "4 / 128"
    );
    // The mode word sits at the band's right edge, clear of the header's
    // centre, which folds the section.
    let head = named(&tree, "conversation/chat-section/head").rect;
    let mode = named(&tree, "conversation/chat-section/head/right/note");
    assert_eq!(text(mode), "signal");
    assert!(mode.rect.x > head.x + head.w / 2. && mode.rect.right() <= head.right());
    assert_eq!(text(named(&tree, "e0")), "● Lumen · waiting · permission");
    assert_eq!(
        text(named(&tree, "e1")),
        "● 14:02 · Vex · reported · A measured report"
    );
    assert_eq!(text(named(&tree, "e2")), "+3 more");
    let pinned = named(&tree, "conversation/pinned").rect;
    let rows = named(&tree, "conversation/rows").rect;
    assert!(pinned.h > 0. && (pinned.bottom() - rows.y).abs() < 0.01);
    assert!((pinned.y - full.y).abs() < 0.01);
    assert!((rows.bottom() - full.bottom()).abs() < 0.01);
    // Scrolled to the tail, the pinned rows have not moved and still act.
    let actions = regions(&tree, &view);
    assert_eq!(
        actions.hit(center(named(&tree, "e0").rect)),
        Some(Action::Seat("seat-1".into()))
    );
    assert_eq!(
        actions.hit(center(named(&tree, "e1").rect)),
        Some(Action::Task("task-1".into()))
    );
    assert_eq!(actions.hit(center(named(&tree, "e2").rect)), None);
    view.feed = Some(Feed {
        all: true,
        shown: 128,
        total: 128,
        pinned: 0,
    });
    let all = solve(&view, [300., 700.], Some(96.));
    assert_eq!(
        text(named(&all, "conversation/chat-section/head/count")),
        "128 / 128"
    );
    assert_eq!(
        text(named(&all, "conversation/chat-section/head/right/note")),
        "all"
    );
    assert!((named(&all, "conversation/rows").rect.h - full.h).abs() < 0.01);
}
