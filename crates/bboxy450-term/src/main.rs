// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
// R2 app shell: event-driven native scene, memory-only UI drain and hitch meter.
mod animation_clock;
#[cfg(all(feature = "browser", target_os = "macos"))]
mod app_browser;
mod app_artifact;
mod app_cartridge;
mod app_overlays;
mod app_inbox;
mod app_starting;
mod assets;
mod attention_frames;
mod budget;
mod capture;
mod command_retry;
mod conversation_cache;
mod desktop_menu;
mod desktop_window;
#[cfg_attr(target_os = "linux", path = "display_link_linux.rs")]
mod display_link;
mod e2e_checklist;
mod gpu;
mod headless;
mod live;
mod log;
mod navigation;
mod perf_fixture;
mod pointer_cursor;
mod rich_faces;
mod scene;
mod settings_destinations;
mod settings_roles;
mod sidebar;
mod sidebar_chat;
mod sidebar_reorder;
mod sidebar_vertical;
mod spawn_gate;
mod stall;
mod startup_modal;
mod swarm_folder;
mod terminal_clipboard;
mod updater;
mod usage_strip;
mod movement;
mod wheel;

use bboxy450_term::launcher::{
    CaretMove, Command as LauncherCommand, Controller as LauncherController,
    Outcome as LauncherOutcome,
};
use bboxy450_term::model::FocusSwell;
use bboxy450_term::scrollback::Request as ScrollRequest;
use bboxy450_term::{documents, keyboard, messaging};
use bbt_proto::{SeatId, View};
use bbt_rt::{HitchMeter, Latest, Phases, UiInbox, UiMsg};
use bbt_ui::modules::composer::{
    self, Command as ComposeCommand, Controller as ComposeController, Field as ComposeField,
    Outcome as ComposeOutcome,
};
use bbt_ui::text_edit::Command as EditCommand;
use bbt_ui_model::{
    Model as UiModel, STYLE, Stage,
    event::Event as InputEvent,
    input::{
        Direction, Focus, FocusContext, FocusOrigin, KeyRoute, Modifiers, Navigation,
        NavigationKey, route_navigation,
    },
    layout::Rect,
    tokens::Theme,
};
use display_link::{DisplayLink, Mode, WakeAction, wake_action};
use e2e_checklist::{LocalTab, PageCommand};
use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering as AtomicOrdering},
};
use std::time::{Duration, Instant};
#[cfg(target_os = "macos")]
use winit::platform::macos::MonitorHandleExtMacOS;
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey},
    window::{Window, WindowId},
};

#[derive(Debug)]
pub enum UiEvent {
    ArtifactFrame,
    FloatArtifact,
    Inbox(app_inbox::Event),
    Usage(bboxy450_usage::poller::Update),
    /// A fresh week of recorded work for the status line and sidebar panel.
    Movement(Box<(movement::Rows, movement::Work)>),
    /// The title bar's update button changed state (`updater.rs`).
    Update(Option<bbt_ui::modules::title_bar::Update>),
    /// Wallet names and short balance lines for the usage popover.
    Wallets(Vec<(String, String)>),
    DocumentRetry(u64),
    TaskRetry(u64),
    TaskPanelTick(u64),
    SeatTaskRetry(bbt_mux::Ulid),
    LaunchDirectoryChecked {
        token: bbt_mux::Ulid,
        value: String,
        valid: bool,
    },
    SwarmMetadataReply {
        op: bbt_mux::Ulid,
        result: Result<(), String>,
    },
    SwarmFolderPicked {
        swarm: bbt_proto::SwarmId,
        path: Option<String>,
    },
    UiFor {
        id: bbt_mux::Ulid,
        request: bbt_proto::gui::UiRequest,
        prior_spawns: Vec<bbt_mux::Ulid>,
    },
    UiDeadline(bbt_mux::Ulid),
    StartingDeadline(bbt_mux::Ulid),
    ChatNoticeExpiry(bbt_mux::Ulid),
    Wake,
    CommandsReady(command_retry::Ready),
    Settings(Arc<preferences::Snapshot>),
    DemoFinished,
    BeginIdle,
    EndIdle(u64),
    EndAnimation,
    Quit,
    BackendStopped(Result<(), String>),
    BackendLost(String),
    BackendReady,
    Startup {
        phase: bboxy450_term::cockpit::startup::Phase,
        run_dir: std::path::PathBuf,
    },
    StartupFailed(String),
    BackendInfo {
        generation: u64,
        custody_backend: String,
    },
    SmokeDeadline,
    VerifyGridDeadline,
    VerifyScrollTop,
    VerifyWheel,
    VerifyClose,
    IdleProbeHide,
    VerifyFailed(String),
    Capture,
    /// A capture asked through an operator door (`ctl capture`); answered when written.
    CaptureFor(live::CaptureAsk),
    /// Focus a seat, asked through an operator door (`ctl seat focus`).
    FocusFor(bboxy450_term::focus_ack::Ask),
    FocusDeadline(bbt_mux::Ulid),
    App(live::AppEvent),
    CloseFor {
        id: bbt_mux::Ulid,
        seat: SeatId,
        undo: bool,
    },
    /// No frame was presented for this capture in time (occluded, or the display asleep).
    CaptureDeadline(bbt_mux::Ulid),
    StallPoll,
    Notification(bboxy450_desktop_notifications::Response),
    DesktopNotification {
        id: String,
        episode: bboxy450_term::attention::EpisodeKey,
    },
    NotificationReady,
    NotificationError(String),
    ErrorCount(u64),
    LocalTimeReady,
    ComposerImageReady {
        id: String,
        result: Result<bboxy450_term::composer_images::OwnedImage, String>,
    },
    DesktopAction(bboxy450_term_desktop::Action, Option<u32>),
    TitlebarDoubleClick,
}
const NONVISUAL_WAKE_INTERVAL: Duration = Duration::from_millis(8);

fn defer_wake(
    pending: Arc<AtomicBool>,
    runtime: &tokio::runtime::Handle,
    wake: impl FnOnce() + Send + 'static,
) {
    if pending.swap(true, AtomicOrdering::AcqRel) {
        return;
    }
    runtime.spawn(async move {
        tokio::time::sleep(NONVISUAL_WAKE_INTERVAL).await;
        pending.store(false, AtomicOrdering::Release);
        wake();
    });
}

struct Wake {
    proxy: UiProxy,
    deferred: Arc<AtomicBool>,
    runtime: tokio::runtime::Handle,
}
impl Wake {
    fn new(proxy: UiProxy, runtime: tokio::runtime::Handle) -> Self {
        Self {
            proxy,
            deferred: Arc::new(AtomicBool::new(false)),
            runtime,
        }
    }
}
impl bbt_rt::Waker for Wake {
    fn wake(&self) {
        let _ = self.proxy.send_event(UiEvent::Wake);
    }
    fn wake_deferred(&self) {
        let proxy = self.proxy.clone();
        defer_wake(self.deferred.clone(), &self.runtime, move || {
            let _ = proxy.send_event(UiEvent::Wake);
        });
    }
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "paused-clock test drivers run outside the app UI thread"
)]
mod wake_post_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[tokio::test(start_paused = true)]
    async fn a_visual_frame_services_raw_work_before_its_deadline_and_keeps_the_newest_model() {
        let posts = Arc::new(AtomicUsize::new(0));
        let posted = posts.clone();
        let waker = Wake::new(
            UiProxy::Headless(Arc::new(move |event| {
                assert!(matches!(event, UiEvent::Wake));
                posted.fetch_add(1, AtomicOrdering::SeqCst);
            })),
            tokio::runtime::Handle::current(),
        );
        let dirty = bbt_rt::DirtySet::new(6, Arc::new(waker));
        let (sender, receiver) = bbt_rt::ui_channel(2, dirty.deferred_source(0));
        let latest = Latest::new(dirty.paint_source(5));
        sender.try_send(UiMsg::Changed { source: 7 }).unwrap();
        latest.publish(7);
        assert_eq!(posts.load(AtomicOrdering::SeqCst), 1);
        assert_eq!(dirty.drain(), vec![0, 5]);
        assert!(matches!(
            receiver.try_recv(),
            Some(UiMsg::Changed { source: 7 })
        ));
        receiver.complete_drain();
        assert_eq!(latest.take(), Some(7));
        latest.publish(8);
        assert_eq!(posts.load(AtomicOrdering::SeqCst), 1);
        latest.complete_drain();
        assert_eq!(posts.load(AtomicOrdering::SeqCst), 2);
        assert_eq!(dirty.drain(), vec![5]);
        assert_eq!(latest.take(), Some(8));
        latest.complete_drain();
        tokio::task::yield_now().await;
        tokio::time::advance(NONVISUAL_WAKE_INTERVAL).await;
        tokio::task::yield_now().await;
        assert_eq!(posts.load(AtomicOrdering::SeqCst), 3);
        assert!(
            dirty.drain().is_empty(),
            "the old deadline has no work left"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn sustained_output_is_deadline_bounded_without_ticks_or_paint() {
        let posts = Arc::new(AtomicUsize::new(0));
        let posted = posts.clone();
        let waker = Wake::new(
            UiProxy::Headless(Arc::new(move |event| {
                assert!(matches!(event, UiEvent::Wake));
                posted.fetch_add(1, AtomicOrdering::SeqCst);
            })),
            tokio::runtime::Handle::current(),
        );
        let dirty = bbt_rt::DirtySet::new(2, Arc::new(waker));
        let (sender, receiver) = bbt_rt::ui_channel(128, dirty.deferred_source(0));
        let mut seen = vec![false; 10_000];
        let mut serviced = 0;
        let mut received = 0;
        for millisecond in 0..=1008 {
            if millisecond < 1000 {
                for offset in 0..10 {
                    sender
                        .try_send(UiMsg::Changed {
                            source: millisecond * 10 + offset,
                        })
                        .unwrap();
                }
            }
            tokio::task::yield_now().await;
            tokio::time::advance(Duration::from_millis(1)).await;
            tokio::task::yield_now().await;
            let posted = posts.load(AtomicOrdering::SeqCst);
            if posted != serviced {
                assert!(matches!(
                    wake_action(&dirty.drain(), false),
                    WakeAction::Drain
                ));
                while let Some(UiMsg::Changed { source }) = receiver.try_recv() {
                    assert!(!std::mem::replace(&mut seen[source], true));
                    received += 1;
                }
                receiver.complete_drain();
                serviced = posted;
            }
        }
        assert_eq!(received, 10_000);
        assert!(seen.into_iter().all(|value| value));
        assert!(
            posts.load(AtomicOrdering::SeqCst)
                <= 1000 / NONVISUAL_WAKE_INTERVAL.as_millis() as usize + 3
        );
    }
}
use bboxy450_term::settings as preferences;
use bbt_ui::modules::settings::{Settings, controller as settings_controller};
#[derive(Debug, PartialEq, Eq)]
enum SettingsKey {
    Commit,
    Cancel,
    Edit(EditCommand),
    Next(bool),
    Nudge(i32),
    Activate,
    Reload,
}
type Prepared = Result<(gpu::Gpu, scene::Scene), String>;

#[derive(Default)]
struct IdleQuiescence {
    observed: Option<(u64, u64)>,
    epoch: u64,
    active: Option<(Instant, u64, u64)>,
    invalidations: u64,
}
impl IdleQuiescence {
    fn ready(&mut self, producer_finished: bool, pending: bool, counts: (u64, u64)) -> bool {
        if !producer_finished || pending {
            self.observed = None;
            return false;
        }
        let quiet = self.observed == Some(counts);
        self.observed = Some(counts);
        quiet
    }
    fn begin(&mut self, now: Instant, counts: (u64, u64)) -> u64 {
        self.epoch += 1;
        self.active = Some((now, counts.0, counts.1));
        self.epoch
    }
    fn interrupt(&mut self) -> bool {
        self.invalidations += 1;
        self.observed = None;
        self.active.take().is_some()
    }
    fn native_invalidation(&mut self, event: &WindowEvent) -> Result<(), String> {
        let reason = match event {
            WindowEvent::Resized(_) => "Resized",
            WindowEvent::ScaleFactorChanged { .. } => "ScaleFactorChanged",
            _ => return Ok(()),
        };
        self.interrupt();
        Err(format!("idle probe invalidated by {reason}"))
    }
    fn finish(&mut self, epoch: u64) -> Option<(Instant, u64, u64)> {
        if epoch != self.epoch {
            return None;
        }
        self.active.take()
    }
    fn deadline_error(&self) -> String {
        if self.invalidations != 0 {
            format!(
                "idle window never stable within 30 seconds (native invalidations: {})",
                self.invalidations
            )
        } else {
            "smoke probe did not finish within 30 seconds".into()
        }
    }
}

/// The logical window size that holds `cols`x`rows` terminal cells (`ctl app resize`): the
/// cell a laid-out pane measures, else the default 8x15, clamped to a usable window.
fn cell_grid_size(
    model: &bboxy450_term::model::Model,
    cols: u16,
    rows: u16,
    scale: f32,
) -> [f32; 2] {
    let cell = model
        .terminal_cell_pixels
        .map(|cell| cell.map(|v| v as f32 / scale))
        .or_else(|| {
            model.frames.iter().find_map(|(id, frame)| {
                let screen = model.screens.get(id)?;
                Some([
                    frame.width as f32 / screen.cols.max(1) as f32 / scale,
                    frame.height as f32 / screen.rows.max(1) as f32 / scale,
                ])
            })
        })
        .unwrap_or([8., 15.]);
    [
        (f32::from(cols) * cell[0]).clamp(320., 4096.),
        (f32::from(rows) * cell[1]).clamp(200., 2304.),
    ]
}
#[allow(
    clippy::too_many_arguments,
    reason = "one readiness DTO shared by both GUI owners"
)]
fn app_status(
    mode: &str,
    unattended: bool,
    backend_ready: bool,
    gui_ready: bool,
    model: &bboxy450_term::model::Model,
    generation: u64,
    frame_seq: u64,
    windows: usize,
) -> bbt_proto::gui::AppStatus {
    bbt_proto::gui::AppStatus {
        gui: Some(bboxy450_term::gui_build::identity()),
        running: true,
        mode: mode.into(),
        unattended,
        backend_ready,
        gui_ready,
        events_ready: matches!(
            model.events.state(),
            bboxy450_term::model::EventLaneState::Active
        ),
        // The IO owner stamps the actual store backend into every relay.
        custody_backend: "unknown".into(),
        generation,
        frame_seq,
        windows,
        close: bboxy450_term::close::status(model, Instant::now()),
        notifications: serde_json::Value::Null,
        history: serde_json::Value::Null,
    }
}

/// Recording can never select the operator's native notification account.
fn notification_recording(args: &[String]) -> Result<bool, String> {
    let mut selected = false;
    for (index, arg) in args.iter().enumerate() {
        let mode = if arg == "--notifications" {
            Some(
                args.get(index + 1)
                    .map(String::as_str)
                    .ok_or("--notifications needs record")?,
            )
        } else {
            arg.strip_prefix("--notifications=")
        };
        let Some(mode) = mode else { continue };
        if selected || mode != "record" {
            return Err("--notifications supports one explicit record selector".into());
        }
        selected = true;
    }
    if selected
        && (!cfg!(debug_assertions)
            || bboxy450_term::cockpit::Config::test_account_from_args(args)
                .map_err(|e| e.to_string())?
                .is_none())
    {
        return Err("notification recording requires a debug build and --test-account DIR".into());
    }
    Ok(selected)
}

/// The logical probe cannot reach the native notification account or OS focus.
fn notification_foreground_admission(
    debug: bool,
    test_account: bool,
    recording: bool,
    native_window: bool,
) -> Result<(), String> {
    if debug && test_account && recording && !native_window {
        Ok(())
    } else {
        Err(
            "notification_foreground_refused: requires a debug headless recording test account"
                .into(),
        )
    }
}

/// Logic publishes this label only after validating the signed test-run context.
fn notification_test_account(selected: bool, identity: Option<&bbt_proto::GuiIdentity>) -> bool {
    selected
        && identity.is_some_and(|identity| {
            matches!(
                identity.state,
                bbt_proto::GuiIdentityState::LocalDev | bbt_proto::GuiIdentityState::Certified
            ) && identity
                .reason
                .as_deref()
                .and_then(|reason| reason.split(" · ").next())
                .and_then(|label| label.strip_prefix("test-account:"))
                .is_some_and(|run| {
                    run.parse::<bbt_mux::Ulid>()
                        .is_ok_and(|run| run != bbt_mux::Ulid::nil())
                })
        })
}

#[cfg(test)]
mod notification_foreground_tests {
    use super::{notification_foreground_admission, notification_test_account};

    #[test]
    fn a_launch_selector_does_not_replace_the_admitted_private_identity() {
        use bbt_proto::{GuiIdentity, GuiIdentityState};
        let mut identity = GuiIdentity {
            state: GuiIdentityState::LocalDev,
            private_test_run: None,
            reason: Some(format!("test-account:{}", bbt_mux::Ulid(1))),
        };
        assert!(notification_test_account(true, Some(&identity)));
        identity.state = GuiIdentityState::Certified;
        assert!(notification_test_account(true, Some(&identity)));
        assert!(!notification_test_account(false, Some(&identity)));
        assert!(!notification_test_account(true, None));
        for reason in [
            "ordinary account",
            "test-account:invalid",
            "test-account:00000000000000000000000000",
        ] {
            identity.reason = Some(reason.into());
            assert!(
                !notification_test_account(true, Some(&identity)),
                "{reason}"
            );
        }
        identity.reason = Some(format!("test-account:{}", bbt_mux::Ulid(1)));
        for state in [GuiIdentityState::Held, GuiIdentityState::Pending] {
            identity.state = state;
            assert!(
                !notification_test_account(true, Some(&identity)),
                "{state:?}"
            );
        }
    }

    #[test]
    fn foreground_control_refuses_every_non_private_recording_context() {
        assert!(notification_foreground_admission(true, true, true, false).is_ok());
        for (context, debug, test_account, recording, native_window) in [
            ("release", false, true, true, false),
            ("ordinary account", true, false, true, false),
            ("non-recording", true, true, false, false),
            ("native window", true, true, true, true),
        ] {
            let refusal =
                notification_foreground_admission(debug, test_account, recording, native_window)
                    .expect_err(context);
            assert!(
                refusal.starts_with("notification_foreground_refused:"),
                "{context}: {refusal}"
            );
        }
    }

    #[test]
    fn foreground_control_has_a_versioned_state_setting_wire() {
        use bbt_proto::gui::{UI_CONTROL_VERSION, UiRequest};
        const { assert!(UI_CONTROL_VERSION >= 7) };
        for frontmost in [false, true] {
            let request = UiRequest::NotificationForeground { frontmost };
            assert!(request.validate().is_ok());
            let wire = serde_json::to_value(&request).unwrap();
            assert_eq!(
                wire,
                serde_json::json!({"kind":"notification_foreground", "body":{"frontmost":frontmost}})
            );
            assert_eq!(serde_json::from_value::<UiRequest>(wire).unwrap(), request);
        }
    }
}

/// Both GUI owners derive close requests from the same retained scene.
fn close_request(
    scene: &scene::Scene,
    model: &bboxy450_term::model::Model,
    seat: SeatId,
    id: bbt_mux::Ulid,
    undo: bool,
    now: Instant,
) -> Result<live::UiMsg, String> {
    if undo {
        model
            .closes
            .undo_in(&model.ui, seat, now)
            .map(|_| live::UiMsg::UndoClose { seat })
    } else if model.ui.tab_of(seat).is_none() && model.closes.pending(seat) {
        // A repeated close of a seat already closing: name it, not MissingTab.
        Err("a close is already pending or in grace; seat undo-close restores it".into())
    } else {
        scene
            .close_intent(model, seat, id, now)
            .map(live::UiMsg::Close)
            .map_err(|reason| match reason {
                bbt_ui_model::EditError::MissingTab => "seat has no tab in this window".into(),
                reason => reason.to_string(),
            })
    }
}

/// The URI the OS should open for a link, or `None` for a knowledge record.
/// Harnesses print web links and file paths (`file:///tmp/shot.png`, `/abs`,
/// `~/rel`), not record locators, so those never resolve as records.
fn outside_link(target: &str) -> Option<String> {
    if ["https://", "http://", "mailto:", "file://", "/"]
        .iter()
        .any(|prefix| target.starts_with(prefix))
    {
        return Some(target.to_owned());
    }
    let rest = target.strip_prefix("~/")?;
    let home = std::env::var_os("HOME")?;
    Some(std::path::Path::new(&home).join(rest).display().to_string())
}
#[test]
fn chat_file_links_open_outside_and_records_stay_inside() {
    for link in ["file:///tmp/zen-390.png", "/tmp/zen-390.png", "https://x.y", "mailto:a@b"] {
        assert_eq!(outside_link(link).as_deref(), Some(link));
    }
    assert!(outside_link("~/shot.png").is_some_and(|p| p.ends_with("/shot.png") && !p.starts_with('~')));
    for record in ["tasks/2026-12-17-chat-file-links.den", "specs/philosophy.md", "[[d365]]"] {
        assert_eq!(outside_link(record), None);
    }
}
fn now_ms() -> u64 {
    unix_ms(Some(std::time::SystemTime::now())).unwrap_or(0)
}

/// The startup pipe carries only public readiness; all logs stay on stderr.
fn write_app_ready(mut status: bbt_proto::gui::AppStatus) {
    // The startup pipe is a small readiness line. Retained UI is requested
    // separately through `app status`, under the admitted GUI frame bound.
    status.close = serde_json::Value::Null;
    bbt_rt::handle().spawn(async move {
        use tokio::io::AsyncWriteExt;
        if let Ok(mut bytes) = serde_json::to_vec(&status) {
            bytes.push(b'\n');
            let _ = tokio::io::stdout().write_all(&bytes).await;
        }
    });
}

#[allow(
    clippy::type_complexity,
    reason = "identical visible-pane admission for window and offscreen GUI"
)]
fn pane_controls(
    model: &bboxy450_term::model::Model,
    bounds: &[(SeatId, Rect)],
    previous: &[(SeatId, View)],
    old_sizes: &BTreeMap<SeatId, (u64, u16, u16)>,
    focused: Option<SeatId>,
    scale: f32,
    grid: Option<(u16, u16)>,
) -> (Vec<(SeatId, View)>, Vec<(SeatId, (u64, u16, u16))>) {
    let mut watched: Vec<_> = bounds
        .iter()
        .filter_map(|(id, _)| {
            if model.leaf(id) {
                return None;
            }
            let generation = model.ui.seats.get(id)?.process_generation;
            let view = previous
                .iter()
                .find(|(old, view)| old == id && view.generation == generation)
                .map(|(_, v)| *v)
                .unwrap_or(View {
                    seat: bbt_mux::Ulid::from(id.0.0),
                    generation,
                    view_generation: bbt_mux::Ulid::new(),
                });
            Some((*id, view))
        })
        .collect();
    watched.sort_by_key(|(id, _)| Some(*id) != focused);
    let mut sizes = Vec::new();
    for (id, rect) in bounds {
        if model.leaf(id) {
            continue;
        }
        let Some(metadata) = model.ui.seats.get(id) else {
            continue;
        };
        let cell = model
            .terminal_cell_pixels
            .map(|cell| cell.map(|v| v as f32 / scale))
            .unwrap_or_else(|| {
                model.frames.get(id).zip(model.screens.get(id)).map_or(
                    [8., 15.],
                    |(frame, screen)| {
                        [
                            frame.width as f32 / screen.cols.max(1) as f32 / scale,
                            frame.height as f32 / screen.rows.max(1) as f32 / scale,
                        ]
                    },
                )
            });
        let (cols, rows) = grid.unwrap_or((
            (rect.w / cell[0]).floor().clamp(1., 512.) as u16,
            (rect.h / cell[1]).floor().clamp(1., 256.) as u16,
        ));
        let size = (metadata.process_generation, cols, rows);
        if old_sizes.get(id) != Some(&size) {
            sizes.push((*id, size));
        }
    }
    (watched, sizes)
}

// bboxy450-singularity font receipts tie desired, live and encoded geometry together.
// Origin/credit: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
fn terminal_font_geometry_ready(
    desired: [usize; 2],
    sent: [usize; 2],
    live: [usize; 2],
    prepared: [usize; 2],
    pixels: [u32; 2],
    cell: [u32; 2],
) -> bool {
    desired == sent
        && desired == live
        && desired == prepared
        && pixels.map(|v| v as usize)
            == [desired[0] * cell[0] as usize, desired[1] * cell[1] as usize]
}

fn terminal_font_display_ready(
    display: &bboxy450_term::terminal_selection::Display,
    pane: &bbt_proto::gui::UiPane,
    cell: [u32; 2],
    scale: f32,
) -> bool {
    let pixels = [
        u32::from(pane.cols) * cell[0],
        u32::from(pane.rows) * cell[1],
    ];
    display.screen.cols == usize::from(pane.cols)
        && display.screen.rows == usize::from(pane.rows)
        && display.cell == cell.map(|v| v as f32 / scale)
        && display.rect.x == pane.rect[0]
        && display.rect.y == pane.rect[1]
        && display.rect.w == pane.rect[2].min(pixels[0] as f32 / scale)
        && display.rect.h == pane.rect[3].min(pixels[1] as f32 / scale)
        && pane
            .rendered
            .as_ref()
            .is_none_or(|rendered| rendered.pixel_size == Some(pixels))
}

#[derive(Default)]
struct FocusState {
    controller: Focus,
    stage: Option<Stage>,
    pending_layout: bool,
    pending_swarm: Option<bbt_ui_model::SwarmId>,
}
enum FocusAction {
    Activate(SeatId, FocusOrigin),
    Navigate(Navigation),
}
#[derive(Clone, Copy)]
enum TextFocus {
    Composer(ComposeField),
    Reject(bbt_mux::Ulid),
}

#[derive(Debug, PartialEq, Eq)]
enum NotificationTarget {
    Pending,
    Ready,
    Refused(&'static str),
}
fn notification_target(
    seat: SeatId,
    received: Instant,
    now: Instant,
    model: Option<&bboxy450_term::model::Model>,
    window: bool,
    expected: Option<bboxy450_term::attention::EpisodeKey>,
) -> NotificationTarget {
    if now.saturating_duration_since(received) >= Duration::from_secs(30) {
        return NotificationTarget::Refused("seat unavailable within 30 seconds");
    }
    let Some(model) = model else {
        return NotificationTarget::Pending;
    };
    let Some(row) = model.ui.seats.get(&seat) else {
        return NotificationTarget::Pending;
    };
    if row.lifecycle != bbt_ui_model::Lifecycle::Open {
        return NotificationTarget::Refused("seat is closed");
    }
    if let Some(expected) = expected {
        if row.process_generation != expected.generation {
            return NotificationTarget::Refused("seat generation changed");
        }
        let Some(current) = model.attention_key(seat) else {
            return NotificationTarget::Pending;
        };
        if current.epoch == bbt_mux::Ulid::nil() && expected.epoch != bbt_mux::Ulid::nil() {
            return NotificationTarget::Pending;
        }
        if current != expected {
            return NotificationTarget::Refused("question changed");
        }
    }
    if window {
        NotificationTarget::Ready
    } else {
        NotificationTarget::Pending
    }
}
impl FocusState {
    fn reconcile(&mut self, _previous: Option<&UiModel>, next: &UiModel) {
        let owner = |seat| {
            if next.seats.get(&seat)?.lifecycle != bbt_ui_model::Lifecycle::Open {
                return None;
            }
            let (swarm, tab) = next.tab_of(seat)?;
            let swarm = &next.window.sidebar.swarms[swarm];
            Some(Stage {
                swarm: Some(swarm.id),
                tab: Some(swarm.tabs[tab].id),
                focused: Some(seat),
            })
        };
        // Metadata never selects a new seat. Only a correlated launch result
        // or an explicit UI focus action changes the focused pane.
        if self
            .pending_swarm
            .is_some_and(|id| next.window.sidebar.swarms.iter().any(|s| s.id == id))
        {
            self.pending_swarm = None;
        }
        self.stage = self
            .stage
            .as_ref()
            .and_then(|s| s.focused)
            .and_then(owner)
            .or_else(|| {
                self.stage
                    .as_ref()
                    .filter(|s| {
                        s.focused.is_none()
                            && s.tab.is_none()
                            && next
                                .window
                                .sidebar
                                .swarms
                                .iter()
                                .any(|row| Some(row.id) == s.swarm && row.tabs.is_empty())
                            || (s.focused.is_none()
                                && s.tab.is_none()
                                && s.swarm.is_some()
                                && s.swarm == self.pending_swarm)
                    })
                    .cloned()
            })
            .or_else(|| Some(next.window.stage.clone()));
    }
    fn restore(&mut self, stage: Stage, source: &UiModel) {
        self.pending_swarm = None;
        self.stage = Some(stage);
        self.reconcile(None, source);
    }
    fn apply(
        &mut self,
        source: &UiModel,
        action: FocusAction,
        panes: &[(SeatId, Rect)],
        now: Instant,
    ) -> Result<Vec<InputEvent>, bbt_ui_model::EditError> {
        self.pending_swarm = None;
        // Clone only for an input action, never for a terminal publication or
        // ordinary frame. Focus is the sole writer of explicit Stage changes.
        let mut model = source.clone();
        if let Some(stage) = &self.stage {
            model.window.stage = stage.clone();
        }
        let events = match action {
            FocusAction::Activate(seat, origin) => {
                self.controller.activate(&mut model, seat, origin, now)
            }
            FocusAction::Navigate(Navigation::Direction(direction)) => {
                self.controller.navigate(&mut model, panes, direction, now)
            }
            FocusAction::Navigate(Navigation::Cycle { backwards }) => {
                self.controller.cycle(&mut model, backwards, now)
            }
        }?;
        self.stage = Some(model.window.stage);
        self.pending_layout |= events.iter().any(|event| {
            matches!(
                event,
                InputEvent::FocusChanged {
                    stage_switched: true,
                    ..
                }
            )
        });
        Ok(events)
    }
    fn layout_ready(&mut self, source: &UiModel, panes: &[(SeatId, Rect)]) -> Vec<InputEvent> {
        if !self.pending_layout {
            return vec![];
        }
        let mut model = source.clone();
        if let Some(stage) = &self.stage {
            model.window.stage = stage.clone();
        }
        let events = self.controller.layout_ready(&model, panes, Instant::now());
        self.pending_layout = model.window.stage.focused.is_some_and(|seat| {
            !panes
                .iter()
                .any(|(id, rect)| *id == seat && rect.w > 0. && rect.h > 0.)
        });
        events
    }
}

fn rect_array(rect: Rect) -> [f32; 4] {
    [rect.x, rect.y, rect.w, rect.h]
}

#[derive(Clone, PartialEq, Eq)]
struct UiVisible {
    launcher: bool,
    page: Option<String>,
    document: Option<String>,
    focused: Option<bbt_mux::Ulid>,
    tab: Option<bbt_mux::Ulid>,
}
impl UiVisible {
    fn from_layout(layout: &bbt_proto::gui::UiLayout) -> Self {
        Self {
            launcher: layout.launcher_open,
            page: layout.page.clone(),
            document: layout.document.clone(),
            focused: layout.focused,
            tab: layout.tab,
        }
    }
}
#[derive(Debug)]
enum UiEffect {
    NotificationForeground(bool),
    LaunchDirectory(bbt_mux::Ulid),
    NewSwarm(bbt_proto::SwarmId),
    /// The live model lists swarms and seat rows in this order.
    SidebarOrder(Vec<(bbt_ui_model::SwarmId, Vec<bbt_ui_model::SeatId>)>),
    SwarmWorkdir(bbt_proto::SwarmId, Option<String>),
    Compose(bbt_proto::gui::UiComposed),
    Spawn(bbt_mux::Ulid),
    Operation(bbt_mux::Ulid),
    Plugin {
        op: bbt_mux::Ulid,
        before: u64,
    },
    Mute(SeatId, bool),
    Scroll(bbt_mux::Ulid, SeatId),
    Lifecycle(bboxy450_term::close_frame::Target),
    Document,
    Artifact(SeatId),
    ArtifactClosed(SeatId),
    Graph,
    Preferences {
        saved: bool,
    },
    TerminalFont,
    ImagePaste(String),
    Clock {
        state: bbt_proto::gui::UiClockState,
        landed: Option<(SeatId, FocusSwell)>,
    },
    /// The window has solved a layout at this logical size (`ctl app resize`).
    Size([f32; 2]),
    SidebarWidth(f32),
    SidebarLayout(bbt_ui::modules::composer::SidebarLayout),
    SidebarSection {
        key: String,
        open: bool,
    },
    Refused(String),
    StartingDismissed(bbt_mux::Ulid),
}
impl UiEffect {
    fn from_message(
        message: &live::UiMsg,
        model: Option<&bboxy450_term::model::Model>,
    ) -> Option<Self> {
        match message {
            live::UiMsg::NewSwarm(id) => Some(Self::NewSwarm(*id)),
            // A move between swarms is the mux's: its operation is the effect.
            live::UiMsg::SidebarMove(
                bbt_ui_model::SidebarMove::SeatToSwarm { .. }
                | bbt_ui_model::SidebarMove::SeatToNewSwarm { .. },
            ) => None,
            live::UiMsg::SidebarMove(change) => model.map(|m| {
                let mut sidebar = m.ui.window.sidebar.clone();
                sidebar.apply_move(*change);
                Self::SidebarOrder(sidebar.order())
            }),
            live::UiMsg::SwarmWorkdir { swarm, path } => {
                Some(Self::SwarmWorkdir(*swarm, path.clone()))
            }
            live::UiMsg::Spawn { id, .. } | live::UiMsg::SpawnSpec { id, .. } => {
                Some(Self::Spawn(*id))
            }
            live::UiMsg::Messaging {
                request: bbt_proto::messaging::Request::Mute { seat, muted },
                ..
            } => Some(Self::Mute(SeatId::from_u128(seat.0), *muted)),
            live::UiMsg::Messaging { id, .. }
            | live::UiMsg::SeatControl { id, .. }
            | live::UiMsg::Task { id, .. }
            | live::UiMsg::SetAttention { id, .. }
            | live::UiMsg::GetAttention { id, .. } => Some(Self::Operation(*id)),
            live::UiMsg::PluginControl { id, .. } | live::UiMsg::KnowledgeControl { id, .. } => {
                Some(Self::Plugin {
                    op: *id,
                    before: model
                        .and_then(|m| m.operation_results.rows().find(|row| row.op == *id))
                        .map_or(0, |row| row.serial),
                })
            }
            live::UiMsg::Scroll { seat, request, .. } => {
                request.op.map(|id| Self::Scroll(id, *seat))
            }
            live::UiMsg::Close(intent) => Some(Self::Lifecycle(
                bboxy450_term::close_frame::Target::close(intent),
            )),
            live::UiMsg::UndoClose { seat } => Some(
                model
                    .ok_or_else(|| "ui_not_ready: no live model".to_owned())
                    .and_then(|model| {
                        bboxy450_term::close_frame::Target::undo(model, *seat, Instant::now())
                    })
                    .map(Self::Lifecycle)
                    .unwrap_or_else(Self::Refused),
            ),
            _ => None,
        }
    }
}
struct UiWait {
    id: bbt_mux::Ulid,
    after: Option<u64>,
    visible: Option<UiVisible>,
    effects: Vec<UiEffect>,
    spawn: Option<UiSpawnCapture>,
    timer: tokio::task::AbortHandle,
}
struct UiSpawnCapture {
    op: bbt_mux::Ulid,
    swarm: bbt_proto::SwarmId,
    placement: bbt_proto::seat_state::Placement,
    layout_revision: u64,
    seat: Option<SeatId>,
    seat_row: Option<bbt_proto::GuiSeat>,
}
impl Drop for UiWait {
    fn drop(&mut self) {
        self.timer.abort();
    }
}
fn ui_layout_node(
    layout: &bbt_ui::components::Layout,
    remaining: &mut usize,
    remaining_text: &mut usize,
) -> Result<bbt_proto::gui::UiLayoutNode, String> {
    ui_layout_node_in_clip(layout, None, remaining, remaining_text)?
        .ok_or_else(|| "ui_layout_unavailable: empty root".into())
}
fn ui_layout_node_in_clip(
    layout: &bbt_ui::components::Layout,
    clip: Option<Rect>,
    remaining: &mut usize,
    remaining_text: &mut usize,
) -> Result<Option<bbt_proto::gui::UiLayoutNode>, String> {
    use bbt_ui::components::LayoutKind as K;
    if clip.is_some_and(|clip| clip.w <= 0. || clip.h <= 0.) {
        return Ok(None);
    }
    // The retained scroll content can be much taller than its viewport. Match
    // the renderer's ScrollView clip while keeping structural ancestors and
    // the original solved geometry of every visible child (ICD ctl-app #347).
    let child_clip = if matches!(&layout.kind, K::ScrollView { .. }) {
        Some(clip.map_or(layout.rect, |clip| {
            let x = clip.x.max(layout.rect.x);
            let y = clip.y.max(layout.rect.y);
            Rect::new(
                x,
                y,
                (clip.right().min(layout.rect.right()) - x).max(0.),
                (clip.bottom().min(layout.rect.bottom()) - y).max(0.),
            )
        }))
    } else {
        clip
    };
    let children: Vec<_> = layout
        .children
        .iter()
        .filter_map(|child| {
            ui_layout_node_in_clip(child, child_clip, remaining, remaining_text).transpose()
        })
        .collect::<Result<_, _>>()?;
    if children.is_empty() && clip.is_some_and(|clip| !layout.rect.intersects(clip)) {
        return Ok(None);
    }
    *remaining = remaining
        .checked_sub(1)
        .ok_or("ui_layout_oversize: more than 4096 nodes")?;
    let kind = match &layout.kind {
        K::Named(name) => format!("named:{name}"),
        K::Filter { .. } => "filter".into(),
        K::Atom(_) => "atom".into(),
        K::Box { .. } => "box".into(),
        K::Text { .. } => "text".into(),
        K::Stack => "stack".into(),
        K::ScrollView { .. } => "scroll_view".into(),
        K::Spacer => "spacer".into(),
        K::Icon { .. } => "icon".into(),
        K::Image { .. } => "image".into(),
        K::Path { .. } => "path".into(),
        K::Rects { .. } => "rects".into(),
    };
    let text = if let K::Text { runs, .. } = &layout.kind {
        let length = runs
            .iter()
            .try_fold(0usize, |length, run| length.checked_add(run.text.len()));
        length
            .filter(|length| *length <= *remaining_text)
            .map(|length| {
                *remaining_text -= length;
                runs.iter().map(|run| run.text.as_str()).collect()
            })
    } else {
        None
    };
    Ok(Some(bbt_proto::gui::UiLayoutNode {
        kind,
        rect: rect_array(layout.rect),
        children,
        text,
    }))
}
fn chrome_input(name: &str) -> Result<keyboard::Input<'_>, String> {
    if bbt_proto::gui::ui_text_key(name) {
        let logical_key = Key::Character(name.into());
        return Ok(keyboard::Input {
            unmodified_key: logical_key.clone(),
            logical_key,
            physical_key: PhysicalKey::Unidentified(winit::keyboard::NativeKeyCode::Unidentified),
            text: Some(name),
            text_all_modifiers: Some(name),
            location: winit::keyboard::KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
            modifiers: keyboard::Modifiers {
                state: ModifiersState::empty(),
                locks: Default::default(),
            },
        });
    }
    let mut parts = name.split('-').collect::<Vec<_>>();
    let name = parts.pop().ok_or("invalid_ui_key: missing key")?;
    let mut state = ModifiersState::empty();
    for modifier in parts {
        state.insert(match modifier {
            "cmd" => ModifiersState::SUPER,
            "alt" => ModifiersState::ALT,
            "shift" => ModifiersState::SHIFT,
            _ => return Err("invalid_ui_key: unsupported modifier".into()),
        });
    }
    let (logical_key, code) = match name {
        "c" => (Key::Character("c".into()), KeyCode::KeyC),
        "v" => (Key::Character("v".into()), KeyCode::KeyV),
        "t" => (Key::Character("t".into()), KeyCode::KeyT),
        "d" => (Key::Character("d".into()), KeyCode::KeyD),
        "a" => (Key::Character("a".into()), KeyCode::KeyA),
        "g" => (Key::Character("g".into()), KeyCode::KeyG),
        "i" => (Key::Character("i".into()), KeyCode::KeyI),
        "m" => (Key::Character("m".into()), KeyCode::KeyM),
        "minus" => (Key::Character("-".into()), KeyCode::Minus),
        "equal" => (Key::Character("=".into()), KeyCode::Equal),
        "plus" => (Key::Character("+".into()), KeyCode::Equal),
        "w" => (Key::Character("w".into()), KeyCode::KeyW),
        "z" => (Key::Character("z".into()), KeyCode::KeyZ),
        "r" => (Key::Character("r".into()), KeyCode::KeyR),
        "pageup" => (Key::Named(NamedKey::PageUp), KeyCode::PageUp),
        "pagedown" => (Key::Named(NamedKey::PageDown), KeyCode::PageDown),
        "home" => (Key::Named(NamedKey::Home), KeyCode::Home),
        "end" => (Key::Named(NamedKey::End), KeyCode::End),
        "comma" => (Key::Character(",".into()), KeyCode::Comma),
        "esc" => (Key::Named(NamedKey::Escape), KeyCode::Escape),
        "enter" => (Key::Named(NamedKey::Enter), KeyCode::Enter),
        "tab" => (Key::Named(NamedKey::Tab), KeyCode::Tab),
        "f10" => (Key::Named(NamedKey::F10), KeyCode::F10),
        "menu" => (Key::Named(NamedKey::ContextMenu), KeyCode::ContextMenu),
        "backspace" => (Key::Named(NamedKey::Backspace), KeyCode::Backspace),
        "up" => (Key::Named(NamedKey::ArrowUp), KeyCode::ArrowUp),
        "down" => (Key::Named(NamedKey::ArrowDown), KeyCode::ArrowDown),
        "left" => (Key::Named(NamedKey::ArrowLeft), KeyCode::ArrowLeft),
        "right" => (Key::Named(NamedKey::ArrowRight), KeyCode::ArrowRight),
        _ => return Err("invalid_ui_key: unsupported chrome key".into()),
    };
    Ok(keyboard::Input {
        unmodified_key: logical_key.clone(),
        logical_key,
        physical_key: PhysicalKey::Code(code),
        text: None,
        text_all_modifiers: None,
        location: winit::keyboard::KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        modifiers: keyboard::Modifiers {
            state,
            locks: Default::default(),
        },
    })
}
#[derive(Debug, PartialEq, Eq)]
enum RoutedKey {
    Quit,
    HardQuit,
    OpenLauncher,
    SplitLauncher(bbt_proto::seat_state::Side),
    OpenGraph,
    OpenInbox,
    OpenSettings,
    MuteFocused,
    TerminalFont(i8),
    CloseFocusedSeat,
    UndoClose,
    DismissStarting(bbt_mux::Ulid),
    SettingsKey(SettingsKey),
    LocalPage(PageCommand),
    Document(bbt_ui::modules::document_modal::controller::Action),
    ToggleHud,
    Launcher(LauncherCommand),
    Composer(ComposeCommand),
    ComposerPaste,
    TerminalPaste,
    TerminalCopy,
    ComposerVertical { backwards: bool, extend: bool },
    ComposerLineEdge { end: bool, extend: bool },
    Pane(Navigation),
    Scroll(ScrollKey),
    Terminal(Vec<u8>),
    Local,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScrollKey {
    PageUp,
    PageDown,
    Top,
    Live,
}
fn input_modifiers(mods: ModifiersState) -> Modifiers {
    Modifiers {
        command: mods.super_key(),
        alt: mods.alt_key(),
        control: mods.control_key(),
        shift: mods.shift_key(),
    }
}
use bbt_ui::modules::harness::launchables;
fn default_spawn(
    id: &str,
    modifiers: Modifiers,
    model: Option<&bboxy450_term::model::Model>,
) -> Option<live::UiMsg> {
    if modifiers != Modifiers::default() {
        return None;
    }
    let (id, role) = match id.rsplit_once(":as:") {
        Some((harness, role)) if bbt_proto::gui::RoleCatalog::valid_name(role) => {
            (harness, Some(role.to_owned()))
        }
        Some(_) => return None,
        None => (id, None),
    };
    for (kind, _, _, _, _) in launchables() {
        let location = if id == kind {
            Some(bbt_proto::Where::Local)
        } else {
            model.and_then(|model| {
                model
                    .hosts
                    .iter()
                    .find(|host| {
                        id == format!("{}:{kind}", bboxy450_term::hosts::key(&host.location))
                    })
                    .map(|host| host.location.clone())
            })
        };
        if let Some(location) = location {
            return Some(live::UiMsg::Spawn {
                id: bbt_mux::Ulid::new(),
                swarm: None,
                placement: None,
                harness_kind: kind.into(),
                name: None,
                role: role.clone(),
                location,
            });
        }
    }
    None
}

fn spawn_pick(
    id: &str,
    modifiers: Modifiers,
    model: Option<&bboxy450_term::model::Model>,
    stage: Option<&Stage>,
) -> Option<live::UiMsg> {
    let (root, swarm, placement) =
        bboxy450_term::launcher::captured_placement(id, modifiers, model, stage);
    let mut message = default_spawn(root, Modifiers::default(), model)?;
    if let live::UiMsg::Spawn {
        swarm: selected,
        placement: captured,
        ..
    } = &mut message
    {
        *selected = swarm;
        *captured = Some(placement);
    }
    Some(message)
}

/// Classify first: ordinary keys never inspect or allocate a terminal selection string.
fn terminal_copy_chord(input: &keyboard::Input<'_>, selected: impl FnOnce() -> bool) -> bool {
    input.state.is_pressed()
        && input.modifiers.state == ModifiersState::SUPER
        && keyboard::shortcut_key(input) == Some('c')
        && selected()
}

/// This is the same routing entry point used by winit and the synthetic tests.
fn kitty_owns_all_keys(modes: u64) -> bool {
    modes & u64::from(bbt_core::term::TermMode::REPORT_ALL_KEYS_AS_ESC.bits()) != 0
}

fn route_key(input: &keyboard::Input<'_>, modes: u64, query: Option<&str>) -> RoutedKey {
    if input.state == ElementState::Released {
        return if query.is_none() {
            keyboard::encode(input, modes).map_or(RoutedKey::Local, RoutedKey::Terminal)
        } else {
            RoutedKey::Local
        };
    }
    let key = &input.logical_key;
    let shortcut = keyboard::shortcut_key(input);
    let text = input.text;
    let mods = input.modifiers.state;
    let repeat = input.repeat;
    let command = mods.super_key();
    if query.is_none()
        && !mods.alt_key()
        && shortcut == Some('v')
        && ((command && !mods.control_key() && !mods.shift_key())
            || (cfg!(not(target_os = "macos"))
                && mods.control_key()
                && mods.shift_key()
                && !command))
    {
        return if repeat {
            RoutedKey::Local
        } else {
            RoutedKey::TerminalPaste
        };
    }
    if command && !mods.alt_key() && !mods.control_key() {
        // Follow the active layout: plus can be a shifted '=' or an unshifted
        // character (including Dvorak layouts). Physical positions own releases only.
        // Origin/credit: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
        match &input.logical_key {
            Key::Character(text) if text == "+" => return RoutedKey::TerminalFont(1),
            Key::Character(text) if text == "-" => return RoutedKey::TerminalFont(-1),
            _ => match shortcut {
                Some('=' | '+') => return RoutedKey::TerminalFont(1),
                Some('-') if !mods.shift_key() => return RoutedKey::TerminalFont(-1),
                _ => {}
            },
        }
    }
    if command && !mods.shift_key() && !mods.control_key() && shortcut == Some('q') {
        return if repeat {
            RoutedKey::Local
        } else if mods.alt_key() {
            RoutedKey::HardQuit
        } else {
            RoutedKey::Quit
        };
    }
    if command
        && !mods.alt_key()
        && !mods.shift_key()
        && !mods.control_key()
        && shortcut == Some('t')
    {
        return if repeat {
            RoutedKey::Local
        } else {
            RoutedKey::OpenLauncher
        };
    }
    if command && !mods.alt_key() && !mods.control_key() && shortcut == Some('d') {
        return if repeat {
            RoutedKey::Local
        } else {
            RoutedKey::SplitLauncher(if mods.shift_key() {
                bbt_proto::seat_state::Side::Bottom
            } else {
                bbt_proto::seat_state::Side::Right
            })
        };
    }
    if command && mods.alt_key() && shortcut == Some('f') {
        return if repeat {
            RoutedKey::Local
        } else {
            RoutedKey::ToggleHud
        };
    }
    if command
        && !mods.alt_key()
        && !mods.shift_key()
        && !mods.control_key()
        && shortcut == Some('g')
    {
        return if repeat {
            RoutedKey::Local
        } else {
            RoutedKey::OpenGraph
        };
    }
    if command && !mods.alt_key() && !mods.shift_key() && !mods.control_key() {
        if shortcut == Some('i') {
            return if repeat { RoutedKey::Local } else { RoutedKey::OpenInbox };
        }
        if shortcut == Some('w') {
            return if repeat {
                RoutedKey::Local
            } else {
                RoutedKey::CloseFocusedSeat
            };
        }
        if shortcut == Some(',') {
            return if repeat {
                RoutedKey::Local
            } else {
                RoutedKey::OpenSettings
            };
        }
        if query.is_none() && shortcut == Some('z') {
            return if repeat {
                RoutedKey::Local
            } else {
                RoutedKey::UndoClose
            };
        }
        if shortcut == Some('m') {
            return if repeat {
                RoutedKey::Local
            } else {
                RoutedKey::MuteFocused
            };
        }
    }
    if query.is_none() && mods.shift_key() && !command && !mods.alt_key() && !mods.control_key() {
        let motion = match key {
            Key::Named(NamedKey::PageUp) => Some(ScrollKey::PageUp),
            Key::Named(NamedKey::PageDown) => Some(ScrollKey::PageDown),
            Key::Named(NamedKey::Home) => Some(ScrollKey::Top),
            Key::Named(NamedKey::End) => Some(ScrollKey::Live),
            _ => None,
        };
        if let Some(motion) = motion {
            return RoutedKey::Scroll(motion);
        }
    }
    let navigation = match key {
        Key::Named(NamedKey::ArrowLeft) => NavigationKey::Arrow(Direction::Left),
        Key::Named(NamedKey::ArrowRight) => NavigationKey::Arrow(Direction::Right),
        Key::Named(NamedKey::ArrowUp) => NavigationKey::Arrow(Direction::Up),
        Key::Named(NamedKey::ArrowDown) => NavigationKey::Arrow(Direction::Down),
        Key::Named(NamedKey::Tab) => NavigationKey::Tab,
        _ => NavigationKey::Other,
    };
    match route_navigation(
        navigation,
        input_modifiers(mods),
        if query.is_some() {
            FocusContext::Launcher
        } else {
            FocusContext::Terminal
        },
    ) {
        KeyRoute::Pane(navigation) => return RoutedKey::Pane(navigation),
        KeyRoute::Terminal => {
            return keyboard::encode(input, modes).map_or(RoutedKey::Local, RoutedKey::Terminal);
        }
        _ => {}
    }
    let Some(query) = query else {
        return RoutedKey::Local;
    };
    let pick = input_modifiers(mods);
    let local = match key {
        Key::Named(NamedKey::ArrowRight) if (command && !mods.alt_key()) || mods.shift_key() => {
            LauncherCommand::MoveCaret {
                motion: if command {
                    CaretMove::End
                } else {
                    CaretMove::Right
                },
                extend: mods.shift_key(),
            }
        }
        Key::Named(NamedKey::ArrowLeft) if (command && !mods.alt_key()) || mods.shift_key() => {
            LauncherCommand::MoveCaret {
                motion: if command {
                    CaretMove::Start
                } else {
                    CaretMove::Left
                },
                extend: mods.shift_key(),
            }
        }
        Key::Named(NamedKey::Home) => LauncherCommand::MoveCaret {
            motion: CaretMove::Start,
            extend: mods.shift_key(),
        },
        Key::Named(NamedKey::End) => LauncherCommand::MoveCaret {
            motion: CaretMove::End,
            extend: mods.shift_key(),
        },
        Key::Named(NamedKey::ArrowUp) => LauncherCommand::Up,
        Key::Named(NamedKey::ArrowDown) => LauncherCommand::Down,
        Key::Named(NamedKey::Tab) if mods.shift_key() => LauncherCommand::Up,
        Key::Named(NamedKey::Tab) => LauncherCommand::Down,
        Key::Named(NamedKey::ArrowRight) => LauncherCommand::Right,
        Key::Named(NamedKey::ArrowLeft) => LauncherCommand::Left,
        Key::Named(NamedKey::Enter) if !repeat => LauncherCommand::Activate(pick),
        Key::Named(NamedKey::Escape) if !repeat => LauncherCommand::Escape,
        Key::Named(NamedKey::Backspace) => LauncherCommand::Backspace,
        Key::Named(NamedKey::Delete) => LauncherCommand::Delete,
        Key::Character(_) if command && shortcut == Some('a') => LauncherCommand::SelectAll,
        Key::Character(_)
            if (command || mods.control_key()) && shortcut == Some('r') && !repeat =>
        {
            LauncherCommand::Reroll
        }
        Key::Character(value)
            if query.is_empty()
                && value.len() == 1
                && matches!(value.as_bytes()[0], b'1'..=b'9') =>
        {
            if repeat {
                return RoutedKey::Local;
            }
            LauncherCommand::Digit {
                digit: value.as_bytes()[0] - b'0',
                modifiers: pick,
            }
        }
        Key::Character(value) if !command && !mods.control_key() => {
            LauncherCommand::Insert(text.unwrap_or(value).into())
        }
        Key::Named(NamedKey::Space) if !command && !mods.control_key() => {
            LauncherCommand::Insert(" ".into())
        }
        _ => return RoutedKey::Local,
    };
    RoutedKey::Launcher(local)
}

/// Local repeats keep their existing navigation/edit behavior. Only a repeat
/// that would cross from a locally consumed press into the PTY is suppressed.
fn route_input(
    state: &mut keyboard::State,
    input: &keyboard::Input<'_>,
    modes: u64,
    query: Option<&str>,
) -> RoutedKey {
    let routed = route_key(input, modes, query);
    finish_route(state, input, routed)
}
fn finish_route(
    state: &mut keyboard::State,
    input: &keyboard::Input<'_>,
    routed: RoutedKey,
) -> RoutedKey {
    let was_local = state.suppressed(input.physical_key, input.state, input.repeat);
    if was_local
        && (input.state == ElementState::Released || matches!(routed, RoutedKey::Terminal(_)))
    {
        return RoutedKey::Local;
    }
    if !matches!(routed, RoutedKey::Terminal(_)) {
        state.consumed(input.physical_key, input.state);
    }
    routed
}
fn route_local_page(input: &keyboard::Input<'_>, modes: u64) -> RoutedKey {
    let global = route_key(input, modes, None);
    if matches!(
        global,
        RoutedKey::Quit
            | RoutedKey::HardQuit
            | RoutedKey::OpenLauncher
            | RoutedKey::SplitLauncher(_)
            | RoutedKey::OpenGraph
            | RoutedKey::OpenInbox
            | RoutedKey::OpenSettings
            | RoutedKey::MuteFocused
            | RoutedKey::TerminalFont(_)
            | RoutedKey::ToggleHud
            | RoutedKey::Pane(_)
    ) {
        return global;
    }
    // Balance a key owned by the PTY before the page opened. finish_route still
    // suppresses releases for presses consumed by this local page.
    if input.state == ElementState::Released {
        return route_key(input, modes, None);
    }
    let mods = input.modifiers.state;
    if mods.super_key()
        && !mods.alt_key()
        && !mods.shift_key()
        && !mods.control_key()
        && keyboard::shortcut_key(input) == Some('w')
    {
        return if input.repeat {
            RoutedKey::Local
        } else {
            RoutedKey::LocalPage(PageCommand::Close)
        };
    }
    if mods.super_key() || mods.control_key() || mods.alt_key() {
        return RoutedKey::Local;
    }
    let command = match &input.logical_key {
        Key::Named(NamedKey::Escape) if !input.repeat => PageCommand::Close,
        Key::Named(NamedKey::ArrowUp) => PageCommand::Up,
        Key::Named(NamedKey::ArrowDown) => PageCommand::Down,
        Key::Named(NamedKey::PageUp) => PageCommand::PageUp,
        Key::Named(NamedKey::PageDown) => PageCommand::PageDown,
        Key::Named(NamedKey::Home) => PageCommand::Top,
        Key::Named(NamedKey::End) => PageCommand::Bottom,
        _ => return RoutedKey::Local,
    };
    RoutedKey::LocalPage(command)
}
fn route_settings(input: &keyboard::Input<'_>, modes: u64, editing: bool) -> RoutedKey {
    if input.state == ElementState::Pressed
        && !input.repeat
        && input.logical_key == Key::Named(NamedKey::Escape)
    {
        return RoutedKey::SettingsKey(SettingsKey::Cancel);
    }
    if input.state == ElementState::Pressed
        && !input.repeat
        && editing
        && input.logical_key == Key::Named(NamedKey::Enter)
    {
        return if input.modifiers.state.shift_key() {
            RoutedKey::SettingsKey(SettingsKey::Edit(EditCommand::Insert("\n".into())))
        } else {
            RoutedKey::SettingsKey(SettingsKey::Commit)
        };
    }
    let global = route_local_page(input, modes);
    if input.state == ElementState::Released
        || matches!(
            global,
            RoutedKey::Quit
                | RoutedKey::HardQuit
                | RoutedKey::OpenLauncher
                | RoutedKey::SplitLauncher(_)
                | RoutedKey::OpenGraph
            | RoutedKey::OpenInbox
                | RoutedKey::OpenSettings
                | RoutedKey::MuteFocused
                | RoutedKey::TerminalFont(_)
                | RoutedKey::ToggleHud
                | RoutedKey::Pane(_)
                | RoutedKey::LocalPage(PageCommand::Close)
        )
    {
        return global;
    }
    if input.logical_key == Key::Named(NamedKey::Tab) && !input.modifiers.state.super_key() {
        return RoutedKey::SettingsKey(SettingsKey::Next(input.modifiers.state.shift_key()));
    }
    if input.modifiers.state.super_key()
        && keyboard::shortcut_key(input) == Some('r')
        && !input.repeat
    {
        return RoutedKey::SettingsKey(SettingsKey::Reload);
    }
    if editing {
        return match route_composer(input, modes, ComposeField::Address) {
            RoutedKey::Composer(ComposeCommand::Edit(edit)) => {
                RoutedKey::SettingsKey(SettingsKey::Edit(edit))
            }
            _ => RoutedKey::Local,
        };
    }
    if input.modifiers.state.super_key()
        || input.modifiers.state.control_key()
        || input.modifiers.state.alt_key()
    {
        return RoutedKey::Local;
    }
    match input.logical_key {
        Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => {
            RoutedKey::SettingsKey(SettingsKey::Nudge(-1))
        }
        Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => {
            RoutedKey::SettingsKey(SettingsKey::Nudge(1))
        }
        Key::Named(NamedKey::Enter | NamedKey::Space) if !input.repeat => {
            RoutedKey::SettingsKey(SettingsKey::Activate)
        }
        _ => global,
    }
}
fn route_document(input: &keyboard::Input<'_>, modes: u64) -> RoutedKey {
    use bbt_ui::modules::document_modal::controller::Action;
    let mods = input.modifiers.state;
    if input.state.is_pressed() && !input.repeat && !mods.alt_key() && !mods.control_key() {
        if mods.super_key() && keyboard::shortcut_key(input) == Some('c') {
            return RoutedKey::Document(if mods.shift_key() {
                Action::CopyPath
            } else {
                Action::Copy
            });
        }
        if matches!(input.logical_key, Key::Named(NamedKey::Enter)) && !mods.shift_key() {
            return RoutedKey::Document(if mods.super_key() {
                Action::FeedSelection
            } else {
                Action::Feed
            });
        }
    }
    let routed = route_local_page(input, modes);
    if matches!(
        routed,
        RoutedKey::Quit
            | RoutedKey::HardQuit
            | RoutedKey::ToggleHud
            | RoutedKey::TerminalFont(_)
            | RoutedKey::LocalPage(_)
    ) || input.state == ElementState::Released
    {
        routed
    } else {
        RoutedKey::Local
    }
}
fn route_composer(input: &keyboard::Input<'_>, modes: u64, field: ComposeField) -> RoutedKey {
    if input.state == ElementState::Released {
        return RoutedKey::Local;
    }
    let global = route_key(input, modes, Some(""));
    if matches!(
        global,
        RoutedKey::Quit
            | RoutedKey::HardQuit
            | RoutedKey::OpenLauncher
            | RoutedKey::SplitLauncher(_)
            | RoutedKey::OpenGraph
            | RoutedKey::OpenInbox
            | RoutedKey::OpenSettings
            | RoutedKey::MuteFocused
            | RoutedKey::TerminalFont(_)
            | RoutedKey::CloseFocusedSeat
            | RoutedKey::ToggleHud
    ) {
        return global;
    }
    let mods = input.modifiers.state;
    let command = mods.super_key();
    if (command || cfg!(not(target_os = "macos")) && mods.control_key())
        && !mods.alt_key()
        && !mods.shift_key()
        && keyboard::shortcut_key(input) == Some('v')
    {
        return if input.repeat {
            RoutedKey::Local
        } else {
            RoutedKey::ComposerPaste
        };
    }
    let navigation = match &input.logical_key {
        Key::Named(NamedKey::ArrowLeft) => NavigationKey::Arrow(Direction::Left),
        Key::Named(NamedKey::ArrowRight) => NavigationKey::Arrow(Direction::Right),
        Key::Named(NamedKey::ArrowUp) => NavigationKey::Arrow(Direction::Up),
        Key::Named(NamedKey::ArrowDown) => NavigationKey::Arrow(Direction::Down),
        Key::Named(NamedKey::Tab) => NavigationKey::Tab,
        _ => NavigationKey::Other,
    };
    if let KeyRoute::Pane(navigation) =
        route_navigation(navigation, input_modifiers(mods), FocusContext::TextField)
    {
        return RoutedKey::Pane(navigation);
    }
    let edit = match &input.logical_key {
        Key::Named(NamedKey::Enter)
            if (command || field == ComposeField::Body)
                && !mods.alt_key()
                && !mods.control_key()
                && !mods.shift_key()
                && !input.repeat =>
        {
            return RoutedKey::Composer(ComposeCommand::Send);
        }
        Key::Named(NamedKey::Enter) if command => return RoutedKey::Local,
        Key::Named(NamedKey::Enter) if field == ComposeField::Address && !input.repeat => {
            return RoutedKey::Composer(ComposeCommand::ChooseSelected);
        }
        Key::Named(NamedKey::Enter)
            if field == ComposeField::Body
                && mods.shift_key()
                && !mods.alt_key()
                && !mods.control_key() =>
        {
            EditCommand::Insert("\n".into())
        }
        Key::Named(NamedKey::Enter) => return RoutedKey::Local,
        Key::Named(NamedKey::Tab) => {
            return RoutedKey::Composer(ComposeCommand::Focus(if field == ComposeField::Body {
                ComposeField::Address
            } else {
                ComposeField::Body
            }));
        }
        Key::Named(NamedKey::Escape) if !input.repeat => {
            return RoutedKey::Composer(ComposeCommand::Escape);
        }
        Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown) if field == ComposeField::Address => {
            return RoutedKey::Composer(ComposeCommand::Next {
                backwards: input.logical_key == Key::Named(NamedKey::ArrowUp),
            });
        }
        Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown) => {
            return RoutedKey::ComposerVertical {
                backwards: input.logical_key == Key::Named(NamedKey::ArrowUp),
                extend: mods.shift_key(),
            };
        }
        Key::Named(NamedKey::Home | NamedKey::End) if field == ComposeField::Body => {
            return RoutedKey::ComposerLineEdge {
                end: input.logical_key == Key::Named(NamedKey::End),
                extend: mods.shift_key(),
            };
        }
        Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight)
            if command && field == ComposeField::Body =>
        {
            return RoutedKey::ComposerLineEdge {
                end: input.logical_key == Key::Named(NamedKey::ArrowRight),
                extend: mods.shift_key(),
            };
        }
        Key::Named(NamedKey::Home) => EditCommand::Move {
            motion: CaretMove::Start,
            extend: mods.shift_key(),
        },
        Key::Named(NamedKey::End) => EditCommand::Move {
            motion: CaretMove::End,
            extend: mods.shift_key(),
        },
        Key::Named(NamedKey::ArrowLeft) => EditCommand::Move {
            motion: if command {
                CaretMove::Start
            } else {
                CaretMove::Left
            },
            extend: mods.shift_key(),
        },
        Key::Named(NamedKey::ArrowRight) => EditCommand::Move {
            motion: if command {
                CaretMove::End
            } else {
                CaretMove::Right
            },
            extend: mods.shift_key(),
        },
        Key::Named(NamedKey::Backspace) => EditCommand::Delete { backwards: true },
        Key::Named(NamedKey::Delete) => EditCommand::Delete { backwards: false },
        Key::Character(_) if command && keyboard::shortcut_key(input) == Some('a') => {
            EditCommand::SelectAll
        }
        Key::Character(value) if !command && !mods.control_key() => {
            EditCommand::Insert(input.text.unwrap_or(value).into())
        }
        Key::Named(NamedKey::Space) if !command && !mods.control_key() => {
            EditCommand::Insert(" ".into())
        }
        _ => return RoutedKey::Local,
    };
    RoutedKey::Composer(ComposeCommand::Edit(edit))
}

fn preedit_command(text: String, cursor: Option<(usize, usize)>) -> LauncherCommand {
    // winit reports UTF-8 bytes; the retained field follows UTF-16 indices.
    let caret = cursor.and_then(|(at, _)| text.get(..at).map(|s| s.encode_utf16().count()));
    LauncherCommand::Preedit { text, caret }
}

/// Public item records. Cloud links retain provider admission; SSH picks
/// configure a locally owned transport client. Picks
/// are identified by id; a display label never becomes a command.
#[cfg(test)]
fn launcher_items(
    model: Option<&bboxy450_term::model::Model>,
) -> Vec<bbt_ui::modules::launcher::Item> {
    launcher_items_for(model, None)
}

// bboxy450-term — https://github.com/bboxy450/bboxy450-term
// Retain source credit: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
fn configure_machine_items(
    items: &mut Vec<bbt_ui::modules::launcher::Item>,
    machines: &std::collections::BTreeMap<String, bbt_ui::modules::settings::Machine>,
) {
    use bbt_ui::modules::launcher::Item;
    if machines.is_empty() {
        return;
    }
    // A machine runs one thing: bboxy450-harness here, its agent there.
    let local: Vec<_> = items
        .iter()
        .filter(|item| item.id == "bboxy450-harness")
        .cloned()
        .collect();
    if !items.iter().any(|item| item.id == "ssh") {
        items.push(Item {
            id: "ssh".into(),
            label: "SSH".into(),
            harness: "ssh".into(),
            kind: "Remote".into(),
            section: Some("Remote".into()),
            sub: "pick a machine, then a harness".into(),
            children: Some(vec![]),
            ..Default::default()
        });
    }
    let root = items.iter_mut().find(|item| item.id == "ssh").unwrap();
    let hosts = root.children.get_or_insert_with(Vec::new);
    fn prefix(item: &mut Item, machine: &str) {
        item.id = format!("{machine}:{}", item.id);
        item.parameters = true;
        if let Some(children) = &mut item.children {
            for child in children {
                prefix(child, machine);
            }
        }
    }
    for (id, machine) in machines {
        if let Some(host) = hosts.iter_mut().find(|host| host.id == *id) {
            host.sub = machine.connect.clone();
            continue;
        }
        let mut choices = local.clone();
        for choice in &mut choices {
            prefix(choice, id);
        }
        hosts.push(Item {
            id: id.clone(),
            label: id.trim_start_matches("ssh:").into(),
            sub: machine.connect.clone(),
            harness: "ssh".into(),
            kind: "Machine".into(),
            children: Some(choices),
            ..Default::default()
        });
    }
}

fn swarm_oracle<'a>(
    model: Option<&'a bboxy450_term::model::Model>,
    stage: Option<&Stage>,
) -> Option<&'a str> {
    let model = model?;
    let swarm = stage.unwrap_or(&model.ui.window.stage).swarm?;
    model.ui.seats.values().find_map(|seat| {
        (seat.swarm == swarm
            && seat.lifecycle == bbt_ui_model::Lifecycle::Open
            && seat
                .role
                .as_ref()
                .is_some_and(|role| role.class == bbt_ui_model::RoleClass::Oracle))
        .then_some(seat.name.as_str())
    })
}

fn launcher_items_for(
    model: Option<&bboxy450_term::model::Model>,
    stage: Option<&Stage>,
) -> Vec<bbt_ui::modules::launcher::Item> {
    use bbt_ui::modules::launcher::Item;
    fn placements(item: &Item, role: &str) -> Vec<Item> {
        let prefix = if item.role.as_deref() == Some(role) {
            item.id.clone()
        } else {
            format!("{}:as:{role}", item.id)
        };
        [
            ("tab", "New tab"),
            ("right", "Split right"),
            ("bottom", "Split down"),
        ]
        .into_iter()
        .map(|(id, label)| Item {
            id: format!("{prefix}:{id}"),
            label: label.into(),
            harness: item.harness.clone(),
            role: Some(role.into()),
            kind: "Placement".into(),
            tile: item.tile.clone(),
            ..Default::default()
        })
        .collect()
    }
    let launchables = || {
        launchables()
            .map(|(id, label, sub, tile, section)| Item {
                id: id.into(),
                label: label.into(),
                sub: sub.into(),
                harness: id.into(),
                role: Some(bbt_proto::gui::default_role(id).into()),
                kind: if id == "zsh" { "Shell" } else { "Harness" }.into(),
                tile: Some(tile.into()),
                section: Some(section.into()),
                aliases: vec![id.into()],
                enter_picks: true,
                ..Default::default()
            })
            .collect::<Vec<_>>()
    };
    let mut items = launchables();
    let note =
        swarm_oracle(model, stage).map(|name| format!("this swarm already has an Oracle: {name}"));
    for item in &mut items {
        item.parameters = true;
        if item.id == "claude"
            && let Some(note) = &note
        {
            item.sub.push_str(&format!(" · {note}"));
        }
        let mut children = placements(item, item.role.as_deref().expect("launch default role"));
        for child in &mut children {
            child.parameters = true;
        }
        item.children = Some(children);
    }
    let mut providers = model.map_or_else(Vec::new, |m| m.provider_launcher_items());
    for root in &mut providers {
        for host in root.children.iter_mut().flatten() {
            let transport = host.id.starts_with("ssh:");
            if transport {
                host.down = false;
                host.link = None;
                host.children.get_or_insert_with(Vec::new);
            }
            if host.children.is_some() {
                host.children = Some(
                    launchables()
                        .into_iter()
                        .map(|mut item| {
                            item.id = format!("{}:{}", host.id, item.id);
                            item.parameters = transport;
                            let mut places = placements(
                                &item,
                                item.role.as_deref().expect("launch default role"),
                            );
                            for place in &mut places {
                                place.parameters = transport;
                            }
                            item.children = Some(places);
                            item
                        })
                        .collect(),
                );
            }
        }
    }
    items.extend(providers);
    let mut seats = model.map_or_else(Vec::new, |m| {
        m.ui.seats
            .values()
            .filter(|s| s.lifecycle == bbt_ui_model::Lifecycle::Open)
            .map(|seat| Item {
                id: format!("seat:{}", seat.id),
                label: seat.name.clone(),
                sub: seat.title.clone(),
                harness: seat.harness.0.clone(),
                kind: "Seat".into(),
                navigation: true,
                ..Default::default()
            })
            .collect()
    });
    if let Some(model) = model {
        for swarm in &model.ui.window.sidebar.swarms {
            seats.push(Item {
                id: format!("swarm:{}", swarm.id),
                label: swarm.name.clone(),
                harness: "sidebarfoxopen".into(),
                kind: "Swarm".into(),
                navigation: true,
                ..Default::default()
            });
            for tab in &swarm.tabs {
                seats.push(Item {
                    id: format!("tab:{}", tab.id),
                    label: tab.name.clone(),
                    harness: "sidebarfoxopen".into(),
                    sub: swarm.name.clone(),
                    kind: "Tab".into(),
                    navigation: true,
                    ..Default::default()
                });
            }
        }
    }
    items.push(Item {
        id: "goto".into(),
        label: "Go to".into(),
        aliases: vec!["go".into(), "goto".into(), "jump".into()],
        harness: "sidebarfoxopen".into(),
        kind: "Navigate".into(),
        section: Some("Navigate".into()),
        navigation: true,
        children: Some(seats),
        ..Default::default()
    });
    items.push(Item {
        id: "graph".into(),
        label: "Movement".into(),
        aliases: vec!["graph".into(), "activity".into(), "work".into()],
        harness: "movement".into(),
        kind: "Open".into(),
        navigation: true,
        ..Default::default()
    });
    items.push(Item {
        id: "settings".into(),
        label: "Settings".into(),
        aliases: vec!["prefs".into(), "preferences".into(), "config".into()],
        harness: "gear".into(),
        kind: "Open".into(),
        navigation: true,
        enter_picks: true,
        children: Some(
            [
                "Account",
                "Cloud",
                "Machines",
                "Phone",
                "Roles",
                "Harnesses",
                "Appearance",
                "Notifications",
                "Shortcuts",
            ]
            .into_iter()
            .map(|section| Item {
                id: format!("settings:{}", section.to_lowercase()),
                label: section.into(),
                harness: "gear".into(),
                kind: "Section".into(),
                navigation: true,
                ..Default::default()
            })
            .collect(),
        ),
        ..Default::default()
    });
    items
}

fn mute_command(
    model: Option<&bboxy450_term::model::Model>,
    stage: Option<&Stage>,
    panes: &[(SeatId, Rect)],
    visible: bool,
) -> Option<live::UiMsg> {
    if !visible {
        return None;
    }
    let model = model?;
    let id = stage?.focused?;
    if !panes.iter().any(|(pane, _)| *pane == id) {
        return None;
    }
    mute_seat_command(Some(model), id)
}
/// A seat's "Fork session": a new bboxy450-harness seat beside it, on the same
/// conversation up to its last finished turn. The seat forked from keeps running.
fn fork_seat_command(
    model: Option<&bboxy450_term::model::Model>,
    id: SeatId,
) -> Option<live::UiMsg> {
    let model = model?;
    let row = model.gui_seats.iter().find(|row| {
        row.record.id.0 == id.0.0
            && row.record.harness_kind == "bboxy450-harness"
            && matches!(row.record.location, bbt_proto::registry::Location::Local)
    })?;
    let session = row.record.harness_session_id.clone()?;
    let swarm = bbt_proto::SwarmId::from_u128(row.record.swarm.0);
    let owner = model.ui.window.sidebar.swarms.iter().find(|s| s.id == swarm)?;
    let tab = owner.tabs.iter().find(|tab| tab.seats.contains(&id))?.id;
    Some(live::UiMsg::SpawnSpec {
        id: bbt_mux::Ulid::new(),
        spec: Box::new(bbt_proto::SpawnSpec {
            via: None,
            // The harness forks on its first start; a restart resumes its own session.
            args: vec!["--fork".into(), session],
            env: Vec::new(),
            command: None,
            swarm,
            harness_kind: row.record.harness_kind.clone(),
            name: Some(format!("{} fork", row.record.name)),
            role: Some(row.record.role.name.clone()),
            cwd: owner
                .workdir
                .clone()
                .unwrap_or_else(|| model.launch_directory.clone()),
            location: bbt_proto::Where::Local,
            resume: None,
            placement: Some(bbt_proto::seat_state::Placement::Split {
                tab,
                target: id,
                target_generation: model.ui.seats.get(&id)?.process_generation,
                side: bbt_proto::seat_state::Side::Right,
            }),
        }),
    })
}
fn mute_seat_command(
    model: Option<&bboxy450_term::model::Model>,
    id: SeatId,
) -> Option<live::UiMsg> {
    let seat = model?.ui.seats.get(&id)?;
    if seat.lifecycle != bbt_ui_model::Lifecycle::Open {
        return None;
    }
    Some(live::UiMsg::Messaging {
        id: bbt_mux::Ulid::new(),
        swarm_id: bbt_proto::SwarmId::from_u128(seat.swarm.0.0),
        request: bbt_proto::messaging::Request::Mute {
            seat: bbt_mux::Ulid(id.0.0),
            muted: !seat.muted,
        },
    })
}
fn new_launcher(model: Option<&bboxy450_term::model::Model>, used: usize) -> LauncherController {
    new_launcher_for(model, used, None)
}

fn preset_launcher_items(
    mut items: Vec<bbt_ui::modules::launcher::Item>,
    preset: Option<bbt_proto::seat_state::Side>,
) -> Vec<bbt_ui::modules::launcher::Item> {
    if preset.is_some() {
        items.retain(|it| launchables().any(|(id, _, _, _, _)| id == it.id));
        for item in &mut items {
            item.children = None;
            item.parameters = true;
        }
    }
    items
}

fn new_launcher_for(
    model: Option<&bboxy450_term::model::Model>,
    used: usize,
    stage: Option<&Stage>,
) -> LauncherController {
    use bbt_ui::modules::launcher::{Cap, Launcher};
    LauncherController::new(
        Launcher {
            items: launcher_items_for(model, stage),
            query: String::new(),
            path: vec![],
            selected: Some(0),
            placeholder: "launch or go to · type to search".into(),
            name: "new seat".into(),
            swatch: [0.18, 0.42, 1., 1.],
            actions: vec![
                ("Launch / go".into(), "↵".into()),
                ("Into".into(), "→".into()),
                ("Back".into(), "←".into()),
            ],
            cap: (used >= PENDING_SPAWNS).then(|| Cap {
                scope: "pending launches".into(),
                used,
                limit: PENDING_SPAWNS,
                counts: "queued spawn requests count".into(),
                ..Default::default()
            }),
            spotlight: true,
            edit: None,
            params: None,
        },
        0,
    )
}

#[derive(Clone)]
enum UiProxy {
    Native(EventLoopProxy<UiEvent>),
    Headless(Arc<dyn Fn(UiEvent) + Send + Sync>),
}
impl UiProxy {
    fn send_event(&self, event: UiEvent) -> Result<(), ()> {
        match self {
            Self::Native(proxy) => proxy.send_event(event).map_err(|_| ()),
            Self::Headless(send) => {
                send(event);
                Ok(())
            }
        }
    }
}
struct App {
    #[cfg(all(feature = "browser", target_os = "macos"))]
    browser: app_browser::Browser,
    artifact_pending: Option<SeatId>,
    /// The six Movement views; every Movement seat shows this one page.
    movement_page: movement::Page,
    movement_max: f32,
    embeds: app_cartridge::Embeds,
    cartridges: BTreeMap<SeatId, app_cartridge::Player>,
    rich_panes: BTreeMap<SeatId, bboxy450_term::rich_pane::Pane>,
    rich_drafts: BTreeMap<SeatId, bboxy450_term::rich_pane::Draft>,
    rich_focused: BTreeMap<SeatId, bool>,
    pane_faces: BTreeMap<bbt_mux::Ulid, bbt_proto::gui::PaneFace>,
    rich_round: usize,
    rich_cursors: BTreeMap<bbt_mux::Ulid, bbt_proto::gui::RichCursor>,
    usage_worker: Option<bboxy450_usage::poller::Worker>,
    proxy: UiProxy,
    inbox: UiInbox,
    wake_counters: std::cell::RefCell<stall::WakeCounters>,
    logger: log::Logger,
    unread_errors: u64,
    prepared: Arc<Latest<Prepared>>,
    updates: Arc<Latest<usize>>,
    live_updates: Arc<Latest<Arc<bboxy450_term::model::Model>>>,
    live_state: Option<Arc<bboxy450_term::model::Model>>,
    scene_dirty: bool,
    live_commands: Option<live::CommandSender>,
    pending_commands: VecDeque<live::UiMsg>,
    command_retry: command_retry::Retry,
    admission_refusals: AdmissionRefusals,
    watched: Vec<(SeatId, View)>,
    pane_sizes: BTreeMap<SeatId, (u64, u16, u16)>,
    pane_bounds: Vec<(SeatId, Rect)>,
    focus_bounds: Vec<(SeatId, Rect)>,
    scroll_wheel: Option<wheel::Intent>,
    wheel_log_at: Option<Instant>,
    focus: FocusState,
    notifications: Option<bboxy450_term::notifications::Worker>,
    frontmost: bool,
    pending_notification: Option<(
        SeatId,
        Instant,
        Option<bboxy450_term::attention::EpisodeKey>,
    )>,
    notification_ui: Option<bboxy450_term::focus_ack::Ask>,
    #[cfg(debug_assertions)]
    notification_recorder: Option<bboxy450_term::notifications::recording::Recorder>,
    spawn_results_seen: BTreeMap<bbt_mux::Ulid, bboxy450_term::model::SpawnOutcome>,
    launcher: Option<LauncherController>,
    launcher_layout: Option<scene::LauncherLayout>,
    launcher_parent: Option<TextFocus>,
    launcher_preset: Option<bbt_proto::seat_state::Side>,
    launcher_stage: Option<Stage>,
    launcher_scroll: f32,
    launcher_reveal: bool,
    launcher_choices: std::collections::BTreeMap<
        bbt_mux::Ulid,
        (
            String,
            bbt_proto::SwarmId,
            bboxy450_term::spawn_params::Resolved,
        ),
    >,
    preferences: preferences::State,
    preferences_io: Option<preferences::Io>,
    role_settings: settings_roles::Sync,
    rim_preview: Option<f32>,
    mute: preferences::Mute,
    custody: preferences::CustodyControl,
    settings_attention: Option<(bbt_mux::Ulid, bbt_mux::Ulid, bool)>,
    settings_plugins: preferences::registry::Requests,
    settings_knowledge: preferences::knowledge::Requests,
    settings_attention_target: Option<(bbt_mux::Ulid, u64, bbt_proto::registry::Role)>,
    system_theme: Theme,
    local_tab: Option<LocalTab>,
    graph_scope: Option<bbt_proto::gui::SwarmScope>,
    local_page_layout: Option<scene::LocalPageLayout>,
    document: documents::Host,
    document_return: Option<Stage>,
    document_recipient: Option<(SeatId, u64)>,
    document_layout: Option<scene::DocumentLayout>,
    app_overlays: app_overlays::Host,
    composer: ComposeController,
    composer_client: messaging::Client,
    composer_images: bboxy450_term::composer_images::Images,
    composer_scope: Option<bbt_proto::SwarmId>,
    task_records: messaging::Records,
    task_panel_timer: Option<sidebar_chat::TaskPanelTimer>,
    task_retry_timer: Option<sidebar_chat::TaskPanelTimer>,
    message_history: messaging::History,
    events_seen: Option<Arc<bboxy450_term::model::EventLane>>,
    task_regions: bbt_ui::modules::stream_dock::Regions,
    close_regions: Vec<(SeatId, Rect, bool)>,
    starting_close_regions: Vec<(bbt_mux::Ulid, Rect)>,
    swarm_folder_regions: Vec<(bbt_proto::SwarmId, Rect, bool)>,
    navigation_regions: Vec<(String, Rect)>,
    row_press: Option<sidebar_reorder::RowPress>,
    sidebar_scroll: Option<f32>,
    sidebar_wheel: bboxy450_term::chat_scroll::WheelIntent,
    sidebar_width: Option<f32>,
    sidebar_accordion_overrides: BTreeMap<String, bool>,
    /// The operator's Chat mode this session; None follows the restored window.
    chat_all: Option<bool>,
    chat_feed: Option<composer::Feed>,
    sidebar_drag: bbt_ui_model::input::SidebarResize,
    titlebar: desktop_window::Titlebar,
    desktop_menu: Option<bboxy450_term_desktop::MenuBar>,
    sidebar_vertical_drag: Option<sidebar_vertical::VerticalDrag>,
    sidebar_layout_preview: Option<bbt_ui::modules::composer::SidebarLayout>,
    sidebar_resize_region: Option<Rect>,
    sidebar_reveal: Option<bbt_proto::SwarmId>,
    sidebar_viewport: Option<(Rect, f32)>,
    launch_directory_pending: Option<bbt_mux::Ulid>,
    launch_directory_error: Option<String>,
    swarm_folder_pending: bool,
    starting: bboxy450_term::starting::Starting,
    spawn_gate: spawn_gate::Gate<live::UiMsg>,
    starting_timers: BTreeMap<bbt_mux::Ulid, tokio::task::AbortHandle>,
    submitted_frame: u64,
    reject: Option<(bbt_mux::Ulid, composer::RejectController)>,
    reject_report: Option<composer::Report>,
    reject_focus: bool,
    conversation: bbt_ui::modules::stream_dock::StreamDock,
    chat_scroll: bboxy450_term::chat_scroll::State,
    task_stream: bbt_ui::modules::stream_dock::StreamDock,
    task_scroll: f32,
    task_wheel: bboxy450_term::chat_scroll::WheelIntent,
    chat_notice_timer: Option<sidebar_chat::NoticeTimer>,
    conversation_layout: Option<scene::ConversationLayout>,
    conversation_cache: conversation_cache::Cache,
    composer_dragging: bool,
    terminal_selection: bboxy450_term::terminal_selection::SelectionState,
    ui_selection: bbt_ui::text_selection::Selection,
    private_clipboard: Option<String>,
    compose_startup: bool,
    operation_backlog: VecDeque<live::UiMsg>,
    pointer: [f32; 2],
    pointer_inside: bool,
    cursor_icon: std::cell::Cell<bbt_ui::cursor::Cursor>,
    query_dragging: bool,
    backend_lost: bool,
    startup: bboxy450_term::cockpit::startup::Modal,
    startup_layout: Option<bbt_ui::components::Layout>,
    startup_tick: Instant,
    /// The Phone settings page re-reads the door's files once a second while open.
    phone_tick: Instant,
    app_generation: u64,
    app_custody: String,
    app_ready_sent: bool,
    render_context: Option<tokio::sync::oneshot::Sender<live::RenderContext>>,
    closing: bool,
    smoke_bootstrap: Option<tokio::sync::oneshot::Sender<()>>,
    smoke_wake_seen: bool,
    window: Option<Arc<Window>>,
    pacer: Option<DisplayLink>,
    normal_redraw: Cell<bool>,
    attention_tick: Option<Instant>,
    attention_requested: bool,
    attention_origins: Vec<(Rect, Instant)>,
    gui_frames: attention_frames::Frames,
    pacing: Mode,
    clock: animation_clock::Clock,
    clock_frame: animation_clock::Frame,
    animation_landing: Option<(SeatId, FocusSwell)>,
    test_account: bool,
    document_headless: bool,
    occluded: bool,
    maximum_hz: f64,
    budget: budget::Budget,
    gpu: Option<gpu::Gpu>,
    scene: scene::Scene,
    meter: HitchMeter,
    modifiers: ModifiersState,
    keyboard: keyboard::State,
    overlay: bool,
    fake: bool,
    smoke: bool,
    demo_started: bool,
    demo_finished: bool,
    idle_scheduled: bool,
    idle_quiet: IdleQuiescence,
    redraw_pending: std::cell::Cell<bool>,
    redraw_queued: std::cell::Cell<bool>,
    last_update: usize,
    error: Option<String>,
    capture: Option<std::path::PathBuf>,
    capture_pending: bool,
    /// Operator captures waiting for the next presented frame.
    ctl_captures: Vec<live::CaptureAsk>,
    ctl_focus: bboxy450_term::focus_ack::Pending,
    ui_observe: bool,
    frame_observations: bboxy450_term::frame_observation::Frames,
    ui_frame: Option<(u64, Result<bbt_proto::gui::UiLayout, String>)>,
    ui_wait: Option<UiWait>,
    ui_focus: Option<bbt_mux::Ulid>,
    ui_collect: Option<Vec<UiEffect>>,
    /// `ctl app resize` for the offscreen owner: the logical size its next frame takes.
    requested_size: Option<[f32; 2]>,
    window_restored: bool,
    window_first_frame: bool,
    window_last: Option<bbt_proto::gui::WindowState>,
    restored_size: Option<[f32; 2]>,
    /// The logical size the last solved layout used.
    solved_size: [f32; 2],
    /// When the last frame was presented; a capture of it names this time.
    last_presented: Option<std::time::SystemTime>,
    pending_resize: Option<LogicalSize<f64>>,
    animate: bool,
    cadence_test: bool,
    animation_start: Option<(Instant, u64)>,
    verify: Verify,
    stall: Option<stall::Native>,
}
impl App {
    /// The same controller owner is used by winit and the windowless driver.
    fn owner(
        proxy: UiProxy,
        inbox: UiInbox,
        logger: log::Logger,
        live_updates: Arc<Latest<Arc<bboxy450_term::model::Model>>>,
        args: &[String],
        verify: Verify,
    ) -> Self {
        let prepared = Arc::new(Latest::new(inbox.dirty.source(2)));
        let updates = Arc::new(Latest::new(inbox.dirty.paint_source(3)));
        let smoke = args.iter().any(|a| a == "--smoke");
        let fake = !args.iter().any(|a| a == "--headless")
            && (smoke || args.iter().any(|a| a == "--fake-source"));
        let overlay = args.iter().any(|a| a == "--meter");
        let cadence_test = args.iter().any(|a| a == "--cadence-test");
        let animate = cadence_test || args.iter().any(|a| a == "--animate");
        #[cfg(target_os = "linux")]
        let pacing = Mode::Fifo;
        #[cfg(target_os = "macos")]
        let pacing = Mode::Metal;
        let capture = args
            .windows(2)
            .find(|v| v[0] == "--capture")
            .map(|v| std::path::PathBuf::from(&v[1]));
        let clock = animation_clock::Clock::default();
        let clock_frame = clock.frame();
        // Timezone discovery is optional metadata: never hold startup or
        // message publication on an OS read. Refresh labels when it completes.
        let time_proxy = proxy.clone();
        drop(bbt_rt::handle().spawn_blocking(move || {
            bboxy450_term::local_time::initialize();
            let _ = time_proxy.send_event(UiEvent::LocalTimeReady);
        }));
        Self {
            #[cfg(all(feature = "browser", target_os = "macos"))]
            browser: app_browser::Browser::default(),
            artifact_pending: None,
            movement_page: movement::Page::default(),
            movement_max: 0.,
            embeds: Default::default(),
            cartridges: BTreeMap::new(),
            rich_panes: BTreeMap::new(),
            rich_drafts: BTreeMap::new(),
            rich_focused: BTreeMap::new(),
            pane_faces: BTreeMap::new(),
            rich_round: 0,
            rich_cursors: BTreeMap::new(),
            proxy,
            inbox,
            usage_worker: None,
            wake_counters: Default::default(),
            logger,
            prepared,
            updates,
            live_updates,
            live_state: None,
            scene_dirty: true,
            live_commands: None,
            pending_commands: VecDeque::new(),
            command_retry: Default::default(),
            admission_refusals: AdmissionRefusals::default(),
            watched: vec![],
            pane_sizes: BTreeMap::new(),
            pane_bounds: vec![],
            focus_bounds: vec![],
            scroll_wheel: None,
            wheel_log_at: None,
            focus: FocusState::default(),
            notifications: None,
            frontmost: false,
            pending_notification: None,
            notification_ui: None,
            #[cfg(debug_assertions)]
            notification_recorder: None,
            spawn_results_seen: BTreeMap::new(),
            launcher: args
                .iter()
                .any(|arg| arg == "--launcher")
                .then(|| new_launcher(None, 0)),
            launcher_layout: None,
            launcher_parent: None,
            launcher_preset: None,
            launcher_stage: None,
            launcher_scroll: 0.,
            launcher_reveal: true,
            launcher_choices: Default::default(),
            preferences: preferences::State::default(),
            preferences_io: None,
            role_settings: Default::default(),
            rim_preview: None,
            mute: preferences::Mute::default(),
            custody: preferences::CustodyControl::default(),
            settings_attention: None,
            settings_plugins: Default::default(),
            settings_knowledge: Default::default(),
            settings_attention_target: None,
            system_theme: Theme::Dark,
            local_tab: None,
            graph_scope: None,
            local_page_layout: None,
            document: {
                let mut host = documents::Host::default();
                if let Some(pair) = args.windows(2).find(|p| p[0] == "--document") {
                    host.show(pair[1].clone());
                }
                host
            },
            document_return: None,
            document_recipient: None,
            document_layout: None,
            app_overlays: Default::default(),
            composer: ComposeController::new(composer::Composer {
                focus: args.iter().any(|arg| arg == "--compose"),
                ..Default::default()
            }),
            composer_client: messaging::Client::default(),
            composer_images: Default::default(),
            composer_scope: None,
            task_records: messaging::Records::default(),
            task_panel_timer: None,
            task_retry_timer: None,
            message_history: messaging::History::default(),
            events_seen: None,
            task_regions: Default::default(),
            close_regions: vec![],
            starting_close_regions: Vec::new(),
            swarm_folder_regions: Vec::new(),
            navigation_regions: Vec::new(),
            row_press: None,
            sidebar_scroll: None,
            sidebar_wheel: Default::default(),
            sidebar_width: None,
            sidebar_accordion_overrides: BTreeMap::new(),
            chat_all: None,
            chat_feed: None,
            sidebar_drag: Default::default(),
            titlebar: Default::default(),
            desktop_menu: None,
            sidebar_vertical_drag: None,
            sidebar_layout_preview: None,
            sidebar_resize_region: None,
            sidebar_reveal: None,
            sidebar_viewport: None,
            launch_directory_pending: None,
            launch_directory_error: None,
            swarm_folder_pending: false,
            starting: Default::default(),
            spawn_gate: Default::default(),
            starting_timers: BTreeMap::new(),
            submitted_frame: 0,
            reject: None,
            reject_report: None,
            reject_focus: false,
            conversation: bbt_ui::modules::stream_dock::StreamDock {
                dock: true,
                framed: false,
                ..Default::default()
            },
            conversation_layout: None,
            conversation_cache: Default::default(),
            chat_scroll: Default::default(),
            task_stream: bbt_ui::modules::stream_dock::StreamDock {
                dock: true,
                framed: false,
                ..Default::default()
            },
            task_scroll: 0.,
            task_wheel: Default::default(),
            chat_notice_timer: None,
            composer_dragging: false,
            terminal_selection: Default::default(),
            ui_selection: Default::default(),
            private_clipboard: None,
            compose_startup: args.iter().any(|arg| arg == "--compose"),
            operation_backlog: VecDeque::new(),
            pointer: [0.; 2],
            pointer_inside: false,
            cursor_icon: Default::default(),
            query_dragging: false,
            backend_lost: false,
            startup: bboxy450_term::cockpit::startup::Modal::new(
                Instant::now(),
                !fake && !animate && !args.iter().any(|arg| arg == "--stall-test"),
            ),
            startup_layout: None,
            startup_tick: Instant::now(),
            phone_tick: Instant::now(),
            app_generation: 0,
            app_custody: "unknown".into(),
            app_ready_sent: false,
            render_context: None,
            closing: false,
            smoke_bootstrap: None,
            smoke_wake_seen: false,
            window: None,
            pacer: None,
            normal_redraw: Cell::new(true),
            attention_tick: None,
            attention_requested: false,
            attention_origins: vec![],
            gui_frames: attention_frames::Frames::default(),
            pacing,
            clock,
            clock_frame,
            animation_landing: None,
            document_headless: args.iter().any(|arg| arg == "--headless"),
            test_account: bboxy450_term::cockpit::Config::test_account_from_args(args)
                .is_ok_and(|account| account.is_some()),
            occluded: false,
            maximum_hz: 60.,
            budget: budget::Budget::default(),
            gpu: None,
            scene: if fake || animate {
                scene::Scene::new()
            } else {
                scene::Scene::live()
            },
            meter: HitchMeter::new(120.),
            modifiers: ModifiersState::empty(),
            keyboard: keyboard::State::default(),
            overlay,
            fake,
            smoke,
            demo_started: false,
            demo_finished: false,
            idle_scheduled: false,
            idle_quiet: IdleQuiescence::default(),
            redraw_pending: std::cell::Cell::new(false),
            redraw_queued: std::cell::Cell::new(false),
            last_update: 0,
            error: None,
            unread_errors: 0,
            capture,
            capture_pending: true,
            ctl_captures: Vec::new(),
            ctl_focus: Default::default(),
            ui_observe: !args.iter().any(|arg| arg == "--no-ctl"),
            frame_observations: Default::default(),
            ui_frame: None,
            ui_wait: None,
            ui_focus: None,
            ui_collect: None,
            requested_size: None,
            window_restored: false,
            window_first_frame: false,
            window_last: None,
            restored_size: None,
            solved_size: [0.; 2],
            last_presented: None,
            pending_resize: None,
            animate,
            cadence_test,
            animation_start: None,
            verify,
            stall: None,
        }
    }
    fn finish_log(&self, text: String) {
        match &self.proxy {
            UiProxy::Native(proxy) => self.logger.finish(text, proxy.clone()),
            UiProxy::Headless(send) => self.logger.finish_with_sink(text, send.clone()),
        }
    }
    fn workspace_scope(&self) -> Result<bbt_proto::gui::SwarmScope, &'static str> {
        let model = self
            .live_state
            .as_deref()
            .ok_or("workspace_metadata_pending")?;
        let stage = self.focus.stage.as_ref().unwrap_or(&model.ui.window.stage);
        model.swarm_scope(stage.swarm.ok_or("swarm_required")?)
    }
    /// A link from a seat's chat: the web, mail and files on this Mac open
    /// outside; anything else is a knowledge record.
    fn open_chat_link(&mut self, target: String) {
        match outside_link(&target) {
            Some(target) => self.open_external_link(target),
            None => self.open_document(target),
        }
    }
    fn open_document(&mut self, target: String) {
        let binding = self.workspace_scope();
        self.open_document_bound(target, binding.map(Some));
    }
    fn follow_document_link(&mut self, target: String) {
        if let Some(target) = outside_link(&target) {
            self.open_external_link(target);
            return;
        }
        self.ui_selection.clear();
        self.document.follow(target);
        self.document_layout = None;
        self.drive_document();
        self.request_redraw();
    }
    fn open_document_bound(
        &mut self,
        target: String,
        binding: Result<Option<bbt_proto::gui::SwarmScope>, &'static str>,
    ) {
        if !self.document.open {
            self.document_return = self.focus.stage.clone();
            self.document_recipient =
                self.focus
                    .stage
                    .as_ref()
                    .and_then(|s| s.focused)
                    .and_then(|seat| {
                        Some((
                            seat,
                            self.live_state
                                .as_ref()?
                                .ui
                                .seats
                                .get(&seat)?
                                .process_generation,
                        ))
                    });
        }
        self.ui_selection.clear();
        match binding {
            Ok(scope) => self.document.show_scoped(target, scope),
            Err(reason) => {
                self.document.show_scoped(target, None);
                self.document.unavailable(reason);
            }
        }
        self.document_layout = None;
        self.composer_dragging = false;
        self.query_dragging = false;
        self.sync_text_ime();
        self.drive_document();
        self.request_redraw();
    }
    fn document_binding(&mut self, model: &bboxy450_term::model::Model) -> bool {
        if let Some(scope) = self.document.scope() {
            let swarm = bbt_proto::SwarmId::from_u128(scope.swarm.0);
            let issue = match model.swarm_scope(swarm) {
                Ok(current) if current == scope => None,
                Ok(_) => Some("swarm_root_changed: working folder changed; open the record again"),
                Err(reason) => Some(reason),
            };
            if let Some(reason) = issue {
                self.document.unavailable(reason);
                self.document_layout = None;
                return false;
            }
        }
        true
    }
    fn close_document(&mut self) {
        self.document.close();
        self.ui_selection.clear();
        self.document_recipient = None;
        if let Some(stage) = self.document_return.take()
            && let Some(model) = &self.live_state
        {
            self.focus.restore(stage, &model.ui);
            self.scene_dirty = true;
        }
        self.document_layout = None;
        self.sync_text_ime();
        self.request_redraw();
    }
    fn drive_document(&mut self) {
        if self.document.open
            && let Some(model) = self.live_state.clone()
            && !self.document_binding(&model)
        {
            self.request_redraw();
            return;
        }
        if self.document.open
            && (self.live_commands.is_none() || (self.backend_lost && !self.document.settled()))
        {
            if self.document.unavailable(
                "document_backend_unavailable: open the record again after the connection recovers",
            ) {
                self.document_layout = None;
                self.request_redraw();
            }
            return;
        }
        if self.live_commands.is_some()
            && let Some((id, read)) = self.document.next_read()
        {
            self.queue(live::UiMsg::DocumentRead {
                id,
                scope: self.document.scope(),
                read,
            });
        }
    }
    fn document_command(&mut self, command: PageCommand) {
        if matches!(command, PageCommand::Close) {
            self.close_document();
            return;
        }
        let Some(layout) = &self.document_layout else {
            return;
        };
        let height = layout.regions.viewport.map_or(200., |r| r.h * 0.9);
        let y = match command {
            PageCommand::Up => -28.,
            PageCommand::Down => 28.,
            PageCommand::PageUp => -height,
            PageCommand::PageDown => height,
            PageCommand::Top => -f32::MAX,
            PageCommand::Bottom => f32::MAX,
            PageCommand::Close => 0.,
        };
        if self.document.scroll.scroll([0., y], layout.regions.extent) {
            self.document_layout = None;
            self.request_redraw();
        }
    }
    fn open_local_tab(&mut self, tab: LocalTab) {
        if matches!(&self.local_tab, Some(LocalTab::Settings { controller, .. }) if controller.editing())
        {
            self.settings_action(settings_controller::Action::Blur);
        }
        if self.rim_preview.take().is_some() {
            self.apply_preferences();
        }
        self.close_launcher();
        self.blur_reject();
        self.composer.handle(ComposeCommand::Blur);
        self.composer_dragging = false;
        self.launcher_parent = None;
        self.local_tab = Some(tab);
        if let Some(commands) = &self.live_commands {
            commands.observe_knowledge_scoped(matches!(&self.local_tab, Some(LocalTab::Graph(_)))
                || matches!(&self.local_tab, Some(LocalTab::Settings {controller,..}) if controller.section == "Knowledge"),self.workspace_scope().map_err(Into::into));
        }
        self.local_page_layout = None;
        if let Some(window) = &self.window {
            window.set_ime_allowed(false);
        }
        self.logger.write(
            if matches!(self.local_tab, Some(LocalTab::Settings { .. })) {
                "local tab opened: Settings"
            } else {
                "local tab opened: Graph"
            },
        );
        self.request_redraw();
    }
    fn observe_workspace_knowledge(&self, enabled: bool) {
        if let Some(commands) = &self.live_commands {
            commands.observe_knowledge_scoped(enabled, self.workspace_scope().map_err(Into::into));
        }
    }
    fn sync_workspace_knowledge(&self) {
        self.observe_workspace_knowledge(matches!(self.local_tab,Some(LocalTab::Graph(_)))||matches!(&self.local_tab,Some(LocalTab::Settings{controller,..})if controller.section=="Knowledge"));
    }
    fn open_graph(&mut self) {
        let binding = self.workspace_scope();
        self.graph_scope = binding.ok();
        if !matches!(self.local_tab, Some(LocalTab::Graph(_))) {
            match e2e_checklist::Graph::new(vec![], vec![]) {
                Ok(mut graph) => {
                    if let Some(model) = &self.live_state
                        && self.graph_scope.is_some()
                        && model.e2e_scope == self.graph_scope
                        && let Some(snapshot) = &model.e2e
                    {
                        graph.checklist = snapshot.clone();
                    } else {
                        Arc::make_mut(&mut graph.checklist).faults =
                            vec![binding.err().unwrap_or("Loading workspace records…").into()];
                    }
                    self.open_local_tab(LocalTab::Graph(graph));
                }
                Err(error) => self.logger.write(format!("Graph refused: {error}")),
            }
        } else {
            self.close_launcher();
            self.blur_reject();
            self.composer.handle(ComposeCommand::Blur);
            self.composer_dragging = false;
            if let Some(window) = &self.window {
                window.set_ime_allowed(false);
            }
            self.request_redraw();
        }
    }
    fn request_attention_read(&mut self, force: bool) {
        if self.live_commands.is_none() || self.backend_lost {
            self.settings_attention_target = None;
            return;
        }
        let target = self
            .focus
            .stage
            .as_ref()
            .and_then(|stage| stage.focused)
            .and_then(|focused| {
                self.live_state
                    .as_ref()?
                    .gui_seats
                    .iter()
                    .find(|seat| SeatId::from_u128(seat.record.id.0) == focused)
                    .map(|seat| {
                        (
                            seat.record.id,
                            seat.record.generation,
                            seat.record.role.clone(),
                        )
                    })
            });
        if !force && self.settings_attention_target == target {
            return;
        }
        self.settings_attention_target = target.clone();
        if let Some((seat, generation, _)) = target {
            let id = bbt_mux::Ulid::new();
            self.settings_attention = Some((id, seat, false));
            self.queue(live::UiMsg::GetAttention {
                id,
                seat,
                generation,
            });
        }
    }
    fn plugin_request(&mut self, request: bbt_proto::gui::PluginRequest) -> Result<(), String> {
        if self.backend_lost || self.live_commands.is_none() || self.closing {
            return Err("Plugin registry connection is unavailable".into());
        }
        let model = self
            .live_state
            .as_deref()
            .ok_or("Plugin registry snapshot is unavailable")?;
        if let Some(message) = self.settings_plugins.issue(model, request)? {
            self.queue(message);
        }
        Ok(())
    }
    fn knowledge_request(
        &mut self,
        request: bbt_proto::gui::KnowledgeRequest,
    ) -> Result<(), String> {
        if self.backend_lost || self.live_commands.is_none() || self.closing {
            return Err("Knowledge connection is unavailable".into());
        }
        let model = self
            .live_state
            .as_deref()
            .ok_or("Knowledge snapshot unavailable")?;
        if let Some(message) = self.settings_knowledge.issue(model, request)? {
            self.queue(message);
        }
        Ok(())
    }
    fn open_settings(&mut self, section: &str) {
        if let Err(reason) = self.knowledge_request(bbt_proto::gui::KnowledgeRequest::Status) {
            self.logger.write(reason);
        }
        if let Err(reason) = self.plugin_request(bbt_proto::gui::PluginRequest::List) {
            self.logger.write(reason);
        }
        if self.live_commands.is_some()
            && !self.backend_lost
            && let Some(message) = self.custody.request(false, Instant::now())
        {
            self.queue(message);
        }
        self.request_attention_read(true);
        let section = bbt_ui::modules::settings::SECTIONS
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(section))
            .map_or("Account", |(name, _)| *name);
        if let Some(LocalTab::Settings { controller, .. }) = &mut self.local_tab {
            controller.handle(
                settings_controller::Action::Section(section.into()),
                &mut Default::default(),
                &Default::default(),
            );
            if let Some(commands) = &self.live_commands {
                commands.observe_knowledge_scoped(
                    section == "Knowledge",
                    self.workspace_scope().map_err(Into::into),
                );
            }
            self.close_launcher();
            if let Some(window) = &self.window {
                window.set_ime_allowed(false);
            }
            self.request_redraw();
            return;
        }
        let swarm = self.focus.stage.as_ref().and_then(|s| s.swarm);
        self.open_local_tab(LocalTab::Settings {
            swarm,
            controller: Box::new(settings_controller::Controller::new(section)),
        });
    }
    fn effective_preferences(&self) -> preferences::Preferences {
        let mut values = self.preferences.preferences.clone();
        if let Some(rim) = self.rim_preview {
            values.appearance.rim = rim;
        }
        values
    }
    fn settings_view(&self, section: &str) -> Settings {
        let mut view = Settings {
            section: section.into(),
            values: preferences::records(self.live_state.as_deref(), &self.preferences.preferences),
            defaults: preferences::records(
                self.live_state.as_deref(),
                &preferences::Preferences::default(),
            ),
            ..Default::default()
        };
        view.launch = launchables()
            .map(
                |(harness, label, _, tile, _)| bbt_ui::modules::settings::Launch {
                    harness: harness.into(),
                    label: label.into(),
                    tile: tile.into(),
                },
            )
            .collect();
        for (id, harness) in &mut view.values.harness {
            if let Some((_, _, _, tile, _)) = launchables().find(|(kind, _, _, _, _)| kind == id) {
                harness.tile = tile.into();
            }
        }
        if let Some(model) = self.live_state.as_deref() {
            self.settings_plugins.decorate(&mut view.values, model);
            self.settings_knowledge.decorate(&mut view.values, model);
        }
        view.values.account.custody = Some(self.custody.view());
        if section == "Phone"
            && let Some(run_dir) = usage_strip::run_dir()
        {
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64);
            view.values.phone = preferences::phone::view(&run_dir, now_ms);
        }
        view.values.messaging = preferences::messaging::view(
            self.live_state.as_deref(),
            self.focus.stage.as_ref().and_then(|stage| stage.focused),
        );
        if let Some((op, seat, writing)) = self.settings_attention
            && view.values.messaging.seat.id == seat.to_string()
        {
            let observation_error = view.values.messaging.error.take();
            view.values.messaging.error = self
                .live_state
                .as_ref()
                .and_then(|model| model.operation_results.rows().find(|row| row.op == op))
                .map_or_else(
                    || {
                        Some(
                            if writing {
                                "Updating messaging policy…"
                            } else {
                                "Reading messaging policy…"
                            }
                            .into(),
                        )
                    },
                    |row| match &row.reply {
                        bboxy450_term::messaging::Reply::Attention => observation_error,
                        bboxy450_term::messaging::Reply::Refused(reason)
                        | bboxy450_term::messaging::Reply::Unknown(reason) => Some(reason.clone()),
                        _ => Some("Unexpected messaging policy response".into()),
                    },
                );
        }
        if self.backend_lost || self.live_commands.is_none() {
            view.values.account.custody.as_mut().unwrap().enabled = false;
            view.values.plugin_controls = false;
            view.values.plugin_notice = Some("Plugin registry connection unavailable; retained observations cannot authorize a control.".into());
            for root in &mut view.values.knowledge.roots {
                root.answering = "read connection unavailable".into();
                root.refused = Some("Knowledge connection is unavailable; the retained view cannot confirm current reads or authorize a provider change. Reconnect before changing providers.".into());
            }
        }
        view
    }
    fn settings_ime(&self) -> bool {
        matches!(&self.local_tab,Some(LocalTab::Settings {controller,..}) if controller.editing())
    }
    fn text_ime_allowed(&self) -> bool {
        #[cfg(all(feature = "browser", target_os = "macos"))]
        if self.browser_target().is_some() {
            return true;
        }
        if self.app_overlays.open() {
            self.app_overlays.focused_field().is_some()
        } else {
            !self.document.open
                && (self.launcher.is_some()
                    || self.composer.view.focus
                    || self.reject_focus
                    || self.settings_ime()
                    || self.rich_target().is_some())
        }
    }
    fn sync_text_ime(&self) {
        if let Some(window) = &self.window {
            window.set_ime_allowed(self.text_ime_allowed());
        }
    }
    fn settings_action(&mut self, action: settings_controller::Action) {
        let read_plugins = matches!(&action, settings_controller::Action::Section(_));
        let pointer_drag = matches!(action, settings_controller::Action::Drag(_));
        let commit_drag = matches!(action, settings_controller::Action::EndDrag)
            .then(|| self.rim_preview.take())
            .flatten();
        let Some(LocalTab::Settings { controller, .. }) = &self.local_tab else {
            return;
        };
        let mut view = self.settings_view(&controller.section);
        let Some(LocalTab::Settings { controller, .. }) = &mut self.local_tab else {
            return;
        };
        let patch = controller
            .handle(action, &mut view.values, &view.defaults)
            .or_else(|| commit_drag.map(settings_controller::Patch::Rim));
        let extra_patches = controller.take_patches();
        if let Some(commands) = &self.live_commands {
            commands.observe_knowledge(
                controller.section == "Knowledge" || !controller.query.trim().is_empty(),
            );
        }
        let plugin = controller.take_plugin();
        let plugin_request = plugin.map(|intent| {
            self.live_state
                .as_deref()
                .ok_or_else(|| "Plugin registry snapshot unavailable".to_owned())
                .and_then(|model| preferences::registry::request(model, intent))
        });
        let knowledge = controller.take_knowledge().map(|intent| {
            self.live_state
                .as_deref()
                .ok_or_else(|| "Knowledge snapshot unavailable".to_owned())
                .and_then(|model| preferences::knowledge::request(model, intent))
        });
        let unlock = controller.take_identity_unlock();
        if let Some(intent) = controller.take_phone()
            && let Err(reason) = usage_strip::run_dir()
                .ok_or_else(|| "run directory unavailable".to_owned())
                .and_then(|run_dir| preferences::phone::apply(intent, &run_dir))
        {
            controller.error = Some(reason);
        }
        let attention = controller.take_attention();
        let attention_message = attention.and_then(|rule| {
            if self.backend_lost || self.live_commands.is_none() {
                controller.error = Some("Messaging connection is unavailable".into());
                None
            } else {
                match preferences::messaging::command(&view.values.messaging, rule) {
                    Ok(message) => Some(message),
                    Err(reason) => {
                        controller.error = Some(reason);
                        None
                    }
                }
            }
        });
        if unlock && let Some(message) = self.custody.request(true, Instant::now()) {
            self.queue(message);
        }
        if let Some(message) = attention_message {
            if let live::UiMsg::SetAttention { id, seat, .. } = &message {
                self.settings_attention = Some((*id, *seat, true));
            }
            self.queue(message);
        }
        if let Some(request) = knowledge
            && let Err(reason) = request.and_then(|r| self.knowledge_request(r))
            && let Some(LocalTab::Settings { controller, .. }) = &mut self.local_tab
        {
            controller.error = Some(reason);
        }
        if let Some(request) = plugin_request {
            if let Err(reason) = request.and_then(|request| self.plugin_request(request))
                && let Some(LocalTab::Settings { controller, .. }) = &mut self.local_tab
            {
                controller.error = Some(reason);
            }
        } else if read_plugins {
            let _ = self.plugin_request(bbt_proto::gui::PluginRequest::List);
        }
        if pointer_drag {
            if let Some(settings_controller::Patch::Rim(rim)) = patch {
                self.rim_preview = Some(rim);
                let retained = self.local_page_layout.take();
                self.apply_preferences();
                self.local_page_layout = retained;
            }
            self.request_redraw();
            return;
        }
        for patch in patch.into_iter().chain(extra_patches) {
            if let Err(reason) = self.validate_role_edit(&patch) {
                if let Some(LocalTab::Settings { controller, .. }) = &mut self.local_tab {
                    controller.error = Some(reason);
                }
                continue;
            }
            match self.preferences.edit(patch) {
                Ok(request) => match &self.preferences_io {
                    Some(io) => {
                        if let Err(reason) = io.submit(request) {
                            self.preferences.refused(reason);
                        }
                    }
                    None => self
                        .preferences
                        .refused("Settings persistence is unavailable"),
                },
                Err(reason) => self.preferences.refused(reason),
            }
            self.apply_preferences();
        }
        self.sync_text_ime();
        if !pointer_drag {
            self.local_page_layout = None;
        }
        self.request_redraw();
    }
    fn settings_key(&mut self, key: SettingsKey) {
        use settings_controller::{Action, Focus};
        let action = match key {
            SettingsKey::Commit => Action::Commit,
            SettingsKey::Cancel => {
                if matches!(&self.local_tab, Some(LocalTab::Settings { controller, .. }) if controller.can_cancel())
                {
                    Action::Cancel
                } else {
                    self.close_local_tab();
                    return;
                }
            }
            SettingsKey::Reload => {
                self.role_settings.retry();
                let request = self.preferences.reload();
                if let Some(io) = &self.preferences_io
                    && let Err(reason) = io.submit(request)
                {
                    self.preferences.refused(reason);
                }
                self.request_redraw();
                return;
            }
            SettingsKey::Edit(edit) => Action::Search(edit),
            SettingsKey::Next(back) => {
                if let (Some(LocalTab::Settings { controller, .. }), Some(regions)) = (
                    &self.local_tab,
                    self.local_page_layout
                        .as_ref()
                        .and_then(|p| p.settings.as_ref()),
                ) {
                    let mut order = vec![Focus::Search, Focus::Navigation];
                    order.extend(regions.fields().into_iter().map(Focus::Control));
                    let at = order
                        .iter()
                        .position(|f| *f == controller.focus)
                        .unwrap_or(if back { 0 } else { order.len() - 1 });
                    Action::Focus(
                        order[(at + if back { order.len() - 1 } else { 1 }) % order.len()].clone(),
                    )
                } else {
                    Action::NextFocus(back)
                }
            }
            SettingsKey::Nudge(n) => {
                if matches!(&self.local_tab,Some(LocalTab::Settings {controller,..}) if controller.focus==Focus::None)
                {
                    self.local_scroll(n as f32 * 28.);
                    return;
                }
                Action::Nudge(n)
            }
            SettingsKey::Activate => {
                let Some(LocalTab::Settings { controller, .. }) = &self.local_tab else {
                    return;
                };
                let Focus::Control(field) = &controller.focus else {
                    return;
                };
                Action::Toggle(field.clone())
            }
        };
        self.settings_action(action);
    }
    fn change_terminal_font(&mut self, delta: i8) {
        let old = self.preferences.preferences.appearance.terminal_font_size;
        let size = (old + f32::from(delta)).clamp(1., 256.);
        if size == old {
            return;
        }
        let result = self
            .preferences
            .edit(settings_controller::Patch::TerminalFontSize(size))
            .and_then(|request| {
                self.preferences_io
                    .as_ref()
                    .ok_or_else(|| "Settings persistence is unavailable".to_owned())?
                    .submit(request)
            });
        if let Err(reason) = result {
            self.preferences.refused(reason.clone());
            self.logger.write(format!("terminal font: {reason}"));
            if let Some(effects) = &mut self.ui_collect {
                effects.push(UiEffect::Refused(reason));
            }
        } else if let Some(effects) = &mut self.ui_collect {
            effects.push(UiEffect::TerminalFont);
        }
        self.apply_preferences();
        self.request_redraw();
    }
    fn apply_preferences(&mut self) {
        self.sync_role_settings();
        if self.launcher.is_some() {
            let mut items =
                launcher_items_for(self.live_state.as_deref(), self.launcher_stage.as_ref());
            configure_machine_items(&mut items, &self.preferences.preferences.machines);
            settings_roles::configure_items(
                &mut items,
                &self.preferences.preferences.role_catalog(),
            );
            settings_destinations::filter(
                &mut items,
                &self.preferences.preferences.disabled_destinations,
                self.live_state
                    .as_ref()
                    .map_or(&[], |model| model.hosts.as_slice()),
            );
            if let Some(launcher) = &mut self.launcher {
                launcher.replace_items(preset_launcher_items(items, self.launcher_preset));
            }
        }
        let system = self.verify.theme.unwrap_or(self.system_theme);
        self.scene
            .set_appearance(&self.effective_preferences(), system);
        self.scene_dirty = true;
        self.rich_theme_changed();
        if let Some(commands) = &self.live_commands {
            let ctx = self.scene.ui_context();
            commands.set_context(preferences::ContextUpdate {
                theme: ctx.theme,
                density: ctx.density,
                snapshot: self.preferences.snapshot(),
            });
        }
        self.local_page_layout = None;
        self.launcher_layout = None;
        self.conversation_layout = None;
        self.sync_notifications();
    }
    fn mute_focused(&mut self) {
        let visible = self.local_tab.is_none()
            && self.launcher.is_none()
            && !self.document.open
            && !self.composer.view.focus
            && !self.reject_focus;
        let message = mute_command(
            self.live_state.as_deref(),
            self.focus.stage.as_ref(),
            &self.pane_bounds,
            visible,
        );
        self.request_mute(message);
    }
    fn fork_seat(&mut self, seat: SeatId) {
        if let Some(message) = fork_seat_command(self.live_state.as_deref(), seat) {
            self.operation_backlog.push_back(message);
            self.flush_operations();
        }
    }
    fn mute_seat(&mut self, seat: SeatId) {
        self.request_mute(mute_seat_command(self.live_state.as_deref(), seat));
    }
    /// Flip a harness seat's automation switch (the bolt beside mute).
    fn toggle_automation(&mut self, seat: SeatId) {
        let Some((generation, on)) = self
            .live_state
            .as_deref()
            .and_then(|model| model.ui.seats.get(&seat))
            .filter(|seat| seat.lifecycle == bbt_ui_model::Lifecycle::Open)
            .map(|seat| (seat.process_generation, seat.automation))
        else {
            return;
        };
        if self.backend_lost || self.closing || self.live_commands.is_none() {
            return;
        }
        let id = bbt_mux::Ulid::new();
        if let Some(effects) = &mut self.ui_collect {
            effects.push(UiEffect::Operation(id));
        }
        self.operation_backlog.push_back(live::UiMsg::SeatControl {
            id,
            seat: bbt_mux::Ulid(seat.0.0),
            generation,
            command: bbt_proto::gui::SeatControl::Automation { on: !on },
        });
        self.flush_operations();
        self.request_redraw();
    }
    fn request_mute(&mut self, message: Option<live::UiMsg>) {
        if self.mute.pending() {
            return;
        }
        if let Some(message) = message {
            self.mute.requested(&message);
            self.composer_notice();
            self.queue(message);
            self.request_redraw();
        }
    }
    fn close_local_tab(&mut self) {
        if matches!(&self.local_tab, Some(LocalTab::Settings { controller, .. }) if controller.editing())
        {
            self.settings_action(settings_controller::Action::Blur);
        }
        if self.rim_preview.take().is_some() {
            self.apply_preferences();
        }
        if let Some(commands) = &self.live_commands {
            commands.observe_knowledge_scoped(false, self.workspace_scope().map_err(Into::into));
        }
        self.local_tab = None;
        self.sync_text_ime();
        self.local_page_layout = None;
        self.logger.write("local tab closed: returning to panes");
        self.request_redraw();
    }
    fn local_scroll(&mut self, delta: f32) {
        let max = self
            .local_page_layout
            .as_ref()
            .map_or(0., |page| page.max_scroll);
        let changed = match &mut self.local_tab {
            Some(LocalTab::Graph(graph)) => graph.scroll_by(delta, max),
            Some(LocalTab::Settings { controller, .. }) => controller.scroll_by(delta, max),
            None => false,
        };
        if changed {
            self.request_redraw();
        }
    }
    fn local_page_command(&mut self, command: PageCommand) {
        let page = self.local_page_layout.as_ref().map_or(0., |p| p.viewport.h);
        match command {
            PageCommand::Close => self.close_local_tab(),
            PageCommand::Up => self.local_scroll(-28.),
            PageCommand::Down => self.local_scroll(28.),
            PageCommand::PageUp => self.local_scroll(-page),
            PageCommand::PageDown => self.local_scroll(page),
            PageCommand::Top => self.local_scroll(-f32::MAX),
            PageCommand::Bottom => self.local_scroll(f32::MAX),
        }
    }
    fn composer_catalog(&mut self) {
        let Some(model) = &self.live_state else {
            return;
        };
        let Some(stage) = &self.focus.stage else {
            return;
        };
        let Some((channel, mut choices)) = messaging::catalog(model, stage) else {
            return;
        };
        if self.composer_scope != stage.swarm {
            if self.composer_scope.is_some() {
                self.composer.view.to.clear();
                if self.composer.view.text.is_empty() && self.composer.view.attach.is_empty() {
                    self.composer.view.to = vec![channel];
                }
            } else if self.composer.view.to.is_empty() {
                self.composer.view.to = vec![channel];
            }
            self.composer_scope = stage.swarm;
            self.task_records
                .select(stage.swarm.expect("catalog has swarm"));
            self.message_history
                .select(stage.swarm.expect("catalog has swarm"));
            self.events_seen = None;
            self.reject = None;
            self.reject_report = None;
            self.reject_focus = false;
            self.task_scroll = 0.;
            self.task_wheel.layout_solved();
        }
        self.conversation_events();
        for (folder, title, kind) in [
            ("channels/", "Channels", "channel"),
            ("groups/", "Groups", "group"),
        ] {
            let items: Vec<_> = self
                .task_records
                .nodes()
                .iter()
                .filter(|n| n.path.starts_with(folder))
                .map(|n| composer::Address {
                    kind: kind.into(),
                    id: n.path.clone(),
                    label: n.path.trim_start_matches(folder).into(),
                    destination: n.path.clone(),
                    ..Default::default()
                })
                .collect();
            if let Some(group) = choices.iter_mut().find(|g| g.title == title) {
                group.items.extend(items);
            } else if !items.is_empty() {
                choices.push(composer::PickGroup {
                    title: title.into(),
                    items,
                });
            }
        }
        self.composer.replace_choices(choices);
        self.composer.replace_attachments(
            self.task_records
                .tasks()
                .iter()
                .map(messaging::task_attachment)
                .chain(self.message_history.artifacts().cloned())
                .collect(),
        );
    }
    fn conversation_events(&mut self) {
        let Some(model) = &self.live_state else {
            return;
        };
        if self
            .events_seen
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, &model.events))
        {
            return;
        }
        if self
            .events_seen
            .as_ref()
            .is_some_and(|old| !matches!(old.state(), bboxy450_term::model::EventLaneState::Active))
            && matches!(
                model.events.state(),
                bboxy450_term::model::EventLaneState::Active
            )
        {
            self.message_history.reconnect();
            self.task_records.refresh();
        }
        for task in self.message_history.observe(&model.events) {
            self.task_records.task_notice(task);
        }
        self.events_seen = Some(model.events.clone());
    }
    fn conversation_reads(&mut self, viewed: bool) {
        if self.closing || self.backend_lost || !self.messaging_scope_ready() {
            return;
        }
        admit_reads(
            self.live_commands.as_deref(),
            &mut self.operation_backlog,
            || {
                let mut reads = Vec::new();
                if viewed && let Some(action) = self.message_history.viewed_all() {
                    reads.push(action.into());
                }
                reads.extend(
                    self.message_history
                        .actions()
                        .into_iter()
                        .map(live::UiMsg::from),
                );
                reads.extend(self.message_history.commands());
                reads
            },
        );
    }
    fn task_reads(&mut self) {
        if self.closing || self.backend_lost {
            return;
        }
        let workspace = self.workspace_scope();
        if self.task_records.bind_workspace(workspace) {
            self.composer
                .view
                .attach
                .retain(|attachment| attachment.kind != "task");
        }
        let messaging_ready = self.messaging_scope_ready();
        admit_reads(
            self.live_commands.as_deref(),
            &mut self.operation_backlog,
            || self.task_records.commands_with_messaging(messaging_ready),
        );
    }
    fn messaging_scope_ready(&self) -> bool {
        // Empty swarms exist in window state before their first seat is
        // registered. Keep their read intents pending until the backend owns
        // that scope; selecting one must not manufacture transport errors.
        self.composer_scope.is_some_and(|scope| {
            self.live_state
                .as_ref()
                .is_some_and(|model| model.ui.seats.values().any(|seat| seat.swarm == scope))
        })
    }
    fn blur_reject(&mut self) {
        self.reject_focus = false;
        if let Some((_, reject)) = &mut self.reject {
            reject.focus(false);
        }
    }
    fn refresh_conversation(&mut self) {
        if let Some(scope) = self.composer_scope {
            let _ = self
                .chat_scroll
                .bind(scope, self.message_history.selected());
        }
        let Some(model) = self.live_state.as_deref() else {
            return;
        };
        self.conversation.entries = self.message_history.entries(
            model,
            self.composer_client.groups(),
            self.task_records.nodes(),
        );
        if let Some(swarm) = self.live_state.as_ref().and_then(|m| {
            m.ui.window
                .sidebar
                .swarms
                .iter()
                .find(|s| Some(s.id) == self.composer_scope)
        }) {
            self.conversation
                .entries
                .extend(swarm.stream.iter().filter_map(|item| {
                    if let bbt_ui_model::StreamItem::Presence { text, time, .. } = item {
                        Some(bbt_ui::modules::stream_dock::Entry::Message {
                            data: Box::new(bbt_ui::modules::stream_dock::Message {
                                text: text.clone(),
                                time: time.clone(),
                                presence: true,
                                kind: Some("presence".into()),
                                ..Default::default()
                            }),
                            show_channel: None,
                        })
                    } else {
                        None
                    }
                }));
            self.conversation
                .entries
                .extend(self.scene.restart_lines(swarm.id).map(|text| {
                    bbt_ui::modules::stream_dock::Entry::Message {
                        data: Box::new(bbt_ui::modules::stream_dock::Message {
                            text: text.into(),
                            presence: true,
                            kind: Some("presence".into()),
                            ..Default::default()
                        }),
                        show_channel: None,
                    }
                }));
        }
        self.task_stream.entries = self
            .task_records
            .entries(model, self.reject.as_ref().map(|(id, r)| (*id, &r.view)));
        if let Some((id, editor)) = &self.reject
            && !self.task_stream.entries.iter().any(|entry| matches!(entry, bbt_ui::modules::stream_dock::Entry::Report {id: actual,..} if actual == &id.to_string()))
            && let Some(snapshot) = &self.reject_report {
            let mut report = snapshot.clone();
            if let Some(card) = self.task_records.task(*id) { report.status = card.status.clone(); report.task = card.title.clone(); }
            let mut reason = editor.view.clone();
            if reason.notice.is_none() { reason.notice = Some(composer::Notice {kind:"refused".into(),text:"Previous report · refreshing · reason kept".into()}); }
            report.reject = Some(reason);
            self.task_stream.entries.push(bbt_ui::modules::stream_dock::Entry::Report {id:id.to_string(),data:report,review:false});
        }
        self.scene.set_tasks(
            self.task_records
                .tasks()
                .iter()
                .filter_map(|card| {
                    let seat = messaging::assignee_seat(card.assignee.as_deref()?)?;
                    let (row, exit) = messaging::task_row(card);
                    Some((seat, card.id.to_string(), row, exit))
                })
                .collect(),
        );
        let unread = model
            .ui
            .seats
            .iter()
            .filter(|(_, seat)| Some(seat.swarm) == self.composer_scope)
            .map(|(id, _)| (*id, self.message_history.seat_unread(&id.to_string())))
            .collect();
        self.scene.set_unread(&unread);
        self.append_close_notices();
        self.project_chat_feed();
        self.schedule_chat_notice_expiry();
        self.sync_task_panel();
        if !self.conversation_cache_matches(self.solved_size) {
            self.conversation_layout = None;
        }
    }
    fn task_action(&mut self, action: bbt_ui::modules::stream_dock::Action) {
        use bbt_ui::modules::stream_dock::Action;
        let parse = |id: &str| id.parse::<bbt_mux::Ulid>().ok();
        match action {
            Action::RefreshTasks => self.task_records.refresh_tasks_now(),
            Action::OpenRecord(target) => self.open_document(target),
            Action::Task(id) => self.open_document(id),
            Action::Seat(id) => self.navigate_to(&format!("seat:{id}")),
            Action::Delegate(id) => {
                if let Some(task) = parse(&id).and_then(|id| self.task_records.task(id)) {
                    let attachment = messaging::task_attachment(task);
                    self.blur_reject();
                    self.composer_command(ComposeCommand::Delegate(attachment));
                }
            }
            Action::Accept(id) => {
                if let Some(id) = parse(&id) {
                    self.review_task(id, None);
                }
            }
            Action::Reject(id) => {
                if let Some(id) = parse(&id) {
                    let snapshot = self
                        .task_records
                        .task(id)
                        .zip(self.task_records.doc(id))
                        .and_then(|(card, doc)| messaging::task_report(card, doc).ok().flatten());
                    if let Some(snapshot) = snapshot {
                        self.composer.handle(ComposeCommand::Blur);
                        if self.reject.as_ref().is_none_or(|(old, _)| *old != id) {
                            self.reject = Some((id, composer::RejectController::default()));
                        }
                        self.reject_report = Some(snapshot);
                        if let Some((_, reject)) = &mut self.reject {
                            reject.focus(true);
                        }
                        self.reject_focus = true;
                    } else {
                        self.task_records.detail(id);
                        self.task_records.issue = Some("Report is refreshing".into());
                    }
                }
            }
            Action::CancelReject(_) => {
                self.reject = None;
                self.reject_report = None;
                self.reject_focus = false;
            }
            Action::SubmitReject(id) => {
                if let Some(id) = parse(&id)
                    && let Some((actual, reason)) = &mut self.reject
                    && *actual == id
                {
                    match reason.submission() {
                        Ok(reason) => self.review_task(id, Some(reason)),
                        Err(reason) => self.reject.as_mut().unwrap().1.refused(reason),
                    }
                }
            }
            Action::RejectInput(id) => {
                if let Some(id) = parse(&id)
                    && let Some((actual, reason)) = &mut self.reject
                    && *actual == id
                {
                    self.composer.handle(ComposeCommand::Blur);
                    self.reject_focus = true;
                    reason.focus(true);
                    if let Some(layout) = &self.conversation_layout
                        && let Some(at) = self.scene.reject_index(
                            layout,
                            &id.to_string(),
                            &reason.view.reason,
                            self.pointer,
                        )
                    {
                        reason.handle(EditCommand::SetCaret {
                            at,
                            extend: self.modifiers.shift_key(),
                        });
                    }
                    self.composer_dragging = true;
                }
            }
            Action::Channel(name) => {
                self.message_history.channel(&if name == "all" {
                    name
                } else {
                    format!("channels/{}", name.trim_start_matches("channels/"))
                });
                self.conversation_reads(true);
            }
        }
        self.task_reads();
        self.refresh_conversation();
        self.sync_text_ime();
        self.request_redraw();
    }
    fn review_task(&mut self, id: bbt_mux::Ulid, reason: Option<String>) {
        if self.backend_lost || self.closing || self.live_commands.is_none() {
            self.task_records.issue = Some("backend_unavailable".into());
            if let Some((actual, editor)) = &mut self.reject
                && *actual == id
            {
                editor.refused("backend_unavailable");
            }
            return;
        }
        match self.task_records.review(id, reason) {
            Ok(command) => self.operation_backlog.push_back(command),
            Err(reason) => {
                self.task_records.issue = Some(reason.into());
                if let Some((actual, edit)) = &mut self.reject
                    && *actual == id
                {
                    edit.refused(reason);
                }
            }
        }
    }
    fn composer_notice(&mut self) {
        if let Some(notice) = &self.mute.notice {
            self.composer.view.notice = Some(notice.clone());
            return;
        }
        self.composer.view.notice = match &self.composer_client.status {
            messaging::Status::Idle => self.mute.notice.clone(),
            messaging::Status::Pending => Some(composer::Notice {
                kind: "pending".into(),
                text: "sending".into(),
            }),
            // The posted message is the success acknowledgement. Keep storage
            // receipts in the control plane, rather than above the next draft.
            messaging::Status::Stored { .. } => None,
            messaging::Status::Held(reason) => Some(composer::Notice {
                kind: "held".into(),
                text: reason.clone(),
            }),
            messaging::Status::Refused(reason) => Some(composer::Notice {
                kind: "refused".into(),
                text: reason.clone(),
            }),
            messaging::Status::Unknown(reason) => Some(composer::Notice {
                kind: "refused".into(),
                text: format!("outcome unknown · Send retries the same operation · {reason}"),
            }),
            messaging::Status::Partial { stored, reason } => Some(composer::Notice {
                kind: "refused".into(),
                text: format!("{stored} stored · {reason}"),
            }),
        };
    }
    fn composer_paste(&mut self) {
        if !self.composer.view.focus
            || self.document.open
            || self.launcher.is_some()
            || self.reject_focus
        {
            return;
        }
        match self.clipboard_content() {
            Ok(Some(content)) => self.composer_paste_content(content),
            Ok(None) => {}
            Err(error) => self.composer_paste_failed(error.to_string()),
        }
    }
    fn composer_paste_content(&mut self, content: bboxy450_term_desktop::ClipboardContent) {
        use bboxy450_term_desktop::ClipboardContent;
        match content {
            ClipboardContent::Text(text) => {
                self.composer_command(ComposeCommand::Edit(EditCommand::Insert(text)))
            }
            ClipboardContent::Image { bytes, format } => {
                if let Err(error) = self.composer_start_image_paste(
                    bboxy450_term::composer_images::Source::Clipboard { bytes, format },
                ) {
                    self.composer_paste_failed(error);
                }
            }
        }
    }
    fn composer_start_image_paste(
        &mut self,
        source: bboxy450_term::composer_images::Source,
    ) -> Result<String, String> {
        if !self.composer.view.focus
            || self.composer.view.field != ComposeField::Body
            || self.composer.view.attach_pick.is_some()
            || self.document.open
            || self.launcher.is_some()
            || self.reject_focus
            || self.app_overlays.open()
        {
            return Err("image_paste_requires_focused_composer_body".into());
        }
        let id = bbt_mux::Ulid::new().to_string();
        match self
            .composer
            .handle(ComposeCommand::Attach(composer::Attachment {
                kind: "image".into(),
                id: id.clone(),
                ..Default::default()
            })) {
            ComposeOutcome::Changed => {}
            ComposeOutcome::Refused(reason) => return Err(reason.into()),
            _ => return Err("image_paste_not_admitted".into()),
        }
        self.composer_images.reconcile(
            &self.composer.view.attach,
            &self.composer_client.protected_image_paths(),
        );
        self.composer_notice();
        self.request_redraw();
        let proxy = self.proxy.clone();
        let pending = id.clone();
        drop(bbt_rt::handle().spawn_blocking(move || {
            let result = bboxy450_term::composer_images::OwnedImage::from_source(source);
            let _ = proxy.send_event(UiEvent::ComposerImageReady {
                id: pending,
                result,
            });
        }));
        Ok(id)
    }
    fn composer_image_ready(
        &mut self,
        id: String,
        result: Result<bboxy450_term::composer_images::OwnedImage, String>,
    ) {
        let mut failure = None;
        match result {
            Ok(image) => {
                if let Some(path) =
                    self.composer_images
                        .ready(&id, image, &self.composer.view.attach)
                {
                    self.composer
                        .handle(ComposeCommand::ImageReady { id, path });
                }
            }
            Err(error) => {
                if let Some(index) = self
                    .composer
                    .view
                    .attach
                    .iter()
                    .position(|a| a.kind == "image" && a.id == id)
                {
                    self.composer
                        .handle(ComposeCommand::RemoveAttachment(index));
                    failure = Some(error);
                }
            }
        }
        self.composer_images.reconcile(
            &self.composer.view.attach,
            &self.composer_client.protected_image_paths(),
        );
        if let Some(error) = failure {
            self.composer_paste_failed(error);
        } else {
            self.composer_notice();
            self.request_redraw();
        }
    }
    fn composer_paste_failed(&mut self, error: String) {
        // A local draft failure must not replace Unknown/Pending and strand its retry operation.
        let pending = self.composer_client.has_pending();
        if !pending {
            self.composer_client.refused(error.clone());
        }
        self.composer_notice();
        if pending {
            let notice = self
                .composer
                .view
                .notice
                .get_or_insert_with(|| composer::Notice {
                    kind: "refused".into(),
                    text: String::new(),
                });
            notice.text.push_str(&format!(" · image paste: {error}"));
        }
        self.request_redraw();
    }
    fn composer_command(&mut self, command: ComposeCommand) {
        if !self.mute.pending() {
            self.mute.notice = None;
        }

        if self.reject_focus {
            if let Some((_, reason)) = &mut self.reject {
                match command {
                    ComposeCommand::Edit(EditCommand::Insert(text) | EditCommand::Commit(text))
                        if text.contains(['\n', '\r']) => {}
                    ComposeCommand::Edit(edit) => {
                        reason.handle(edit);
                    }
                    ComposeCommand::Escape => {
                        if reason.composing() {
                            reason.handle(EditCommand::CancelPreedit);
                        } else {
                            self.blur_reject();
                        }
                    }
                    ComposeCommand::Focus(field) => {
                        self.blur_reject();
                        self.composer.handle(ComposeCommand::Focus(field));
                    }
                    _ => {}
                }
            }
            self.refresh_conversation();
            self.sync_text_ime();
            self.request_redraw();
            return;
        }
        if matches!(command, ComposeCommand::Focus(ComposeField::Address)) {
            self.composer_catalog();
        }
        if matches!(command, ComposeCommand::Send)
            && !self.composer.composing()
            && matches!(self.composer_client.status, messaging::Status::Unknown(_))
        {
            if !self.backend_lost
                && self.live_commands.is_some()
                && self.operation_backlog.is_empty()
            {
                self.operation_backlog.extend(self.composer_client.retry());
                self.composer_client.retry_admitted();
            }
        } else {
            match self.composer.handle(command) {
                ComposeOutcome::Submit(draft) => {
                    if !self.composer_images.validate(&draft.attach) {
                        self.composer_client.refused("image_attachment_not_owned");
                    } else if self.live_commands.is_none() || self.closing || self.backend_lost {
                        self.composer_client.refused("backend_unavailable");
                    } else {
                        let prepared =
                            match self.live_state.as_deref().zip(self.focus.stage.as_ref()) {
                                Some((model, stage)) => {
                                    self.composer_client.prepare_for(model, stage, draft)
                                }
                                None => Err("swarm_required"),
                            };
                        match prepared {
                            Ok(batch) => {
                                self.admit_composer(batch);
                            }
                            Err(reason) => self.composer_client.refused(reason),
                        }
                    }
                }
                ComposeOutcome::Refused(reason) => self.composer_client.refused(reason),
                _ => {}
            }
        }
        self.composer_images.reconcile(
            &self.composer.view.attach,
            &self.composer_client.protected_image_paths(),
        );
        self.composer_notice();
        self.sync_text_ime();
        self.request_redraw();
    }
    /// Native sends and the UI relay admit the same prepared composer batch.
    fn admit_composer(&mut self, batch: messaging::Batch) -> Vec<bbt_mux::Ulid> {
        self.chat_scroll.follow_latest();
        let commands = self.composer_client.admitted(batch);
        let ids: Vec<_> = commands
            .iter()
            .filter_map(|command| match command {
                live::UiMsg::Messaging { id, .. } => Some(*id),
                _ => None,
            })
            .collect();
        self.message_history.watch_sends(&ids);
        self.operation_backlog.extend(commands);
        ids
    }

    fn compose_ui(&mut self, request: bbt_proto::gui::UiCompose) -> Result<(), String> {
        if self.live_commands.is_none() || self.closing || self.backend_lost {
            return Err("backend_unavailable".into());
        }
        if self.document.open || self.launcher.is_some() {
            return Err("composer_not_visible: close the document or launcher first".into());
        }
        if self.scene.sidebar_sections_closed.contains("panels/Chat") {
            self.toggle_sidebar_section("panels/Chat");
        }
        let (model, stage) = self
            .live_state
            .as_deref()
            .zip(self.focus.stage.as_ref())
            .ok_or("swarm_required")?;
        let draft = messaging::ui_compose_draft(model, stage, &request)?;
        let label = draft.to[0].label.clone();
        let mut controller = ComposeController::new(composer::Composer {
            to: draft.to.clone(),
            text: draft.text.clone(),
            kind: draft.kind.clone(),
            focus: true,
            ..Default::default()
        });
        let ComposeOutcome::Submit(draft) = controller.handle(ComposeCommand::Send) else {
            return Err("composer_submission_refused".into());
        };
        // In particular, a role over 32 refuses here before draft, queue or group changes.
        let batch = self.composer_client.prepare_for(model, stage, draft)?;
        self.composer_catalog();
        self.composer = controller;
        self.composer_images.reconcile(
            &self.composer.view.attach,
            &self.composer_client.protected_image_paths(),
        );
        self.message_history.channel("all");
        if let Some(scope) = self.composer_scope {
            let _ = self.chat_scroll.bind(scope, "all");
        }
        let messages = self.admit_composer(batch);
        self.conversation_reads(false);
        self.composer_notice();
        self.ui_collect
            .as_mut()
            .expect("UI command collection")
            .push(UiEffect::Compose(bbt_proto::gui::UiComposed {
                to: request.to,
                text: request.text,
                messages,
                label,
                rect: [0.; 4],
            }));
        Ok(())
    }

    fn composed_entry(&self, sent: &bbt_proto::gui::UiComposed) -> Option<usize> {
        let ids: Vec<_> = sent.messages.iter().map(ToString::to_string).collect();
        self.conversation.entries.iter().position(|entry| {
            matches!(entry, bbt_ui::modules::stream_dock::Entry::Message {data, ..}
                if data.message_ids == ids && data.text == sent.text
                    && (!matches!(sent.to, bbt_proto::gui::UiComposeTarget::Role(_))
                        || data.to_label.as_deref() == Some(format!("{} · {} recipients", sent.label, ids.len()).as_str())))
        })
    }

    fn composed_frame(
        &self,
        sent: &bbt_proto::gui::UiComposed,
    ) -> Option<bbt_proto::gui::UiComposed> {
        fn named<'a>(
            layout: &'a bbt_ui::components::Layout,
            name: &str,
        ) -> Option<&'a bbt_ui::components::Layout> {
            if matches!(&layout.kind, bbt_ui::components::LayoutKind::Named(key) if key == name) {
                return Some(layout);
            }
            layout.children.iter().find_map(|child| named(child, name))
        }
        let index = self.composed_entry(sent)?;
        let layout = &self.conversation_layout.as_ref()?.layout;
        let viewport = named(layout, "conversation/rows")?.rect;
        let row = named(layout, &format!("e{index}"))?.rect;
        let (x, y) = (row.x.max(viewport.x), row.y.max(viewport.y));
        let (w, h) = (
            (row.right().min(viewport.right()) - x).max(0.),
            (row.bottom().min(viewport.bottom()) - y).max(0.),
        );
        if w <= 0. || h <= 0. {
            return None;
        }
        let mut receipt = sent.clone();
        receipt.rect = [x, y, w, h];
        Some(receipt)
    }
    fn composer_move(&mut self, vertical: Option<bool>, end: Option<bool>, extend: bool) {
        if self.reject_focus {
            if let Some(end) = end {
                self.composer_command(ComposeCommand::Edit(EditCommand::Move {
                    motion: if end {
                        bbt_ui::text_edit::Motion::End
                    } else {
                        bbt_ui::text_edit::Motion::Start
                    },
                    extend,
                }));
            }
            return;
        }
        if self.composer.view.attach_pick.is_some() {
            if let Some(end) = end {
                self.composer_command(ComposeCommand::Edit(EditCommand::Move {
                    motion: if end {
                        bbt_ui::text_edit::Motion::End
                    } else {
                        bbt_ui::text_edit::Motion::Start
                    },
                    extend,
                }));
            }
            return;
        }
        if self.composer.composing() {
            return;
        }
        let Some(layout) = &self.conversation_layout else {
            return;
        };
        let caret = self
            .composer
            .view
            .edit
            .as_ref()
            .and_then(|e| e.caret)
            .unwrap_or(self.composer.view.text.encode_utf16().count());
        let mut at = self
            .scene
            .conversation_position(layout, &self.composer.view.text, caret);
        if let Some(backwards) = vertical {
            at[1] += if backwards { -1. } else { 1. }
                * (STYLE.r#type.caption as f32 * 1.45 * 64.).floor()
                / 64.;
        }
        if let Some(end) = end {
            at[0] = if end { 1_000_000. } else { -1_000_000. };
        }
        let index = self
            .scene
            .conversation_index(layout, &self.composer.view.text, at);
        self.composer_command(ComposeCommand::Edit(EditCommand::SetCaret {
            at: index,
            extend,
        }));
    }
    fn flush_operations(&mut self) {
        if self.backend_lost || self.closing || self.live_commands.is_none() {
            return;
        }
        while self
            .pending_commands
            .iter()
            .filter(|m| is_operation(m))
            .count()
            < PENDING_OPERATIONS
        {
            let Some(message) = self.operation_backlog.pop_front() else {
                break;
            };
            queue_pending(&mut self.pending_commands, message).expect("reserved operation slot");
        }
    }
    fn open_launcher(&mut self) {
        self.launcher_scroll = 0.;
        self.launcher_reveal = true;
        self.launch_directory_pending = None;
        self.launch_directory_error = None;
        if self.launcher.is_none() {
            self.launcher_parent = if self.reject_focus {
                self.reject.as_ref().map(|(id, _)| TextFocus::Reject(*id))
            } else {
                self.composer
                    .view
                    .focus
                    .then_some(TextFocus::Composer(self.composer.view.field))
            };
        }
        self.launcher_preset = None;
        self.launcher_stage = self.focus.stage.clone();
        self.blur_reject();
        self.composer.handle(ComposeCommand::Blur);
        self.composer_dragging = false;
        let used = self
            .pending_commands
            .iter()
            .filter(|m| m.is_spawn())
            .count();
        self.launcher = Some(new_launcher_for(
            self.live_state.as_deref(),
            used,
            self.focus.stage.as_ref(),
        ));
        if let Some(launcher) = &mut self.launcher {
            configure_machine_items(
                &mut launcher.launcher.items,
                &self.preferences.preferences.machines,
            );
            settings_roles::configure_items(
                &mut launcher.launcher.items,
                &self.preferences.preferences.role_catalog(),
            );
            settings_destinations::filter(
                &mut launcher.launcher.items,
                &self.preferences.preferences.disabled_destinations,
                self.live_state
                    .as_ref()
                    .map_or(&[], |model| model.hosts.as_slice()),
            );
        }
        self.launcher_layout = None;
        if let Some(window) = &self.window {
            window.set_ime_allowed(true);
        }
        self.query_dragging = false;
        self.logger.write("launcher open");
        self.request_redraw();
    }
    fn split_launcher(&mut self, side: bbt_proto::seat_state::Side) {
        if self.focus.stage.as_ref().and_then(|s| s.focused).is_none() {
            return;
        }
        self.open_launcher();
        self.launcher_preset = Some(side);
        if let Some(controller) = &mut self.launcher {
            controller.launcher.items =
                preset_launcher_items(std::mem::take(&mut controller.launcher.items), Some(side));
            controller.launcher.placeholder = if side == bbt_proto::seat_state::Side::Right {
                "Split right · pick a harness"
            } else {
                "Split down · pick a harness"
            }
            .into();
            controller.launcher.actions = vec![
                ("Split".into(), "↵".into()),
                ("Parameters".into(), "→".into()),
                ("New tab instead".into(), "⌥↵".into()),
            ];
        }
    }
    fn close_launcher(&mut self) {
        self.launch_directory_pending = None;
        self.launch_directory_error = None;
        self.launcher = None;
        self.launcher_layout = None;
        self.query_dragging = false;
        match self.launcher_parent.take() {
            Some(TextFocus::Composer(field)) => {
                self.composer.handle(ComposeCommand::Focus(field));
            }
            Some(TextFocus::Reject(id)) => {
                if let Some((actual, reason)) = &mut self.reject
                    && *actual == id
                {
                    reason.focus(true);
                    self.reject_focus = true;
                }
            }
            None => {}
        }
        self.sync_text_ime();
        self.request_redraw();
    }
    fn launcher_command(&mut self, command: LauncherCommand) {
        if !matches!(
            command,
            LauncherCommand::Hover(_)
                | LauncherCommand::SetCaret { .. }
                | LauncherCommand::MoveCaret { .. }
        ) {
            self.launch_directory_pending = None;
        }
        let Some(launcher) = &mut self.launcher else {
            return;
        };
        let pointer_edit = matches!(
            command,
            LauncherCommand::SetCaret { .. } | LauncherCommand::Hover(_)
        );
        self.launcher_reveal = !pointer_edit;
        // Hover changes selection only; repeated motion must not re-filter rows,
        // clone query text, or resolve the unchanged launch preview.
        // Origin: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
        if let LauncherCommand::Hover(index) = &command
            && launcher
                .launcher
                .selected
                .or_else(|| self.launcher_layout.as_ref().map(|layout| layout.selected))
                == Some(*index)
        {
            return;
        }
        let old_query = (!pointer_edit).then(|| launcher.launcher.query.clone());
        let outcome = launcher.handle(command);
        if old_query
            .as_ref()
            .is_some_and(|old| *old != launcher.launcher.query)
        {
            self.launch_directory_error = None;
        }
        match outcome {
            LauncherOutcome::Directory { value } => {
                let remote = self
                    .launcher
                    .as_ref()
                    .and_then(|l| l.launcher.params.as_ref())
                    .is_some_and(|p| {
                        p.fields
                            .iter()
                            .any(|f| f.key == bbt_ui_model::FieldKey::Via)
                    });
                if remote {
                    match bbt_ui_model::transport::remote_directory(&value) {
                        Ok(_) => {
                            self.launch_directory_error = None;
                            self.launcher.as_mut().unwrap().accept_directory(value);
                        }
                        Err(reason) => self.launch_directory_error = Some(reason),
                    }
                    self.update_launcher_runs();
                    self.launcher_layout = None;
                    self.request_redraw();
                    return;
                }
                let token = bbt_mux::Ulid::new();
                self.launch_directory_pending = Some(token);
                if let Some(effects) = &mut self.ui_collect {
                    effects.push(UiEffect::LaunchDirectory(token));
                }
                let proxy = self.proxy.clone();
                let home = std::env::var("HOME").unwrap_or_default();
                bbt_rt::handle().spawn_blocking(move || {
                    let path = if value == "~" {
                        home
                    } else if let Some(tail) = value.strip_prefix("~/") {
                        format!("{home}/{tail}")
                    } else {
                        value.clone()
                    };
                    let valid = bbt_proto::gui::valid_workdir(&path)
                        && std::path::Path::new(&path).is_dir();
                    let _ = proxy.send_event(UiEvent::LaunchDirectoryChecked {
                        token,
                        value,
                        valid,
                    });
                });
            }
            LauncherOutcome::Parameters { id } => {
                let Some((harness, swarm)) = self.configured_launcher_target(&id) else {
                    return;
                };
                let fields = self.launcher_fields(&id, &harness, swarm);
                if let Some(launcher) = &mut self.launcher {
                    launcher.open_parameters(&id, fields);
                }
                self.update_launcher_runs();
                self.launcher_layout = None;
                self.request_redraw();
            }
            LauncherOutcome::LaunchParams { id, modifiers } => {
                let fields = self
                    .launcher
                    .as_ref()
                    .and_then(|l| l.launcher.params.as_ref())
                    .map(|p| p.fields.clone())
                    .unwrap_or_default();
                self.launch_configured(&id, modifiers, Some(fields));
            }
            LauncherOutcome::Close => self.close_launcher(),
            LauncherOutcome::Changed => {
                // Pointer selection changes neither query nor row membership.
                // Retain those hit regions until redraw so a second motion
                // before the frame cannot lose the drag's final position.
                if !pointer_edit {
                    self.launcher_layout = None;
                }
                self.request_redraw();
            }
            LauncherOutcome::Pick { id, modifiers } => {
                if id.starts_with("seat:") || id.starts_with("tab:") || id.starts_with("swarm:") {
                    self.close_launcher();
                    self.navigate_to(&id);
                    return;
                }
                if id == "graph" {
                    self.close_launcher();
                    self.open_movement();
                    return;
                }
                if id == "settings" || id.starts_with("settings:") {
                    self.open_settings(id.strip_prefix("settings:").unwrap_or("Account"));
                    return;
                }
                if self.configured_launcher_target(&id).is_some() {
                    self.launch_configured(&id, modifiers, None);
                    return;
                }
                if let Some(mut message) = spawn_pick(
                    &id,
                    modifiers,
                    self.live_state.as_deref(),
                    self.focus.stage.as_ref(),
                ) && self.live_commands.is_some()
                {
                    if !self
                        .role_settings
                        .applied(&self.preferences.preferences.role_catalog())
                    {
                        self.launch_directory_error = Some(
                            self.role_settings
                                .error
                                .clone()
                                .unwrap_or_else(|| "Role settings are still being applied".into()),
                        );
                        self.request_redraw();
                        return;
                    }
                    if let live::UiMsg::Spawn { role, .. } = &mut message
                        && !id.contains(":as:")
                    {
                        *role = None;
                    }
                    self.logger
                        .write(format!("launcher default spawn requested: id={id}"));
                    self.queue(message);
                    self.close_launcher();
                } else {
                    self.logger.write(format!(
                        "launcher pick not_wired_yet: id={id} modifiers={modifiers:?}"
                    ));
                }
            }
            LauncherOutcome::Local => {}
            other => self.logger.write(format!("launcher outcome: {other:?}")),
        }
        if !pointer_edit {
            self.update_launcher_runs();
        }
    }
    fn update_launcher_runs(&mut self) {
        let transports = bboxy450_term::settings::registry::transports(self.live_state.as_deref());
        if let Some(params) = self
            .launcher
            .as_mut()
            .and_then(|l| l.launcher.params.as_mut())
        {
            if bboxy450_term::spawn_params::refresh_transport_fields(
                &mut params.fields,
                &transports,
            ) {
                params.refresh();
            }
            let home = std::env::var("HOME").unwrap_or_default();
            params.runs = self.launch_directory_error.clone().unwrap_or_else(|| {
                bboxy450_term::spawn_params::Resolved::from_fields(&params.fields, &home)
                    .map_or_else(|error| error, |value| value.runs())
            });
        }
    }
    fn launcher_machine(&self, id: &str) -> Option<(String, String)> {
        if let Some((_, machine)) =
            bboxy450_term::spawn_params::machine_target(id, &self.preferences.preferences.machines)
        {
            return Some((
                machine.clone(),
                self.preferences.preferences.machines[&machine]
                    .connect
                    .clone(),
            ));
        }
        let model = self.live_state.as_deref()?;
        let live::UiMsg::Spawn {
            location: location @ bbt_proto::Where::Ssh { .. },
            ..
        } = spawn_pick(
            id,
            Default::default(),
            Some(model),
            self.launcher_stage.as_ref(),
        )?
        else {
            return None;
        };
        let bbt_proto::Where::Ssh { host: name } = &location else {
            unreachable!()
        };
        let route = model
            .hosts
            .iter()
            .find(|host| host.location == location)
            .and_then(|host| host.address.clone())
            .unwrap_or_else(|| name.clone());
        Some((bboxy450_term::hosts::key(&location), route))
    }
    fn launcher_fields(
        &self,
        id: &str,
        harness: &str,
        swarm: Option<bbt_proto::SwarmId>,
    ) -> Vec<bbt_ui_model::SpawnField> {
        let model = self.live_state.as_deref();
        let row = model.and_then(|m| {
            m.ui.window
                .sidebar
                .swarms
                .iter()
                .find(|s| Some(s.id) == swarm)
        });
        let fields = bboxy450_term::spawn_params::resolve_with_catalog(
            harness,
            &self.preferences.preferences.harnesses,
            &self.preferences.preferences.role_catalog(),
            row,
            model.map_or("/", |m| m.launch_directory.as_str()),
        );
        if let Some((machine, route)) = self.launcher_machine(id) {
            let defaults = self
                .preferences
                .preferences
                .machines
                .get(&machine)
                .cloned()
                .unwrap_or_else(|| bbt_ui::modules::settings::Machine {
                    connect: route,
                    ..Default::default()
                });
            bboxy450_term::spawn_params::with_machine_transports(
                fields,
                &defaults,
                &bboxy450_term::settings::registry::transports(model),
            )
        } else {
            fields
        }
    }
    fn configured_launcher_target(&self, id: &str) -> Option<(String, Option<bbt_proto::SwarmId>)> {
        if let Some((harness, _)) =
            bboxy450_term::spawn_params::machine_target(id, &self.preferences.preferences.machines)
        {
            let (_, swarm, _) = bboxy450_term::launcher::captured_placement(
                id,
                Default::default(),
                self.live_state.as_deref(),
                self.launcher_stage.as_ref(),
            );
            return Some((harness, swarm));
        }
        match spawn_pick(
            id,
            Default::default(),
            self.live_state.as_deref(),
            self.launcher_stage.as_ref(),
        )? {
            live::UiMsg::Spawn {
                harness_kind,
                swarm,
                location: bbt_proto::Where::Local | bbt_proto::Where::Ssh { .. },
                ..
            } => Some((harness_kind, swarm)),
            _ => None,
        }
    }
    fn launch_configured(
        &mut self,
        id: &str,
        mut modifiers: Modifiers,
        fields: Option<Vec<bbt_ui::modules::launcher::SpawnField>>,
    ) {
        if self.live_commands.is_none() || !self.preferences.loaded {
            return;
        }
        self.sync_role_settings();
        if !self
            .role_settings
            .applied(&self.preferences.preferences.role_catalog())
        {
            self.launch_directory_error = Some(
                self.role_settings
                    .error
                    .clone()
                    .unwrap_or_else(|| "Role settings are still being applied".into()),
            );
            self.request_redraw();
            return;
        }
        let Some((harness, swarm)) = self.configured_launcher_target(id) else {
            return;
        };
        let model = self.live_state.as_deref();
        let fields = fields.unwrap_or_else(|| self.launcher_fields(id, &harness, swarm));
        let mut resolved = match bboxy450_term::spawn_params::Resolved::from_fields(
            &fields,
            &std::env::var("HOME").unwrap_or_default(),
        ) {
            Ok(value) => value,
            Err(reason) => {
                self.logger.write(format!("launcher refused: {reason}"));
                return;
            }
        };
        resolved.machine = self.launcher_machine(id).map(|(machine, _)| machine);
        if let Some(side) = self.launcher_preset {
            modifiers.command = !modifiers.alt;
            modifiers.shift = side == bbt_proto::seat_state::Side::Bottom;
        }
        let (_, swarm, placement) = bboxy450_term::launcher::captured_placement(
            id,
            modifiers,
            model,
            self.launcher_stage.as_ref(),
        );
        let op = bbt_mux::Ulid::new();
        let placement = Some(placement);
        let swarm = swarm.unwrap_or_else(|| bbt_proto::SwarmId::from_u128(bbt_mux::Ulid::new().0));
        let spec = bbt_proto::SpawnSpec {
            via: resolved.via.clone(),
            swarm,
            harness_kind: harness.clone(),
            name: None,
            role: resolved.role.clone(),
            cwd: resolved.cwd.clone(),
            location: bbt_proto::Where::Local,
            resume: None,
            placement,
            command: Some(resolved.command.clone()),
            args: resolved.args.clone(),
            env: resolved.env.clone(),
        };
        self.launcher_choices.insert(op, (harness, swarm, resolved));
        self.queue(live::UiMsg::SpawnSpec {
            id: op,
            spec: Box::new(spec),
        });
        self.close_launcher();
    }
    fn remember_launcher_choices(&mut self, state: &bboxy450_term::model::Model) {
        let completed: Vec<_> = self
            .launcher_choices
            .keys()
            .filter_map(|op| {
                state
                    .spawns
                    .get(op)
                    .filter(|s| s.outcome.is_result())
                    .map(|s| {
                        (
                            *op,
                            matches!(s.outcome, bboxy450_term::model::SpawnOutcome::Placed(_)),
                        )
                    })
            })
            .collect();
        for (op, launched) in completed {
            let (harness, swarm, values) =
                self.launcher_choices.remove(&op).expect("captured choice");
            if !launched {
                continue;
            }
            let patch = settings_controller::Patch::HarnessLaunch {
                harness,
                command: values.command.clone(),
                arguments: values.args.clone(),
            };
            let machine_patch =
                values
                    .machine
                    .as_ref()
                    .map(|id| settings_controller::Patch::MachineLaunch {
                        id: id.clone(),
                        machine: values.remember_machine(
                            self.preferences
                                .preferences
                                .machines
                                .get(id)
                                .cloned()
                                .unwrap_or_default(),
                        ),
                    });
            for patch in std::iter::once(patch).chain(machine_patch) {
                match self.preferences.edit(patch) {
                    Ok(request) => {
                        if let Some(io) = &self.preferences_io
                            && let Err(reason) = io.submit(request)
                        {
                            self.preferences.refused(reason);
                        }
                    }
                    Err(reason) => self.preferences.refused(reason),
                }
            }
            let directory = if values.via.is_some() {
                state
                    .ui
                    .window
                    .sidebar
                    .swarms
                    .iter()
                    .find(|row| row.id == swarm)
                    .and_then(|row| row.workdir.clone())
                    .unwrap_or_else(|| state.launch_directory.clone())
            } else {
                values.cwd
            };
            self.queue(live::UiMsg::SwarmLaunchDefaults {
                swarm,
                directory,
                environment: values.env,
            });
        }
    }
    fn focus_action(&mut self, action: FocusAction) {
        self.starting.release_focus();
        if let Some(answer) = self
            .ctl_focus
            .fail("focus_superseded: a newer UI focus action replaced this request")
        {
            self.answer_focus(answer);
        }
        self.focus_action_applied(action);
    }
    fn focus_action_applied(&mut self, action: FocusAction) {
        if self.document.open {
            self.close_document();
        }
        if self.local_tab.is_some() {
            self.close_local_tab();
        }
        self.launcher_parent = None;
        self.blur_reject();
        self.composer.handle(ComposeCommand::Blur);
        self.composer_dragging = false;
        if self.launcher.is_none()
            && let Some(window) = &self.window
        {
            window.set_ime_allowed(false);
        }
        let Some(model) = self.live_state.clone() else {
            return;
        };
        match self
            .focus
            .apply(&model.ui, action, &self.focus_bounds, Instant::now())
        {
            Ok(events) => {
                self.scene_dirty = true;
                self.attention_focus_events(&events, true);
                for event in events {
                    self.logger.write(format!("ui input: {event:?}"));
                }
                self.request_redraw();
                self.sync_notifications();
            }
            Err(error) => self.logger.write(format!("focus refused: {error}")),
        }
        self.sync_text_ime();
    }
    fn attention_focus_events(&mut self, events: &[InputEvent], explicit: bool) {
        let Some(model) = &self.live_state else {
            return;
        };
        let now = self.clock.now();
        let mut landed: BTreeMap<SeatId, Option<FocusSwell>> = BTreeMap::new();
        if explicit && let Some(seat) = self.focus.stage.as_ref().and_then(|stage| stage.focused) {
            landed.insert(seat, None);
        }
        for event in events {
            if let InputEvent::Locate { seat, where_ } = event {
                landed.insert(
                    *seat,
                    Some(FocusSwell {
                        at: now,
                        where_: *where_,
                    }),
                );
            }
        }
        let actions: Vec<_> = landed
            .into_iter()
            .filter_map(|(seat, landed)| {
                let row = model.ui.seats.get(&seat)?;
                Some(live::UiMsg::AttentionFocus {
                    seat,
                    generation: row.process_generation,
                    episode: model.attention_key(seat),
                    landed,
                })
            })
            .collect();
        for action in actions {
            if let live::UiMsg::AttentionFocus {
                seat,
                landed: Some(pulse),
                ..
            } = &action
            {
                self.animation_landing = Some((*seat, *pulse));
            }
            self.queue(action);
        }
    }
    fn recording_active(&self) -> bool {
        #[cfg(debug_assertions)]
        {
            self.notification_recorder.is_some()
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }
    fn notification_foreground_allowed(&self) -> Result<(), String> {
        notification_foreground_admission(
            cfg!(debug_assertions),
            notification_test_account(
                self.test_account,
                self.live_state
                    .as_ref()
                    .and_then(|model| model.identity.as_ref()),
            ),
            self.recording_active(),
            self.window.is_some(),
        )
    }
    fn recording_status(&self) -> serde_json::Value {
        #[cfg(debug_assertions)]
        if let Some(recorder) = &self.notification_recorder {
            // Read the completion fence before the recording; a settled
            // snapshot therefore includes every effect of that plan.
            let (submitted, processed) = self
                .notifications
                .as_ref()
                .map_or((0, 0), |worker| worker.progress());
            return match recorder.snapshot() {
                Ok(mut state) => {
                    state["available"] = serde_json::json!(true);
                    state["plan_revision"] = serde_json::json!(submitted);
                    state["processed_revision"] = serde_json::json!(processed);
                    state["settled"] = serde_json::json!(submitted == processed);
                    state["frontmost"] = serde_json::json!(self.frontmost);
                    state["waiting"]=serde_json::json!(self.live_state.as_ref().map(|model|model.attention.iter().take(64).map(|(seat,attention)|serde_json::json!({"seat":bbt_mux::Ulid(seat.0.0),"muted":attention.muted})).collect::<Vec<_>>()).unwrap_or_default());
                    state["focused"] = serde_json::json!(
                        self.focus
                            .stage
                            .as_ref()
                            .and_then(|stage| stage.focused)
                            .map(|seat| bbt_mux::Ulid(seat.0.0))
                    );
                    bbt_mux::debug::sanitize(state)
                }
                Err(reason) => {
                    serde_json::json!({"backend":"recording","available":false,"reason":reason,"os_presentation":false})
                }
            };
        }
        serde_json::json!({"backend":"not_recording","available":false,
            "reason":"start a debug app with --test-account DIR --notifications record"})
    }
    fn install_recording(&mut self) -> Result<(), String> {
        #[cfg(debug_assertions)]
        {
            let proxy = self.proxy.clone();
            let recorder =
                bboxy450_term::notifications::recording::Recorder::new(Arc::new(move |response| {
                    let _ = proxy.send_event(UiEvent::Notification(response));
                }));
            let proxy = self.proxy.clone();
            self.notifications = Some(
                bboxy450_term::notifications::Worker::start(
                    Box::new(recorder.clone()),
                    Arc::new(move |event| {
                        let _ = proxy.send_event(match event {
                            bboxy450_term::notifications::Event::Ready => {
                                UiEvent::NotificationReady
                            }
                            bboxy450_term::notifications::Event::Error(reason) => {
                                UiEvent::NotificationError(reason)
                            }
                        });
                    }),
                )
                .map_err(|e| e.to_string())?,
            );
            self.notification_recorder = Some(recorder);
            Ok(())
        }
        #[cfg(not(debug_assertions))]
        {
            Err("notification recording needs debug assertions".into())
        }
    }
    fn recording_click(&self, seat: bbt_mux::Ulid) -> Result<(), String> {
        #[cfg(debug_assertions)]
        {
            self.notification_recorder
                .as_ref()
                .ok_or("notification recording is not selected")?
                .activate(&bboxy450_desktop_notifications::NotificationId(
                    seat.to_string(),
                ))
                .map_err(String::from)
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = seat;
            Err("notification recording needs debug assertions".into())
        }
    }
    /// A switched pane lands only after the driver solves an actual frame.
    /// Both native and headless use the same focus owner and cover rules.
    fn focus_layout_ready(&mut self) {
        if let Some(model) = &self.live_state
            && self.local_tab.is_none()
            && !self.document.open
        {
            let events = self.focus.layout_ready(&model.ui, &self.focus_bounds);
            self.attention_focus_events(&events, false);
            for event in events {
                self.logger.write(format!("ui input: {event:?}"));
            }
        }
    }
    fn sync_notifications(&mut self) {
        let policy = self.preferences.notification_policy();
        if let (Some(commands), Some(model)) = (&self.live_commands, &self.live_state) {
            let focused = (self.local_tab.is_none()
                && !self.document.open
                && self.launcher.is_none()
                && !self.app_overlays.open())
            .then(|| self.focus.stage.as_ref().and_then(|stage| stage.focused))
            .flatten();
            commands.desktop_context(bboxy450_term::cockpit::desktop::Context {
                policy: policy.clone(),
                frontmost: self.frontmost,
                focused: focused.map(|id| bbt_mux::Ulid(id.0.0)),
                handled: model
                    .attention_episodes
                    .handled()
                    .into_iter()
                    .map(|(id, key)| (bbt_mux::Ulid(id.0.0), key))
                    .collect(),
            });
        }
        if let (Some(worker), Some(model)) = (&mut self.notifications, &self.live_state) {
            let focused = self.focus.stage.as_ref().and_then(|stage| stage.focused);
            let known = model
                .ui
                .seats
                .keys()
                .map(|seat| bboxy450_desktop_notifications::NotificationId(seat.0.to_string()))
                .collect();
            worker.submit(
                model.notifications(&policy, self.frontmost, focused),
                known,
                policy.enabled,
            );
        }
    }
    /// Native focus events and the private recording probe share every effect.
    fn set_frontmost(&mut self, focused: bool) {
        self.frontmost = focused;
        if !focused {
            self.end_sidebar_resize();
            if self.rim_preview.take().is_some() {
                self.apply_preferences();
            }
            if matches!(self.local_tab, Some(LocalTab::Settings { .. })) {
                self.settings_action(settings_controller::Action::Blur);
            }
        }
        self.update_cursor();
        self.sync_notifications();
    }
    fn notification_clicked(&mut self, id: bboxy450_desktop_notifications::NotificationId) {
        match id.0.parse::<bbt_mux::Ulid>() {
            Ok(id) => {
                if self.recording_active() {
                    if self
                        .notification_ui
                        .as_ref()
                        .is_some_and(|ask| ask.seat == SeatId::from_u128(id.0))
                    {
                        let ask = self
                            .notification_ui
                            .take()
                            .expect("matching recording click");
                        self.begin_focus(ask);
                    }
                    return;
                }
                let seat = SeatId::from_u128(id.0);
                let Some(episode) = self
                    .live_state
                    .as_ref()
                    .and_then(|model| model.attention_key(seat))
                else {
                    self.logger
                        .write("notification click refused: current question unavailable");
                    return;
                };
                self.pending_notification = Some((seat, Instant::now(), Some(episode)));
                self.apply_notification_click();
            }
            Err(_) => self
                .logger
                .write("notification focus refused: invalid seat id"),
        }
    }
    fn desktop_notification_clicked(
        &mut self,
        id: String,
        episode: bboxy450_term::attention::EpisodeKey,
    ) {
        match id.parse::<bbt_mux::Ulid>() {
            Ok(id) => {
                self.pending_notification =
                    Some((SeatId::from_u128(id.0), Instant::now(), Some(episode)));
                self.apply_notification_click();
            }
            Err(_) => self
                .logger
                .write("notification focus refused: invalid seat id"),
        }
    }
    fn apply_notification_click(&mut self) {
        let Some((seat, at, expected)) = self.pending_notification else {
            return;
        };
        match notification_target(
            seat,
            at,
            Instant::now(),
            self.live_state.as_deref(),
            self.window.is_some()
                || self.recording_active()
                || (cfg!(debug_assertions)
                    && notification_test_account(
                        self.test_account,
                        self.live_state
                            .as_ref()
                            .and_then(|model| model.identity.as_ref()),
                    )
                    && std::env::args().any(|arg| arg == "--desktop-fixture")),
            expected,
        ) {
            NotificationTarget::Pending => return,
            NotificationTarget::Refused(reason) => {
                self.pending_notification = None;
                self.logger
                    .write(format!("notification focus refused: {reason}"));
                return;
            }
            NotificationTarget::Ready => {}
        }
        self.pending_notification = None;
        // The same controller used for a sidebar activation owns tab selection
        // and the deferred Locate after the target tab's layout becomes ready.
        self.focus_action(FocusAction::Activate(seat, FocusOrigin::Row));
        if self.focus.stage.as_ref().and_then(|stage| stage.focused) == Some(seat)
            && let Some(window) = &self.window
        {
            window.set_minimized(false);
            window.focus_window();
            self.logger
                .write(format!("notification focused seat {seat}"));
        }
    }
    fn answer_focus(&mut self, answer: bboxy450_term::focus_ack::Answer) {
        if self.ui_focus == Some(answer.id) {
            self.ui_focus = None;
            let result = answer
                .result
                .map_err(|reason| {
                    if reason.starts_with("focus_timeout:") {
                        format!("timeout: {reason}")
                    } else {
                        format!("ui_frame_refused: {reason}")
                    }
                })
                .and_then(|frame| {
                    self.last_ui_frame().and_then(|layout| {
                        if layout.frame_seq >= frame.frame_seq
                            && layout.focused == Some(bbt_mux::Ulid(frame.seat.0.0))
                        {
                            Ok(layout)
                        } else {
                            Err(
                                "ui_frame_refused: no produced layout contains the focused pane"
                                    .into(),
                            )
                        }
                    })
                });
            self.answer_ui(answer.id, result);
            return;
        }
        self.queue(live::UiMsg::Focused {
            id: answer.id,
            result: answer.result,
        });
    }
    fn begin_focus(&mut self, ask: bboxy450_term::focus_ack::Ask) {
        let id = ask.id;
        if let Some(answer) = self.ctl_focus.set(ask) {
            self.answer_focus(answer);
        }
        let proxy = self.proxy.clone();
        let timer = bbt_rt::handle().spawn(async move {
            tokio::time::sleep(bboxy450_term::focus_ack::DEADLINE).await;
            let _ = proxy.send_event(UiEvent::FocusDeadline(id));
        });
        self.ctl_focus.arm(timer.abort_handle());
    }
    fn poll_focus(&mut self) {
        // The headless driver supplies its own submitted/completed counters.
        if self.window.is_some() {
            let completed = self.meter.total_frames();
            self.poll_focus_frame(completed, completed + 1);
        }
    }
    fn poll_focus_frame(&mut self, completed: u64, next_frame: u64) -> bool {
        let Some(model) = self.live_state.as_deref() else {
            return false;
        };
        let effect = self.ctl_focus.poll(
            model,
            self.scene.focused(),
            |seat| self.pane_bounds.iter().any(|(id, _)| *id == seat),
            completed,
        );
        match effect {
            Some(bboxy450_term::focus_ack::Effect::Apply(seat)) => {
                let generation = model.ui.seats[&seat].process_generation;
                self.focus_action_applied(FocusAction::Activate(seat, FocusOrigin::Row));
                if self.focus.stage.as_ref().and_then(|stage| stage.focused) == Some(seat) {
                    self.ctl_focus.applied(next_frame, generation);
                    self.request_redraw();
                    return true;
                } else if let Some(answer) = self
                    .ctl_focus
                    .fail("not_on_screen: focus could not activate the requested pane")
                {
                    self.answer_focus(answer);
                }
            }
            Some(bboxy450_term::focus_ack::Effect::Answer(answer)) => self.answer_focus(answer),
            None => (),
        }
        false
    }
    fn open_browser_pane(&mut self, target: Option<SeatId>, url: String) -> Result<(), String> {
        if !cfg!(all(feature = "browser", target_os = "macos")) {
            return Err("Chromium requires a macOS bundle built with BROWSER=1".into());
        }
        let model = self.live_state.as_ref().ok_or("window not ready")?;
        let stage = self.focus.stage.as_ref().unwrap_or(&model.ui.window.stage);
        let focused = target.or(stage.focused).ok_or("Select the seat that will share this browser")?;
        if target.is_some() && let Some((&pane, _)) = model.browser_panes.iter()
            .find(|(_, pane)| pane.seat.0 == focused.0.0 && pane.host.is_some())
        {
            self.focus_action(FocusAction::Activate(pane, FocusOrigin::Row));
            return Ok(());
        }
        let (seat, generation) = if let Some(pane) = model.browser_panes.get(&focused) {
            (pane.seat, pane.generation)
        } else {
            let seat = model.ui.seats.get(&focused)
                .filter(|_| model.states.get(&focused).is_some_and(|state| matches!(
                    state.process, bbt_proto::seat_state::ProcessStatus::Running { .. }
                )))
                .ok_or("Select a running seat to share its browser")?;
            (bbt_mux::Ulid(focused.0.0), seat.process_generation)
        };
        if self.try_queue(live::UiMsg::BrowserWindow(bbt_proto::gui::BrowserWindow::Open { seat, generation, url })) {
            Ok(())
        } else {
            Err("browser pane control is busy".into())
        }
    }

    /// Open Movement as a seat: a tab in the staged swarm, or the one already open.
    fn open_movement(&mut self) {
        let Some(model) = &self.live_state else {
            return;
        };
        if let Some(pane) = model.movement_panes.keys().next().copied() {
            self.focus_action(FocusAction::Activate(pane, FocusOrigin::Row));
            return;
        }
        let stage = self.focus.stage.as_ref().unwrap_or(&model.ui.window.stage);
        let Some(swarm) = stage
            .swarm
            .or_else(|| model.ui.window.sidebar.swarms.first().map(|s| s.id))
        else {
            return;
        };
        let pane = SeatId::from_u128(bbt_mux::Ulid::new().0);
        let placement = bbt_ui_model::Placement::Tab {
            swarm,
            tab: bbt_ui_model::TabId::from_u128(bbt_mux::Ulid::new().0),
        };
        if self.try_queue(live::UiMsg::OpenMovement { pane, swarm, placement }) {
            self.local_tab = None;
            self.artifact_pending = Some(pane);
        }
    }

    fn movement_under(&self, at: [f32; 2]) -> Option<bbt_ui_model::layout::Rect> {
        let model = self.live_state.as_ref()?;
        self.pane_bounds
            .iter()
            .find(|(id, r)| {
                model.movement_panes.contains_key(id)
                    && at[0] >= r.x
                    && at[0] < r.right()
                    && at[1] >= r.y
                    && at[1] < r.bottom()
            })
            .map(|(_, r)| *r)
    }

    fn movement_paints(&mut self) -> Vec<bbt_ui::components::Paint> {
        let Some(model) = self.live_state.as_ref() else {
            return Vec::new();
        };
        let theme = self.scene.ui_context().theme;
        let mut paints = Vec::new();
        for (id, rect) in &self.pane_bounds {
            if model.movement_panes.contains_key(id) {
                let (draw, max) = self.movement_page.draw(*rect, theme, self.pointer);
                self.movement_max = max;
                paints.push(bbt_ui::components::Paint::Draw(draw));
            }
        }
        paints
    }

    fn close_seat(&mut self, seat: SeatId, id: bbt_mux::Ulid, undo: bool) {
        if self.live_state.as_ref().is_some_and(|m| m.movement_panes.contains_key(&seat)) {
            if !undo {
                self.try_queue(live::UiMsg::CloseMovement { pane: seat });
            }
            return;
        }
        if self.live_state.as_ref().is_some_and(|m| m.artifact_panes.contains_key(&seat)) {
            if !undo
                && self.try_queue(live::UiMsg::CloseArtifact { pane: seat })
                && let Some(effects) = &mut self.ui_collect
            {
                effects.push(UiEffect::ArtifactClosed(seat));
            }
            return;
        }
        if self.live_state.as_ref().is_some_and(|m| m.browser_panes.contains_key(&seat)) {
            if !undo {
                self.queue(live::UiMsg::BrowserWindow(bbt_proto::gui::BrowserWindow::Close {
                    pane: bbt_mux::Ulid(seat.0.0),
                }));
            }
            return;
        }
        if self.closing || self.live_commands.is_none() {
            if let Some(effects) = &mut self.ui_collect {
                effects.push(UiEffect::Refused("ui_not_ready: no command sender".into()));
            }
            return;
        }
        let Some(model) = &self.live_state else {
            return;
        };
        match close_request(&self.scene, model, seat, id, undo, Instant::now()) {
            Ok(message) => self.queue(message),
            Err(reason) => {
                self.logger.write(format!(
                    "{} {seat} refused: {reason}",
                    if undo { "undo close" } else { "close" }
                ));
                if let Some(effects) = &mut self.ui_collect {
                    effects.push(UiEffect::Refused(reason));
                }
            }
        }
    }
    fn undo_latest_close(&mut self) {
        let now = Instant::now();
        if let Some(seat) = self.live_state.as_ref().and_then(|m| m.closes.latest(now)) {
            self.close_seat(seat, bbt_mux::Ulid::new(), true);
        }
    }
    fn close_focused_seat(&mut self) {
        if self.document.open {
            self.close_document();
        } else if self.local_tab.is_some() {
            self.close_local_tab();
        } else if let Some(op) = self.starting.focused() {
            if self.dismiss_starting(op)
                && let Some(effects) = &mut self.ui_collect
            {
                effects.push(UiEffect::StartingDismissed(op));
            }
        } else if let Some(seat) = self.focus.stage.as_ref().and_then(|stage| stage.focused) {
            self.close_launcher();
            self.close_seat(seat, bbt_mux::Ulid::new(), false);
        }
    }
    fn queue(&mut self, message: live::UiMsg) {
        self.try_queue(message);
    }
    /// Local bounded admission only; transport/PTY completion remains asynchronous.
    fn try_queue(&mut self, mut message: live::UiMsg) -> bool {
        if self.closing || self.live_commands.is_none() {
            return false;
        }
        let launch = match self.prepare_starting(&mut message) {
            Ok(launch) => launch,
            Err(reason) => {
                self.logger.write(format!("launch refused: {reason}"));
                if let Some(effects) = &mut self.ui_collect {
                    effects.push(UiEffect::Refused(reason));
                }
                return false;
            }
        };
        let superseding_scroll = match &message {
            live::UiMsg::Input { seat, .. } => Some(*seat),
            live::UiMsg::Scroll { seat, request, .. } if request.op.is_none() => Some(*seat),
            _ => None,
        };
        let effect = self
            .ui_collect
            .as_ref()
            .and_then(|_| UiEffect::from_message(&message, self.live_state.as_deref()));
        let admitted = match queue_pending(&mut self.pending_commands, message) {
            Err(kind) => {
                self.admission_refusals.record(kind);
                self.logger.write(self.admission_refusals.report());
                if let Some(effects) = &mut self.ui_collect {
                    effects.push(UiEffect::Refused("ui_command_queue_full".into()));
                }
                false
            }
            Ok(()) => {
                if let Some(launch) = launch {
                    let op = launch.op;
                    self.admit_starting(launch);
                    let pending = &mut self.pending_commands;
                    self.spawn_gate.capture(op, || {
                        let index = pending
                            .iter()
                            .position(|message| match message {
                                live::UiMsg::Spawn { id, .. }
                                | live::UiMsg::SpawnSpec { id, .. } => *id == op,
                                _ => false,
                            })
                            .expect("newly admitted spawn is still queued");
                        pending.remove(index).expect("admitted queue entry")
                    });
                }
                if superseding_scroll.is_some_and(|seat| self.ui_wait.as_ref().is_some_and(|wait| wait.effects.iter().any(|effect| matches!(effect, UiEffect::Scroll(_, target) if *target == seat)))) {
                    self.cancel_ui("ui_scroll_refused: superseded by admitted input/navigation");
                }
                if let (Some(effect), Some(effects)) = (effect, &mut self.ui_collect) {
                    effects.push(effect);
                }
                true
            }
        };
        self.flush_commands();
        admitted
    }
    fn scroll_pane(&mut self, seat: SeatId, request: ScrollRequest) {
        self.terminal_selection.clear();
        let Some(generation) = self
            .live_state
            .as_ref()
            .and_then(|model| model.ui.seats.get(&seat))
            .map(|seat| seat.process_generation)
        else {
            return;
        };
        self.queue(live::UiMsg::Scroll {
            seat,
            generation,
            request,
        });
    }
    /// Writes the presented frame for an operator capture, cropped to the seat's pane.
    fn capture_for(&self, ask: live::CaptureAsk, scale: f32, frame: bbt_proto::gui::CaptureFrame) {
        let crop = match ask.seat {
            None => None,
            Some(seat) => match self.pane_bounds.iter().find(|(id, _)| *id == seat) {
                Some((_, rect)) => Some(capture::Crop {
                    x: (rect.x * scale).round() as u32,
                    y: (rect.y * scale).round() as u32,
                    width: (rect.w * scale).round() as u32,
                    height: (rect.h * scale).round() as u32,
                }),
                None => {
                    self.answer_capture(
                        ask.id,
                        Err(format!(
                            "not_on_screen: seat {seat} has no pane on screen in frame {}",
                            frame.frame_seq
                        )),
                    );
                    return;
                }
            },
        };
        let Some(sender) = self.live_commands.as_ref().map(|sender| (**sender).clone()) else {
            return;
        };
        let id = ask.id;
        self.gpu
            .as_ref()
            .unwrap()
            .capture(ask.path, crop, self.logger.clone(), move |result| {
                bbt_rt::handle().spawn(async move {
                    let _ = sender
                        .send(live::UiMsg::Captured {
                            id,
                            error: result.err(),
                            frame,
                        })
                        .await;
                });
            });
    }
    /// Answers a capture that cannot wait for a presented frame: the last composed frame
    /// stays in the render target, so it is encoded as `--capture` would; with none, the
    /// reason is the answer.
    fn capture_now(&self, ask: live::CaptureAsk, step: CaptureStep) {
        match step {
            CaptureStep::Refuse(reason) => self.answer_capture(ask.id, Err(reason.into())),
            _ => {
                let scale = self.window.as_ref().map_or(1., |w| w.scale_factor() as f32);
                self.logger.write(format!(
                    "capture {}: no frame presented in time (occluded={}); encoding the last one",
                    ask.id, self.occluded
                ));
                let frame = bbt_proto::gui::CaptureFrame {
                    stale: true,
                    occluded: self.occluded,
                    presented_at_ms: unix_ms(self.last_presented),
                    frame_seq: self.meter.total_frames(),
                    ..Default::default()
                };
                self.capture_for(ask, scale, frame);
            }
        }
    }
    fn answer_capture(&self, id: bbt_mux::Ulid, result: Result<(), String>) {
        if let Some(sender) = &self.live_commands {
            let _ = sender.try_send(live::UiMsg::Captured {
                id,
                error: result.err(),
                frame: Default::default(),
            });
        }
    }
    fn flush_commands(&mut self) {
        if self.closing || self.backend_lost || self.live_commands.is_none() {
            self.command_retry.cancel();
            return;
        }
        // Refill bounded operation batches in this delivery turn. Once Busy,
        // channel capacity, rather than a rendered frame, resumes delivery.
        loop {
            self.flush_operations();
            let sender = self.live_commands.as_ref().unwrap();
            if flush_pending(sender, &mut self.pending_commands, false).is_err() {
                self.command_delivery_lost();
                return;
            }
            if !self.pending_commands.is_empty() {
                let proxy = self.proxy.clone();
                self.command_retry.arm(sender, move |ready| {
                    let _ = proxy.send_event(UiEvent::CommandsReady(ready));
                });
                return;
            }
            if self.operation_backlog.is_empty() {
                self.command_retry.cancel();
                return;
            }
        }
    }
    fn commands_ready(&mut self, ready: command_retry::Ready) {
        let Some(permit) = self.command_retry.accept(ready) else {
            return;
        };
        if self.closing || self.backend_lost || self.live_commands.is_none() {
            return;
        }
        self.flush_operations();
        match permit {
            Ok(permit) => {
                if let Some(message) = self.pending_commands.pop_front() {
                    permit.send(message);
                }
            }
            Err(()) => self.command_delivery_lost(),
        }
        self.flush_commands();
    }
    fn command_delivery_lost(&mut self) {
        self.command_retry.cancel();
        if !self.backend_lost {
            self.backend_lost = true;
            self.scene.backend_lost();
            // A changed backend status is paint work; retained commands aren't.
            self.request_redraw();
        }
    }
    fn watch_panes(&mut self, bounds: &[(SeatId, Rect)], scale: f32) {
        if self.live_commands.is_none() {
            return;
        }
        let Some(model) = &self.live_state else {
            return;
        };
        let (watched, sizes) = pane_controls(
            model,
            bounds,
            &self.watched,
            &self.pane_sizes,
            self.scene.focused(),
            scale,
            self.verify.grid_size.filter(|_| !self.verify.grid_ready),
        );
        if watched != self.watched {
            self.watched = watched.clone();
            self.queue(live::UiMsg::Watched(watched));
        }
        self.pane_sizes
            .retain(|id, _| bounds.iter().any(|(visible, _)| visible == id));
        for (seat, (generation, cols, rows)) in sizes {
            self.pane_sizes.insert(seat, (generation, cols, rows));
            self.queue(live::UiMsg::Resize {
                seat,
                generation,
                cols,
                rows,
            });
        }
    }
    fn request_close(&mut self, event_loop: &ActiveEventLoop) {
        self.close_app(event_loop, false);
    }
    fn request_shutdown(&mut self, event_loop: &ActiveEventLoop) {
        self.close_app(event_loop, true);
    }
    fn close_app(&mut self, event_loop: &ActiveEventLoop, hard: bool) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.command_retry.cancel();
        self.pending_commands.clear();
        self.logger.write(if hard {
            "app hard quit requested; stopping backend owners"
        } else {
            "app close requested; detaching UI"
        });
        if let Some(stall) = &mut self.stall {
            stall.cancel();
            return;
        }
        if let Some(commands) = self.live_commands.take() {
            if hard {
                commands.shutdown();
            } else {
                commands.detach(self.window_last.clone());
            }
        } else {
            event_loop.exit();
        }
        // The IO owner saves/detaches or explicitly stops the backends, then
        // sends BackendStopped. The UI thread never waits on either path.
    }
    fn request_redraw(&self) {
        self.request_redraw_sources(&[stall::DIRECT_REDRAW_SOURCE]);
    }
    fn request_redraw_sources(&self, sources: &[usize]) {
        if sources.iter().any(|source| *source != attention_frames::PULSE_SOURCE) {
            self.normal_redraw.set(true);
        }
        self.wake_counters.borrow_mut().redraw(sources);
        let first = !self.redraw_pending.replace(true);
        if !self.occluded
            && let Some(pacer) = &self.pacer
        {
            pacer.request_frame();
        }
        // A Metal invalidation retains demand and waits for its display tick.
        // Calling winit here used to drain/layout before a drawable existed.
        if self.pacer.as_ref().is_some_and(DisplayLink::is_metal)
            && !sources.contains(&display_link::TICK_SOURCE)
        {
            self.wake_counters.borrow_mut().coalesced(sources);
            return;
        }
        // Paint demand survives a tickless callback. Only a tick, GPU-ready
        // notice or direct window action can request its next delivery. FIFO
        // and inactive CV paths have no future Metal tick to wait for.
        let explicit = sources.iter().any(|source| {
            matches!(
                *source,
                2 | display_link::TICK_SOURCE | stall::DIRECT_REDRAW_SOURCE
            )
        });
        let unpaced = self
            .pacer
            .as_ref()
            .is_some_and(|pacer| pacer.is_fifo() || (!pacer.is_metal() && !self.animate));
        if first || explicit || unpaced {
            self.queue_redraw(sources);
        } else {
            self.wake_counters.borrow_mut().coalesced(sources);
        }
    }
    fn queue_redraw(&self, sources: &[usize]) {
        if self.redraw_queued.replace(true) {
            self.wake_counters.borrow_mut().coalesced(sources);
            return;
        }
        self.wake_counters.borrow_mut().scheduled(sources);
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
    fn schedule_idle_check(&self) {
        let proxy = self.proxy.clone();
        bbt_rt::handle().spawn(async move {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let _ = proxy.send_event(UiEvent::BeginIdle);
        });
    }
    fn show_repository_error(&mut self, error: &str) -> bool {
        if !error.starts_with("repository_unavailable:") {
            return false;
        }
        self.logger.write(error);
        self.error = Some(error.into());
        self.backend_lost = true;
        self.live_commands = None;
        self.scene.backend_lost();
        // Use the existing Settings error surface; keep the window open so a
        // Finder launch cannot turn a repository refusal into a disappearing app.
        self.open_settings("Account");
        if let Some(LocalTab::Settings { controller, .. }) = &mut self.local_tab {
            controller.error = Some(error.into());
        }
        self.request_redraw();
        true
    }
    fn fail(&mut self, error: String, event_loop: &ActiveEventLoop) {
        bbt_rt::error_journal::report(bbt_rt::error_journal::Failure::new(
            "app", "failure", &error,
        ));
        self.logger.write(format!("app error: {error}"));
        self.error = Some(error);
        event_loop.exit();
    }
    fn init(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Singularity")
                        .with_inner_size(LogicalSize::new(1600., 960.))
                        .with_min_inner_size(if self.verify.grid_size.is_some() {
                            LogicalSize::new(1., 1.)
                        } else {
                            LogicalSize::new(800., 600.)
                        })
                        .with_decorations(false),
                )
                .map_err(|e| e.to_string())?,
        );
        if self.verify.idle_probe {
            window.set_window_level(winit::window::WindowLevel::AlwaysOnTop);
            #[cfg(target_os = "macos")]
            {
                let mtm = objc2::MainThreadMarker::new().ok_or("idle probe requires UI owner")?;
                objc2_app_kit::NSApplication::sharedApplication(mtm).activate();
            }
            window.focus_window();
        }
        self.install_desktop_menu();
        if !self.document.open
            && self.text_ime_allowed()
        {
            window.set_ime_allowed(true);
            self.logger.write("debug text field open");
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            #[cfg(target_os = "linux")]
            backends: wgpu::Backends::VULKAN | wgpu::Backends::GL,
            #[cfg(target_os = "macos")]
            backends: wgpu::Backends::METAL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let size = window.inner_size();
        if let Some(monitor) = window.current_monitor() {
            self.maximum_hz = display_link::maximum_hz(&monitor);
            self.meter = HitchMeter::new(self.maximum_hz);
            let max_hz = monitor
                .video_modes()
                .map(|mode| mode.refresh_rate_millihertz())
                .max()
                .unwrap_or(0);
            self.logger.write(format!(
                "panel: {:?}, current={}mHz max_mode={}mHz maximumFramesPerSecond={}",
                monitor.name(),
                monitor.refresh_rate_millihertz().unwrap_or(0),
                max_hz,
                self.maximum_hz
            ));
        }
        let prepared = self.prepared.clone();
        let scale = window.scale_factor() as f32;
        self.system_theme = if window.theme() == Some(winit::window::Theme::Light) {
            Theme::Light
        } else {
            Theme::Dark
        };
        let effects = self.animate;
        let fixture = self.fake || self.animate;
        let bootstrap = if self.smoke {
            let (open, wait) = tokio::sync::oneshot::channel();
            self.smoke_bootstrap = Some(open);
            Some(wait)
        } else {
            None
        };
        bbt_rt::handle().spawn(async move {
            if let Some(wait) = bootstrap {
                let _ = wait.await;
            }
            let result = async {
                let mut gpu = gpu::Gpu::new(instance, surface, [size.width, size.height]).await?;
                let scene = if fixture {
                    scene::Scene::new()
                } else {
                    scene::Scene::live()
                };
                let logical = [size.width as f32 / scale, size.height as f32 / scale];
                let layouts = scene.layout(logical, effects)?;
                gpu.warm(scene.paint(&layouts, logical, None, None), scale)?;
                Ok((gpu, scene))
            }
            .await;
            prepared.publish(result);
        });
        self.window = Some(window);
        self.apply_notification_click();
        if self.smoke {
            // Force an early producer wake before GPU bootstrap. This catches
            // the live-seat startup race in the real native CI probe.
            self.inbox.dirty.paint_source(5).mark();
        }
        Ok(())
    }
    fn install_gpu(&mut self) -> Result<(), String> {
        if let Some(result) = self.prepared.take() {
            let (mut gpu, scene) = result?;
            let mut scene = scene;
            scene.inherit_usage(&mut self.scene);
            self.scene = scene;
            self.apply_preferences();
            let size = self.window.as_ref().unwrap().inner_size();
            gpu.resize(size.width, size.height);
            // Configure before the IO preparer can submit to this queue. wgpu
            // refuses configuration if concurrent submission keeps it nonempty.
            if let Some(sender) = self.render_context.take() {
                let theme = self
                    .preferences
                    .preferences
                    .context(self.verify.theme.unwrap_or(self.system_theme))
                    .theme;
                let _ = sender.send(live::RenderContext {
                    context: gpu.shared_context(),
                    scale: self.window.as_ref().unwrap().scale_factor() as f32,
                    theme,
                });
            }
            self.logger.write(format!(
                "renderer ready: {}, Fifo, frame latency 2, scene seats={}",
                gpu.adapter_name(),
                self.scene.seats.len()
            ));
            self.logger.write(format!(
                "Metal maximumDrawableCount={:?}, configured latency={}",
                gpu.maximum_drawables(),
                gpu.config.desired_maximum_frame_latency
            ));
            #[cfg(target_os = "linux")]
            let display = 0;
            #[cfg(target_os = "macos")]
            let display = self
                .window
                .as_ref()
                .unwrap()
                .current_monitor()
                .map_or(0, |monitor| monitor.native_id());
            let pacer = DisplayLink::new(
                &gpu.surface,
                display,
                self.maximum_hz,
                self.inbox.dirty.source(4),
                self.pacing,
            )?;
            self.logger.write(format!(
                "pacing: {}, requested range={}/{}/{} Hz; initially paused",
                pacer.name(),
                80_f64.min(self.maximum_hz),
                self.maximum_hz,
                self.maximum_hz
            ));
            self.pacer = Some(pacer);
            self.gpu = Some(gpu);
            self.request_redraw();
        }
        Ok(())
    }
    fn drain_runtime_notices(&self) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(1) {
            let message = self.inbox.messages.try_recv();
            let output = self.inbox.output.pop();
            if message.is_none() && output.is_none() {
                break;
            }
            // These runtime notices carry no process handles or socket IO.
            if let Some(UiMsg::Exited { task, status }) = message {
                self.logger
                    .write(format!("task {} exited {:?}", task.id(), status.code));
            }
        }
        // A budgeted drain must make progress even if the producer has stopped.
        // These memory-only queues are not inputs to the visible scene.
        self.inbox.messages.complete_drain();
        self.inbox.output.complete_drain();
    }
    fn drain(&mut self) -> Vec<usize> {
        let _measurement = bbt_rt::diagnostics::span(bbt_rt::diagnostics::Phase::UiDrain);
        if let Some(stall) = &self.stall {
            stall.drain();
        }
        let sources = self.inbox.dirty.drain();
        self.wake_counters.borrow_mut().drained(&sources);
        self.drain_runtime_notices();
        if let Some(sequence) = self.updates.take() {
            self.normal_redraw.set(true);
            self.scene.update(sequence);
            self.last_update = sequence;
        }
        let latest_measurement =
            bbt_rt::diagnostics::span(bbt_rt::diagnostics::Phase::UiLatestTake);
        let state = self.live_updates.take();
        drop(latest_measurement);
        let received_at = bbt_rt::diagnostics::now();
        if let Some(state) = state {
            // The publication can race the preceding dirty-bit snapshot.
            self.normal_redraw.set(true);
            if !self.window_restored
                && state.metadata_initialized
                && let Some(saved) = &state.window_restore
            {
                self.window_restored = true;
                self.window_first_frame = true;
                self.pane_faces = saved.pane_faces.clone();
                self.rich_cursors = saved.rich_cursors.clone();
                self.window_last = Some((**saved).clone());
                if let Some(window) = &self.window {
                    self.restored_size = Some(saved.size);
                    let _ = window.request_inner_size(LogicalSize::new(
                        f64::from(saved.size[0]),
                        f64::from(saved.size[1]),
                    ));
                } else {
                    self.requested_size = Some(saved.size);
                }
            }

            if self.ui_observe {
                self.frame_observations.ingest(&state);
            }
            self.remember_launcher_choices(&state);
            if self.starting.observe(&state) {
                self.starting_changed();
            }
            self.mute.observe(&state);
            if let Some(reply) = &state.custody_reply {
                self.custody.observe(reply, Instant::now());
            }
            let signing_ready = state.identity.as_ref().is_some_and(|identity| {
                matches!(
                    identity.state,
                    bbt_proto::gui::GuiIdentityState::LocalDev
                        | bbt_proto::gui::GuiIdentityState::Certified
                )
            });
            if let Some(message) = self.custody.signing_changed(signing_ready, Instant::now()) {
                self.queue(message);
            }
            self.composer_notice();
            let artifact_refreshed = self.document_binding(&state)
                && self
                    .live_state
                    .as_ref()
                    .is_some_and(|old| old.artifact_epoch != state.artifact_epoch)
                && self.document.artifact_changed();
            if artifact_refreshed {
                self.document_layout = None;
            }
            if let Some(reply) = &state.document_reply
                && self.document.apply(reply)
            {
                self.queue(live::UiMsg::ConsumeDocument { id: reply.id });
                self.logger.write(format!(
                    "document {}: {:?}",
                    self.document.target,
                    reply.response.status()
                ));
                self.document_layout = None;
                self.request_redraw();
            }
            let graph_scope = self
                .focus
                .stage
                .as_ref()
                .unwrap_or(&state.ui.window.stage)
                .swarm
                .and_then(|swarm| state.swarm_scope(swarm).ok());
            if self.graph_scope != graph_scope {
                self.graph_scope = graph_scope;
                if let Some(LocalTab::Graph(graph)) = &mut self.local_tab {
                    graph.checklist = Arc::new(bbt_ui::modules::e2e_checklist::Checklist {
                        promises: graph.checklist.promises.clone(),
                        faults: vec![
                            if graph_scope.is_some() {
                                "Loading workspace records…"
                            } else {
                                "Workspace metadata is pending or unavailable"
                            }
                            .into(),
                        ],
                        ..Default::default()
                    });
                    self.local_page_layout = None;
                }
            }
            if let Some(snapshot) = &state.e2e
                && graph_scope.is_some_and(|scope| state.e2e_scope == Some(scope))
                && !self
                    .live_state
                    .as_ref()
                    .and_then(|old| old.e2e.as_ref())
                    .is_some_and(|old| Arc::ptr_eq(old, snapshot))
                && let Some(LocalTab::Graph(graph)) = &mut self.local_tab
            {
                graph.checklist = snapshot.clone();
                self.local_page_layout = None;
            }
            if let Some(stall) = &mut self.stall {
                stall.model_received_at(&state, received_at);
            }
            self.spawn_results_seen
                .retain(|op, _| state.spawns.contains_key(op));
            let results: Vec<_> = state
                .spawns
                .iter()
                .filter_map(|(&op, request)| {
                    (!request.consumed
                        && request.outcome.is_result()
                        && self.spawn_results_seen.get(&op) != Some(&request.outcome))
                    .then_some((op, request.outcome.clone()))
                })
                .collect();
            let new_browser = self.live_state.as_ref().filter(|old| old.metadata_initialized)
                .and_then(|old| state.browser_panes.iter()
                    .filter(|(seat, pane)| pane.reveal != bbt_mux::Ulid::nil()
                        && old.browser_panes.get(seat).is_none_or(|before| before.reveal != pane.reveal))
                    .max_by_key(|(_, pane)| pane.reveal)
                    .map(|(seat, _)| *seat));
            let restored = state.ui.window.stage.focused.filter(|id| {
                self.live_state.as_ref().is_some_and(|old| {
                    old.ui
                        .seats
                        .get(id)
                        .zip(state.ui.seats.get(id))
                        .is_some_and(|(a, b)| {
                            matches!(a.lifecycle, bbt_ui_model::Lifecycle::ClosedGrace { .. })
                                && b.lifecycle == bbt_ui_model::Lifecycle::Open
                                && a.process_generation == b.process_generation
                        })
                })
            });
            self.focus
                .reconcile(self.live_state.as_ref().map(|old| &old.ui), &state.ui);
            if self.document.open && self.document_return.is_none() {
                self.document_return = self.focus.stage.clone();
            }
            let refresh = self.live_state.as_ref().is_none_or(|old| {
                old.hosts != state.hosts
                    || old.ui.seats.keys().ne(state.ui.seats.keys())
                    || (self.launcher.is_some()
                        && swarm_oracle(Some(old), self.focus.stage.as_ref())
                            != swarm_oracle(Some(&state), self.focus.stage.as_ref()))
            });
            if refresh && let Some(launcher) = &mut self.launcher {
                let mut items = launcher_items_for(Some(&state), self.focus.stage.as_ref());
                configure_machine_items(&mut items, &self.preferences.preferences.machines);
                settings_roles::configure_items(
                    &mut items,
                    &self.preferences.preferences.role_catalog(),
                );
                settings_destinations::filter(
                    &mut items,
                    &self.preferences.preferences.disabled_destinations,
                    &state.hosts,
                );
                launcher.replace_items(preset_launcher_items(items, self.launcher_preset));
                self.launcher_layout = None;
            }
            self.scene_dirty = true;
            let document_root = self.document.source().map(|source| source.root.as_str());
            let provider_revision = |status: &bbt_proto::gui::KnowledgeStatus| {
                match document_root {
                    Some(root) => status.roots.iter().find(|entry| entry.id == root),
                    None if self.document.scope().is_none() => status.roots.first(),
                    None => None,
                }
                .map(|entry| entry.revision)
            };
            let previous_provider = self
                .live_state
                .as_ref()
                .and_then(|model| model.knowledge_roots.as_deref())
                .and_then(provider_revision);
            let current_provider = state.knowledge_roots.as_deref().and_then(provider_revision);
            let root_changed = previous_provider.is_some() && previous_provider != current_provider;
            // The status the knowledge-provider event refreshes: a changed
            // provider selection or revision re-reads the Tasks section.
            self.task_records
                .knowledge(state.knowledge_roots.as_deref());
            if root_changed && !artifact_refreshed && self.document.open {
                self.document.unavailable(
                    "document_source_changed: provider changed; open the record again",
                );
                self.document_layout = None;
            }
            let (completed, follow_up, committed_images) = self
                .composer_client
                .replies_with_images(&state.operation_results);
            self.composer_images.committed(&committed_images);
            if let Some(draft) = completed {
                if draft.delegate {
                    self.task_records.refresh();
                }
                self.composer.stored(&draft);
                self.conversation_layout = None;
            }
            self.composer_images.reconcile(
                &self.composer.view.attach,
                &self.composer_client.protected_image_paths(),
            );
            let follow_up_ids: Vec<_> = follow_up
                .iter()
                .filter_map(|command| match command {
                    live::UiMsg::Messaging { id, .. } => Some(*id),
                    _ => None,
                })
                .collect();
            self.message_history.watch_sends(&follow_up_ids);
            self.operation_backlog.extend(follow_up);
            self.composer_notice();
            self.rich_reclaim_closed(&state.gui_seats);
            {
                let _drop = bbt_rt::diagnostics::span(bbt_rt::diagnostics::Phase::UiOldModelDrop);
                self.live_state = Some(state);
            }
            if let Some(seat) = new_browser {
                self.focus_action_applied(FocusAction::Activate(seat, FocusOrigin::Row));
            }
            if let Some(pane) = self.artifact_pending
                && self.live_state.as_ref().is_some_and(|m| m.artifact_panes.contains_key(&pane) || m.movement_panes.contains_key(&pane)) {
                self.artifact_pending = None;
                self.focus_action(FocusAction::Activate(pane, FocusOrigin::Row));
            }
            self.sync_role_settings();
            self.sync_workspace_knowledge();
            if matches!(self.local_tab, Some(LocalTab::Settings { .. })) {
                self.request_attention_read(false);
            }
            if let Some(seat) = restored {
                self.focus_action(FocusAction::Activate(seat, FocusOrigin::Keyboard));
            }
            let records_changed = self
                .task_records
                .replies(&self.live_state.as_ref().unwrap().operation_results);
            if self
                .message_history
                .replies(&self.live_state.as_ref().unwrap().operation_results)
            {
                self.conversation_layout = None;
            }
            if records_changed
                && let Some((id, reason)) = &mut self.reject
                && let Some((actual, issue)) = &self.task_records.review_issue
                && *actual == *id
            {
                reason.refused(issue);
            }
            if let Some((task, submitted)) = self.task_records.take_review_completion()
                && let Some((id, editor)) = &self.reject
                && *id == task
                && submitted.as_deref() == Some(editor.view.reason.as_str())
                && !editor.composing()
            {
                self.reject = None;
                self.reject_report = None;
                self.reject_focus = false;
            }
            self.composer_catalog();
            self.conversation_reads(false);
            self.task_reads();
            self.refresh_conversation();
            for (op, outcome) in results {
                if let bboxy450_term::model::SpawnOutcome::Placed(seat) = &outcome {
                    if !self.document.open
                        && !self.app_overlays.open()
                        && self.starting.should_focus(op)
                    {
                        self.focus_action_applied(FocusAction::Activate(
                            *seat,
                            FocusOrigin::Keyboard,
                        ));
                    } else {
                        self.logger
                            .write(format!("spawn {op} placed; document return focus retained"));
                    }
                } else {
                    self.logger
                        .write(format!("spawn {op} outcome: {outcome:?}"));
                }
                self.spawn_results_seen.insert(op, outcome);
                self.queue(live::UiMsg::ConsumeSpawn { id: op });
            }
            self.apply_notification_click();
            self.sync_notifications();
            self.verify();
        }
        self.sync_task_retry();
        if let Some((epoch, delay)) = self.document.take_retry() {
            let proxy = self.proxy.clone();
            bbt_rt::handle().spawn(async move {
                tokio::time::sleep(delay).await;
                let _ = proxy.send_event(UiEvent::DocumentRetry(epoch));
            });
        }
        self.drive_document();
        self.poll_focus();
        if self.window.is_some() {
            self.poll_ui_frame(self.meter.total_frames());
        }
        self.flush_commands();
        sources
    }
    fn demo(&mut self) {
        if !self.fake || self.demo_started {
            return;
        }
        self.demo_started = true;
        let updates = self.updates.clone();
        let sender = self.inbox.sender.clone();
        let proxy = self.proxy.clone();
        bbt_rt::handle().spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            for sequence in 1..=20 {
                updates.publish(sequence);
                let _ = sender.try_send(UiMsg::Changed { source: 3 });
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            // Observing update20 alone is insufficient: its Changed notice
            // may not have been posted yet if the producer was descheduled.
            let _ = proxy.send_event(UiEvent::DemoFinished);
        });
    }
    /// Returns true for every key while open, including releases and unsupported
    /// shortcuts: an overlay must never leak terminal protocol bytes.
    fn overlay_key(&mut self, input: &keyboard::Input<'_>) -> bool {
        use app_overlays::{Surface, Target};
        use bbt_ui::overlays::{Outcome, context_menu as menu, dialog};
        if !self.app_overlays.open() {
            if self.document.open || self.launcher.is_some() || self.local_tab.is_some() {
                return false;
            }
            let kitty = self
                .focus
                .stage
                .as_ref()
                .and_then(|stage| stage.focused)
                .and_then(|seat| self.live_state.as_ref()?.screens.get(&seat))
                .is_some_and(|screen| kitty_owns_all_keys(screen.modes));
            if !kitty
                && input.state.is_pressed()
                && !input.repeat
                && (matches!(input.logical_key, Key::Named(NamedKey::ContextMenu))
                    || (matches!(input.logical_key, Key::Named(NamedKey::F10))
                        && input.modifiers.state.shift_key()))
                && let Some(seat) = self.focus.stage.as_ref().and_then(|s| s.focused)
            {
                let anchor = self
                    .focus_bounds
                    .iter()
                    .find(|(id, _)| *id == seat)
                    .map_or(self.pointer, |(_, r)| [r.x + 16., r.y + 24.]);
                self.open_context(Target::Seat(seat), anchor);
                return true;
            }
            return false;
        }
        if self.app_overlays.diagram.is_some() { return self.diagram_key(input); }
        match route_key(input, 0, Some("")) {
            RoutedKey::Quit | RoutedKey::HardQuit | RoutedKey::TerminalFont(_) => return false,
            RoutedKey::CloseFocusedSeat => {
                self.close_app_overlay();
                return true;
            }
            _ => {}
        }
        if !input.state.is_pressed() {
            return true;
        }
        let mut edit = None;
        let outcome = match &mut self.app_overlays.surface {
            Some(Surface::Menu { controller, .. }) => match input.logical_key {
                Key::Named(NamedKey::Escape) => controller.handle(menu::Command::Cancel),
                Key::Named(NamedKey::Enter | NamedKey::Space) => {
                    controller.handle(menu::Command::Submit {
                        repeat: input.repeat,
                    })
                }
                Key::Named(NamedKey::ArrowUp) => {
                    controller.handle(menu::Command::Next { backwards: true })
                }
                Key::Named(NamedKey::ArrowDown | NamedKey::Tab) => {
                    controller.handle(menu::Command::Next {
                        backwards: input.modifiers.state.shift_key(),
                    })
                }
                Key::Named(NamedKey::Home) => controller.handle(menu::Command::First),
                Key::Named(NamedKey::End) => controller.handle(menu::Command::Last),
                _ => Outcome::Local,
            },
            Some(Surface::Dialog { dialog, .. }) => match input.logical_key {
                Key::Named(NamedKey::Escape) => {
                    if dialog.composing {
                        edit = Some(EditCommand::CancelPreedit);
                        Outcome::Changed
                    } else {
                        dialog
                            .controller
                            .handle(dialog::Command::Cancel { composing: false })
                    }
                }
                Key::Named(NamedKey::Enter) => dialog.controller.handle(dialog::Command::Submit {
                    composing: dialog.composing,
                    repeat: input.repeat,
                }),
                Key::Named(NamedKey::Tab) => {
                    edit = Some(EditCommand::CancelPreedit);
                    dialog.controller.handle(dialog::Command::Next {
                        backwards: input.modifiers.state.shift_key(),
                    })
                }
                _ => {
                    if let RoutedKey::Composer(ComposeCommand::Edit(command)) =
                        route_composer(input, 0, ComposeField::Address)
                    {
                        edit = Some(command);
                    }
                    Outcome::Changed
                }
            },
            None => Outcome::Local,
        };
        if let Some(edit) = edit {
            self.overlay_edit(edit);
        }
        self.overlay_outcome(outcome);
        true
    }
    fn terminal_copy_shortcut(&self, input: &keyboard::Input<'_>) -> bool {
        terminal_copy_chord(input, || {
            self.ui_selection.text().is_some()
                || (!self.document.open && self.terminal_copy_text().is_some())
        })
    }
    /// Choose a UI command without changing the physical keyboard lifecycle.
    /// ctl sends logical chords; only the native adapter tracks held keys.
    fn route_chrome(&self, input: &keyboard::Input<'_>, modes: u64) -> RoutedKey {
        if self.terminal_copy_shortcut(input) {
            return RoutedKey::TerminalCopy;
        }
        if self.launcher.is_none()
            && !self.document.open
            && self.local_tab.is_none()
            && input.state == ElementState::Pressed
            && !input.repeat
            && (matches!(&input.logical_key, Key::Named(NamedKey::Escape))
                || (input.modifiers.state.super_key()
                    && keyboard::shortcut_key(input) == Some('w')))
            && let Some(op) = self.starting.focused()
            && self
                .starting
                .get(op)
                .is_some_and(|launch| launch.refused.is_some())
        {
            return RoutedKey::DismissStarting(op);
        }
        if self.document.open {
            route_document(input, modes)
        } else if self.local_tab.is_some()
            && self.launcher.is_none()
            && !self.composer.view.focus
            && !self.reject_focus
        {
            if matches!(self.local_tab, Some(LocalTab::Settings { .. })) {
                route_settings(input, modes, self.settings_ime())
            } else {
                route_local_page(input, modes)
            }
        } else if self.launcher.is_none() && (self.composer.view.focus || self.reject_focus) {
            route_composer(
                input,
                modes,
                if self.reject_focus {
                    ComposeField::Body
                } else if self.composer.view.kind_menu || self.composer.view.attach_pick.is_some() {
                    ComposeField::Address
                } else {
                    self.composer.view.field
                },
            )
        } else {
            route_key(
                input,
                modes,
                self.launcher
                    .as_ref()
                    .map(|launcher| launcher.launcher.query.as_str()),
            )
        }
    }
    fn dispatch_chrome(&mut self, routed: RoutedKey) -> Option<RoutedKey> {
        match routed {
            RoutedKey::Document(action) => self.document_action(action),
            RoutedKey::TerminalCopy => {
                self.copy_terminal_selection();
            }
            RoutedKey::TerminalPaste => {
                self.desktop_action(bboxy450_term_desktop::Action::Paste);
            }
            RoutedKey::OpenLauncher => self.open_launcher(),
            RoutedKey::SplitLauncher(side) => self.split_launcher(side),
            RoutedKey::OpenGraph => self.open_graph(),
            RoutedKey::OpenInbox => self.open_inbox(),
            RoutedKey::OpenSettings => self.open_settings("Account"),
            RoutedKey::SettingsKey(key) => self.settings_key(key),
            RoutedKey::MuteFocused => self.mute_focused(),
            RoutedKey::TerminalFont(delta) => self.change_terminal_font(delta),
            RoutedKey::CloseFocusedSeat => self.close_focused_seat(),
            RoutedKey::UndoClose => self.undo_latest_close(),
            RoutedKey::DismissStarting(op) => {
                if self.dismiss_starting(op)
                    && let Some(effects) = &mut self.ui_collect
                {
                    effects.push(UiEffect::StartingDismissed(op));
                }
            }
            RoutedKey::LocalPage(command) => {
                if self.document.open {
                    self.document_command(command);
                } else {
                    self.local_page_command(command);
                }
            }
            RoutedKey::ToggleHud => {
                self.overlay = !self.overlay;
                self.logger.write(format!("hitch overlay={}", self.overlay));
                self.request_redraw();
            }
            RoutedKey::Launcher(command) => self.launcher_command(command),
            RoutedKey::Composer(command) => self.composer_command(command),
            RoutedKey::ComposerPaste => self.composer_paste(),
            RoutedKey::ComposerVertical { backwards, extend } => {
                self.composer_move(Some(backwards), None, extend)
            }
            RoutedKey::ComposerLineEdge { end, extend } => {
                self.composer_move(None, Some(end), extend)
            }
            RoutedKey::Pane(navigation) => self.focus_action(FocusAction::Navigate(navigation)),
            other => return Some(other),
        }
        None
    }
    /// Both a Wake and a ctl read can consume the coalesced data/tick sources.
    fn dispatch_wake_sources(&self, sources: &[usize]) {
        if sources.iter().any(|source| matches!(*source, 0 | 1)) {
            self.drain_runtime_notices();
        }
        match wake_action(
            sources,
            self.pacer.as_ref().is_some_and(DisplayLink::is_active),
        ) {
            WakeAction::Ignore => {
                if sources.contains(&display_link::TICK_SOURCE) {
                    self.wake_counters.borrow_mut().ignored_tick();
                }
                if let Some(pacer) = &self.pacer
                    && !pacer.is_active()
                {
                    pacer.clear();
                }
            }
            WakeAction::Drain => {
                // The smoke's first producer releases GPU preparation from a
                // pre-GPU callback. Keep that one startup handshake, even when
                // its notice carries no paint change.
                if self.gpu.is_none() && self.smoke_wake_seen && self.smoke_bootstrap.is_some() {
                    self.request_redraw();
                }
            }
            WakeAction::Tick => {
                self.wake_counters.borrow_mut().redraw(sources);
                self.redraw_pending.set(true);
                self.queue_redraw(sources);
            }
            WakeAction::Invalidate => self.request_redraw_sources(sources),
        }
    }
    fn answer_ui(&mut self, id: bbt_mux::Ulid, result: Result<bbt_proto::gui::UiLayout, String>) {
        if let Err(kind) = queue_pending(
            &mut self.pending_commands,
            live::UiMsg::UiReply {
                id,
                result: Box::new(result),
            },
        ) {
            self.admission_refusals.record(kind);
            self.logger.write(self.admission_refusals.report());
        }
        self.flush_commands();
    }
    fn last_ui_frame(&self) -> Result<bbt_proto::gui::UiLayout, String> {
        self.ui_frame
            .as_ref()
            .map(|(_, layout)| layout.clone())
            .unwrap_or_else(|| Err("ui_not_ready: no produced layout frame".into()))
    }
    fn ui_visible(&self) -> UiVisible {
        let stage = self
            .focus
            .stage
            .as_ref()
            .or_else(|| self.live_state.as_ref().map(|model| &model.ui.window.stage));
        UiVisible {
            launcher: self.launcher.is_some(),
            page: self.local_tab.as_ref().map(|tab| match tab {
                LocalTab::Graph(_) => "graph".into(),
                LocalTab::Settings { .. } => "settings".into(),
            }),
            document: self.document.open.then(|| self.document.target.clone()),
            focused: stage
                .and_then(|stage| stage.focused)
                .map(|seat| bbt_mux::Ulid(seat.0.0)),
            tab: stage
                .and_then(|stage| stage.tab)
                .map(|tab| bbt_mux::Ulid(tab.0.0)),
        }
    }
    fn cancel_ui(&mut self, reason: &str) {
        if let Some(ask) = self.notification_ui.take() {
            self.ui_focus = None;
            self.answer_ui(ask.id, Err(reason.into()));
        }
        if let Some(wait) = self.ui_wait.take() {
            self.answer_ui(wait.id, Err(reason.into()));
        }
        if self.ui_focus.is_some()
            && let Some(answer) = self.ctl_focus.fail(reason)
        {
            self.answer_focus(answer);
        }
    }
    fn ui_scroll_position(
        &self,
        id: bbt_mux::Ulid,
        seat: SeatId,
    ) -> Result<Option<bbt_proto::gui::UiScrollPosition>, String> {
        let Some(model) = self.live_state.as_ref() else {
            return Ok(None);
        };
        let Some(reply) = model
            .scroll
            .reply
            .as_ref()
            .filter(|reply| reply.id == id && reply.seat == seat)
        else {
            return Ok(None);
        };
        if !model.ui.seats.get(&seat).is_some_and(|record| {
            record.process_generation == reply.generation
                && record.lifecycle == bbt_ui_model::Lifecycle::Open
        }) {
            return Err("ui_scroll_refused: pane generation is no longer live".into());
        }
        let expected = reply
            .result
            .as_ref()
            .map_err(|reason| format!("ui_scroll_refused: {reason}"))?;
        let actual = model
            .scroll
            .position(seat, model.history.get(&seat).map(Arc::as_ref));
        if actual.live != expected.live || (!actual.live && actual.top_row != expected.top_row) {
            return Err("ui_scroll_refused: display changed before the produced frame".into());
        }
        Ok(Some(*expected))
    }
    fn ui_effect_ready(&self, effect: &UiEffect) -> Result<bool, String> {
        use bboxy450_term::model::SpawnOutcome;
        let Some(model) = &self.live_state else {
            return Ok(false);
        };
        match effect {
            UiEffect::NotificationForeground(frontmost) => {
                if self.frontmost == *frontmost {
                    Ok(true)
                } else {
                    Err("ui_frame_refused: notification foreground state was superseded".into())
                }
            }
            UiEffect::LaunchDirectory(token) => Ok(self.launch_directory_pending != Some(*token)),
            UiEffect::NewSwarm(id) => {
                Ok(model.ui.window.sidebar.swarms.iter().any(|s| s.id == *id))
            }
            UiEffect::SidebarOrder(order) => Ok(model.ui.window.sidebar.order() == *order),
            UiEffect::SwarmWorkdir(swarm, path) => model
                .ui
                .window
                .sidebar
                .swarms
                .iter()
                .find(|row| row.id == *swarm)
                .map(|row| {
                    row.workdir == *path
                        && model.swarm_metadata_loaded
                        && !model.swarm_metadata_pending.contains(swarm)
                        && model.swarm_metadata.contains_key(&bbt_mux::Ulid(swarm.0.0))
                })
                .ok_or_else(|| "swarm_unavailable".into()),
            UiEffect::Compose(sent) => Ok(self.composed_entry(sent).is_some()),
            UiEffect::ImagePaste(id) => {
                let image = self
                    .composer
                    .view
                    .attach
                    .iter()
                    .find(|a| a.kind == "image" && a.id == *id)
                    .ok_or("image_paste_unavailable: paste failed or its marker was removed")?;
                Ok(!image.path.is_empty())
            }
            UiEffect::Spawn(id) => {
                if let Some(launch) = self.starting.get(*id) {
                    return launch
                        .refused
                        .as_ref()
                        .map_or(Ok(false), |reason| Err(reason.clone()));
                }
                if let Some(seat) = self.starting.completed_seat(*id) {
                    return Ok(model.ui.tab_of(seat).is_some());
                }
                match self
                    .spawn_results_seen
                    .get(id)
                    .or_else(|| model.spawns.get(id).map(|request| &request.outcome))
                {
                    Some(SpawnOutcome::Placed(seat)) => Ok(model.ui.tab_of(*seat).is_some()),
                    Some(SpawnOutcome::Pending | SpawnOutcome::AwaitingSeat(_)) | None => Ok(false),
                    Some(outcome) => Err(format!("ui_frame_refused: spawn {id}: {outcome:?}")),
                }
            }
            UiEffect::Plugin { op, before } => Ok(model
                .operation_results
                .rows()
                .any(|row| row.op == *op && row.serial > *before)),
            UiEffect::Operation(id) => {
                Ok(model.operation_results.rows().any(|reply| reply.op == *id))
            }
            UiEffect::Scroll(id, seat) => self
                .ui_scroll_position(*id, *seat)
                .map(|position| position.is_some()),
            UiEffect::Mute(seat, muted) => {
                if model
                    .ui
                    .seats
                    .get(seat)
                    .is_some_and(|record| record.muted == *muted)
                {
                    Ok(true)
                } else if self.mute.pending() {
                    Ok(false)
                } else {
                    Err(format!("ui_frame_refused: mute for {seat} was not applied"))
                }
            }
            UiEffect::Lifecycle(target) => target.ready(model),
            UiEffect::Document => {
                Ok(self.document.prepared.is_some() || self.document.error.is_some())
            }
            UiEffect::Artifact(pane) => Ok(model.artifact_panes.get(pane)
                .is_some_and(|view| view.view.picture.is_some() || view.view.error.is_some())
                && self.pane_bounds.iter().any(|(id, _)| id == pane)),
            UiEffect::ArtifactClosed(pane) => Ok(!model.artifact_panes.contains_key(pane)),
            UiEffect::Graph => Ok(self.workspace_scope().is_err()
                || (self.graph_scope.is_some()
                    && model.e2e.is_some()
                    && model.e2e_scope == self.graph_scope)),
            UiEffect::TerminalFont => {
                if let Some(reason) = &self.preferences.error {
                    return Err(format!("ui_frame_refused: terminal font: {reason}"));
                }
                let scale = self
                    .window
                    .as_ref()
                    .map_or(1., |window| window.scale_factor() as f32);
                let (_, desired) = pane_controls(
                    model,
                    &self.pane_bounds,
                    &self.watched,
                    &BTreeMap::new(),
                    self.scene.focused(),
                    scale,
                    self.verify.grid_size,
                );
                Ok(self.preferences.saved()
                    && model.settings.as_ref().is_some_and(|settings| {
                        settings.preferences.appearance.terminal_font_size
                            == self.preferences.preferences.appearance.terminal_font_size
                    })
                    && desired.len() == self.pane_bounds.len()
                    && desired.iter().all(|(seat, expected)| {
                        let Some((screen, sent)) =
                            model.screens.get(seat).zip(self.pane_sizes.get(seat))
                        else {
                            return false;
                        };
                        let selected = model
                            .history
                            .get(seat)
                            .map_or(screen, |history| &history.screen);
                        model
                            .frames
                            .get(seat)
                            .zip(model.prepared_screens.get(seat))
                            .zip(model.terminal_cell_pixels)
                            .is_some_and(|((frame, source), cell)| {
                                expected.0 == sent.0
                                    && Arc::ptr_eq(&source.screen, selected)
                                    && terminal_font_geometry_ready(
                                        [usize::from(expected.1), usize::from(expected.2)],
                                        [usize::from(sent.1), usize::from(sent.2)],
                                        [screen.cols, screen.rows],
                                        [source.screen.cols, source.screen.rows],
                                        [frame.width, frame.height],
                                        cell,
                                    )
                            })
                    }))
            }
            UiEffect::Preferences { saved } => Ok(self.preferences.loaded
                && (!*saved
                    || self.preferences.error.is_some()
                    || (self.preferences.saved()
                        && self
                            .role_settings
                            .settled(&self.preferences.preferences.role_catalog())))),
            UiEffect::Clock { state, landed } => {
                if self.clock.revision() == state.revision {
                    // A clock step must not outrun the earlier focus episode whose
                    // phase it is about to render. The model keeps the original
                    // App-clock landing instant; publication is the completion.
                    Ok(landed.is_none_or(|target| model.focus_swell == Some(target)))
                } else {
                    Err(
                        "ui_frame_refused: a newer animation clock command superseded this request"
                            .into(),
                    )
                }
            }
            UiEffect::SidebarLayout(layout) => {
                if let Some(error) = &self.preferences.error {
                    Err(format!(
                        "ui_resize_refused: sidebar layout was not saved: {error}"
                    ))
                } else if self.preferences.preferences.sidebar != *layout {
                    Err(
                        "ui_frame_refused: a newer vertical sidebar resize superseded this request"
                            .into(),
                    )
                } else {
                    Ok(self.scene.sidebar_layout == *layout)
                }
            }
            UiEffect::SidebarWidth(width) => {
                if self.sidebar_width != Some(*width) {
                    Err("ui_frame_refused: a newer sidebar resize superseded this request".into())
                } else {
                    Ok(self.scene.sidebar_width == *width)
                }
            }
            UiEffect::SidebarSection { key, open } => {
                if self.sidebar_accordion_overrides.get(key) != Some(open) {
                    Err("ui_frame_refused: a newer accordion toggle superseded this request".into())
                } else {
                    Ok(self.scene.sidebar_open().get(key) == Some(open)
                        && (self.clock.is_frozen()
                            || !self.scene.sidebar_animating(key, self.clock_frame.now)))
                }
            }
            UiEffect::Size([w, h]) => {
                Ok((self.solved_size[0] - w).abs() < 1. && (self.solved_size[1] - h).abs() < 1.)
            }
            UiEffect::Refused(reason) => Err(format!("ui_frame_refused: {reason}")),
            UiEffect::StartingDismissed(op) => {
                Ok(self.starting.get(*op).is_none_or(|launch| launch.dismissed))
            }
        }
    }
    fn poll_ui_frame(&mut self, submitted: u64) -> bool {
        let Some(wait) = &self.ui_wait else {
            return false;
        };
        if wait.after.is_some() {
            return false;
        }
        let ready = wait.effects.iter().try_fold(true, |ready, effect| {
            self.ui_effect_ready(effect).map(|next| ready && next)
        });
        match ready {
            Err(reason) => {
                let wait = self.ui_wait.take().expect("UI waiter observed");
                self.answer_ui(wait.id, Err(reason));
                false
            }
            Ok(false) => false,
            Ok(true) => {
                let visible = self.ui_visible();
                let placed = self
                    .ui_wait
                    .as_ref()
                    .and_then(|wait| wait.spawn.as_ref())
                    .and_then(|spawn| {
                        self.starting.completed_seat(spawn.op).or_else(|| {
                            match self.spawn_results_seen.get(&spawn.op).or_else(|| {
                                self.live_state
                                    .as_ref()?
                                    .spawns
                                    .get(&spawn.op)
                                    .map(|s| &s.outcome)
                            }) {
                                Some(bboxy450_term::model::SpawnOutcome::Placed(seat)) => {
                                    Some(*seat)
                                }
                                _ => None,
                            }
                        })
                    });
                let seat_row = placed.and_then(|seat| {
                    self.live_state
                        .as_ref()?
                        .gui_seats
                        .iter()
                        .find(|row| row.record.id.0 == seat.0.0)
                        .cloned()
                });
                let wait = self.ui_wait.as_mut().expect("UI waiter observed");
                if let Some(spawn) = &mut wait.spawn {
                    spawn.seat = placed;
                    spawn.seat_row = seat_row;
                }
                wait.after = Some(submitted + 1);
                wait.visible = Some(visible);
                self.request_redraw();
                true
            }
        }
    }
    fn terminal_font_presented_ready(&self, layout: &bbt_proto::gui::UiLayout) -> bool {
        if self.ui_effect_ready(&UiEffect::TerminalFont) != Ok(true) {
            return false;
        }
        let Some(cell) = self
            .live_state
            .as_ref()
            .and_then(|model| model.terminal_cell_pixels)
        else {
            return false;
        };
        let scale = self
            .window
            .as_ref()
            .map_or(1., |window| window.scale_factor() as f32);
        layout.panes.iter().all(|pane| {
            self.frame_observations
                .displayed(SeatId::from_u128(pane.seat.0))
                .is_some_and(|display| terminal_font_display_ready(display, pane, cell, scale))
        })
    }
    fn present_ui(&mut self, frame: u64, mut layout: Result<bbt_proto::gui::UiLayout, String>) {
        if let Ok(layout) = &mut layout {
            layout.frame_seq = frame;
            if let Some(observed) = &mut layout.document_observation {
                observed.frame_seq = frame;
            }
            for launch in &mut layout.starting {
                launch.first_frame_seq =
                    self.starting.first(launch.op).map(|first| first.frame_seq);
            }
        }
        self.ui_frame = Some((frame, layout.clone()));
        if self
            .ui_wait
            .as_ref()
            .is_some_and(|wait| wait.after.is_some_and(|after| frame >= after))
        {
            if self.ui_wait.as_ref().is_some_and(|wait| {
                wait.effects
                    .iter()
                    .any(|effect| matches!(effect, UiEffect::TerminalFont))
            }) && let Ok(produced) = &layout
                && !self.terminal_font_presented_ready(produced)
            {
                // Keep the original absolute deadline and frame threshold. Geometry/model
                // publications drive the next candidate; a rejected frame schedules no paint.
                return;
            }
            let wait = self.ui_wait.take().expect("qualifying UI frame");
            let result = layout.and_then(|mut layout| {
                for effect in &wait.effects {
                    if let UiEffect::NotificationForeground(frontmost) = effect
                        && layout.notification_frontmost != Some(*frontmost)
                    {
                        return Err("ui_frame_refused: produced frame has a different notification foreground state".into());
                    }
                    if let UiEffect::SidebarSection { key, open } = effect
                        && (self.sidebar_accordion_overrides.get(key) != Some(open)
                            || layout.sidebar_open.get(key) != Some(open))
                    {
                        return Err("ui_frame_refused: sidebar section changed before its frame".into());
                    }
                    if let UiEffect::SidebarWidth(width) = effect {
                        let expected = scene::Scene::fitted_sidebar_width(*width, layout.size);
                        if self.sidebar_width != Some(*width)
                            || layout.tree.get(1).is_none_or(|node| node.rect[2] != expected) {
                            return Err("ui_frame_refused: sidebar width changed before its frame".into());
                        }
                    }
                    if let UiEffect::SwarmWorkdir(swarm,path)=effect
                        && layout.swarm_workdirs.get(&bbt_mux::Ulid(swarm.0.0)) != path.as_ref() {
                        return Err("ui_frame_refused: swarm folder changed before its frame".into());
                    }
                    if let UiEffect::ImagePaste(id) = effect {
                        let image = layout.pasted_image.as_ref().ok_or("ui_frame_refused: pasted image missing from produced frame")?;
                        if image.id != *id || image.path.is_empty() {return Err("ui_frame_refused: pasted image changed before its frame".into());}
                    }
                    if let UiEffect::Compose(sent) = effect {
                        let actual = layout.composed.as_ref().ok_or("ui_frame_refused: sent group is not visible in the produced frame")?;
                        if actual.to != sent.to || actual.messages != sent.messages || actual.text != sent.text || actual.label != sent.label {
                            return Err("ui_frame_refused: produced frame shows a different composer send".into());
                        }
                    }
                    if let UiEffect::Clock { state: expected, .. } = effect {
                        let actual = layout.clock.ok_or("ui_frame_refused: frame has no animation clock")?;
                        if actual.revision != expected.revision
                            || actual.frozen != expected.frozen
                            || (expected.frozen && actual.time_ms != expected.time_ms)
                            || actual.time_ms < expected.time_ms
                        {
                            return Err("ui_frame_refused: frame does not show the requested animation time".into());
                        }
                    }
                    if let UiEffect::Lifecycle(target) = effect {
                        let model = self.live_state.as_ref().ok_or("ui_not_ready: no live model")?;
                        if !target.ready(model)?
                            || !target.shown(
                                layout.focused.map(|seat| SeatId::from_u128(seat.0)),
                                |seat| layout.panes.iter().any(|pane| pane.seat.0 == seat.0.0),
                            )
                        {
                            return Err("close_superseded: the produced frame does not show the requested lifecycle".into());
                        }
                    }
                    if let UiEffect::Scroll(id, seat) = effect {
                        let expected = self.ui_scroll_position(*id, *seat)?.ok_or("ui_scroll_refused: completion no longer available")?;
                        let actual = &layout.panes.iter().find(|pane| pane.seat.0 == seat.0.0).ok_or("not_on_screen: scroll pane left the produced frame")?.scroll;
                        if actual.live != expected.live || (!actual.live && actual.top_row != expected.top_row) {
                            return Err("ui_scroll_refused: produced frame has a different scroll position".into());
                        }
                    }
                }
                if wait.visible.as_ref() != Some(&UiVisible::from_layout(&layout)) {
                    return Err("ui_frame_refused: a newer UI state superseded this operation before its frame".into());
                }
                if let Some(spawn) = &wait.spawn {
                    let seat = spawn.seat.ok_or(
                        "ui_frame_refused: spawn target was not captured before its frame",
                    )?;
                    let id = bbt_mux::Ulid(seat.0.0);
                    if layout.focused != Some(id)
                        || !layout.panes.iter().any(|pane| pane.seat == id)
                    {
                        return Err("ui_frame_refused: produced frame does not show the spawned pane".into());
                    }
                    layout.seats = Some(vec![spawn.seat_row.clone()
                        .ok_or("ui_frame_refused: spawned seat metadata is unavailable")?]);
                    layout.spawned = Some(bbt_proto::gui::UiSpawned {
                        seat: id,
                        op: spawn.op,
                        swarm: bbt_mux::Ulid(spawn.swarm.0.0),
                        placement: spawn.placement.clone(),
                        layout_revision: spawn.layout_revision,
                        applied_layout_revision: layout
                            .layout_revision
                            .ok_or("ui_frame_refused: frame revision is unavailable")?,
                        starting: self.starting.first(spawn.op).cloned(),
                    });
                }
                Ok(layout)
            });
            self.answer_ui(wait.id, result);
        }
    }
    fn begin_ui(
        &mut self,
        id: bbt_mux::Ulid,
        request: bbt_proto::gui::UiRequest,
        logical: [f32; 2],
        submitted: u64,
        prior_spawns: Vec<bbt_mux::Ulid>,
    ) -> bool {
        use bbt_proto::gui::UiRequest;
        self.submitted_frame = submitted;
        if let Err(reason) = request.validate() {
            self.answer_ui(id, Err(reason.into()));
            return false;
        }
        if matches!(request, UiRequest::NotificationForeground { .. })
            && let Err(reason) = self.notification_foreground_allowed()
        {
            self.answer_ui(id, Err(reason));
            return false;
        }
        if matches!(request, UiRequest::Seats) {
            let sources = self.drain();
            self.rich_drain();
            self.dispatch_wake_sources(&sources);
            self.answer_seats(id);
            return false;
        }
        if matches!(request, UiRequest::ClipboardRead) {
            let result = if !self.test_account {
                Err(
                    "test_account_required: clipboard receipt requires a verified test account"
                        .into(),
                )
            } else {
                self.last_ui_frame().map(|mut layout| {
                    layout.test_clipboard = self.private_clipboard.clone();
                    layout
                })
            };
            self.answer_ui(id, result);
            return false;
        }
        if matches!(request, UiRequest::Layout) {
            self.answer_ui(id, self.last_ui_frame());
            return false;
        }
        if let UiRequest::SpawnGate(command) = request {
            let result = (|| {
                // Fixture control preserves the pending UI action and reports
                // the last completed frame, rather than predicting a new one.
                let layout = self.last_ui_frame()?;
                match command {
                    bbt_proto::gui::UiSpawnGateCommand::Arm => {
                        self.spawn_gate
                            .arm(self.test_account)
                            .map_err(str::to_owned)?;
                    }
                    bbt_proto::gui::UiSpawnGateCommand::Release { op } => {
                        let message = self
                            .spawn_gate
                            .release(self.test_account, op)
                            .map_err(str::to_owned)?;
                        // Move the existing bounded reservation; never prepare
                        // or admit a second launch for the release command.
                        self.pending_commands.push_front(message);
                        self.flush_commands();
                    }
                }
                Ok(layout)
            })();
            self.answer_ui(id, result);
            return false;
        }
        self.cancel_ui("ui_frame_refused: a newer UI operation superseded this request");
        let sources = self.drain();
        self.dispatch_wake_sources(&sources);
        if self.live_state.is_none() {
            self.answer_ui(id, Err("ui_not_ready: no live model".into()));
            return false;
        }
        self.ui_observe = true;
        if let UiRequest::Focus { seat } = request {
            self.ui_focus = Some(id);
            self.begin_focus(bboxy450_term::focus_ack::Ask {
                id,
                seat: SeatId::from_u128(seat.0),
                prior_spawns,
            });
            self.request_redraw();
            return true;
        }
        if let UiRequest::NotificationClick { seat } = request {
            self.ui_focus = Some(id);
            self.notification_ui = Some(bboxy450_term::focus_ack::Ask {
                id,
                seat: SeatId::from_u128(seat.0),
                prior_spawns,
            });
            if let Err(reason) = self.recording_click(seat) {
                self.notification_ui = None;
                self.ui_focus = None;
                self.answer_ui(id, Err(reason));
                return false;
            }
            self.request_redraw();
            return true;
        }
        if let Err(reason) = self.solve_ui(logical) {
            self.answer_ui(id, Err(reason));
            return false;
        }
        let previous_ops: std::collections::BTreeSet<_> = self
            .operation_backlog
            .iter()
            .filter_map(|message| match message {
                live::UiMsg::Messaging { id, .. }
                | live::UiMsg::SeatControl { id, .. }
                | live::UiMsg::Task { id, .. }
                | live::UiMsg::SetAttention { id, .. }
                | live::UiMsg::GetAttention { id, .. }
                | live::UiMsg::PluginControl { id, .. }
                | live::UiMsg::KnowledgeControl { id, .. } => Some(*id),
                _ => None,
            })
            .collect();
        let preference_revision = self.preferences.revision;
        self.ui_collect = Some(Vec::new());
        let result = self.apply_ui(id, request);
        let mut effects = self.ui_collect.take().expect("UI command collection");
        effects.extend(
            self.operation_backlog
                .iter()
                .filter_map(|message| match message {
                    live::UiMsg::Messaging { id, .. }
                    | live::UiMsg::SeatControl { id, .. }
                    | live::UiMsg::Task { id, .. }
                    | live::UiMsg::SetAttention { id, .. }
                    | live::UiMsg::GetAttention { id, .. }
                    | live::UiMsg::PluginControl { id, .. }
                    | live::UiMsg::KnowledgeControl { id, .. }
                        if !previous_ops.contains(id) =>
                    {
                        Some(UiEffect::Operation(*id))
                    }
                    _ => None,
                }),
        );
        let spawn = match result {
            Ok(spawn) => spawn,
            Err(reason) => {
                self.answer_ui(id, Err(reason));
                return true;
            }
        };
        if self.document.open {
            effects.push(UiEffect::Document);
        }
        match &self.local_tab {
            Some(LocalTab::Graph(_)) => effects.push(UiEffect::Graph),
            Some(LocalTab::Settings { .. }) => effects.push(UiEffect::Preferences {
                saved: self.preferences.revision != preference_revision,
            }),
            None => {}
        }
        let spawn = spawn.or_else(|| {
            effects.iter().find_map(|effect| match effect {
                UiEffect::Spawn(op) => self.starting_capture(*op),
                _ => None,
            })
        });
        self.await_ui_frame(id, effects, submitted, spawn);
        self.request_redraw();
        true
    }
    /// Close relays use the same lifecycle effect and produced-frame waiter as UI keys.
    fn begin_close(
        &mut self,
        id: bbt_mux::Ulid,
        seat: SeatId,
        undo: bool,
        logical: [f32; 2],
        submitted: u64,
    ) {
        self.cancel_ui("ui_frame_refused: a newer UI operation superseded this request");
        let sources = self.drain();
        self.dispatch_wake_sources(&sources);
        if self.closing || self.live_commands.is_none() || self.live_state.is_none() {
            self.answer_ui(id, Err("ui_not_ready: no live command sender".into()));
            return;
        }
        if let Err(reason) = self.solve_ui(logical) {
            self.answer_ui(id, Err(reason));
            return;
        }
        self.ui_observe = true;
        self.ui_collect = Some(Vec::new());
        self.close_seat(seat, id, undo);
        let effects = self.ui_collect.take().expect("close command collection");
        self.await_ui_frame(id, effects, submitted, None);
    }
    fn await_ui_frame(
        &mut self,
        id: bbt_mux::Ulid,
        effects: Vec<UiEffect>,
        submitted: u64,
        spawn: Option<UiSpawnCapture>,
    ) {
        // Document preparation may run a cartridge up to its watchdog before
        // painting its fallback and healthy siblings. Stay inside the 10s GUI relay.
        let deadline = if self.document.prepared.is_none()
            && effects.iter().any(|effect| matches!(effect, UiEffect::Document))
        {
            Duration::from_secs(8)
        } else {
            bboxy450_term::focus_ack::DEADLINE
        };
        let proxy = self.proxy.clone();
        let timer = bbt_rt::handle().spawn(async move {
            tokio::time::sleep(deadline).await;
            let _ = proxy.send_event(UiEvent::UiDeadline(id));
        });
        self.ui_wait = Some(UiWait {
            id,
            after: None,
            visible: None,
            effects,
            spawn,
            timer: timer.abort_handle(),
        });
        self.poll_ui_frame(submitted);
    }
    fn ui_deadline(&mut self, id: bbt_mux::Ulid) {
        if self.ui_wait.as_ref().is_some_and(|wait| wait.id == id) {
            let wait = self.ui_wait.take().expect("UI deadline matched");
            let effects: Vec<_> = wait
                .effects
                .iter()
                .map(|effect| format!("{effect:?}={:?}", self.ui_effect_ready(effect)))
                .collect();
            self.answer_ui(
                id,
                Err(format!("timeout: UI frame incomplete; target={:?}, last={}, pending={}, effects={effects:?}",
                    wait.after, self.ui_frame.as_ref().map_or(0, |(frame, _)| *frame), self.pending_commands.len())),
            );
        }
    }
    // Shared by the winit callback and the private ctl normalized-input seam.
    fn ime_input(&mut self, event: Ime) {
        if self.startup.visible || self.inline_focused() || self.rich_ime(&event) {
            return;
        }
        #[cfg(all(feature = "browser", target_os = "macos"))]
        if self.browser_ime(&event) {
            return;
        }
        match event {
            event if self.app_overlays.open() => match event {
                Ime::Preedit(text, cursor) => {
                    let LauncherCommand::Preedit { text, caret } = preedit_command(text, cursor)
                    else {
                        unreachable!()
                    };
                    self.overlay_edit(EditCommand::Preedit { text, caret });
                }
                Ime::Commit(text) => self.overlay_edit(EditCommand::Commit(text)),
                Ime::Disabled => self.overlay_edit(EditCommand::CancelPreedit),
                _ => {}
            },
            _ if self.document.open => {}
            Ime::Preedit(text, cursor) => {
                if self.launcher.is_some() {
                    self.launcher_command(preedit_command(text, cursor));
                } else if self.settings_ime() {
                    let LauncherCommand::Preedit { text, caret } = preedit_command(text, cursor)
                    else {
                        unreachable!()
                    };
                    self.settings_action(settings_controller::Action::Search(
                        EditCommand::Preedit { text, caret },
                    ));
                } else if self.composer.view.focus || self.reject_focus {
                    let LauncherCommand::Preedit { text, caret } = preedit_command(text, cursor)
                    else {
                        unreachable!()
                    };
                    self.composer_command(ComposeCommand::Edit(EditCommand::Preedit {
                        text,
                        caret,
                    }));
                }
            }
            Ime::Disabled => {
                if self.settings_ime() {
                    self.settings_action(settings_controller::Action::Search(
                        EditCommand::CancelPreedit,
                    ));
                }
                self.launcher_command(LauncherCommand::Preedit {
                    text: String::new(),
                    caret: None,
                });
                if self.composer.view.focus || self.reject_focus {
                    self.composer_command(ComposeCommand::Edit(EditCommand::CancelPreedit));
                }
            }
            Ime::Commit(text) => {
                if self.launcher.is_some() {
                    self.launcher_command(LauncherCommand::Commit(text));
                } else if self.settings_ime() {
                    self.settings_action(settings_controller::Action::Search(EditCommand::Commit(
                        text,
                    )));
                } else if self.composer.view.focus || self.reject_focus {
                    self.composer_command(ComposeCommand::Edit(EditCommand::Commit(text)));
                } else {
                    self.send_terminal_bytes(text.into_bytes());
                }
            }
            _ => {}
        }
    }
    fn key_input(&mut self, input: &keyboard::Input<'_>) -> Option<RoutedKey> {
        if self.startup.visible {
            // Startup owns the normalized key and its repeat/release lifecycle,
            // including keys still held when the backend attaches.
            self.keyboard.consumed(input.physical_key, input.state);
            if input.state.is_pressed() && !input.repeat {
                let mods = input.modifiers.state;
                if mods.super_key()
                    && !mods.shift_key()
                    && keyboard::shortcut_key(input) == Some('q')
                {
                    return Some(if mods.alt_key() {
                        RoutedKey::HardQuit
                    } else {
                        RoutedKey::Quit
                    });
                }
                if input.logical_key == Key::Named(NamedKey::Enter) {
                    self.retry_startup();
                }
            }
            return None;
        }
        #[cfg(all(feature = "browser", target_os = "macos"))]
        if self.browser_key(input) {
            self.keyboard.consumed(input.physical_key, input.state);
            return None;
        }
        if self.inline_key(input) || self.rich_key(input) {
            self.keyboard.consumed(input.physical_key, input.state);
            return None;
        }
        if self.overlay_key(input) {
            self.keyboard.consumed(input.physical_key, input.state);
            return None;
        }
        if self.cartridge_key(input) {
            self.keyboard.consumed(input.physical_key, input.state);
            return None;
        }
        if input.state.is_pressed() {
            self.focus.controller.key_pressed(Instant::now());
        }
        let modes = self
            .focus
            .stage
            .as_ref()
            .and_then(|stage| stage.focused)
            .and_then(|seat| {
                self.live_state
                    .as_ref()?
                    .screens
                    .get(&seat)
                    .map(|screen| screen.modes)
            });
        let routed = if self.terminal_copy_shortcut(input) {
            finish_route(&mut self.keyboard, input, RoutedKey::TerminalCopy)
        } else if self.document.open
            || (self.launcher.is_none()
                && (self.local_tab.is_some() || self.composer.view.focus || self.reject_focus))
        {
            let routed = self.route_chrome(input, modes.unwrap_or_default());
            finish_route(&mut self.keyboard, input, routed)
        } else {
            // The live PTY boundary keeps physical repeat/release
            // suppression and the focused Screen's actual modes.
            route_input(
                &mut self.keyboard,
                input,
                modes.unwrap_or_default(),
                self.launcher
                    .as_ref()
                    .map(|launcher| launcher.launcher.query.as_str()),
            )
        };
        match self.dispatch_chrome(routed) {
            None => {}
            Some(key @ (RoutedKey::Quit | RoutedKey::HardQuit)) => return Some(key),
            Some(RoutedKey::Scroll(motion)) => {
                if let Some(seat) = self.focus.stage.as_ref().and_then(|s| s.focused) {
                    let page = self
                        .live_state
                        .as_ref()
                        .and_then(|model| model.screens.get(&seat))
                        .map_or(1, |screen| screen.rows.saturating_sub(1).max(1))
                        as i64;
                    let request = match motion {
                        ScrollKey::PageUp => ScrollRequest::lines(page),
                        ScrollKey::PageDown => ScrollRequest::lines(-page),
                        ScrollKey::Top => ScrollRequest::top(),
                        ScrollKey::Live => ScrollRequest::live(),
                    };
                    self.scroll_pane(seat, request);
                }
            }
            Some(RoutedKey::Terminal(bytes)) => {
                if modes.is_some() {
                    self.send_terminal_bytes(bytes);
                }
            }
            Some(RoutedKey::Local) => {}
            Some(_) => unreachable!("chrome routed above"),
        }
        None
    }
    fn send_terminal_bytes(&mut self, bytes: Vec<u8>) {
        if let Some(seat) = self.focus.stage.as_ref().and_then(|stage| stage.focused)
            && let Some(generation) = self
                .live_state
                .as_ref()
                .and_then(|model| model.ui.seats.get(&seat))
                .map(|seat| seat.process_generation)
        {
            self.queue(live::UiMsg::Input {
                seat,
                generation,
                id: bbt_mux::Ulid::new(),
                bytes,
            });
        }
    }
    fn apply_ui(
        &mut self,
        id: bbt_mux::Ulid,
        request: bbt_proto::gui::UiRequest,
    ) -> Result<Option<UiSpawnCapture>, String> {
        use bbt_proto::gui::{UiRequest, UiTarget};
        match request {
            UiRequest::Input(inputs) => {
                if !self.test_account
                    || self
                        .live_state
                        .as_ref()
                        .and_then(|s| s.identity.as_ref())
                        .and_then(|identity| identity.private_test_run)
                        .is_none()
                {
                    return Err(
                        "test_account_required: native input requires a verified test account"
                            .into(),
                    );
                }
                use bbt_proto::gui::UiInput;
                for input in &inputs {
                    input.validate().map_err(str::to_owned)?;
                    match input {
                        UiInput::Key { .. } => {
                            let key = self.keyboard.structured(input)?;
                            if matches!(
                                route_key(&key, 0, None),
                                RoutedKey::Quit | RoutedKey::HardQuit
                            ) {
                                return Err("invalid_ui_input: use app stop for shutdown".into());
                            }
                            self.key_input(&key);
                        }
                        UiInput::Preedit { text, cursor } => {
                            self.ime_input(Ime::Preedit(text.clone(), *cursor))
                        }
                        UiInput::Commit { text } => self.ime_input(Ime::Commit(text.clone())),
                        UiInput::CancelComposition => self.ime_input(Ime::Disabled),
                        UiInput::Click { x, y, modifiers } => {
                            let original = self.modifiers;
                            self.modifiers = keyboard::structured_modifiers(*modifiers).state;
                            self.pointer_pressed([*x as f32, *y as f32]);
                            self.pointer_released();
                            self.modifiers = original;
                        }
                        UiInput::Wheel { x, y, dy } => {
                            self.pointer = [*x as f32, *y as f32];
                            self.mouse_wheel(MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0., f64::from(*dy))));
                        }
                    }
                }
            }
            UiRequest::NotificationForeground { frontmost } => {
                self.notification_foreground_allowed()?;
                self.set_frontmost(frontmost);
                if let Some(effects) = &mut self.ui_collect {
                    effects.push(UiEffect::NotificationForeground(frontmost));
                }
            }
            UiRequest::SwarmWorkdir { swarm, path } => {
                self.set_swarm_workdir(bbt_proto::SwarmId::from_u128(swarm.0), path)?;
            }
            UiRequest::LauncherWheel { lines } => self.scroll_launcher(-(lines as f32) * 28.),
            UiRequest::SidebarWheel { lines } => {
                self.scroll_sidebar(-(lines as f32) * 28.);
            }
            UiRequest::ChatWheel { dy } => {
                self.scroll_sidebar_section(false, dy)?;
            }
            UiRequest::TaskWheel { dy } => {
                self.scroll_sidebar_section(true, dy)?;
            }
            UiRequest::Drag { from, to } => {
                let resized = self.drag_sidebar(from.map(|v| v as f32), to.map(|v| v as f32))?;
                if let Some(vertical) = resized
                    && let Some(effects) = &mut self.ui_collect
                {
                    if vertical {
                        effects.push(UiEffect::SidebarLayout(
                            self.preferences.preferences.sidebar,
                        ));
                        effects.push(UiEffect::Preferences { saved: true });
                    } else {
                        effects.push(UiEffect::SidebarWidth(
                            self.sidebar_width.expect("completed resize"),
                        ));
                    }
                }
            }
            UiRequest::TerminalSelect { from, to, shift } => {
                let at = from.map(|n| n as f32);
                let original = self.modifiers;
                self.modifiers.set(ModifiersState::SHIFT, shift);
                self.pointer_pressed(at);
                self.modifiers = original;
                if self.ui_selection.dragging {
                    self.ui_selection
                        .extend(to.map(|n| n as f32), self.scene.text_metrics());
                } else if self.terminal_selection.dragging {
                    self.extend_terminal_selection(to.map(|n| n as f32));
                } else {
                    return Err("selection_unavailable: drag must start in displayed terminal or selectable UI text".into());
                }
                self.pointer_released();
            }
            UiRequest::Copy => {
                self.desktop_action(bboxy450_term_desktop::Action::Copy);
            }
            UiRequest::RightClick { x, y } => {
                let at = [x as f32,y as f32];
                #[cfg(all(feature = "browser", target_os = "macos"))]
                if self.browser_click(at, 2, true) {
                    self.browser_click(at, 2, false);
                    return Ok(None);
                }
                self.overlay_right_click(at);
            }
            UiRequest::Click { x, y } => {
                self.pointer_pressed([x as f32, y as f32]);
                self.pointer_released();
            }
            UiRequest::Compose(request) => self.compose_ui(request)?,
            UiRequest::PasteImage { path } => {
                let pasted = self.composer_start_image_paste(
                    bboxy450_term::composer_images::Source::File(path.into()),
                )?;
                if let Some(effects) = &mut self.ui_collect {
                    effects.push(UiEffect::ImagePaste(pasted));
                }
            }
            UiRequest::Spawn(pick) => {
                let model = self.live_state.as_deref().ok_or("ui_not_ready: no model")?;
                let stage = self.focus.stage.as_ref().unwrap_or(&model.ui.window.stage);
                let captured = bboxy450_term::launcher::operator_placement(
                    *pick,
                    model,
                    stage,
                    self.scene.layout_revision(),
                )?;
                let op = bbt_mux::Ulid::new();
                if self.document.open {
                    self.close_document();
                }
                if self.local_tab.is_some() {
                    self.close_local_tab();
                }
                if self.launcher.is_some() {
                    self.close_launcher();
                }
                self.queue(live::UiMsg::SpawnSpec {
                    id: op,
                    spec: Box::new(captured.spec.clone()),
                });
                return Ok(Some(UiSpawnCapture {
                    op,
                    swarm: captured.spec.swarm,
                    placement: captured
                        .spec
                        .placement
                        .clone()
                        .expect("explicit captured placement"),
                    layout_revision: captured.layout_revision,
                    seat: None,
                    seat_row: None,
                }));
            }
            UiRequest::Clock(command) => {
                if !self.test_account {
                    return Err(
                        "test_account_required: UI clock control requires a test-account owner"
                            .into(),
                    );
                }
                let frame = self.clock.apply(command)?;
                if let Some(effects) = &mut self.ui_collect {
                    effects.push(UiEffect::Clock {
                        state: frame.state,
                        landed: self.animation_landing,
                    });
                }
                if let Some(pacer) = &self.pacer {
                    pacer.set_active(
                        !self.clock.is_frozen()
                            && !self.occluded
                            && (self.animate || self.scene.animating(self.clock.now()) || self.task_panel_animating()),
                    )?;
                }
            }
            UiRequest::Resize { cols, rows } => {
                let empty = bboxy450_term::model::Model::default();
                let model = self.live_state.as_deref().unwrap_or(&empty);
                let scale = self.window.as_ref().map_or(1., |w| w.scale_factor() as f32);
                let target = cell_grid_size(model, cols, rows, scale);
                if self.window.is_some() {
                    self.pending_resize =
                        Some(LogicalSize::new(f64::from(target[0]), f64::from(target[1])));
                } else {
                    self.requested_size = Some(target);
                }
                if let Some(effects) = &mut self.ui_collect {
                    effects.push(UiEffect::Size(target));
                }
            }
            UiRequest::Open(UiTarget::Launcher) => self.open_launcher(),
            UiRequest::Open(UiTarget::Graph) => self.open_graph(),
            UiRequest::Open(UiTarget::Settings) => self.open_settings("Account"),
            UiRequest::Open(UiTarget::Docs(path)) => self.open_document(path),
            UiRequest::Open(UiTarget::Artifact {id,revision,place}) => self.open_artifact_pane(id,revision,place)?,
            UiRequest::Open(UiTarget::Browser(url)) => self.open_browser_pane(None, url)?,
            UiRequest::Key(keys) => {
                for (applied, key) in keys.into_iter().enumerate() {
                    let input = chrome_input(&key)?;
                    if self.overlay_key(&input) {
                        continue;
                    }
                    let modes = self
                        .focus
                        .stage
                        .as_ref()
                        .and_then(|s| s.focused)
                        .and_then(|seat| {
                            self.live_state
                                .as_ref()?
                                .screens
                                .get(&seat)
                                .map(|s| s.modes)
                        })
                        .unwrap_or_default();
                    let routed = self.route_chrome(&input, modes);
                    if matches!(
                        routed,
                        RoutedKey::Terminal(_)
                            | RoutedKey::Scroll(_)
                            | RoutedKey::Local
                            | RoutedKey::Quit
                            | RoutedKey::HardQuit
                    ) {
                        return Err(format!(
                            "ui_key_not_applicable: {key} after {applied} earlier chrome keys; terminal input uses seat key"
                        ));
                    }
                    if self.dispatch_chrome(routed).is_some() {
                        return Err("ui_key_not_applicable".into());
                    }
                }
            }
            UiRequest::Scroll { seat, motion } => {
                let seat = SeatId::from_u128(seat.0);
                if self.local_tab.is_some()
                    || self.document.open
                    || self.launcher.is_some()
                    || !self.pane_bounds.iter().any(|(id, _)| *id == seat)
                {
                    return Err("not_on_screen: requested scroll pane is not visible".into());
                }
                let screen = self
                    .live_state
                    .as_ref()
                    .and_then(|model| model.screens.get(&seat))
                    .ok_or("history_view_unavailable")?;
                let page = i64::try_from(screen.rows.saturating_sub(1).max(1))
                    .map_err(|_| "history_dimensions_unsupported")?;
                let request = match motion {
                    bbt_proto::gui::UiScroll::Top => ScrollRequest::top(),
                    bbt_proto::gui::UiScroll::Bottom => ScrollRequest::live(),
                    bbt_proto::gui::UiScroll::PageUp => ScrollRequest::lines(page),
                    bbt_proto::gui::UiScroll::PageDown => ScrollRequest::lines(-page),
                    bbt_proto::gui::UiScroll::Row(row) => ScrollRequest::row(row),
                };
                self.scroll_pane(seat, request.correlated(id));
            }
            UiRequest::Focus { .. }
            | UiRequest::SpawnGate(_)
            | UiRequest::NotificationClick { .. }
            | UiRequest::Seats
            | UiRequest::ClipboardRead
            | UiRequest::Layout => {
                return Err("UI request uses the frame acknowledgment path".into());
            }
        }
        Ok(None)
    }
    /// Inspect the exact document paint vector that the caller submits once.
    fn document_paint(
        &mut self,
        frame: u64,
    ) -> (
        Option<Vec<bbt_ui::components::Paint>>,
        Option<bbt_proto::gui::UiDocumentObservation>,
    ) {
        let mut document_paints = self
            .document_layout
            .as_ref()
            .map(scene::DocumentLayout::paint);
        let document_observation = self
            .ui_observe
            .then_some(())
            .and(self.live_state.as_ref())
            .and_then(|model| {
                let run = documents::observation::admitted_test_run(
                    model.identity.as_ref(),
                    self.document_headless,
                )?;
                let source = self.document.observation_source()?;
                let document = self.document_layout.as_ref()?;
                if document.source.as_ref() != Some(&source) {
                    return None;
                }
                documents::observation::collect(
                    &document.layout,
                    document_paints.as_deref()?,
                    source,
                    run,
                    frame,
                )
            });
        if let (Some(paints), Some(doc)) = (&mut document_paints, &self.document.prepared) {
            self.embeds.paint(app_cartridge::Host::Document(doc.reference.id.clone()), paints,
                self.document_layout.as_ref().and_then(|l| l.regions.viewport).unwrap_or_default(), &self.proxy,self.pointer, self.window.as_ref().map_or(1., |w| w.scale_factor() as f32));
        }
        (document_paints, document_observation)
    }
    fn ui_layout(
        &self,
        size: [f32; 2],
        layouts: &[bbt_ui::components::Layout],
        document_observation: Option<bbt_proto::gui::UiDocumentObservation>,
    ) -> Result<bbt_proto::gui::UiLayout, String> {
        use bbt_proto::gui::{UiLayout, UiPane};
        let model = self.live_state.as_ref().ok_or("ui_not_ready: no model")?;
        let stage = self.focus.stage.as_ref().unwrap_or(&model.ui.window.stage);
        let scale = self.window.as_ref().map_or(1., |w| w.scale_factor() as f32);
        let (_, sizes) = pane_controls(
            model,
            &self.pane_bounds,
            &self.watched,
            &BTreeMap::new(),
            stage.focused,
            scale,
            self.verify.grid_size,
        );
        let mut terminal_text = 16 * 1024;
        let panes = self
            .pane_bounds
            .iter()
            .filter_map(|(seat, rect)| {
                let (cols, rows) = sizes.iter().find(|(id, _)| id == seat)
                    .map(|(_, (_, cols, rows))| (*cols, *rows))
                    .or_else(|| model.browser_panes.contains_key(seat).then_some((0, 0)))?;
                Some(UiPane {
                    seat: bbt_mux::Ulid::from(seat.0.0),
                    rect: rect_array(*rect),
                    cols,
                    rows,
                    focused: stage.focused == Some(*seat),
                    scroll: model
                        .scroll
                        .position(*seat, model.history.get(seat).map(Arc::as_ref)),
                    rendered: model
                        .prepared_screens
                        .get(seat)
                        .filter(|_| !self.rich_face(*seat))
                        .and_then(|source| {
                            self.frame_observations
                                .read(*seat, source, &mut terminal_text)
                                .map(|mut rendered| {
                                    rendered.pixel_size = model
                                        .frames
                                        .get(seat)
                                        .map(|grid| [grid.width, grid.height]);
                                    rendered
                                })
                        }),
                    historical: model
                        .history
                        .get(seat)
                        .filter(|_| !self.rich_face(*seat))
                        .and_then(|history| {
                            let source = model.prepared_screens.get(seat)?;
                            if !Arc::ptr_eq(&source.screen, &history.screen) {
                                return None;
                            }
                            let grid = model.frames.get(seat)?;
                            Some(bbt_proto::gui::UiHistoricalScreen {
                                top_row: history.top_row,
                                lines: bboxy450_term::frame_observation::bounded_lines(
                                    source,
                                    &mut terminal_text,
                                ),
                                pixel_size: [grid.width, grid.height],
                            })
                        }),
                })
            })
            .collect();
        let mut roots: Vec<_> = layouts.iter().collect();
        if let Some(page) = &self.local_page_layout {
            roots.push(&page.layout);
        }
        if let Some(dock) = &self.conversation_layout {
            roots.push(&dock.layout);
        }
        if let Some(launcher) = &self.launcher_layout {
            roots.push(launcher.solved());
        }
        if let Some(document) = &self.document_layout {
            roots.push(&document.layout);
        }
        if let Some(overlay) = self.app_overlays.tree() {
            roots.push(overlay);
        }
        let mut remaining = 4096;
        let mut remaining_text = 16 * 1024;
        let tree = roots
            .into_iter()
            .map(|l| ui_layout_node(l, &mut remaining, &mut remaining_text))
            .collect::<Result<_, _>>()?;
        let starting_stage = self.scene.starting_stage();
        let (swarm, tab, focused) = starting_stage.map_or(
            (stage.swarm, stage.tab, stage.focused),
            |(swarm, tab, focused)| {
                (
                    swarm,
                    tab,
                    focused.and_then(|slot| match slot {
                        bboxy450_term::starting::Slot::Seat(seat) => Some(seat),
                        bboxy450_term::starting::Slot::Launch(_) => None,
                    }),
                )
            },
        );
        let layout = UiLayout {
            artifacts: self.artifact_observation(),
            sidebar_sections: self.sidebar_section_positions(),
            notification_frontmost: self
                .notification_foreground_allowed()
                .is_ok()
                .then_some(self.frontmost),
            sidebar_open: self.scene.sidebar_open(),
            regions: self.interaction_regions(),
            test_clipboard: None,
            swarm_workdirs: model
                .ui
                .window
                .sidebar
                .swarms
                .iter()
                .filter_map(|row| {
                    row.workdir
                        .as_ref()
                        .map(|path| (bbt_mux::Ulid(row.id.0.0), path.clone()))
                })
                .collect(),
            frame_seq: 0, // filled only by the actual produced-frame callback
            layout_revision: Some(self.scene.layout_revision()),
            clock: Some(self.clock_frame.state),
            size,
            swarm: swarm.map(|id| bbt_mux::Ulid::from(id.0.0)),
            tab: tab.map(|id| bbt_mux::Ulid::from(id.0.0)),
            focused: focused.map(|id| bbt_mux::Ulid::from(id.0.0)),
            launcher_open: self.launcher.is_some(),
            launcher_params: self
                .launcher
                .as_ref()
                .and_then(|l| l.launcher.params.as_ref())
                .map(|p| bbt_proto::gui::UiLauncherParams {
                    launch: p.launch.id.clone(),
                    runs: p.runs.clone(),
                    fields: p
                        .fields
                        .iter()
                        .map(|f| bbt_proto::gui::UiSpawnField {
                            label: f.label().into(),
                            value: f.value.clone(),
                            source: f.source.label().into(),
                            fixed: f.fixed,
                        })
                        .collect(),
                    editing: p.editing.map(|i| p.fields[i].key.label().into()),
                    choosing: p.choosing.map(|i| p.fields[i].key.label().into()),
                }),
            page: self.local_tab.as_ref().map(|tab| {
                match tab {
                    LocalTab::Graph(_) => "graph",
                    LocalTab::Settings { .. } => "settings",
                }
                .to_owned()
            }),
            document: self.document.open.then(|| self.document.target.clone()),
            document_observation,
            rich_observation: self.rich_observation(),
            panes,
            tree,
            spawned: None,
            starting: self.starting_layout(layouts),
            seats: None,
            pasted_image: self.ui_wait.as_ref().and_then(|wait| {
                wait.effects.iter().find_map(|effect| {
                    let UiEffect::ImagePaste(id) = effect else {
                        return None;
                    };
                    let image = self
                        .composer
                        .view
                        .attach
                        .iter()
                        .find(|a| a.kind == "image" && a.id == *id && !a.path.is_empty())?;
                    Some(bbt_proto::gui::UiImagePaste {
                        id: id.clone(),
                        marker: image.title.clone(),
                        path: image.path.clone(),
                    })
                })
            }),
            composed: self.ui_wait.as_ref().and_then(|wait| {
                wait.effects.iter().find_map(|effect| {
                    if let UiEffect::Compose(sent) = effect {
                        self.composed_frame(sent)
                    } else {
                        None
                    }
                })
            }),
        };
        if serde_json::to_vec(&layout)
            .map_err(|e| e.to_string())?
            .len()
            > 128 * 1024
        {
            return Err("ui_layout_oversize: solved layout exceeds 128 KiB".into());
        }
        Ok(layout)
    }
    fn solve_ui(&mut self, logical: [f32; 2]) -> Result<Vec<bbt_ui::components::Layout>, String> {
        self.scene.set_pane_views(self.rich_header_views());
        self.clock_frame = self.clock.frame();
        self.scene.advance_sidebar_motion(self.clock_frame.now);
        self.scene.sidebar_layout = self.effective_sidebar_layout();
        self.solved_size = logical;
        if let Some(width) = self.sidebar_width {
            self.scene.sidebar_width = width;
        }
        for (key, open) in &self.sidebar_accordion_overrides {
            self.scene.set_sidebar_open(key, *open);
        }
        self.solve_conversation(logical)?;
        let dock = self.conversation_layout.as_ref().map_or(0., |l| l.height);
        self.scene.sidebar_scroll = self.sidebar_scroll.unwrap_or_else(|| {
            self.live_state
                .as_ref()
                .map_or(0., |m| m.ui.window.sidebar.scroll)
        });
        let local = self.local_tab.is_some();
        let effects = self.animation_start.is_some() || self.animate;
        let now = self.clock_frame.now;
        let layout = |scene: &scene::Scene| {
            if local {
                scene.local_page_chrome_at(logical, dock, now)
            } else {
                scene.layout_docked_at(logical, effects, dock, now)
            }
        };
        let mut layouts = layout(&self.scene)?;
        if let Some(swarm) = self.sidebar_reveal
            && let Some(scroll) = self.scene.swarm_folder_scroll(&layouts, swarm)
        {
            self.sidebar_reveal = None;
            if scroll != self.scene.sidebar_scroll {
                self.scene.sidebar_scroll = scroll;
                self.sidebar_scroll = Some(scroll);
                layouts = layout(&self.scene)?;
            }
        }
        self.local_page_layout = self
            .local_tab
            .as_ref()
            .map(|tab| match tab {
                LocalTab::Graph(graph) => {
                    self.scene
                        .graph_page_layout(logical, dock, &graph.checklist, graph.scroll)
                }
                LocalTab::Settings { controller, swarm } => {
                    let view = self.settings_view(&controller.section);
                    let custody_notice = (controller.section == "Account")
                        .then(|| self.custody.notice())
                        .flatten();
                    let issue = self
                        .preferences
                        .error
                        .as_deref()
                        .or(controller.error.as_deref())
                        .or(self.role_settings.error.as_deref())
                        .or(custody_notice);
                    let status = issue.unwrap_or(
                        if self.preferences.saved()
                            && !self
                                .role_settings
                                .applied(&self.preferences.preferences.role_catalog())
                        {
                            "applying roles"
                        } else if self.preferences.saved() {
                            "saved"
                        } else if !self.preferences.loaded {
                            "loading"
                        } else {
                            "saving"
                        },
                    );
                    let status = if self.focus.stage.as_ref().and_then(|s| s.swarm) != *swarm {
                        format!("{status} · local to original swarm")
                    } else {
                        status.into()
                    };
                    self.scene.settings_page_layout(
                        logical,
                        &view,
                        &controller.presentation(),
                        &status,
                    )
                }
            })
            .transpose()?;
        if let (Some(LocalTab::Graph(graph)), Some(layout)) =
            (&mut self.local_tab, &self.local_page_layout)
        {
            graph.scroll = graph.scroll.min(layout.max_scroll);
        }
        if let (Some(LocalTab::Settings { controller, .. }), Some(layout)) =
            (&mut self.local_tab, &self.local_page_layout)
        {
            controller.scroll = controller.scroll.min(layout.max_scroll);
        }
        let bounds = self.scene.pane_bounds(&layouts);
        self.task_regions = self.scene.task_regions(&layouts);
        self.close_regions = self.scene.close_regions(&layouts);
        self.starting_close_regions = self.scene.starting_close_regions(&layouts);
        self.swarm_folder_regions = self.scene.swarm_folder_regions(&layouts);
        self.focus_bounds = self.scene.focus_bounds(&layouts);
        self.navigation_regions = self.scene.navigation_regions(&layouts);
        self.sidebar_viewport = self.scene.sidebar_extent(&layouts);
        self.sidebar_resize_region = self.scene.sidebar_resize_region(&layouts, logical);
        self.pane_bounds = bounds;
        self.rich_sync();
        self.solve_launcher(logical)?;
        self.solve_app_overlay(logical)?;
        if self.document.open {
            let context = self.scene.ui_context();
            if self
                .document_layout
                .as_ref()
                .is_none_or(|layout| !layout.matches(logical, context))
            {
                let layout = self.scene.document_layout(logical, &self.document)?;
                self.document.scroll.scroll([0.; 2], layout.regions.extent);
                self.document_layout = Some(layout);
            }
        } else {
            self.document_layout = None;
        }
        if let Some(model) = &self.live_state
            && model.metadata_initialized
        {
            let stage = self.focus.stage.as_ref().unwrap_or(&model.ui.window.stage);
            let mut state = bboxy450_term::window_state::capture(
                model,
                stage,
                logical,
                self.window_last.as_ref(),
            );
            state.pane_faces = self.pane_faces.clone();
            state.rich_cursors = self.rich_cursors.clone();
            state.sidebar_scroll = self.scene.sidebar_scroll;
            state.sidebar_width = self.scene.sidebar_width;
            state.open_swarms = self
                .scene
                .open_swarms
                .iter()
                .map(|id| bbt_mux::Ulid(id.0.0))
                .collect();
            state.sidebar_sections_closed =
                self.scene.sidebar_sections_closed.iter().cloned().collect();
            state.chat_all = self.chat_all();
            if self.window_last.as_ref() != Some(&state) {
                self.window_last = Some(state.clone());
                self.queue(live::UiMsg::WindowState(state));
            }
        }
        self.titlebar.retain(&layouts);
        let mut text_runs = Vec::new();
        let clip = Rect::new(0., 0., logical[0], logical[1]);
        if let Some(doc) = &self.document_layout {
            self.scene.selection_runs(&doc.layout, clip, &mut text_runs);
        } else if !self.app_overlays.open() && self.launcher.is_none() {
            if let Some(page) = &self.local_page_layout {
                self.scene
                    .selection_runs(&page.layout, clip, &mut text_runs);
            }
            if let Some(chat) = &self.conversation_layout {
                self.scene
                    .selection_runs(&chat.layout, clip, &mut text_runs);
            }
            for (id, _) in &self.pane_bounds {
                if self.rich_face(*id)
                    && let Some(pane) = self.rich_panes.get(id)
                    && !pane.painted().is_empty()
                {
                    text_runs.extend(pane.snapshot.text_runs.iter().cloned());
                }
            }
        }
        self.ui_selection.retain(text_runs);
        self.update_cursor();
        self.chat_scroll.layout_solved();
        self.task_wheel.layout_solved();
        self.sidebar_wheel.layout_solved();
        Ok(layouts)
    }
    /// Data and focus may change between ticks; only a usable frame projects
    /// their newest state. A refused drawable leaves the pending work intact.
    fn project_scene(&mut self, frame_ready: bool) {
        if !frame_ready {
            return;
        }
        if self.scene_dirty {
            let Some(model) = &self.live_state else {
                return;
            };
            self.scene.set_model_with_clock(
                model,
                self.focus.stage.as_ref().unwrap_or(&model.ui.window.stage),
                &self.clock,
            );
            self.scene.set_starting(
                &self.starting,
                model,
                self.focus.stage.as_ref().unwrap_or(&model.ui.window.stage),
            );
            self.scene_dirty = false;
            if let Some(stall) = &self.stall {
                stall.model_applied();
            }
        }
        if self.scene.advance_restarts(self.clock.now()) {
            self.refresh_conversation();
        }
    }
    // Layout/watch work drained the current model; a later IO publication must wake us.
    // This retires no produced frame and keeps the bootstrap gate intact.
    fn window_data_wait(&self) {
        self.updates.complete_drain();
        self.live_updates.complete_drain();
    }
    fn window_restore_waits(&self) -> bool {
        self.live_state.as_ref().is_some_and(|model| {
            self.pane_bounds.iter().any(|(id, _)| {
                if model.leaf(id) {return false;}
                model.window_waiting.contains(id)
                    || (self.window_first_frame && !model.frames.contains_key(id))
            })
        })
    }
    fn complete_paint_sources(&mut self) {
        self.window_first_frame = false;
        self.updates.complete_drain();
        self.live_updates.complete_drain();
    }
    fn redraw(&mut self) -> Result<(), String> {
        // Delivery retires only the queued callback. Paint remains pending
        // through a missing tick/drawable until a frame is actually drawn.
        self.redraw_queued.set(false);
        if self.gpu.is_none() {
            // A producer may wake us before GPU preparation finishes. Drain
            // admission even on an empty frame, or GPU-ready can lose its wake.
            let sources = self.inbox.dirty.drain();
            self.wake_counters.borrow_mut().drained(&sources);
            if self.smoke_wake_seen
                && let Some(open) = self.smoke_bootstrap.take()
            {
                self.logger
                    .write("smoke bootstrap: early producer handled before GPU ready");
                let _ = open.send(());
            }
            self.install_gpu()?;
            if self.gpu.is_none() {
                return Ok(());
            }
        }
        let frame_cpu = Instant::now();
        let size = self.window.as_ref().unwrap().inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        // Reconfigure at the frame boundary. AppKit may enqueue Resized from
        // inside another native callback; surface configuration can itself
        // dispatch AppKit events and must not nest that resize callback.
        if self
            .gpu
            .as_ref()
            .is_some_and(|gpu| gpu.config.width != size.width || gpu.config.height != size.height)
        {
            // Detach the display link and its old-size drawables before
            // reconfiguring the layer, then bind it to the new size.
            let native = self.pacer.as_ref().is_some_and(DisplayLink::is_metal);
            self.pacer.take();
            if native {
                self.gpu
                    .as_mut()
                    .unwrap()
                    .resize_native(size.width, size.height)?;
            } else {
                self.gpu.as_mut().unwrap().resize(size.width, size.height);
            }
            let gpu = self.gpu.as_ref().unwrap();
            #[cfg(target_os = "linux")]
            let display = 0;
            #[cfg(target_os = "macos")]
            let display = self
                .window
                .as_ref()
                .unwrap()
                .current_monitor()
                .map_or(0, |monitor| monitor.native_id());
            let pacer = DisplayLink::new(
                &gpu.surface,
                display,
                self.maximum_hz,
                self.inbox.dirty.source(display_link::TICK_SOURCE),
                self.pacing,
            )?;
            pacer.set_active(self.animate && !self.occluded && !self.clock.is_frozen())?;
            self.pacer = Some(pacer);
            self.request_redraw();
        }
        let mut phases = Phases::default();
        let start = Instant::now();
        let projections_before =
            bbt_rt::diagnostics::calls(bbt_rt::diagnostics::Phase::UiProjection);
        let sources = self.drain();
        self.rich_drain();
        if wake_action(&sources, false) == WakeAction::Invalidate {
            self.normal_redraw.set(true);
        }
        // A native redraw can consume data before its queued Wake arrives.
        // If no drawable is pending, preserve that invalidation before the
        // later empty Wake is ignored.
        if self
            .pacer
            .as_ref()
            .is_some_and(|pacer| pacer.is_metal() && !pacer.is_active())
            && wake_action(&sources, false) == WakeAction::Invalidate
        {
            self.request_redraw_sources(&sources);
        }
        // Drain the coalesced dirty flag before consuming its latest tick, so a
        // concurrent CV callback cannot publish a tick without a future wake.
        let mut tick = self.pacer.as_ref().and_then(DisplayLink::take_tick);
        let fifo = self.pacer.as_ref().is_none_or(DisplayLink::is_fifo);
        let metal = self.pacer.as_ref().is_some_and(DisplayLink::is_metal);
        if self.occluded
            || (metal && tick.is_none())
            || (self.animate && self.animation_start.is_some() && !fifo && tick.is_none())
        {
            if metal && tick.is_none() {
                self.wake_counters.borrow_mut().tickless();
                bbt_rt::diagnostics::span(bbt_rt::diagnostics::Phase::TicklessRedraw).finish(
                    bbt_rt::diagnostics::calls(bbt_rt::diagnostics::Phase::UiProjection)
                        .unwrap_or(0)
                        .saturating_sub(projections_before.unwrap_or(0)),
                    0,
                );
            }
            return Ok(());
        }
        let frame = self
            .gpu
            .as_mut()
            .unwrap()
            .acquire(tick.as_mut().and_then(|tick| tick.drawable.take()))?;
        if self.attention_requested
            && !self.normal_redraw.get()
            && !self.verify.full_scene_pulse
            && self.gpu.as_ref().unwrap().can_draw_attention()
            && let Some(acquired) = frame
        {
            self.clock_frame = self.clock.frame();
            let origins = &self.attention_origins;
            let now = self.clock_frame.now;
            let scale = self.window.as_ref().unwrap().scale_factor() as f32;
            let rendered = self.gpu.as_mut().unwrap().draw_attention(
                acquired, self.meter.total_frames() + 1, scale,
                self.clock_frame.time_ms,
                |ops| scene::Scene::update_attention_paint(origins, ops, now),
            )?;
            if let Some((encode, wait)) = rendered {
                self.gui_frames.pulse += 1;
                self.redraw_pending.set(false);
                self.attention_requested = false;
                self.complete_paint_sources();
                self.wake_counters.borrow_mut().frame();
                let _ = self.meter.record(Instant::now(), Phases { encode, present_wait: wait, ..Default::default() });
                self.last_presented = Some(std::time::SystemTime::now());
                self.gpu.as_ref().unwrap().collect_gpu(&mut self.budget, |_| {});
                self.pace_after_frame()?;
            } else {
                self.request_redraw();
            }
            return Ok(());
        }
        let project_start = self.stall.as_ref().map(|_| Instant::now());
        self.project_scene(frame.is_some());
        let project_scene = project_start.map(|start| start.elapsed());
        let Some(frame) = frame else {
            if (self.animate && fifo)
                || !self.inbox.messages.is_empty()
                || !self.inbox.output.is_empty()
            {
                self.request_redraw();
            }
            return Ok(());
        };
        phases.drain = start.elapsed().saturating_sub(frame.wait());
        let scale = self.window.as_ref().unwrap().scale_factor() as f32;
        let logical = [size.width as f32 / scale, size.height as f32 / scale];
        let start = Instant::now();
        if let Some(prepared) = &self.document.prepared
            && let Err(reason) = self
                .gpu
                .as_mut()
                .unwrap()
                .install_document_images(&prepared.images)
        {
            self.document.image_failed(reason);
            self.document_layout = None;
        }
        for pane in self.rich_panes.values() {
            self.gpu
                .as_mut()
                .unwrap()
                .install_document_images(&pane.snapshot.images)?;
        }
        let layouts = self.solve_ui(logical)?;
        let pane_rasters = self.pane_rasters();
        self.gpu
            .as_mut()
            .unwrap()
            .install_document_images(&pane_rasters)?;
        self.attention_origins = self.scene.attention_frame_origins(&layouts);
        let bounds = self.pane_bounds.clone();
        self.focus_layout_ready();
        self.fit_verify_grid(&bounds, scale);
        self.watch_panes(&bounds, scale);
        if self.window_restore_waits() {
            self.window_data_wait();
            return Ok(());
        }
        if let Some(target) = self.restored_size {
            if (logical[0] - target[0]).abs() > 1. || (logical[1] - target[1]).abs() > 1. {
                return Ok(());
            }
            self.restored_size = None;
        }
        if !self.app_overlays.open()
            && let Some(launcher) = &self.launcher_layout
        {
            let caret = launcher.candidate_area();
            self.window.as_ref().unwrap().set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(caret.x, caret.y),
                winit::dpi::LogicalSize::new(caret.w, caret.h),
            );
        }
        if !self.app_overlays.open()
            && self.launcher.is_none()
            && (self.composer.view.focus || self.reject_focus)
            && let Some(layout) = &self.conversation_layout
        {
            let caret = if self.reject_focus {
                self.reject
                    .as_ref()
                    .and_then(|(id, _)| layout.actions.candidate_area(&id.to_string()))
                    .unwrap_or_else(|| layout.regions.candidate_area())
            } else {
                layout.regions.candidate_area()
            };
            self.window.as_ref().unwrap().set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(caret.x, caret.y),
                winit::dpi::LogicalSize::new(caret.w, caret.h),
            );
        }
        if !self.app_overlays.open()
            && self.launcher.is_none()
            && self.settings_ime()
            && let Some(regions) = self
                .local_page_layout
                .as_ref()
                .and_then(|page| page.settings.as_ref())
        {
            let caret = regions.caret.unwrap_or(regions.search);
            self.window.as_ref().unwrap().set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(caret.x, caret.y),
                winit::dpi::LogicalSize::new(caret.w, caret.h),
            );
        }
        if let Some(pane) = self.rich_target().and_then(|id| self.rich_panes.get(&id))
            && let Some(caret) = pane.snapshot.ime_caret
        {
            self.window.as_ref().unwrap().set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(pane.rect.x + caret.x, pane.rect.y + caret.y),
                winit::dpi::LogicalSize::new(caret.w, caret.h),
            );
        }
        phases.layout = start.elapsed();
        let overlay = self.overlay.then(|| {
            perf_hud(
                self.meter
                    .perf_record(Instant::now(), self.budget.gpu_mean(bbt_rt::HUD_FRAMES)),
            )
        });
        let start = Instant::now();
        let live = self.live_state.is_some();
        let (mut ops, rims) =
            bbt_ui::components::split_rims(self.scene.paint(&layouts, logical, None, None));
        if let Some(page) = &self.local_page_layout {
            ops.extend(page.paint());
        }
        let mut pane_overlay = if let Some(model) = &self.live_state {
            self.scene
                .history_foreground(model, &self.pane_bounds, scale)?
        } else {
            vec![]
        };
        pane_overlay.extend(self.paint_terminal_selection());
        self.embeds.begin();
        pane_overlay.extend(self.rich_paints());
        let cartridge_frames = self.cartridge_frames();
        pane_overlay.extend(self.artifact_paints());
        pane_overlay.extend(self.movement_paints());
        #[cfg(all(feature = "browser", target_os = "macos"))]
        let browser_frames = {
            let (toolbar, frames) = self.browser_present(scale);
            pane_overlay.extend(toolbar);
            frames
        };
        let (document_paints, document_observation) =
            self.document_paint(self.meter.total_frames() + 1);
        self.embeds.finish();
        // The conversation dock is painted between the pane foreground and the
        // rims; it travels as its own retained list so the GPU can keep it in
        // a layer while it is unchanged (gpu::draw_overlay).
        let retained = self
            .conversation_layout
            .as_ref()
            .map(|layout| layout.painted().clone());
        let mut overlay_after = self.scene.foreground_with_document(
            logical,
            self.launcher_layout.as_ref(),
            overlay.as_ref(),
            None,
            document_paints,
            rims,
        );
        overlay_after.push(bbt_ui::components::Paint::Draw(
            self.ui_selection.paint(self.scene.text_metrics()),
        ));
        overlay_after.extend(self.scene.error_overlay(logical, self.unread_errors));
        overlay_after.extend(self.paint_app_overlay());
        if self.pointer_inside {
            match self.titlebar.hit(self.pointer) {
                Some(desktop_window::Hit::Usage) => {
                    overlay_after.extend(self.scene.usage_tooltip(self.solved_size))
                }
                Some(desktop_window::Hit::Theme) => {
                    overlay_after.extend(self.scene.theme_tooltip(self.solved_size))
                }
                _ => {}
            }
        }
        overlay_after.extend(self.paint_startup_modal()?);
        let mut retained = retained;
        if !live {
            ops.append(&mut pane_overlay);
            if let Some(list) = retained.take() {
                ops.extend(list.iter().cloned());
            }
            ops.append(&mut overlay_after);
        }
        phases.draw = start.elapsed();
        let terminal_bounds: Vec<_> = self
            .pane_bounds
            .iter()
            .filter(|(id, _)| {
                !self.rich_face(*id)
                    && !self
                        .live_state
                        .as_ref()
                        .is_some_and(|m| m.leaf(id))
            })
            .copied()
            .collect();
        let cache_attention = !self.verify.full_scene_pulse
            && !self.animate && !self.overlay
            && !self.task_panel_animating()
            && !self.scene.transient_animating(self.clock_frame.now);
        self.gpu.as_mut().unwrap().set_attention_cache(cache_attention);
        if let Some((encode, wait)) = self.gpu.as_mut().unwrap().draw(
            ops,
            scale,
            self.clock_frame.time_ms,
            frame,
            self.meter.total_frames() + 1,
            self.live_state.as_ref().map(|model| gpu::Panes {
                model,
                bounds: &terminal_bounds,
                cartridges: &cartridge_frames,
                #[cfg(all(feature = "browser", target_os = "macos"))]
                browser: &browser_frames,
                focused: self.scene.focused(),
                overlay: pane_overlay,
                retained,
                overlay_after,
            }),
        )? {
            self.gui_frames.full += 1;
            self.normal_redraw.set(false);
            self.attention_requested = false;
            self.redraw_pending.set(false);
            self.complete_paint_sources();
            self.wake_counters.borrow_mut().frame();
            phases.encode = encode;
            phases.present_wait = wait;
            if let Some((phase, time)) = self.meter.record(Instant::now(), phases) {
                let gpu = self.gpu.as_ref().unwrap();
                let (p, e) = (gpu.passes, gpu.last_split);
                let ms = |d: Duration| d.as_secs_f64() * 1000.;
                self.logger.write(format!("hitch frame={} phase={phase} {:.3}ms cpu={:.3}ms drain={:.3} layout={:.3} draw={:.3} encode={:.3} present_wait={:.3} chrome={:.3} cells={:.3} overlay={:.3} composite={:.3} submit={:.3} passes={} flat={} clear={} path={} group={} blur={} material={} cells_p={} copy={} mask_misses={} shadow_req={} retained={:?}",self.meter.total_frames(),ms(time),ms(phases.cpu()),ms(phases.drain),ms(phases.layout),ms(phases.draw),ms(phases.encode),ms(phases.present_wait),ms(e.chrome),ms(e.cells),ms(e.overlay),ms(e.composite),ms(e.submit),p.passes(),p.flat,p.clear,p.path,p.group,p.blur,p.material,p.cells,p.copy,e.mask_misses,e.shadow_requests,e.retained));
            }
            // Under the meter, the render-pass mix of every 120th frame (R12-3 profiling).
            if self.overlay && self.meter.total_frames().is_multiple_of(120) {
                let p = self.gpu.as_ref().unwrap().passes;
                self.logger.write(format!(
                    "passes frame={} total={} flat={} clear={} path={} group={} blur={} material={} cells={} copy={}",
                    self.meter.total_frames(), p.passes(), p.flat, p.clear, p.path, p.group, p.blur, p.material, p.cells, p.copy
                ));
            }
            if self.animation_start.is_some() && self.animate {
                // The Metal path never waits for acquisition: include its full
                // redraw wall time, including overlay/import/present overhead.
                let cpu =
                    frame_cpu
                        .elapsed()
                        .saturating_sub(if metal { Duration::ZERO } else { wait });
                self.budget.cpu(self.meter.total_frames(), cpu);
            }
            if let Some(stall) = &mut self.stall
                && let Some(model) = &self.live_state
            {
                let cpu = bbt_rt::fault::thread_cpu_time().map_err(|e| e.to_string())?;
                stall.frame(
                    self.meter.total_frames(),
                    model,
                    &self.pane_bounds,
                    stall::FramePhases {
                        raw: phases,
                        project_scene,
                    },
                    cpu,
                    scale,
                );
            }
            let stall = &mut self.stall;
            self.gpu
                .as_ref()
                .unwrap()
                .collect_gpu(&mut self.budget, |sample| {
                    if let Some(stall) = stall {
                        stall.gpu_execution(sample.frame, sample.time);
                        stall.gpu_complete(sample.frame, sample.completed_at);
                    }
                });
            self.pace_after_frame()?;
            if self.meter.total_frames() == 1 {
                self.logger.write(format!(
                    "first frame: native scene presented, seats={}",
                    self.scene.seats.len()
                ));
                self.demo();
                if self.animate {
                    self.animation_start = Some((Instant::now(), self.meter.total_frames()));
                    self.pacer
                        .as_mut()
                        .unwrap()
                        .set_active(!self.occluded && !self.clock.is_frozen())?;
                    if self.cadence_test {
                        let proxy = self.proxy.clone();
                        bbt_rt::handle().spawn(async move {
                            tokio::time::sleep(Duration::from_secs(3)).await;
                            let _ = proxy.send_event(UiEvent::EndAnimation);
                        });
                    }
                }
            }
            if (!self.fake || self.last_update == 20)
                && self.capture_pending
                && (!self.document.open || self.document.settled())
                && (self.verify.grid_size.is_none() || self.verify.grid_ready)
                && let Some(path) = &self.capture
            {
                self.capture_pending = false;
                self.gpu
                    .as_ref()
                    .unwrap()
                    .capture(path.clone(), None, self.logger.clone(), |_| {});
                if self.verify.grid_hash {
                    self.dump_grid_hash(path.clone(), scale);
                }
            }
            self.last_presented = Some(std::time::SystemTime::now());
            self.remember_terminal_frame();
            self.starting_produced(self.meter.total_frames(), &layouts);
            if self.ui_observe {
                if let Some(model) = &self.live_state {
                    self.frame_observations.produced(
                        self.meter.total_frames(),
                        model,
                        self.pane_bounds.iter().map(|(seat, _)| *seat),
                    );
                }
                let layout = self.ui_layout(logical, &layouts, document_observation);
                self.present_ui(self.meter.total_frames(), layout);
                // An effect can settle during painting (a sidebar animation ending) with
                // no backend wake to drain; poll here so its frame target is still set.
                self.poll_ui_frame(self.meter.total_frames());
            }
            if !self.app_ready_sent
                && !self.backend_lost
                && self.live_state.is_some()
                && self.app_generation > 0
                && std::env::args().any(|arg| arg == "--app-ready")
            {
                self.app_ready_sent = true;
                let mut status = app_status(
                    "window",
                    std::env::args().any(|a| {
                        a == "--unattended"
                            || a == "--test-account"
                            || a.starts_with("--test-account=")
                    }),
                    true,
                    true,
                    self.live_state.as_deref().unwrap(),
                    self.app_generation,
                    self.meter.total_frames(),
                    1,
                );
                status.custody_backend = self.app_custody.clone();
                write_app_ready(status);
            }
            self.poll_focus();
            for ask in std::mem::take(&mut self.ctl_captures) {
                let frame = bbt_proto::gui::CaptureFrame {
                    stale: false,
                    occluded: false,
                    presented_at_ms: unix_ms(self.last_presented),
                    frame_seq: self.meter.total_frames(),
                    ..Default::default()
                };
                self.capture_for(ask, scale, frame);
            }
            if self.fake && self.last_update == 20 && !self.idle_scheduled {
                self.idle_scheduled = true;
                self.schedule_idle_check();
            }
        }
        if ((self.animate || self.verify.continuous_redraw) && fifo)
            || !self.inbox.messages.is_empty()
            || !self.inbox.output.is_empty()
        {
            self.request_redraw();
        }
        Ok(())
    }
}
impl ApplicationHandler<UiEvent> for App {
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let _callback = bbt_rt::diagnostics::callback(bbt_rt::diagnostics::Phase::AboutToWait);
        self.apply_notification_click();
        self.sync_role_settings();
        self.poll_attention_frame();
        if self.startup.visible && Instant::now() >= self.startup_tick {
            self.startup_tick = Instant::now() + Duration::from_secs(1);
            self.request_redraw();
        }
        let phone_page = matches!(
            &self.local_tab,
            Some(LocalTab::Settings { controller, .. }) if controller.section == "Phone"
        );
        if phone_page && Instant::now() >= self.phone_tick {
            self.phone_tick = Instant::now() + Duration::from_secs(1);
            self.local_page_layout = None;
            self.request_redraw();
        }
        let pending = self.custody.wake_at();
        if let Some(message) = self.custody.next(Instant::now(), !self.backend_lost) {
            self.queue(message);
        }
        if pending.is_some() && self.custody.wake_at().is_none() {
            self.pending_commands
                .retain(|message| !matches!(message, live::UiMsg::IdentityControl { .. }));
            self.local_page_layout = None;
            self.request_redraw();
        }
        event_loop.set_control_flow(
            self.pending_notification
                .map(|(_, at, _)| at + Duration::from_secs(30))
                .into_iter()
                .chain(self.custody.wake_at())
                .chain(self.role_settings.wake_at())
                .chain(self.startup.visible.then_some(self.startup_tick))
                .chain(phone_page.then_some(self.phone_tick))
                .chain(self.attention_tick)
                .min()
                .map_or(ControlFlow::Wait, ControlFlow::WaitUntil),
        );
        if let Some(size) = self.pending_resize.take()
            && let Some(window) = &self.window
        {
            let _ = window.request_inner_size(size);
        }
    }
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let _callback = bbt_rt::diagnostics::callback(bbt_rt::diagnostics::Phase::Resumed);
        event_loop.set_control_flow(ControlFlow::Wait);
        if self.window.is_none()
            && let Err(error) = self.init(event_loop)
        {
            self.fail(error, event_loop);
        }
    }
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UiEvent) {
        let _callback = bbt_rt::diagnostics::callback(match &event {
            UiEvent::Wake => bbt_rt::diagnostics::Phase::UserWake,
            UiEvent::StallPoll => bbt_rt::diagnostics::Phase::UserStallPoll,
            _ => bbt_rt::diagnostics::Phase::UserOther,
        });
        match event {
            UiEvent::IdleProbeHide => {
                if let Some(window) = &self.window { window.set_visible(false); }
            }
            UiEvent::Usage(update) => {
                self.scene.apply_usage(update);
                self.request_redraw();
            }
            UiEvent::Movement(read) => {
                let (rows, activity) = *read;
                if let Ok(activity) = &activity {
                    self.scene.apply_movement(Arc::new(activity.clone()));
                }
                self.movement_page.rows = Some(rows);
                self.movement_page.activity = Some(activity);
                self.request_redraw();
            }
            UiEvent::Update(update) => self.update_arrived(update),
            UiEvent::Wallets(lines) => {
                self.scene.apply_wallets(lines);
                self.request_redraw();
            }
            UiEvent::SeatTaskRetry(op) => {
                self.retry_seat_tasks(op);
            }
            UiEvent::ChatNoticeExpiry(id) => self.chat_notice_expired(id),
            UiEvent::TaskRetry(epoch) => {
                if self.task_records.retry_ready(epoch) {
                    self.task_reads();
                    self.request_redraw();
                }
            }
            UiEvent::TaskPanelTick(epoch) => self.task_panel_tick(epoch),
            UiEvent::DocumentRetry(epoch) => {
                if self.document.retry_ready(epoch) {
                    self.drive_document();
                    self.request_redraw();
                }
            }
            UiEvent::SwarmMetadataReply { op, result } => self.overlay_metadata_reply(op, result),
            UiEvent::Inbox(event) => self.inbox_event(event),
            UiEvent::DesktopAction(action, scancode) => {
                if self.startup.visible
                    && !matches!(
                        action,
                        bboxy450_term_desktop::Action::CloseWindow
                            | bboxy450_term_desktop::Action::HardQuit
                    )
                {
                    return;
                }
                self.consume_desktop_font_key(action, scancode);
                if let Some(hard) = self.desktop_action(action) {
                    if hard {
                        self.request_shutdown(event_loop);
                    } else {
                        self.request_close(event_loop);
                    }
                }
            }
            UiEvent::TitlebarDoubleClick => self.titlebar_double_click(),
            UiEvent::ComposerImageReady { id, result } => self.composer_image_ready(id, result),
            UiEvent::LocalTimeReady => {
                self.refresh_conversation();
                self.request_redraw();
            }
            UiEvent::LaunchDirectoryChecked {
                token,
                value,
                valid,
            } => {
                self.launch_directory_checked(token, value, valid);
            }
            UiEvent::SwarmFolderPicked { swarm, path } => {
                self.swarm_folder_pending = false;
                if let Some(path) = path
                    && let Err(reason) = self.set_swarm_workdir(swarm, Some(path))
                {
                    self.logger.write(reason);
                }
            }
            UiEvent::ErrorCount(count) => {
                if self.unread_errors != count {
                    self.unread_errors = count;
                    self.request_redraw();
                }
            }
            UiEvent::CommandsReady(ready) => self.commands_ready(ready),
            UiEvent::Notification(bboxy450_desktop_notifications::Response::Clicked(id)) => {
                self.notification_clicked(id)
            }
            UiEvent::DesktopNotification { id, episode } => {
                self.desktop_notification_clicked(id, episode)
            }
            UiEvent::Notification(bboxy450_desktop_notifications::Response::Dismissed(_)) => {}
            UiEvent::NotificationReady => {
                if let Some(worker) = &mut self.notifications {
                    worker.flush();
                }
            }
            UiEvent::NotificationError(reason) => self.logger.write(reason),
            UiEvent::Settings(snapshot) => {
                if self.preferences.accept(&snapshot) {
                    self.apply_preferences();
                    self.request_redraw();
                }
            }
            UiEvent::StallPoll => {
                let stall = &mut self.stall;
                if let Some(gpu) = &self.gpu {
                    gpu.collect_gpu(&mut self.budget, |sample| {
                        if let Some(stall) = stall {
                            stall.gpu_execution(sample.frame, sample.time);
                            stall.gpu_complete(sample.frame, sample.completed_at);
                        }
                    });
                }
                if let Some(stall) = &mut self.stall {
                    let wakes = self.wake_counters.borrow().snapshot().with_pending(
                        self.redraw_pending.get(),
                        !self.inbox.messages.is_empty(),
                        !self.inbox.output.is_empty(),
                    );
                    let result = stall.poll_with_wakes(
                        self.meter.total_frames(),
                        self.pacer.as_ref().map_or(0, DisplayLink::callbacks),
                        wakes,
                        self.maximum_hz,
                    );
                    if let Some(line) = stall.settle_line(!matches!(&result, Ok(None))) {
                        self.logger.write(line);
                    }
                    match result {
                        Ok(Some(report)) => {
                            if !report.failures.is_empty() {
                                self.error = Some(format!("r5-gate-failed: {:?}", report.failures));
                            }
                            event_loop.exit();
                        }
                        Err(error) => {
                            self.error.get_or_insert(error);
                            // The R5 IO owner has already completed teardown.
                            // Its final poll may also be the last timer wake.
                            event_loop.exit();
                        }
                        Ok(None) => {}
                    }
                }
            }
            UiEvent::DemoFinished => self.demo_finished = true,
            UiEvent::Capture => {
                self.capture_pending = true;
                self.request_redraw();
            }
            UiEvent::CloseFor { id, seat, undo } => {
                if let Some(window) = &self.window {
                    let scale = window.scale_factor() as f32;
                    let size = window.inner_size();
                    let logical = [size.width as f32 / scale, size.height as f32 / scale];
                    self.begin_close(id, seat, undo, logical, self.meter.total_frames());
                } else {
                    self.answer_ui(id, Err("endpoint_unavailable: window is not ready".into()));
                }
            }
            UiEvent::FocusFor(ask) => {
                self.begin_focus(ask);
                self.drain();
                self.request_redraw();
            }
            UiEvent::UiFor {
                id,
                request,
                prior_spawns,
            } => {
                let size = self
                    .window
                    .as_ref()
                    .map(|window| {
                        let scale = window.scale_factor() as f32;
                        let size = window.inner_size();
                        [size.width as f32 / scale, size.height as f32 / scale]
                    })
                    .ok_or_else(|| "endpoint_unavailable: window is not ready".to_owned());
                match size {
                    Ok(size) => {
                        self.begin_ui(id, request, size, self.meter.total_frames(), prior_spawns);
                    }
                    Err(reason) => self.answer_ui(id, Err(reason)),
                }
            }
            UiEvent::UiDeadline(id) => self.ui_deadline(id),
            UiEvent::StartingDeadline(op) => self.starting_deadline(op),
            UiEvent::FocusDeadline(id) => {
                if let Some(answer) = self.ctl_focus.expire(id) {
                    self.answer_focus(answer);
                }
            }
            UiEvent::CaptureFor(ask) => {
                if self.gpu.is_none() {
                    self.answer_capture(ask.id, Err("the window is not presenting".into()));
                    return;
                }
                match capture_step(false, self.occluded, self.meter.total_frames()) {
                    CaptureStep::Wait => {
                        let (proxy, id) = (self.proxy.clone(), ask.id);
                        bbt_rt::handle().spawn(async move {
                            tokio::time::sleep(CAPTURE_WAIT).await;
                            let _ = proxy.send_event(UiEvent::CaptureDeadline(id));
                        });
                        self.ctl_captures.push(ask);
                        self.request_redraw();
                    }
                    step => self.capture_now(ask, step),
                }
            }
            UiEvent::App(live::AppEvent::Ask { id, request }) => {
                if request == bbt_proto::gui::AppRequest::Activate
                    && let Some(window) = &self.window
                {
                    window.set_minimized(false);
                    window.focus_window();
                }
                let empty = bboxy450_term::model::Model::default();
                let mut status = app_status(
                    "window",
                    std::env::args().any(|a| {
                        a == "--unattended"
                            || a == "--test-account"
                            || a.starts_with("--test-account=")
                    }),
                    !self.backend_lost && self.live_state.is_some(),
                    self.meter.total_frames() > 0,
                    self.live_state.as_deref().unwrap_or(&empty),
                    self.app_generation,
                    self.meter.total_frames(),
                    usize::from(self.window.is_some()),
                );
                if self.verify.idle_probe { status.history = self.gui_render_observation(); }
                if request == bbt_proto::gui::AppRequest::Notifications {
                    status.notifications = self.recording_status();
                }
                self.queue(if request == bbt_proto::gui::AppRequest::HistoryMetrics {
                    live::UiMsg::HistoryMetrics { id, status }
                } else {
                    live::UiMsg::AppReply { id, status }
                });
            }
            UiEvent::App(live::AppEvent::Stop { id }) => {
                self.logger
                    .write(format!("app stop {id}: orderly Session shutdown"));
                self.request_shutdown(event_loop);
            }
            UiEvent::CaptureDeadline(id) => {
                if let Some(at) = self.ctl_captures.iter().position(|ask| ask.id == id) {
                    let ask = self.ctl_captures.remove(at);
                    let step = capture_step(true, self.occluded, self.meter.total_frames());
                    self.capture_now(ask, step);
                }
            }
            UiEvent::VerifyWheel => self.verify_wheel(),
            UiEvent::VerifyScrollTop => {
                self.logger.write(format!(
                    "scroll verification start: frame={}",
                    self.meter.total_frames()
                ));
                self.verify.scroll_frame = Some(self.meter.total_frames());
                self.verify.scroll_due = true;
                self.verify();
            }
            UiEvent::VerifyClose => self.request_close(event_loop),
            UiEvent::VerifyGridDeadline => {
                if self.verify.grid_size.is_some() && !self.verify.grid_ready && !self.closing {
                    let error = format!(
                        "verification-grid-size-unreachable: expected {:?}",
                        self.verify.grid_size
                    );
                    self.logger.write(&error);
                    self.error = Some(error);
                    self.request_close(event_loop);
                }
            }
            UiEvent::VerifyFailed(error) => {
                self.logger.write(&error);
                self.error = Some(error);
                self.request_close(event_loop);
            }
            UiEvent::FloatArtifact => self.open_artifact_window(event_loop),
            UiEvent::ArtifactFrame => {
                self.embeds.redraw_windows();
                self.request_redraw();
            }
            UiEvent::Wake => {
                let sources = self.inbox.dirty.drain();
                self.wake_counters.borrow_mut().wake(&sources);
                if self.smoke && self.gpu.is_none() {
                    self.smoke_wake_seen = true;
                }
                if let Err(error) = self.install_gpu() {
                    self.fail(error, event_loop);
                    return;
                }
                self.rich_drain();
                self.dispatch_wake_sources(&sources);
            }
            UiEvent::BeginIdle => {
                let counts = (
                    self.meter.total_frames(),
                    self.pacer.as_ref().map_or(0, DisplayLink::callbacks),
                );
                let queued = !self.inbox.messages.is_empty() || !self.inbox.output.is_empty();
                if self.fake
                    && !self.idle_quiet.ready(
                        self.demo_finished && self.last_update == 20,
                        queued || self.redraw_pending.get() || self.occluded,
                        counts,
                    )
                {
                    self.logger.write(format!(
                        "idle probe settling: producer_done={} queued={} redraw_pending={} occluded={} frames={} callbacks={}",
                        self.demo_finished, queued, self.redraw_pending.get(), self.occluded, counts.0, counts.1,
                    ));
                    if queued {
                        self.request_redraw();
                    }
                    self.schedule_idle_check();
                    return;
                }
                if self.cadence_test {
                    self.gpu
                        .as_ref()
                        .unwrap()
                        .collect_gpu(&mut self.budget, |_| {});
                    self.logger.write(self.budget.report());
                }
                let epoch = self.idle_quiet.begin(
                    Instant::now(),
                    (
                        self.meter.total_frames(),
                        self.pacer.as_ref().map_or(0, DisplayLink::callbacks),
                    ),
                );
                self.logger.write(format!(
                    "idle probe begins: frames={} last_update={}",
                    self.meter.total_frames(),
                    self.last_update
                ));
                let proxy = self.proxy.clone();
                bbt_rt::handle().spawn(async move {
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    let _ = proxy.send_event(UiEvent::EndIdle(epoch));
                });
            }
            UiEvent::EndAnimation => {
                self.animate = false;
                let pacer = self.pacer.as_mut().expect("pacer installed");
                if let Err(error) = pacer.set_active(false) {
                    self.fail(error, event_loop);
                    return;
                }
                let (start, frames) = self.animation_start.expect("animation started");
                let seconds = start.elapsed().as_secs_f64();
                let count = self.meter.total_frames() - frames;
                self.logger.write(format!("cadence {}: frames={count} callbacks={} seconds={seconds:.6} hz={:.3} CPU_p50={:.3}ms CPU_p99={:.3}ms",pacer.name(),pacer.callbacks(), count as f64 / seconds, self.meter.cpu_percentile(0.5).as_secs_f64()*1000., self.meter.cpu_percentile(0.99).as_secs_f64()*1000.));
                let mut intervals: Vec<_> = self
                    .meter
                    .samples()
                    .iter()
                    .skip(2)
                    .filter_map(|s| s.interval)
                    .collect();
                intervals.sort_unstable();
                let dropped = intervals
                    .iter()
                    .filter(|time| time.as_secs_f64() > 1.5 / self.maximum_hz)
                    .count();
                self.logger.write(format!("cadence intervals (initial tick excluded): samples={} p50={:.3}ms p99={:.3}ms max={:.3}ms late_intervals={dropped} (>1.5 panel intervals)",intervals.len(),intervals.get(intervals.len()/2).copied().unwrap_or_default().as_secs_f64()*1000.,intervals.get((intervals.len()*99/100).min(intervals.len().saturating_sub(1))).copied().unwrap_or_default().as_secs_f64()*1000.,intervals.last().copied().unwrap_or_default().as_secs_f64()*1000.));
                let proxy = self.proxy.clone();
                bbt_rt::handle().spawn(async move {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    let _ = proxy.send_event(UiEvent::BeginIdle);
                });
            }
            UiEvent::EndIdle(epoch) => {
                let Some((start, frames, callbacks)) = self.idle_quiet.finish(epoch) else {
                    if self.smoke {
                        self.logger.write("idle probe ignored stale end timer");
                    }
                    return;
                };
                let delta = self.meter.total_frames() - frames;
                let callbacks = self.pacer.as_ref().map_or(0, DisplayLink::callbacks) - callbacks;
                let passed =
                    delta == 0 && callbacks == 0 && (self.cadence_test || self.last_update == 20);
                // Reporting patch supplied by Nyx: retain fast warm encode
                // values too, rather than relying on over-budget hitch logs.
                let mut encode: Vec<_> = self
                    .meter
                    .samples()
                    .iter()
                    .skip(1)
                    .map(|s| s.phases.encode)
                    .collect();
                encode.sort_unstable();
                let encode_percentile = |p: f64| {
                    encode
                        .get(((encode.len() as f64 * p).ceil() as usize).saturating_sub(1))
                        .copied()
                        .unwrap_or_default()
                        .as_secs_f64()
                        * 1000.
                };
                let text = format!(
                    "idle probe {}: idle {:.3}s frames={} callbacks={} updates={} CPU p50={:.3}ms p99={:.3}ms samples={} warm_encode_p50={:.3}ms warm_encode_p99={:.3}ms",
                    if passed { "PASS" } else { "FAIL" },
                    start.elapsed().as_secs_f64(),
                    delta,
                    callbacks,
                    self.last_update,
                    self.meter.cpu_percentile(0.5).as_secs_f64() * 1000.,
                    self.meter.cpu_percentile(0.99).as_secs_f64() * 1000.,
                    self.meter.samples().len(),
                    encode_percentile(0.5),
                    encode_percentile(0.99)
                );
                if !passed {
                    self.error = Some("R2 idle/update probe failed".into());
                }
                if self.smoke || self.cadence_test {
                    self.finish_log(text);
                } else {
                    self.logger.write(text);
                }
            }
            UiEvent::Quit => event_loop.exit(),
            UiEvent::SmokeDeadline => self.fail(self.idle_quiet.deadline_error(), event_loop),
            UiEvent::BackendStopped(result) => {
                if !self.closing
                    && let Err(error) = &result
                {
                    self.logger
                        .write(format!("backend startup failed: {error}"));
                    self.startup.fail(error.clone());
                    self.backend_lost = true;
                    self.request_redraw();
                    return;
                }
                if self.admission_refusals.input != 0 || self.admission_refusals.spawn != 0 {
                    let mut report = self.admission_refusals.report();
                    if let Err(error) = result {
                        report = format!("app error: {error}; {report}");
                        self.error = Some(error);
                    }
                    // Unlike best-effort per-event diagnostics, this final
                    // cumulative count is flushed on IO before Quit is sent.
                    self.finish_log(report);
                } else {
                    match result {
                        Ok(()) => event_loop.exit(),
                        Err(error) => {
                            if !self.show_repository_error(&error) {
                                self.fail(error, event_loop);
                            }
                        }
                    }
                }
            }
            UiEvent::BackendLost(reason) => {
                #[cfg(all(feature = "browser", target_os = "macos"))]
                self.browser_detach();
                self.role_settings.disconnected();
                self.logger
                    .write(format!("backend lost; retaining last pane frame: {reason}"));
                self.backend_lost = true;
                if !self.startup.visible {
                    self.startup.update(
                        bboxy450_term::cockpit::startup::Phase::Reconnecting {
                            attempt: 1,
                            reason: reason.clone(),
                        },
                        Instant::now(),
                    );
                }
                self.overlay_backend_lost();
                self.inbox_disconnected();
                self.command_retry.cancel();
                self.custody.next(Instant::now(), false);
                self.pending_commands
                    .retain(|message| !matches!(message, live::UiMsg::IdentityControl { .. }));
                self.scene.backend_lost();
                self.request_redraw();
            }
            UiEvent::BackendReady => {
                self.inbox_reload();
                self.backend_lost = false;
                self.startup.attached();
                self.sync_role_settings();
                self.scene.backend_ready();
                self.conversation_reads(false);
                self.task_reads();
                self.flush_commands();
                self.request_redraw();
            }
            UiEvent::Startup { phase, run_dir } => {
                self.startup.run_dir = Some(run_dir);
                self.startup.update(phase, Instant::now());
                self.request_redraw();
            }
            UiEvent::StartupFailed(reason) => {
                self.startup.fail(reason);
                self.backend_lost = true;
                self.request_redraw();
            }
            UiEvent::BackendInfo {
                generation,
                custody_backend,
            } => {
                self.app_generation = generation;
                self.app_custody = custody_backend;
            }
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let main_window = self.window.as_ref().is_some_and(|main| main.id() == id);
        let _callback = stall::window_callback(&event);
        if main_window && self.startup.visible {
            match &event {
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    match self.startup_action_at(self.pointer) {
                        Some("startup/quit") => self.request_close(event_loop),
                        Some("startup/retry") => self.retry_startup(),
                        _ => {}
                    }
                    return;
                }
                WindowEvent::MouseWheel { .. }
                | WindowEvent::MouseInput { .. }
                | WindowEvent::Ime(_) => return,
                _ => {}
            }
        }
        if main_window && self.smoke && !self.cadence_test {
            if let WindowEvent::Occluded(occluded) = &event {
                // A locked display can toggle occlusion throughout the night.
                // The smoke fixture keeps draining/rendering its producer, but
                // occlusion alone must neither repaint nor reset its idle probe.
                self.logger.write(format!(
                    "idle probe ignores native occlusion: occluded={occluded}"
                ));
                return;
            }
            if self.idle_scheduled
                && let Err(error) = self.idle_quiet.native_invalidation(&event)
            {
                self.fail(error, event_loop);
                return;
            }
        }
        if main_window && self.diagram_gesture(&event) { return; }
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                if !main_window {
                    self.embeds.window_key(id, |keyboard, mods| keyboard.event(&event, mods));
                    return;
                }
                let input = self.keyboard.event(&event, self.modifiers);
                if self.startup.visible {
                    if input.state.is_pressed() && !input.repeat {
                        match route_key(&input, 0, None) {
                            RoutedKey::Quit => self.request_close(event_loop),
                            RoutedKey::HardQuit => self.request_shutdown(event_loop),
                            _ if input.logical_key == Key::Named(NamedKey::Enter) => {
                                self.retry_startup()
                            }
                            _ => {}
                        }
                    }
                    return;
                }
                if event.state == ElementState::Pressed {
                    self.cancel_ui(
                        "ui_frame_refused: physical keyboard input superseded this request",
                    );
                }
                // Verification-only resize exercises the real OS Resized event
                // on borderless windows whose native edge is hard to grab.
                if event.state.is_pressed()
                    && !self.startup.visible
                    && self.capture.is_some()
                    && self.modifiers.super_key()
                    && self.modifiers.shift_key()
                    && keyboard::shortcut_key(&input) == Some('r')
                    && !event.repeat
                {
                    if let Some(window) = &self.window {
                        let width = window.inner_size().width as f64 / window.scale_factor();
                        let size = if width > 1200. {
                            LogicalSize::new(1200., 760.)
                        } else {
                            LogicalSize::new(1600., 960.)
                        };
                        self.pending_resize = Some(size);
                    }
                    self.keyboard.consumed(event.physical_key, event.state);
                    return;
                }
                // The existing --capture path can be refreshed after an
                // interactive verification scene (no readback on the UI).
                if event.state.is_pressed()
                    && !self.startup.visible
                    && self.capture.is_some()
                    && self.modifiers.super_key()
                    && self.modifiers.shift_key()
                    && keyboard::shortcut_key(&input) == Some('s')
                    && !event.repeat
                {
                    self.capture_pending = true;
                    self.request_redraw();
                    self.keyboard.consumed(event.physical_key, event.state);
                    return;
                }
                match self.key_input(&input) {
                    Some(RoutedKey::Quit) => self.request_close(event_loop),
                    Some(RoutedKey::HardQuit) => self.request_shutdown(event_loop),
                    _ => {}
                }
            }
            event if !main_window => {
                let theme = self.scene.ui_context().theme;
                if self.embeds.window_event(id, event, self.gpu.as_mut(), theme, &self.logger) {
                    self.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.embeds.blur();
                    self.pointer_released();
                    for player in self.cartridges.values_mut() {
                        player.clear_input();
                    }
                }
                self.set_frontmost(focused);
            }
            WindowEvent::ThemeChanged(theme) => {
                self.system_theme = if theme == winit::window::Theme::Light {
                    Theme::Light
                } else {
                    Theme::Dark
                };
                self.apply_preferences();
                self.request_redraw();
            }
            WindowEvent::CloseRequested => {
                self.request_close(event_loop);
            }
            WindowEvent::Resized(size) => {
                if self.capture.is_some() {
                    self.logger.write(format!(
                        "verification window resize: {}x{} physical pixels",
                        size.width, size.height
                    ));
                }
                if let Some(pacer) = &self.pacer {
                    pacer.clear();
                }
                self.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.request_redraw();
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
                if occluded {
                    #[cfg(all(feature = "browser", target_os = "macos"))]
                    self.browser_detach();
                    self.attention_tick = None;
                    self.attention_requested = false;
                    self.rich_panes.clear();
                    self.rich_focused.clear();
                }
                if let Some(pacer) = &mut self.pacer
                    && let Err(error) =
                        pacer.set_active(self.animate && !occluded && !self.clock.is_frozen())
                {
                    self.fail(error, event_loop);
                    return;
                }
                if !occluded {
                    self.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                self.keyboard.modifiers_changed(modifiers);
                self.update_cursor();
            }
            WindowEvent::CursorEntered { .. } => {
                self.pointer_inside = true;
                self.update_cursor();
            }
            WindowEvent::CursorLeft { .. } => self.pointer_left(),
            WindowEvent::CursorMoved { position, .. } => {
                let tip = |hit| {
                    matches!(
                        hit,
                        Some(desktop_window::Hit::Usage | desktop_window::Hit::Theme)
                    )
                    .then_some(hit)
                    .flatten()
                };
                let was_tip = tip(self.titlebar.hit(self.pointer));
                let scale = self
                    .window
                    .as_ref()
                    .map_or(1., |window| window.scale_factor()) as f32;
                self.pointer = [position.x as f32 / scale, position.y as f32 / scale];
                if was_tip != tip(self.titlebar.hit(self.pointer)) {
                    self.request_redraw();
                }
                self.titlebar.moved(self.pointer);
                self.pointer_inside = true;
                self.update_cursor();
                if self.startup.visible {
                    return;
                }
                #[cfg(all(feature = "browser", target_os = "macos"))]
                self.browser_move(self.pointer, false);
                if self.movement_under(self.pointer).is_some() {
                    self.request_redraw();
                }
                if self.overlay_hover(self.pointer) {
                    return;
                }
                if self.ui_selection.dragging {
                    if self
                        .ui_selection
                        .extend(self.pointer, self.scene.text_metrics())
                    {
                        self.request_redraw();
                    }
                    return;
                }
                if self.extend_terminal_selection(self.pointer) {
                    return;
                }
                if self.move_sidebar_resize(self.pointer) || self.move_row_press(self.pointer) {
                    return;
                }
                if self.document.open {
                    return;
                }
                if matches!(&self.local_tab,Some(LocalTab::Settings {controller,..}) if controller.dragging())
                {
                    if let Some(fraction) = self
                        .local_page_layout
                        .as_ref()
                        .and_then(|p| p.settings.as_ref())
                        .and_then(|r| r.rim_fraction(self.pointer[0]))
                    {
                        self.settings_action(settings_controller::Action::Drag(fraction));
                    }
                    return;
                }
                if self.composer_dragging && self.launcher.is_none() {
                    if self.reject_focus {
                        if let Some((id, reason)) = &self.reject
                            && let Some(layout) = &self.conversation_layout
                            && let Some(at) = self.scene.reject_index(
                                layout,
                                &id.to_string(),
                                &reason.view.reason,
                                self.pointer,
                            )
                        {
                            self.composer_command(ComposeCommand::Edit(EditCommand::SetCaret {
                                at,
                                extend: true,
                            }));
                        }
                        return;
                    }
                    if let Some(layout) = &self.conversation_layout {
                        let at = if let Some(p) = &self.composer.view.attach_pick {
                            self.scene
                                .conversation_attachment_index(layout, &p.query, self.pointer)
                        } else {
                            self.scene.conversation_index(
                                layout,
                                &self.composer.view.text,
                                self.pointer,
                            )
                        };
                        self.composer_command(ComposeCommand::Edit(EditCommand::SetCaret {
                            at,
                            extend: true,
                        }));
                    }
                    return;
                }
                if self.query_dragging {
                    if let (Some(layout), Some(launcher)) = (&self.launcher_layout, &self.launcher)
                    {
                        let at = self.scene.query_index(
                            layout,
                            &launcher.launcher.query,
                            self.pointer[0],
                        );
                        self.launcher_command(LauncherCommand::SetCaret { at, extend: true });
                    }
                    return;
                }
                if let Some(index) = self
                    .launcher_layout
                    .as_ref()
                    .and_then(|layout| layout.row_at(self.pointer))
                {
                    self.launcher_command(LauncherCommand::Hover(index));
                }
            }
            WindowEvent::MouseWheel { delta, .. } => self.mouse_wheel(delta),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if !self.app_overlays.open()
                    && !self.document.open
                    && self.launcher.is_none()
                    && self.titlebar_pressed(self.pointer, true)
                {
                    return;
                }
                self.pointer_pressed(self.pointer);
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => self.pointer_released(),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                #[cfg(all(feature = "browser", target_os = "macos"))]
                if self.browser_click(self.pointer, 2, true) { return; }
                self.overlay_right_click(self.pointer);
            }
            #[cfg(all(feature = "browser", target_os = "macos"))]
            WindowEvent::MouseInput { state, button: button @ (MouseButton::Right | MouseButton::Middle), .. } => {
                self.browser_click(self.pointer, if button == MouseButton::Right { 2 } else { 1 }, state.is_pressed());
            }
            WindowEvent::DroppedFile(path) => {
                if let Some(pane) = self
                    .focus
                    .stage
                    .as_ref()
                    .and_then(|stage| stage.focused)
                    .filter(|seat| self.rich_face(*seat))
                    .and_then(|seat| self.rich_panes.get(&seat))
                {
                    pane.send(bboxy450_term::rich_pane::Input::Attach(
                        bboxy450_harness::frontends::gui::attachments::Intake::Files(vec![path]),
                    ));
                }
            }
            WindowEvent::Ime(event) => self.ime_input(event),
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.redraw() {
                    self.fail(error, event_loop);
                }
            }
            _ => {}
        }
    }
}
const PENDING_INPUT_BYTES: usize = 1024 * 1024;
const PENDING_INPUT_ENTRIES: usize = 256;
const PENDING_SPAWNS: usize = bboxy450_term::model::PENDING_SPAWNS;
const PENDING_OPERATIONS: usize = 32;
fn is_operation(message: &live::UiMsg) -> bool {
    matches!(
        message,
        live::UiMsg::Messaging { .. }
            | live::UiMsg::SeatControl { .. }
            | live::UiMsg::Task { .. }
            | live::UiMsg::GetAttention { .. }
            | live::UiMsg::SetAttention { .. }
            | live::UiMsg::Close(_)
            | live::UiMsg::UndoClose { .. }
            | live::UiMsg::PluginControl { .. }
            | live::UiMsg::KnowledgeControl { .. }
            | live::UiMsg::IdentityControl { .. }
            | live::UiMsg::SwarmRename { .. }
            | live::UiMsg::SwarmArchive { .. }
    )
}

#[derive(Debug, PartialEq, Eq)]
enum AdmissionRefused {
    Input,
    Spawn,
    Operation,
}

#[derive(Default)]
struct AdmissionRefusals {
    input: u64,
    spawn: u64,
    operation: u64,
}
impl AdmissionRefusals {
    fn record(&mut self, kind: AdmissionRefused) {
        let count = match kind {
            AdmissionRefused::Input => &mut self.input,
            AdmissionRefused::Spawn => &mut self.spawn,
            AdmissionRefused::Operation => &mut self.operation,
        };
        *count = count.saturating_add(1);
    }
    fn report(&self) -> String {
        format!(
            "admission refused: input={} spawn={} operation={} (pending input limit={} bytes/{} entries; spawn limit={}; operation limit={})",
            self.input,
            self.spawn,
            self.operation,
            PENDING_INPUT_BYTES,
            PENDING_INPUT_ENTRIES,
            PENDING_SPAWNS,
            PENDING_OPERATIONS,
        )
    }
}

fn queue_pending(
    pending: &mut VecDeque<live::UiMsg>,
    mut message: live::UiMsg,
) -> Result<(), AdmissionRefused> {
    if is_operation(&message)
        && pending.iter().filter(|m| is_operation(m)).count() >= PENDING_OPERATIONS
    {
        return Err(AdmissionRefused::Operation);
    }
    if let live::UiMsg::AttentionFocus {
        seat,
        generation,
        episode,
        landed,
    } = &message
        && let Some(index) = pending.iter().position(
            |old| matches!(old, live::UiMsg::AttentionFocus { seat: old, .. } if old == seat),
        )
    {
        if let live::UiMsg::AttentionFocus {
            generation: old_generation,
            episode: old_episode,
            landed: old_landed,
            ..
        } = &mut pending[index]
            && *old_generation == *generation
        {
            *old_episode = *episode;
            *old_landed = landed.or(*old_landed);
            return Ok(());
        }
        pending.remove(index);
    }
    if let live::UiMsg::Input { bytes, .. } = &message {
        let mut input_bytes = 0;
        let mut input_entries = 0;
        for old in pending.iter() {
            if let live::UiMsg::Input { bytes, .. } = old {
                input_bytes += bytes.len();
                input_entries += 1;
            }
        }
        if bytes.len() > PENDING_INPUT_BYTES.saturating_sub(input_bytes) {
            return Err(AdmissionRefused::Input);
        }
        // A merge does not consume another entry, even at the entry cap.
        if let live::UiMsg::Input {
            seat, generation, ..
        } = &message
            && let Some(live::UiMsg::Input {
                seat: old_seat,
                generation: old_generation,
                bytes: old_bytes,
                ..
            }) = pending.back_mut()
            && seat == old_seat
            && generation == old_generation
            && old_bytes.len() + bytes.len() <= 16 * 1024
        {
            old_bytes.extend_from_slice(bytes);
            return Ok(());
        }
        if input_entries >= PENDING_INPUT_ENTRIES {
            return Err(AdmissionRefused::Input);
        }
    }
    if let live::UiMsg::Scroll {
        seat,
        generation,
        request,
    } = &mut message
        && let Some(index) = pending
            .iter()
            .position(|old| matches!(old, live::UiMsg::Scroll { seat: id, .. } if id == seat))
        && let Some(live::UiMsg::Scroll {
            generation: old_generation,
            request: mut old,
            ..
        }) = pending.remove(index)
        && old_generation == *generation
    {
        old.merge(*request);
        *request = old;
    }
    match &message {
        // An admitted key returns live before it is delivered. Older scroll
        // intents are superseded, so a later wheel delta cannot inherit their
        // Top anchor across this input while the worker is backpressured.
        live::UiMsg::Input { seat, .. } => pending
            .retain(|old| !matches!(old,live::UiMsg::Scroll {seat:old_seat,..} if old_seat==seat)),
        live::UiMsg::Resize { seat, .. } => pending.retain(
            |old| !matches!(old, live::UiMsg::Resize { seat: old_seat, .. } if old_seat == seat),
        ),
        // Watched carries the whole visible set, including focused-first
        // ordering. Keep only the latest set and sizes of its visible panes.
        live::UiMsg::Watched(panes) => pending.retain(|old| match old {
            live::UiMsg::Watched(_) => false,
            live::UiMsg::Resize { seat, .. } | live::UiMsg::Scroll { seat, .. } => {
                panes.iter().any(|(id, _)| id == seat)
            }
            _ => true,
        }),
        message
            if message.is_spawn()
                && pending.iter().filter(|old| old.is_spawn()).count() >= PENDING_SPAWNS =>
        {
            return Err(AdmissionRefused::Spawn);
        }
        _ => {}
    }
    pending.push_back(message);
    Ok(())
}
fn admit_reads(
    sender: Option<&tokio::sync::mpsc::Sender<live::UiMsg>>,
    backlog: &mut VecDeque<live::UiMsg>,
    reads: impl FnOnce() -> Vec<live::UiMsg>,
) {
    // Calling the controllers consumes their demand and assigns pending ids.
    // A fixture with no IO owner must leave that demand untouched.
    if sender.is_some() {
        backlog.extend(reads());
    }
}
fn flush_pending(
    sender: &tokio::sync::mpsc::Sender<live::UiMsg>,
    pending: &mut VecDeque<live::UiMsg>,
    paused: bool,
) -> Result<(), ()> {
    if paused {
        return Ok(());
    }
    while let Some(message) = pending.pop_front() {
        match sender.try_send(message) {
            Ok(()) => {}
            Err(tokio::sync::mpsc::error::TrySendError::Full(message)) => {
                pending.push_front(message);
                return Ok(());
            }
            Err(tokio::sync::mpsc::error::TrySendError::Closed(message)) => {
                pending.push_front(message);
                return Err(());
            }
        }
    }
    Ok(())
}
#[cfg(test)]
fn test_key<'a>(
    key: &Key,
    physical: PhysicalKey,
    text: Option<&'a str>,
    mods: ModifiersState,
    repeat: bool,
) -> keyboard::Input<'a> {
    keyboard::Input {
        logical_key: key.clone(),
        physical_key: physical,
        unmodified_key: key.clone(),
        text,
        // These legacy fixture arguments contain no platform Ctrl supplement.
        text_all_modifiers: text.filter(|_| !mods.control_key()),
        location: winit::keyboard::KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat,
        modifiers: keyboard::Modifiers {
            state: mods,
            ..Default::default()
        },
    }
}
#[cfg(test)]
fn terminal_input(key: &Key, text: Option<&str>, mods: ModifiersState) -> Option<Vec<u8>> {
    keyboard::encode(
        &test_key(key, PhysicalKey::Code(KeyCode::Space), text, mods, false),
        0,
    )
}
/// The meter's window in the HUD's record shape (the lab's field names).
fn perf_hud(r: bbt_rt::PerfRecord) -> bbt_ui::modules::perf_hud::PerfHud {
    use bbt_ui::modules::perf_hud::{PerfCpu, PerfFrame, PerfHitch, PerfHud, PerfPhases};
    let phases = |p: [f64; 5]| PerfPhases {
        drain: p[0],
        layout: p[1],
        draw: p[2],
        encode: p[3],
        present_wait: p[4],
    };
    PerfHud {
        hz: r.hz,
        interval_ms: r.interval_ms,
        budget_ms: r.budget_ms,
        cpu: PerfCpu {
            p50: r.cpu_p50,
            p99: r.cpu_p99,
        },
        gpu_ms: r.gpu_ms,
        phases: phases(r.phases),
        frames: r
            .frames
            .into_iter()
            .map(|f| match f {
                bbt_rt::HudFrame::Busy { phases: p, hitch } => PerfFrame {
                    phases: phases(p),
                    idle: false,
                    hitch: hitch.map(Into::into),
                },
                bbt_rt::HudFrame::Idle => PerfFrame {
                    idle: true,
                    ..Default::default()
                },
            })
            .collect(),
        hitch: r.hitch.map(|(phase, ms, frame)| PerfHitch {
            phase: phase.into(),
            ms,
            frame,
        }),
        late: r.late,
        idle_ms: r.idle_ms,
    }
}

const HELP: &str = "Singularity: GPU terminal for agent swarms.

  Cmd-I opens the questions and approvals inbox.
  Cmd-Q / window close keep live sessions; Cmd-Option-Q hard quits their backends.
  --meter              open with the perf HUD (Cmd+Opt+F toggles it)
  --run-dir DIR        runtime directory (default: the user's)
  --repository PATH    repository directory (default: cwd, or a writable app workspace)
  node                 run seats, MCP and ctl without the renderer
  mcp --help           how an outside MCP client (Codex, Claude, an assistant) connects
  ctl --help           the operator's command line: seats, tasks, app, remote door
  --headless           run the app and renderer without opening a window
  --ctl                enable the operator's ctl endpoint
  --recover-seats      resume retained open sessions when starting a new backend
  --version / -V       print the version without activating the app

Debug and verification only, never for normal use:
  --launcher           open the launcher at startup (same controller as Cmd+T)
  --document <record>  open a record via Knowledge (debug capture only)
  --compose            focus the inline composer at startup
  --settings SECTION   open the local Settings tab
  --settings-config P  use this preferences TOML path (for isolated probes)
  --capture PNG        write the first presented frame to PNG; Cmd+Shift+S re-captures
  --capture-after SECS re-capture once, SECS after the cockpit's first model
  --native-frame-probe DIR  bounded normal-frame bands; debug unattended native test account only
  --native-frame-control source|copy|final  inject a GPU blank strip into that private probe
  --spawn-zsh N        open N zsh seats once the cockpit is ready (default zsh picks)
  --theme light|dark   terminal palette for live verification (default: dark)
  --grid-size COLSxROWS fit one live pane by resizing the real window; 10s deadline
  --grid-hash          write actual visible-screen hashes to PNG's .grid.json
  --wheel-after SECS   private test-account wheel up in each visible pane
  --scroll-top-after SECS scroll panes to the capture's first row (0..300)
  --quit-after SECS    close this verification instance cleanly (0..300)
  BBOXY_VERIFY_INPUT   env: bytes typed into each new seat once, \\n sent as Return
  --smoke, --fake-source, --animate, --cadence-test, --pacing MODE: frozen scenes and pacing probes";

/// Verification-only automation (see HELP): seats, first input and a delayed capture,
/// driven from the app's own queue so no OS input injection is needed.
#[derive(Default)]
struct Verify {
    idle_probe: bool,
    continuous_redraw: bool,
    full_scene_pulse: bool,
    idle_occluded: bool,
    idle_hide_scheduled: bool,
    spawn: usize,
    capture_after: Option<Duration>,
    input: Option<Vec<u8>>,
    typed: std::collections::BTreeSet<SeatId>,
    started: bool,
    theme: Option<Theme>,
    grid_size: Option<(u16, u16)>,
    grid_hash: bool,
    grid_ready: bool,
    capture_started: bool,
    scroll_after: Option<Duration>,
    wheel_after: Option<Duration>,
    quit_after: Option<Duration>,
    scroll_due: bool,
    scrolled: std::collections::BTreeSet<(SeatId, u64)>,
    scroll_frame: Option<u64>,
}
impl Verify {
    fn from_args(args: &[String]) -> Result<Self, String> {
        let idle_probe = args.iter().any(|arg| arg == "--idle-cpu-probe");
        let continuous_redraw = args.iter().any(|arg| arg == "--idle-redraw-control");
        let full_scene_pulse = args.iter().any(|arg| arg == "--idle-full-scene-control");
        let idle_occluded = args.iter().any(|arg| arg == "--idle-occluded");
        if (idle_probe || continuous_redraw || full_scene_pulse || idle_occluded)
            && (!cfg!(debug_assertions)
                || !args.iter().any(|arg| arg == "--unattended")
                || bboxy450_term::cockpit::Config::test_account_from_args(args)
                    .map_err(|error| error.to_string())?.is_none())
        {
            return Err("idle probe controls require a debug unattended test account".into());
        }
        let value = |flag: &str| {
            args.windows(2)
                .find(|pair| pair[0] == flag)
                .map(|pair| pair[1].clone())
        };
        let required = |flag: &str| -> Result<Option<&str>, String> {
            args.iter()
                .position(|arg| arg == flag)
                .map(|index| {
                    args.get(index + 1)
                        .map(String::as_str)
                        .filter(|value| !value.starts_with("--"))
                        .ok_or_else(|| format!("verification-missing-value: {flag}"))
                })
                .transpose()
        };
        let theme = required("--theme")?
            .map(|theme| match theme {
                "light" => Ok(Theme::Light),
                "dark" => Ok(Theme::Dark),
                _ => Err(format!("verification-invalid-theme: {theme}")),
            })
            .transpose()?;
        let grid_size = required("--grid-size")?
            .map(parse_verify_grid)
            .transpose()?;
        let seconds = |flag: &str| -> Result<Option<Duration>, String> {
            required(flag)?
                .map(|value| {
                    value
                        .parse::<u64>()
                        .ok()
                        .filter(|seconds| *seconds <= 300)
                        .map(Duration::from_secs)
                        .ok_or_else(|| format!("verification-invalid-delay: {flag} {value}"))
                })
                .transpose()
        };
        Ok(Self {
            idle_probe,
            continuous_redraw,
            full_scene_pulse,
            idle_occluded,
            spawn: value("--spawn-zsh")
                .and_then(|n| n.parse().ok())
                .unwrap_or(0),
            capture_after: value("--capture-after")
                .and_then(|s| s.parse().ok())
                .map(Duration::from_secs_f64),
            input: std::env::var("BBOXY_VERIFY_INPUT")
                .ok()
                .map(|text| text.replace("\\n", "\r").into_bytes()),
            theme,
            grid_size,
            grid_hash: args.iter().any(|arg| arg == "--grid-hash"),
            scroll_after: seconds("--scroll-top-after")?,
            wheel_after: seconds("--wheel-after")?,
            quit_after: seconds("--quit-after")?,
            ..Default::default()
        })
    }
}
impl App {
    /// Runs on every live model: the first one means the cockpit is ready.
    fn verify(&mut self) {
        if !self.verify.started {
            self.verify.started = true;
            if self.verify.grid_size.is_some() {
                let proxy = self.proxy.clone();
                bbt_rt::handle().spawn(async move {
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    let _ = proxy.send_event(UiEvent::VerifyGridDeadline);
                });
            }
            for _ in 0..self.verify.spawn {
                self.queue(live::UiMsg::SpawnZsh);
            }
            for (after, event) in [
                (self.verify.scroll_after, UiEvent::VerifyScrollTop),
                (self.verify.wheel_after, UiEvent::VerifyWheel),
                (self.verify.quit_after, UiEvent::VerifyClose),
            ] {
                if let Some(after) = after {
                    let proxy = self.proxy.clone();
                    bbt_rt::handle().spawn(async move {
                        tokio::time::sleep(after).await;
                        let _ = proxy.send_event(event);
                    });
                }
            }
        }
        if self.verify.idle_occluded && !self.verify.idle_hide_scheduled
            && self.live_state.as_ref().is_some_and(|model| model.ui.seats.len() >= self.verify.spawn)
        {
            self.verify.idle_hide_scheduled = true;
            let proxy = self.proxy.clone();
            bbt_rt::handle().spawn(async move {
                tokio::time::sleep(Duration::from_secs(8)).await;
                let _ = proxy.send_event(UiEvent::IdleProbeHide);
            });
        }
        if self.verify.grid_size.is_some() && !self.verify.grid_ready {
            return;
        }
        // Grid verification waits for a real resize before typing. Start its
        // settling interval here, so fitting cannot consume the capture delay.
        if !self.verify.capture_started
            && let Some(after) = self.verify.capture_after
        {
            self.verify.capture_started = true;
            let proxy = self.proxy.clone();
            bbt_rt::handle().spawn(async move {
                tokio::time::sleep(after).await;
                let _ = proxy.send_event(UiEvent::Capture);
            });
        }
        if self.verify.scroll_due {
            let panes: Vec<_> = self
                .live_state
                .iter()
                .flat_map(|m| {
                    m.screens.keys().filter_map(|seat| {
                        let generation = m.ui.seats.get(seat)?.process_generation;
                        (!self.verify.scrolled.contains(&(*seat, generation)))
                            .then_some((*seat, generation))
                    })
                })
                .collect();
            for (seat, generation) in panes {
                self.verify.scrolled.insert((seat, generation));
                self.scroll_pane(seat, ScrollRequest::top());
            }
        }
        let Some(bytes) = self.verify.input.clone() else {
            return;
        };
        let fresh: Vec<_> = self
            .live_state
            .iter()
            .flat_map(|model| model.ui.seats.iter())
            .filter(|(id, _)| !self.verify.typed.contains(id))
            .map(|(id, seat)| (*id, seat.process_generation))
            .collect();
        for (seat, generation) in fresh {
            self.verify.typed.insert(seat);
            self.queue(live::UiMsg::Input {
                seat,
                generation,
                id: bbt_mux::Ulid::new(),
                bytes: bytes.clone(),
            });
        }
    }

    fn fit_verify_grid(&mut self, bounds: &[(SeatId, Rect)], scale: f32) {
        let Some(wanted) = self.verify.grid_size else {
            return;
        };
        self.verify.grid_ready = false;
        let [(seat, rect)] = bounds else {
            return;
        };
        let Some(model) = &self.live_state else {
            return;
        };
        let (Some(screen), Some(frame)) = (model.screens.get(seat), model.frames.get(seat)) else {
            return;
        };
        let cell = [
            frame.width as f32 / screen.cols as f32 / scale,
            frame.height as f32 / screen.rows as f32 / scale,
        ];
        let window = self.window.as_ref().unwrap();
        let size = window.inner_size();
        if let Some(size) = fit_grid_window(
            [size.width as f32 / scale, size.height as f32 / scale],
            *rect,
            cell,
            wanted,
        ) {
            // about_to_wait applies this outside the native resize callback.
            self.pending_resize = Some(size);
        } else if (screen.cols, screen.rows) == (usize::from(wanted.0), usize::from(wanted.1)) {
            self.verify.grid_ready = true;
            self.verify();
        }
    }

    fn dump_grid_hash(&self, png: std::path::PathBuf, scale: f32) {
        let Some(model) = self.live_state.clone() else {
            return;
        };
        let bounds = self.pane_bounds.clone();
        let frame_number = self.meter.total_frames();
        let scroll_meter=self.verify.scroll_frame.map(|start| {
            let first=frame_number.saturating_sub(self.meter.samples().len() as u64);
            let samples:Vec<_>=self.meter.samples().iter().enumerate().filter(|(index,_)|first+*index as u64>=start)
                .map(|(_,sample)|sample.phases.cpu().as_secs_f64()*1000.).collect();
            serde_json::json!({"first_frame":start+1,"last_frame":frame_number,"samples":samples.len(),
                "cpu_max_ms":samples.iter().copied().fold(0.,f64::max),"cpu_ms":samples})
        });
        let logger = self.logger.clone();
        let proxy = self.proxy.clone();
        bbt_rt::handle().spawn(async move {
            let panes: Vec<_> = bounds
                .iter()
                .filter_map(|(seat, rect)| {
                    let live = model.screens.get(seat)?;
                    let historical=model.history.get(seat);
                    let screen=historical.map_or(live,|history|&history.screen);
                    let frame = model.frames.get(seat)?;
                    let mut pane=serde_json::json!({"seat":bbt_mux::Ulid::from(seat.0.0).to_string(),"cols":screen.cols,"rows":screen.rows,
                    "cursor":screen.cursor,"modes":screen.modes,"fnv1a64":screen_hash(screen),
                    "crop":[(rect.x*scale).round() as u32,(rect.y*scale).round() as u32,
                        frame.width.min((rect.w*scale).floor() as u32),
                        frame.height.min((rect.h*scale).floor() as u32)]});
                    if let Some(history)=historical {
                        let lines:Vec<String>=screen.cells.iter().map(|row|row.iter().map(|cell|cell.c).collect::<String>().trim_end().to_owned()).collect();
                        pane["history"]=serde_json::json!({"lines":lines,"live_fnv1a64":screen_hash(live),
                            "gaps":history.gaps.iter().map(|gap|serde_json::json!({"row":gap.row,"from":gap.from,"to":gap.to})).collect::<Vec<_>>()});
                    }
                    Some(pane)
                })
                .collect();
            let theme = match model.ui.window.theme { Theme::Dark => "dark", Theme::Light => "light" };
            let mut report = serde_json::json!({"schema":"bboxy-firehose-screen-v1","png":png,
                "theme":theme,"scale":scale,"frame":frame_number,"panes":panes});
            if let Some(scroll_meter)=scroll_meter {report["scroll_meter"]=scroll_meter;}
            let path = png.with_extension("grid.json");
            let result = tokio::fs::write(&path, serde_json::to_vec_pretty(&report).unwrap()).await;
            logger.write(format!("grid-hash {}: {result:?}", path.display()));
            if let Err(error) = result {
                let _ = proxy.send_event(UiEvent::VerifyFailed(format!(
                    "verification-grid-hash-write: {error}"
                )));
            }
        });
    }
}

fn parse_verify_grid(value: &str) -> Result<(u16, u16), String> {
    let size = value
        .split_once('x')
        .and_then(|(cols, rows)| Some((cols.parse::<u16>().ok()?, rows.parse::<u16>().ok()?)));
    size.filter(|&(cols, rows)| (1..=512).contains(&cols) && (1..=256).contains(&rows))
        .ok_or_else(|| format!("verification-invalid-grid-size: {value}"))
}

fn fit_grid_window(
    window: [f32; 2],
    pane: Rect,
    cell: [f32; 2],
    wanted: (u16, u16),
) -> Option<LogicalSize<f64>> {
    let actual = [
        (pane.w / cell[0]).floor() as u16,
        (pane.h / cell[1]).floor() as u16,
    ];
    if actual == [wanted.0, wanted.1] {
        return None;
    }
    // Aim halfway through the integer-cell bin, avoiding rounding oscillation.
    let fit = |current: f32, body: f32, cell: f32, cells: u16, actual: u16| {
        f64::from(if cells == actual {
            current
        } else {
            (current + (f32::from(cells) + 0.5) * cell - body).max(1.)
        })
    };
    Some(LogicalSize::new(
        fit(window[0], pane.w, cell[0], wanted.0, actual[0]),
        fit(window[1], pane.h, cell[1], wanted.1, actual[1]),
    ))
}

/// Exact schema documented in bboxy-firehose/README.md (no pixel/theme data).
fn screen_hash(screen: &bbt_proto::Screen) -> String {
    use bbt_core::Color;
    let color = |color| match color {
        Color::Indexed(index) => serde_json::json!([0, index]),
        Color::Named(name) => serde_json::json!([1, name as u16]),
        Color::Spec(rgb) => serde_json::json!([2, rgb.r, rgb.g, rgb.b]),
    };
    let cells: Vec<_> = screen
        .cells
        .iter()
        .flatten()
        .map(|cell| {
            serde_json::json!([
                cell.c as u32,
                color(cell.fg),
                color(cell.bg),
                cell.flags.bits(),
                cell.zerowidth()
                    .unwrap_or_default()
                    .iter()
                    .map(|c| *c as u32)
                    .collect::<Vec<_>>(),
                cell.underline_color().map(color),
                cell.hyperlink()
                    .map(|link| [link.id().to_owned(), link.uri().to_owned()])
            ])
        })
        .collect();
    let bytes = serde_json::to_vec(&serde_json::json!([
        screen.cols,
        screen.rows,
        screen.cursor.0,
        screen.cursor.1,
        screen.modes,
        cells
    ]))
    .unwrap();
    let hash = bytes.iter().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    });
    format!("{hash:016x}")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(all(feature = "browser", target_os = "macos"))]
    if let Some(result) = browser_host::entry() {
        return result;
    }
    let hook_args: Vec<_> = std::env::args().skip(1).collect();
    qos::startup(hook_args.first().map_or("", String::as_str));
    if cfg!(debug_assertions) && hook_args.len() == 2 && hook_args[0] == "--qos-witness" {
        qos::startup(&hook_args[1]);
        println!("{}", serde_json::json!({"role": hook_args[1], "requested_class": bbt_rt::qos::requested_class(), "nofile": qos::raise_descriptor_limit()}));
        return Ok(());
    }
    if hook_args.first().map(String::as_str) == Some(bboxy450_term::restart::FLAG) {
        let run_dir = hook_args
            .get(1)
            .map(std::path::PathBuf::from)
            .or_else(bboxy450_term::restart::run_dir)
            .ok_or("run directory unavailable")?;
        return bboxy450_term::restart::worker(&run_dir, &mut |line| println!("{line}"))
            .map_err(|reason| format!("restart: {reason}").into());
    }
    // --movement-shot <png> [view [x y]]: one view, optionally with the pointer at x y.
    if let [flag, path, rest @ ..] = hook_args.as_slice()
        && flag == "--movement-shot"
    {
        let at = |i: usize| rest.get(i).and_then(|s| s.parse().ok()).unwrap_or(0.);
        return movement::shot(path, rest.first().map(String::as_str), [at(1), at(2)]);
    }
    if hook_args == ["--movement"] || hook_args == ["--movement-check"] {
        return movement::preview(hook_args == ["--movement-check"]);
    }
    if hook_args == ["--p1-headless"] {
        let report = perf_fixture::run()?;
        println!("{}", report);
        return Ok(());
    }
    if hook_args == ["--version"] || hook_args == ["-V"] {
        println!("bboxy450-singularity {}", env!("CARGO_PKG_VERSION"));
        #[cfg(feature = "browser")]
        println!("browser: cef {}", bboxy450_cef::engine::version());
        return Ok(());
    }
    if hook_args.iter().any(|a| a == "--desktop-fixture")
        && (!cfg!(debug_assertions)
            || bboxy450_term::cockpit::Config::test_account_from_args(&hook_args)
                .map_err(|error| error as Box<dyn std::error::Error>)?
                .is_none())
    {
        return Err("--desktop-fixture requires a debug build and --test-account".into());
    }
    let diagnostics_root = diagnostic_root(&hook_args).ok();
    // Private backends read their authoritative run from stdin. Let their
    // bootstrap configure the once-only producer, rather than pinning an
    // unrelated inherited run before that configuration has arrived.
    if !hook_args
        .first()
        .is_some_and(|arg| matches!(arg.as_str(), "supervisor" | "logic" | "desktop"))
        && let Some(root) = &diagnostics_root
    {
        bbt_rt::error_journal::configure(root);
    }
    if let Some(result) = stall::private_entry(&hook_args) {
        return result.map_err(Into::into);
    }
    // Subcommands with their own help keep control of their usage text.
    if hook_args
        .first()
        .is_none_or(|arg| !matches!(arg.as_str(), "ctl" | "e2e" | "mcp" | "node" | "plugin"))
        && hook_args.iter().any(|arg| arg == "--help" || arg == "-h")
    {
        println!("{HELP}\n{}", stall::HELP);
        return Ok(());
    }
    // The journal withholds any 32-character path-like run as an opaque token,
    // so a location is written as its crate and a short path tail:
    // " in bboxy450-harness at frontends/gui/rich.rs:486".
    fn panic_location(l: &std::panic::Location<'_>) -> String {
        let parts: Vec<&str> = l.file().split('/').collect();
        let krate = parts
            .iter()
            .position(|p| *p == "crates")
            .and_then(|i| parts.get(i + 1))
            .map_or_else(String::new, |c| format!(" in {c}"));
        let line = format!(":{}", l.line());
        let mut tail = String::new();
        for part in parts.iter().rev() {
            let next = if tail.is_empty() {
                (*part).to_owned()
            } else {
                format!("{part}/{tail}")
            };
            if next.len() + line.len() >= 32 {
                break;
            }
            tail = next;
        }
        if tail.is_empty() {
            tail = parts.last().copied().unwrap_or("?").chars().take(24).collect();
        }
        format!("{krate} at {tail}{line}")
    }
    // Every process records its panics where `ctl debug errors` shows them: the
    // window's stderr is /dev/null, so a panic in a pane's task (a frozen pane,
    // 2026-11-18) otherwise left no trace at all. The default hook still prints.
    {
        let role = hook_args.first().cloned().unwrap_or_else(|| "window".into());
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let message = info
                .payload()
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "non-string panic".into());
            let at = info.location().map_or_else(String::new, panic_location);
            let thread = std::thread::current().name().unwrap_or("unnamed").to_owned();
            bbt_rt::error_journal::report(bbt_rt::error_journal::Failure::new(
                &role,
                "panic",
                format!("{message}{at} (thread {thread})"),
            ));
            previous(info);
        }));
    }
    if hook_args.iter().any(|arg| arg == "--capture") {
        std::panic::set_hook(Box::new(|info| {
            eprintln!(
                "verification panic payload: {:?}; location: {:?}",
                info.payload()
                    .downcast_ref::<&str>()
                    .copied()
                    .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str)),
                info.location()
            );
            eprintln!("{}", std::backtrace::Backtrace::force_capture());
        }));
    }
    if let Some(result) = service_entry(&hook_args) {
        return result;
    }
    if hook_args.first().is_some_and(|arg| arg == "e2e") {
        // The unattended e2e runner (#282): its own windowless app, ctl scripts as verdicts.
        match bboxy450_term::e2e_night::main(&hook_args[1..]) {
            Ok(green) => std::process::exit(bboxy450_term::e2e_night::exit_code(green)),
            Err(reason) => {
                eprintln!("{reason}");
                std::process::exit(2);
            }
        }
    }
    if let Some(status) = bboxy450_term::cockpit::gui_handoff::probe(&hook_args).map_err(|error| error as Box<dyn std::error::Error>)? {
        println!("{}", serde_json::to_string(&status)?);
        return Ok(());
    }
    let notification_test_account =
        bboxy450_term::cockpit::Config::test_account_from_args(&hook_args)
            .map_err(|error| error as Box<dyn std::error::Error>)?
            .is_some();
    bboxy450_term::cockpit::Config::repository_from_args(&hook_args)
        .map_err(|error| error as Box<dyn std::error::Error>)?;
    let record_notifications = notification_recording(&hook_args)?;
    let verify = Verify::from_args(&hook_args)?;
    bboxy450_term::cockpit::gui_handoff::prepare(&hook_args).map_err(|error| error as Box<dyn std::error::Error>)?;
    if hook_args.iter().any(|arg| arg == "--headless") {
        return headless::run(&hook_args).map_err(Into::into);
    }
    let stall_config = stall::Config::parse(&hook_args)?;
    if let Some(config) = stall_config.as_ref().filter(|config| config.headless) {
        return stall::headless(config.clone()).map_err(Into::into);
    }
    // Headless measurement/tool entries above retain the caller's default QoS.
    // Claim the UI role when entering the real window thread, before AppKit.
    qos::startup("ui");
    let mut event_loop_builder = EventLoop::<UiEvent>::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        // The default Quit menu sends NSApplication::terminate before our
        // async child shutdown can run. Route Command-Q through App instead.
        event_loop_builder.with_default_menu(false);
    }
    let event_loop = event_loop_builder.build()?;
    let proxy = event_loop.create_proxy();
    let handoff_proxy = proxy.clone();
    bbt_rt::handle().spawn(async move {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut close) = signal(SignalKind::hangup()) {
            close.recv().await;
            let _ = handoff_proxy.send_event(UiEvent::DesktopAction(
                bboxy450_term_desktop::Action::CloseWindow,
                None,
            ));
        }
    });

    let diagnostics_proxy = proxy.clone();
    let _diagnostics = diagnostics_root.and_then(|root| {
        bbt_rt::error_journal::Server::start(root, move |n| {
            let _ = diagnostics_proxy.send_event(UiEvent::ErrorCount(n));
        })
        .ok()
    });
    let inbox = bbt_rt::init_ui(Wake::new(
        UiProxy::Native(proxy.clone()),
        bbt_rt::handle().clone(),
    ));
    let prepared = Arc::new(Latest::new(inbox.dirty.source(2)));
    let updates = Arc::new(Latest::new(inbox.dirty.paint_source(3)));
    let live_updates = Arc::new(Latest::new(inbox.dirty.paint_source(5)));
    let smoke = std::env::args().any(|arg| arg == "--smoke");
    if smoke {
        let timeout_proxy = proxy.clone();
        bbt_rt::handle().spawn(async move {
            tokio::time::sleep(Duration::from_secs(30)).await;
            let _ = timeout_proxy.send_event(UiEvent::SmokeDeadline);
        });
    }
    let fake = smoke || std::env::args().any(|arg| arg == "--fake-source");
    let args: Vec<_> = std::env::args().collect();
    let cadence_test = args.iter().any(|arg| arg == "--cadence-test");
    let animate = cadence_test || args.iter().any(|arg| arg == "--animate");
    if cadence_test && fake {
        return Err("--cadence-test and fake-source/smoke are separate probes".into());
    }
    let pacing = Mode::parse(args.windows(2).find(|pair| pair[0] == "--pacing").map_or(
        if cfg!(target_os = "linux") {
            "fifo"
        } else {
            "metal"
        },
        |pair| pair[1].as_str(),
    ))?;
    let logger = log::Logger::new();
    // The delegate is installed before run_app finishes application launch.
    // Authorization and native completion waits run only on the bounded worker.
    let callback_proxy = proxy.clone();
    // macOS may route a click to the foreground application process. Retain
    // its response delegate, while the desktop owner alone authorizes/posts.
    let _notification_listener = if cfg!(target_os = "macos")
        && !record_notifications
        && !notification_test_account
        && !fake
    {
        let response_proxy = proxy.clone();
        match bboxy450_desktop_notifications::open(Box::new(move |response| {
            let _ = response_proxy.send_event(UiEvent::Notification(response));
        })) {
            Ok(listener) => Some(listener),
            Err(error) => {
                logger.write(error.to_string());
                None
            }
        }
    } else {
        None
    };
    let notifications =
        if record_notifications || notification_test_account || cfg!(target_os = "macos") {
            None
        } else {
            match bboxy450_desktop_notifications::open(Box::new(move |response| {
                let _ = callback_proxy.send_event(UiEvent::Notification(response));
            })) {
                Ok(notifier) => {
                    let progress = proxy.clone();
                    match bboxy450_term::notifications::Worker::start(
                        notifier,
                        Arc::new(move |event| {
                            let _ = progress.send_event(match event {
                                bboxy450_term::notifications::Event::Ready => {
                                    UiEvent::NotificationReady
                                }
                                bboxy450_term::notifications::Event::Error(reason) => {
                                    UiEvent::NotificationError(reason)
                                }
                            });
                        }),
                    ) {
                        Ok(worker) => Some(worker),
                        Err(error) => {
                            logger.write(format!("notifications unavailable: {error}"));
                            None
                        }
                    }
                }
                Err(error) => {
                    logger.write(error.to_string());
                    None
                }
            }
        };
    let (render_context, rendering) = tokio::sync::oneshot::channel();
    let (stall, live_commands) = if let Some(config) = stall_config {
        let proxy = proxy.clone();
        (
            Some(stall::Native::start(
                config,
                live_updates.clone(),
                rendering,
                inbox.sender.clone(),
                move || {
                    let _ = proxy.send_event(UiEvent::StallPoll);
                },
            )),
            None,
        )
    } else if fake || animate {
        (None, None)
    } else {
        (
            None,
            Some(live::start(
                live_updates.clone(),
                proxy.clone(),
                logger.clone(),
                args.windows(2)
                    .find(|pair| pair[0] == "--run-dir")
                    .map(|pair| std::path::PathBuf::from(&pair[1])),
                // The operator's ctl door (decision #260): on by default since 2026-11-02 (operator); --no-ctl closes it.
                !args.iter().any(|arg| arg == "--no-ctl"),
                rendering,
            )),
        )
    };
    let settings_path = args
        .windows(2)
        .find(|v| v[0] == "--settings-config")
        .map(|v| std::path::PathBuf::from(&v[1]));
    let settings_path = if settings_path.is_some() || (!fake && !animate) {
        Some(settings_path.map_or_else(preferences::default_path, Ok)?)
    } else {
        None
    };
    let preferences_io = settings_path.map(|path| {
        let proxy = proxy.clone();
        preferences::Io::start(path, bbt_rt::handle(), move |snapshot| {
            let _ = proxy.send_event(UiEvent::Settings(snapshot));
        })
    });
    let mut preference_state = preferences::State::default();
    if preferences_io.is_none() {
        preference_state.accept(&preferences::Snapshot {
            loaded: true,
            ..Default::default()
        });
    }
    let mut app = App::owner(
        UiProxy::Native(proxy),
        inbox,
        logger,
        live_updates,
        &args,
        verify,
    );
    app.prepared = prepared;
    app.updates = updates;
    app.live_commands = live_commands;
    app.notifications = notifications;
    if record_notifications {
        app.install_recording()?;
    }
    app.preferences = preference_state;
    app.preferences_io = preferences_io;
    app.pacing = pacing;
    app.render_context = (!fake && !animate).then_some(render_context);
    app.stall = stall;
    if !fake
        && !animate
        && bboxy450_term::cockpit::Config::test_account_from_args(&args)
            .is_ok_and(|account| account.is_none())
    {
        app.start_usage();
        movement::start(app.proxy.clone());
        app.start_wallets();
        app.start_updater();
    }
    if let Some(pair) = args.windows(2).find(|pair| pair[0] == "--settings") {
        app.open_settings(&pair[1]);
    }
    event_loop.run_app(&mut app)?;
    if let Some(error) = app.error {
        return Err(error.into());
    }
    Ok(())
}

fn unix_ms(at: Option<std::time::SystemTime>) -> Option<u64> {
    at?.duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|since| since.as_millis() as u64)
}

/// How long an operator capture waits for a presented frame before encoding the last one.
const CAPTURE_WAIT: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq, Eq)]
enum CaptureStep {
    /// Capture the next presented frame.
    Wait,
    /// No frame will come soon (occluded, or none came in time): encode the last one.
    LastFrame,
    Refuse(&'static str),
}
/// What an operator capture does now: `waited` once `CAPTURE_WAIT` has passed.
fn capture_step(waited: bool, occluded: bool, frames: u64) -> CaptureStep {
    match (waited || occluded, frames) {
        (false, _) => CaptureStep::Wait,
        (true, 0) => CaptureStep::Refuse("window occluded, no frame presented"),
        (true, _) => CaptureStep::LastFrame,
    }
}

#[cfg(test)]
mod capture_step_tests {
    use super::{CaptureStep, capture_step};
    #[test]
    fn an_occluded_window_answers_from_its_last_frame_or_says_why_not() {
        // Visible and presenting: the next frame.
        assert_eq!(capture_step(false, false, 9), CaptureStep::Wait);
        // Occluded: the last composed frame, now; never a timeout.
        assert_eq!(capture_step(false, true, 9), CaptureStep::LastFrame);
        // Visible, but no frame came in time (display asleep): the last frame.
        assert_eq!(capture_step(true, false, 9), CaptureStep::LastFrame);
        // Nothing ever presented: the reason, not a timeout.
        for (waited, occluded) in [(false, true), (true, false), (true, true)] {
            assert_eq!(
                capture_step(waited, occluded, 0),
                CaptureStep::Refuse("window occluded, no frame presented")
            );
        }
    }
}

#[cfg(test)]
mod lazy_projection_tests {
    use super::*;
    use bbt_ui_model::{Axis, Seat, SplitNode, Swarm, SwarmId, Tab, TabId};

    #[test]
    fn idle_frame_model_take_invalidates_retained_scene_without_source_dispatch() {
        if isolated_ui_case("lazy_projection_tests::idle_frame_model_take_invalidates_retained_scene_without_source_dispatch") { return; }
        let (mut app, latest) = fixture();
        app.normal_redraw.set(false);
        latest.publish(published_model(1));
        app.drain();
        assert!(app.normal_redraw.get(), "consuming a model must retire retained pulse eligibility");
    }

    /// CPU-only profile of the real host solve; socket echo and completed GPU
    /// frames have separate fixtures. Keep this workload stable for comparisons.
    #[test]
    fn input_frame_cpu_profile() {
        if isolated_ui_case("lazy_projection_tests::input_frame_cpu_profile") {
            return;
        }
        let (mut app, latest) = fixture();
        latest.publish(published_model(1));
        app.drain();
        app.project_scene(true);
        let measured = std::env::var_os("BBOXY_INPUT_PROFILE").is_some();
        let iterations = if measured { 100 } else { 2 };
        for messages in [0, 128] {
            app.conversation.entries = (0..messages)
                .map(|index| {
                    bbt_ui::modules::stream_dock::Entry::Message {
                        data: Box::new(bbt_ui::modules::stream_dock::Message {
                            message_ids: vec![format!("message-{index}")],
                            from: "Executor".into(),
                            text: format!("Input profile message {index}. A representative multi-line conversation with a useful amount of text to wrap in the sidebar."),
                            ..Default::default()
                        }),
                        show_channel: Some(false),
                    }
                })
                .collect();
            for _ in 0..3 {
                app.solve_ui([1440., 1000.]).unwrap();
            }
            let mut micros = Vec::new();
            for _ in 0..iterations {
                let start = Instant::now();
                app.solve_ui([1440., 1000.]).unwrap();
                micros.push(start.elapsed().as_micros());
            }
            micros.sort_unstable();
            if measured {
                println!(
                    "INPUT_UI_CPU {}",
                    serde_json::json!({
                        "messages": messages, "samples": iterations,
                        "solve_p50_us": micros[micros.len()/2],
                        "solve_p99_us": micros[(micros.len()*99/100).min(micros.len()-1)],
                        "boundary": "CPU App::solve_ui only; no GPU or physical key latency"
                    })
                );
            }
            assert!(app.conversation_layout.is_some());
        }
    }

    pub(super) fn published_model(revision: usize) -> Arc<bboxy450_term::model::Model> {
        let id = SeatId::from_u128(1);
        let swarm = SwarmId::from_u128(2);
        let mut seat = Seat::new(id, swarm, [1; 32], "fixture", "zsh");
        seat.title = format!("revision {revision}");
        Arc::new(bboxy450_term::model::Model {
            ui: UiModel::new(
                vec![Swarm::new(
                    swarm,
                    "fixture",
                    vec![Tab::new(
                        TabId::from_u128(3),
                        "fixture",
                        SplitNode::split(
                            Axis::Row,
                            0.5,
                            SplitNode::Leaf(id),
                            SplitNode::Leaf(SeatId::from_u128(4)),
                        ),
                    )],
                )],
                vec![
                    seat,
                    Seat::new(SeatId::from_u128(4), swarm, [4; 32], "other", "zsh"),
                ],
            )
            .unwrap(),
            ..Default::default()
        })
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "the fixture owns an isolated process-wide UI thread registration"
    )]
    pub(super) fn isolated_ui_case(name: &str) -> bool {
        const CHILD: &str = "BBOXY_R5J_UI_FIXTURE_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", name, "--nocapture", "--test-threads=1"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed;"),
                "isolated UI fixture {:?}:\n{}\n{}",
                output.status,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            if std::env::var_os("BBOXY_INPUT_PROFILE").is_some() {
                print!("{}", String::from_utf8_lossy(&output.stdout));
            }
            return true;
        }
        false
    }
    #[cfg(target_os = "macos")]
    #[test]
    #[allow(clippy::disallowed_methods)] // Private headless fixture validates worker IO and exact owned cleanup.
    fn image_paste_injected_snapshot_uses_real_async_owner_and_atomic_delete_without_system_clipboard()
     {
        if isolated_ui_case(
            "lazy_projection_tests::image_paste_injected_snapshot_uses_real_async_owner_and_atomic_delete_without_system_clipboard",
        ) {
            return;
        }
        let (mut app, _) = fixture();
        let (events, receive) = std::sync::mpsc::channel();
        app.proxy = UiProxy::Headless(Arc::new(move |event| {
            let _ = events.send(event);
        }));
        app.composer_command(ComposeCommand::Focus(ComposeField::Body));
        app.composer_command(ComposeCommand::Edit(EditCommand::Insert(
            "before after".into(),
        )));
        app.composer_command(ComposeCommand::Edit(EditCommand::SetCaret {
            at: 7,
            extend: false,
        }));
        let mut png = Vec::new();
        {
            let mut writer = png::Encoder::new(&mut png, 1, 1).write_header().unwrap();
            writer.write_image_data(&[123]).unwrap();
        }
        app.composer_paste_content(bboxy450_term_desktop::ClipboardContent::Image {
            bytes: png.clone(),
            format: bboxy450_term_desktop::ClipboardImageFormat::Png,
        });
        assert_eq!(app.composer.view.text, "before [Image #1]after");
        assert!(app.composer.view.attach[0].path.is_empty());
        let UiEvent::ComposerImageReady { id, result } =
            receive.recv_timeout(Duration::from_secs(10)).unwrap()
        else {
            panic!("image completion")
        };
        app.reject_focus = true;
        app.composer_image_ready(id, result);
        app.reject_focus = false;
        let path = std::path::PathBuf::from(&app.composer.view.attach[0].path);
        assert_eq!(std::fs::read(&path).unwrap(), png);
        assert!(app.composer_images.validate(&app.composer.view.attach));
        app.composer_command(ComposeCommand::Edit(EditCommand::SetCaret {
            at: 17,
            extend: false,
        }));
        app.composer_command(ComposeCommand::Edit(EditCommand::Delete {
            backwards: true,
        }));
        assert_eq!(app.composer.view.text, "before after");
        assert!(app.composer.view.attach.is_empty());
        let deadline = Instant::now() + Duration::from_secs(5);
        while path.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!path.exists());
        app.composer.view.to = vec![composer::Address {
            destination: "swarms/fixture".into(),
            ..Default::default()
        }];
        let ComposeOutcome::Submit(draft) = app.composer.handle(ComposeCommand::Send) else {
            panic!("fixture draft")
        };
        let commands = app.composer_client.admitted(
            app.composer_client
                .prepare(Some(bbt_proto::SwarmId::from_u128(1)), draft)
                .unwrap(),
        );
        let live::UiMsg::Messaging { id: operation, .. } = commands[0] else {
            panic!("fixture message")
        };
        let mut results = messaging::Results::default();
        results.push(
            operation,
            messaging::Reply::Unknown("fixture disconnect".into()),
        );
        app.composer_client.replies(&results);
        app.composer
            .handle(ComposeCommand::Attach(composer::Attachment {
                kind: "image".into(),
                id: "failed".into(),
                ..Default::default()
            }));
        app.reject_focus = true;
        app.composer_image_ready("failed".into(), Err("invalid_image_fixture".into()));
        assert!(app.composer.view.attach.is_empty());
        assert_eq!(app.composer.view.text, "before after");
        assert!(matches!(
            app.composer_client.status,
            messaging::Status::Unknown(_)
        ));
        assert!(!app.composer_client.retry().is_empty());
        app.composer_paste_failed("clipboard snapshot fixture failure".into());
        assert!(matches!(
            app.composer_client.status,
            messaging::Status::Unknown(_)
        ));
        assert!(!app.composer_client.retry().is_empty());
    }
    #[test]
    #[allow(
        clippy::disallowed_methods,
        reason = "private home and isolated UI registration"
    )]
    fn startup_modal_owns_normalized_keys_and_cursors_until_attachment() {
        const CHILD: &str = "BBOXY_STARTUP_INPUT_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let home = tempfile::tempdir().unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "lazy_projection_tests::startup_modal_owns_normalized_keys_and_cursors_until_attachment", "--nocapture", "--test-threads=1"])
                .env(CHILD, "1")
                .env("HOME", home.path())
                .env("ZDOTDIR", home.path())
                .env("CODEX_HOME", home.path().join(".codex"))
                .env("CLAUDE_CONFIG_DIR", home.path().join(".claude"))
                .output().unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let (mut app, _) = fixture();
        app.test_account = true;
        let seat = SeatId::from_u128(1);
        let record =
            bbt_proto::SeatRecord::new(bbt_mux::Ulid(1), bbt_mux::Ulid(90), "covered seat", "zsh");
        let mut model = bboxy450_term::model::build_at(
            &[record],
            &bboxy450_term::grids::Grids::new(),
            &Default::default(),
            Instant::now(),
            1000,
        );
        model.identity = Some(bbt_proto::GuiIdentity {
            state: bbt_proto::GuiIdentityState::LocalDev,
            private_test_run: Some(bbt_mux::Ulid(99)),
            reason: None,
        });
        let mut term = bbt_core::Term::new(40, 2, 0);
        term.advance(b"\x1b[>11u");
        model.screens.insert(
            seat,
            Arc::new(bbt_proto::Screen::from_term(
                &term,
                String::new(),
                None,
                None,
            )),
        );
        app.scene.set_model(&model, &model.ui.window.stage);
        app.focus.stage = Some(model.ui.window.stage.clone());
        app.live_state = Some(Arc::new(model));
        app.solve_ui([1200., 900.]).unwrap();
        app.live_commands = Some(live::disconnected_commands());
        let pending = app.pending_commands.len();
        let rect = app.navigation_regions[0].1;
        let covered = [rect.x + rect.w / 2., rect.y + rect.h / 2.];
        assert!(
            app.startup.visible,
            "real headless cold start must remain modal"
        );
        assert_eq!(app.cursor_at(covered), bbt_ui::cursor::Cursor::Default);
        use bbt_proto::gui::{UiInput, UiKeyEvent, UiRequest};
        let key = |event| UiInput::Key {
            logical: "a".into(),
            physical: "KeyA".into(),
            unmodified: "a".into(),
            text: Some("a".into()),
            text_all_modifiers: Some("a".into()),
            event,
            modifiers: Default::default(),
            location: "Standard".into(),
        };
        let inject = |app: &mut App, input| {
            app.apply_ui(bbt_mux::Ulid(100), UiRequest::Input(vec![input]))
                .unwrap();
        };
        // Exercise ctl's admitted normalized-input API, which never visits winit.
        inject(&mut app, key(UiKeyEvent::Press));
        assert_eq!(app.pending_commands.len(), pending);
        assert!(app.key_input(&chrome_input("cmd-t").unwrap()).is_none());
        assert!(app.launcher.is_none());
        let mut quit = test_key(
            &Key::Character("q".into()),
            PhysicalKey::Code(KeyCode::KeyQ),
            None,
            ModifiersState::SUPER,
            false,
        );
        assert_eq!(app.key_input(&quit), Some(RoutedKey::Quit));
        quit.modifiers.state.insert(ModifiersState::ALT);
        assert_eq!(app.key_input(&quit), Some(RoutedKey::HardQuit));
        quit.repeat = true;
        assert!(app.key_input(&quit).is_none());
        quit.state = ElementState::Released;
        assert!(app.key_input(&quit).is_none());

        app.startup.fail("private startup failure".into());
        app.startup.attached();
        assert!(
            app.startup.visible,
            "attachment cannot clear a sticky failure"
        );
        assert_eq!(app.cursor_at(covered), bbt_ui::cursor::Cursor::Default);
        app.paint_startup_modal().unwrap();
        fn region(layout: &bbt_ui::components::Layout, key: &str) -> Option<Rect> {
            if matches!(&layout.kind, bbt_ui::components::LayoutKind::Named(name) if name == key) {
                return Some(layout.rect);
            }
            layout.children.iter().find_map(|child| region(child, key))
        }
        for key in ["startup/quit", "startup/retry"] {
            let rect = region(app.startup_layout.as_ref().unwrap(), key).unwrap();
            let at = [rect.x + rect.w / 2., rect.y + rect.h / 2.];
            assert_eq!(app.startup_action_at(at), Some(key));
            assert_eq!(app.cursor_at(at), bbt_ui::cursor::Cursor::Pointer);
        }
        app.composer
            .handle(ComposeCommand::Focus(ComposeField::Body));
        inject(
            &mut app,
            UiInput::Commit {
                text: "covered text".into(),
            },
        );
        assert!(app.composer.view.text.is_empty());
        app.composer.handle(ComposeCommand::Blur);
        let mut enter = chrome_input("enter").unwrap();
        enter.repeat = true;
        assert!(app.key_input(&enter).is_none());
        assert!(app.startup.error.is_some());
        enter.repeat = false;
        assert!(app.key_input(&enter).is_none());
        assert!(app.startup.error.is_none());
        assert!(app.startup.visible, "Retry remains modal until attachment");
        assert_eq!(app.pending_commands.len(), pending);
        app.startup.attached();
        assert!(!app.startup.visible);
        assert_eq!(app.cursor_at(covered), bbt_ui::cursor::Cursor::Pointer);
        inject(&mut app, key(UiKeyEvent::Repeat));
        inject(&mut app, key(UiKeyEvent::Release));
        assert!(
            app.pending_commands.len() == pending,
            "modal-owned repeats/releases must not leak after attachment"
        );
        inject(&mut app, key(UiKeyEvent::Press));
        assert!(
            matches!(app.pending_commands.back(), Some(live::UiMsg::Input { bytes, .. }) if bytes == b"\x1b[97u")
        );
    }
    pub(super) fn fixture() -> (App, Arc<Latest<Arc<bboxy450_term::model::Model>>>) {
        struct QuietWake;
        impl bbt_rt::Waker for QuietWake {
            fn wake(&self) {}
        }
        let inbox = bbt_rt::init_ui(QuietWake);
        let latest = Arc::new(Latest::new(inbox.dirty.paint_source(5)));
        let app = App::owner(
            UiProxy::Headless(Arc::new(|_| {})),
            inbox,
            log::Logger::new(),
            latest.clone(),
            &["--headless".into()],
            Verify::default(),
        );
        (app, latest)
    }
    // keeps: release #54 (an unusable explicit repository stays visible in the window).
    #[test]
    fn repository_refusal_opens_the_existing_settings_error_surface() {
        if isolated_ui_case(
            "lazy_projection_tests::repository_refusal_opens_the_existing_settings_error_surface",
        ) {
            return;
        }
        let (mut app, _) = fixture();
        let reason = "repository_unavailable: /read-only: permission denied; choose a writable directory with --repository PATH";
        assert!(app.show_repository_error(reason));
        app.solve_ui([1200., 900.]).unwrap();
        let layout = &app.local_page_layout.as_ref().unwrap().layout;
        let node = ui_layout_node(layout, &mut 4096, &mut (16 * 1024)).unwrap();
        assert!(serde_json::to_string(&node).unwrap().contains(reason));
        assert!(app.backend_lost);
        assert_eq!(app.error.as_deref(), Some(reason));
    }

    #[test]
    fn composer_storage_success_is_quiet_but_failure_states_stay_visible() {
        if isolated_ui_case(
            "lazy_projection_tests::composer_storage_success_is_quiet_but_failure_states_stay_visible",
        ) {
            return;
        }
        let (mut app, _) = fixture();
        app.composer_client.status = messaging::Status::Stored {
            id: bbt_mux::Ulid(7),
            sends: 2,
        };
        app.composer_notice();
        assert!(app.composer.view.notice.is_none());
        for status in [
            messaging::Status::Pending,
            messaging::Status::Held("held".into()),
            messaging::Status::Refused("refused".into()),
            messaging::Status::Unknown("unknown".into()),
            messaging::Status::Partial {
                stored: 1,
                reason: "partial".into(),
            },
        ] {
            app.composer_client.status = status;
            app.composer_notice();
            assert!(app.composer.view.notice.is_some());
        }
    }
    // keeps: decision #344; a deferred first frame cannot suppress history-ready wakes
    #[test]
    fn a_restore_wait_rearms_model_wakes_without_claiming_a_frame() {
        if isolated_ui_case(
            "lazy_projection_tests::a_restore_wait_rearms_model_wakes_without_claiming_a_frame",
        ) {
            return;
        }
        let (mut app, latest) = fixture();
        app.window_first_frame = true;
        latest.publish(published_model(1));
        assert!(app.drain().contains(&5));
        app.window_data_wait();
        latest.publish(published_model(2));
        assert!(app.drain().contains(&5), "history-ready data lost its wake");
        assert!(
            app.window_first_frame,
            "a wait must not retire the first-frame gate"
        );
        assert_eq!(app.meter.total_frames(), 0);
        assert_eq!(app.scene.projections(), 0);
    }
    #[test]
    fn model_publishes_between_frames_do_not_project_during_drain() {
        if isolated_ui_case(
            "lazy_projection_tests::model_publishes_between_frames_do_not_project_during_drain",
        ) {
            return;
        }
        let (mut app, latest) = fixture();
        for revision in 0..64 {
            let model = published_model(revision);
            latest.publish(model.clone());
            let sources = app.drain();
            assert!(sources.contains(&5), "the data invalidation must survive");
            assert!(Arc::ptr_eq(app.live_state.as_ref().unwrap(), &model));
            assert_eq!(
                app.scene.projections(),
                0,
                "drain projected without a frame"
            );
            app.project_scene(false);
            assert_eq!(app.scene.projections(), 0, "a missing drawable projected");
        }
        app.project_scene(true);
        app.complete_paint_sources();
        assert_eq!(app.scene.projections(), 1);
        assert_eq!(app.scene.seats[0].title, "revision 63");
        for revision in 64..128 {
            let model = published_model(revision);
            latest.publish(model.clone());
            app.drain();
            assert!(Arc::ptr_eq(app.live_state.as_ref().unwrap(), &model));
            app.project_scene(false);
            assert_eq!(app.scene.projections(), 1);
        }
        app.project_scene(true);
        app.complete_paint_sources();
        assert_eq!(
            app.scene.projections(),
            2,
            "N publishes added one projection"
        );
        assert_eq!(app.scene.seats[0].title, "revision 127");
        app.project_scene(true);
        app.complete_paint_sources();
        assert_eq!(
            app.scene.projections(),
            2,
            "unchanged state is already projected"
        );

        for id in [4, 1, 4] {
            app.focus_action_applied(FocusAction::Activate(
                SeatId::from_u128(id),
                FocusOrigin::Keyboard,
            ));
        }
        assert_eq!(
            app.focus.stage.as_ref().unwrap().focused,
            Some(SeatId::from_u128(4))
        );
        assert_eq!(
            app.scene.projections(),
            2,
            "focus changes only mark pending work"
        );
        app.project_scene(false);
        assert_eq!(app.scene.projections(), 2);
        app.project_scene(true);
        app.complete_paint_sources();
        assert_eq!(app.scene.projections(), 3);
        assert_eq!(app.scene.focused(), Some(SeatId::from_u128(4)));

        let target = SeatId::from_u128(1);
        app.ctl_focus.set(bboxy450_term::focus_ack::Ask {
            id: bbt_mux::Ulid(9),
            seat: target,
            prior_spawns: vec![],
        });
        assert!(app.poll_focus_frame(10, 11));
        assert_eq!(app.focus.stage.as_ref().unwrap().focused, Some(target));
        assert_eq!(app.scene.focused(), Some(SeatId::from_u128(4)));
        let model = app.live_state.clone().unwrap();
        assert!(
            app.ctl_focus
                .poll(&model, app.scene.focused(), |_| true, 10)
                .is_none(),
            "accepted focus still waits for its produced frame"
        );
        app.project_scene(false);
        assert_eq!(app.scene.projections(), 3);
        app.project_scene(true);
        app.complete_paint_sources();
        assert_eq!(app.scene.projections(), 4);
        let Some(bboxy450_term::focus_ack::Effect::Answer(answer)) =
            app.ctl_focus
                .poll(&model, app.scene.focused(), |_| true, 11)
        else {
            panic!("the projected completed frame must acknowledge focus");
        };
        let frame = answer.result.unwrap();
        assert_eq!(frame.seat, target);
        assert_eq!(frame.frame_seq, 11);
    }

    #[test]
    fn one_thousand_publications_between_two_ticks_schedule_at_most_two_callbacks() {
        if isolated_ui_case(
            "lazy_projection_tests::one_thousand_publications_between_two_ticks_schedule_at_most_two_callbacks",
        ) {
            return;
        }
        let (mut app, latest) = fixture();
        let first = published_model(0);
        latest.publish(first);
        app.drain();
        app.project_scene(true);
        app.complete_paint_sources();
        assert_eq!(app.scene.projections(), 1);
        let mut callbacks = 0;
        for revision in 1..=1000 {
            latest.publish(published_model(revision));
            let sources = app.inbox.dirty.drain();
            app.dispatch_wake_sources(&sources);
            if revision == 1 {
                assert!(app.redraw_queued.get());
                callbacks += 1;
                // Deliver the first callback before a tick. Native redraw
                // retires its queue entry, but must retain the paint demand.
                app.redraw().unwrap();
                assert!(!app.redraw_queued.get());
                app.drain();
                app.project_scene(false);
            } else {
                assert!(
                    !app.redraw_queued.get(),
                    "publication {revision} queued another callback"
                );
            }
            assert!(
                app.redraw_pending.get(),
                "tickless return retired paint demand"
            );
            assert_eq!(app.scene.projections(), 1);
        }
        // The tick and final model notification may share one dirty-set wake.
        app.dispatch_wake_sources(&[display_link::TICK_SOURCE, 5]);
        assert!(app.redraw_queued.get());
        app.dispatch_wake_sources(&[display_link::TICK_SOURCE, 5]);
        assert!(app.redraw_queued.get());
        app.redraw().unwrap();
        assert!(!app.redraw_queued.get());
        callbacks += 1;
        app.drain();
        app.project_scene(true);
        app.complete_paint_sources();
        assert_eq!(app.scene.seats[0].title, "revision 1000");
        assert_eq!(app.scene.projections(), 2);
        assert_eq!(callbacks, 2);

        app.redraw_pending.set(false);
        for _ in 0..1000 {
            app.inbox
                .sender
                .try_send(UiMsg::Changed { source: 6 })
                .unwrap();
            app.inbox.dirty.source(1).mark();
            let sources = app.inbox.dirty.drain();
            app.dispatch_wake_sources(&sources);
            assert!(
                !app.redraw_queued.get(),
                "a non-paint notice queued a frame"
            );
            assert!(!app.redraw_pending.get());
        }
        assert!(app.inbox.messages.is_empty());
        // GPU preparation can follow an early, GPU-unready callback.
        app.redraw_pending.set(true);
        app.dispatch_wake_sources(&[2]);
        assert!(
            app.redraw_queued.get(),
            "GPU readiness was stranded behind paint demand"
        );
        // The unattended smoke deliberately holds preparation until its first
        // pre-GPU callback has handled a producer notice.
        app.redraw_queued.set(false);
        app.smoke_wake_seen = true;
        let (open, mut ready) = tokio::sync::oneshot::channel();
        app.smoke_bootstrap = Some(open);
        app.dispatch_wake_sources(&[0]);
        assert!(app.redraw_queued.get());
        app.redraw().unwrap();
        assert_eq!(ready.try_recv(), Ok(()));
    }
}

#[cfg(test)]
mod verification_tests {
    use super::*;

    #[test]
    fn no_sender_model_retains_read_demand_without_undeliverable_commands() {
        let scope = bbt_proto::SwarmId::from_u128(42);
        let model = bboxy450_term::model::Model {
            ui: UiModel::new(
                vec![bbt_ui_model::Swarm::new(scope, "fixture", vec![])],
                vec![],
            )
            .unwrap(),
            ..Default::default()
        };
        let mut history = messaging::History::default();
        let mut records = messaging::Records::default();
        let mut backlog = VecDeque::new();
        for _ in 0..120 {
            let scope = model.ui.window.sidebar.swarms[0].id;
            history.select(scope);
            records.select(scope);
            admit_reads(None, &mut backlog, || {
                let mut reads: Vec<_> = history
                    .actions()
                    .into_iter()
                    .map(live::UiMsg::from)
                    .collect();
                reads.extend(history.commands());
                reads.extend(records.commands());
                reads
            });
            assert!(
                backlog.is_empty(),
                "a fixture without IO has no deliverable reads"
            );
        }
        // Admission resumes from the original demand, without a fake pending
        // operation/cursor left behind by the sender-less publications.
        let (sender, _receiver) = tokio::sync::mpsc::channel(1);
        admit_reads(Some(&sender), &mut backlog, || {
            let mut reads: Vec<_> = history
                .actions()
                .into_iter()
                .map(live::UiMsg::from)
                .collect();
            reads.extend(history.commands());
            reads.extend(records.commands());
            reads
        });
        assert_eq!(backlog.len(), 6); // cursor, page, message list, three record reads
        assert!(matches!(backlog[0], live::UiMsg::EventCursor { .. }));
        assert!(matches!(
            backlog[1],
            live::UiMsg::EventPage { after: 0, .. }
        ));
        assert_eq!(history.commands().len(), 0);
        assert_eq!(records.commands().len(), 0);
    }

    #[test]
    fn verification_grid_validation_and_window_fit_use_real_cell_bounds() {
        assert_eq!(parse_verify_grid("80x24").unwrap(), (80, 24));
        for invalid in ["0x24", "513x24", "80x257", "80", "80x24x2"] {
            assert!(
                parse_verify_grid(invalid)
                    .unwrap_err()
                    .starts_with("verification-invalid-grid-size:")
            );
        }
        let args = ["--theme", "light", "--grid-size", "80x24", "--grid-hash"].map(String::from);
        let verify = Verify::from_args(&args).unwrap();
        assert_eq!(verify.theme, Some(Theme::Light));
        assert_eq!(verify.grid_size, Some((80, 24)));
        assert!(verify.grid_hash);
        assert!(Verify::from_args(&["--theme".into(), "bogus".into()]).is_err());
        assert!(Verify::from_args(&["--grid-size".into()]).is_err());
        let pane = Rect::new(320., 80., 1280., 840.);
        let next = fit_grid_window([1600., 960.], pane, [8., 15.], (80, 24)).unwrap();
        assert_eq!(next, LogicalSize::new(964., 487.5));
        let fitted = Rect::new(
            pane.x,
            pane.y,
            pane.w + next.width as f32 - 1600.,
            pane.h + next.height as f32 - 960.,
        );
        assert!(
            fit_grid_window(
                [next.width as f32, next.height as f32],
                fitted,
                [8., 15.],
                (80, 24)
            )
            .is_none()
        );
    }

    #[test]
    fn live_screen_hash_matches_frozen_palette_unicode_and_link_fixtures() {
        let expected = include_str!("../../bboxy-firehose/corpus/screen-hashes.txt");
        for (name, bytes) in [
            (
                "palette",
                include_bytes!("../../bboxy-firehose/corpus/palette.ansi").as_slice(),
            ),
            (
                "unicode",
                include_bytes!("../../bboxy-firehose/corpus/unicode.ansi").as_slice(),
            ),
            (
                "scroll-links-sync",
                include_bytes!("../../bboxy-firehose/corpus/scroll-links-sync.ansi").as_slice(),
            ),
        ] {
            let mut term = bbt_core::Term::new(80, 24, 0);
            term.advance(b"\x1b[?2026l\x1b[?1049l\x1b[0m\x1b[r\x1b[2J\x1b[H");
            term.advance(bytes);
            term.advance(b"\x1b[0m\x1b[r\x1b[?2026l\x1b[?25h\x1b[24;1H");
            let screen = bbt_proto::Screen::from_term(&term, String::new(), None, None);
            let frozen = expected
                .lines()
                .find_map(|line| {
                    line.split_once(' ')
                        .filter(|(scene, _)| *scene == name)
                        .map(|(_, hash)| hash)
                })
                .unwrap();
            assert_eq!(screen_hash(&screen), frozen, "{name}");
        }
    }
}

#[cfg(test)]
mod smoke_tests {
    use super::{IdleQuiescence, WindowEvent};
    use std::time::{Duration, Instant};
    use winit::dpi::PhysicalSize;

    #[test]
    fn interrupted_idle_windows_never_pass_and_deadline_has_a_named_reason() {
        let mut quiet = IdleQuiescence::default();
        assert_eq!(
            quiet.deadline_error(),
            "smoke probe did not finish within 30 seconds"
        );
        let now = Instant::now();
        let first = quiet.begin(now, (21, 21));
        for second in 0..30 {
            quiet.interrupt();
            assert!(!quiet.ready(true, false, (21 + second, 21 + second)));
            assert!(quiet.finish(first).is_none());
        }
        assert_eq!(quiet.invalidations, 30);
        assert_eq!(
            quiet.deadline_error(),
            "idle window never stable within 30 seconds (native invalidations: 30)"
        );
    }

    #[test]
    fn occlusion_keeps_the_full_idle_window_and_old_timers_cannot_end_a_new_one() {
        let mut quiet = IdleQuiescence::default();
        let now = Instant::now();
        assert!(!quiet.ready(true, false, (21, 21)));
        assert!(quiet.ready(true, false, (21, 21)));
        let first = quiet.begin(now, (21, 21));
        for event in (0..100).map(|n| WindowEvent::Occluded(n % 2 == 0)) {
            quiet.native_invalidation(&event).unwrap();
        }
        assert_eq!(quiet.invalidations, 0);
        assert_eq!(quiet.finish(first), Some((now, 21, 21)));
        let replacement_start = now + Duration::from_secs(2);
        let replacement = quiet.begin(replacement_start, (21, 21));
        assert!(
            quiet.finish(first).is_none(),
            "old timer cannot shorten the full ten seconds"
        );
        assert_eq!(quiet.finish(replacement), Some((replacement_start, 21, 21)));
        assert!(
            quiet.finish(replacement).is_none(),
            "duplicate timer is harmless"
        );
    }

    #[test]
    fn a_real_resize_fails_the_probe_even_without_any_frame_or_callback() {
        let mut quiet = IdleQuiescence::default();
        let epoch = quiet.begin(Instant::now(), (21, 21));
        let error = quiet
            .native_invalidation(&WindowEvent::Resized(PhysicalSize::new(1600, 960)))
            .unwrap_err();
        assert_eq!(error, "idle probe invalidated by Resized");
        assert_eq!(quiet.invalidations, 1);
        assert!(quiet.finish(epoch).is_none());
    }

    #[test]
    fn idle_waits_for_producer_queued_work_and_late_frames_before_starting() {
        let mut quiet = IdleQuiescence::default();
        // The final value was rendered, but its producer can still be paused
        // before posting the matching Changed notice. A timer is not a barrier.
        assert!(!quiet.ready(false, false, (21, 21)));
        assert!(!quiet.ready(false, false, (21, 21)));
        assert!(!quiet.ready(true, true, (21, 21)));
        // Draining the notice can leave a native redraw and then a callback.
        assert!(!quiet.ready(true, false, (22, 22)));
        assert!(!quiet.ready(true, false, (23, 22)));
        assert!(!quiet.ready(true, false, (23, 23)));
        // Pending work invalidates an earlier observation even if it has not
        // changed either counter yet. Only a full quiet interval may start idle.
        assert!(!quiet.ready(true, true, (23, 23)));
        assert!(!quiet.ready(true, false, (23, 23)));
        assert!(quiet.ready(true, false, (23, 23)));
    }
}

#[cfg(test)]
mod input_tests {
    use super::*;

    #[test]
    fn produced_text_budget_omits_whole_runs_and_keeps_empty_distinct() {
        use bbt_ui::components::{Layout, LayoutKind, PositionedRun};
        let rect = bbt_ui_model::layout::Rect::new(0., 0., 200., 30.);
        let style = bbt_ui::Style::new(bbt_ui::Preset::Card)
            .resolve(bbt_ui::Context::new(Theme::Dark, bbt_ui::Density::Cozy))
            .unwrap()
            .text;
        let text = |value: &str| Layout {
            rect,
            baseline: 20.,
            kind: LayoutKind::Text {
                runs: vec![PositionedRun {
                    text: value.into(),
                    style: style.clone(),
                    rect,
                    line_height: 30.,
                    baseline: 20.,
                }],
                selectable: false,
                ellipsis: false,
                shadow: None,
            },
            children: vec![],
        };
        let layout = Layout {
            rect,
            baseline: 20.,
            kind: LayoutKind::Stack,
            children: vec![text("界界"), text("é"), text("x"), text("")],
        };
        let (mut nodes, mut bytes) = (5, 3);
        let observed = ui_layout_node(&layout, &mut nodes, &mut bytes).unwrap();
        assert_eq!(nodes, 0);
        assert_eq!(bytes, 0);
        assert_eq!(observed.children[0].text, None);
        assert_eq!(observed.children[1].text.as_deref(), Some("é"));
        assert_eq!(observed.children[2].text.as_deref(), Some("x"));
        assert_eq!(observed.children[3].text.as_deref(), Some(""));
    }

    fn input(seat: SeatId, id: u128, bytes: Vec<u8>) -> live::UiMsg {
        live::UiMsg::Input {
            seat,
            generation: 7,
            id: bbt_mux::Ulid::from(id),
            bytes,
        }
    }

    #[test]
    fn admission_limits_preserve_accepted_bytes_and_allow_merging_at_the_entry_cap() {
        let seats = [SeatId::from_u128(42), SeatId::from_u128(43)];
        let mut pending = VecDeque::new();
        assert_eq!(
            queue_pending(
                &mut pending,
                input(seats[0], 1, vec![0; PENDING_INPUT_BYTES + 1])
            ),
            Err(AdmissionRefused::Input)
        );
        assert!(pending.is_empty());
        queue_pending(
            &mut pending,
            input(seats[0], 2, vec![b'x'; PENDING_INPUT_BYTES]),
        )
        .unwrap();
        assert_eq!(
            queue_pending(&mut pending, input(seats[0], 3, b"refused".to_vec())),
            Err(AdmissionRefused::Input)
        );
        assert!(
            matches!(pending.pop_front().unwrap(), live::UiMsg::Input { id, bytes, .. }
            if id == bbt_mux::Ulid::from(2) && bytes == vec![b'x'; PENDING_INPUT_BYTES])
        );

        for index in 0..PENDING_INPUT_ENTRIES {
            queue_pending(
                &mut pending,
                input(seats[index % 2], index as u128 + 1, vec![b'x']),
            )
            .unwrap();
        }
        assert_eq!(
            queue_pending(&mut pending, input(seats[0], 300, b"refused".to_vec())),
            Err(AdmissionRefused::Input)
        );
        // The existing last entry can grow without admitting another entry.
        queue_pending(&mut pending, input(seats[1], 301, b"m".to_vec())).unwrap();
        assert_eq!(pending.len(), PENDING_INPUT_ENTRIES);
        assert!(
            matches!(pending.back().unwrap(), live::UiMsg::Input { id, bytes, .. }
            if *id == bbt_mux::Ulid::from(256) && bytes == b"xm")
        );
    }

    #[test]
    fn pane_controls_coalesce_to_the_latest_visible_set_and_size() {
        let seats = [SeatId::from_u128(42), SeatId::from_u128(43)];
        let view = |seat: SeatId, token| View {
            seat: bbt_mux::Ulid::from(seat.0.0),
            generation: 7,
            view_generation: bbt_mux::Ulid::from(token),
        };
        let mut pending = VecDeque::new();
        queue_pending(
            &mut pending,
            live::UiMsg::Watched(vec![
                (seats[0], view(seats[0], 1)),
                (seats[1], view(seats[1], 1)),
            ]),
        )
        .unwrap();
        for seat in seats {
            queue_pending(
                &mut pending,
                live::UiMsg::Resize {
                    seat,
                    generation: 7,
                    cols: 80,
                    rows: 24,
                },
            )
            .unwrap();
        }
        queue_pending(&mut pending, input(seats[0], 1, b"kept".to_vec())).unwrap();
        queue_pending(
            &mut pending,
            live::UiMsg::Resize {
                seat: seats[0],
                generation: 8,
                cols: 120,
                rows: 30,
            },
        )
        .unwrap();
        queue_pending(
            &mut pending,
            live::UiMsg::Watched(vec![(seats[0], view(seats[0], 2))]),
        )
        .unwrap();
        assert_eq!(pending.len(), 3);
        assert!(
            matches!(pending.front().unwrap(), live::UiMsg::Input { bytes, .. } if bytes == b"kept")
        );
        assert!(
            pending.iter().any(|message| matches!(message,
            live::UiMsg::Resize { seat, generation: 8, cols: 120, rows: 30 } if *seat == seats[0]))
        );
        assert!(
            matches!(pending.back().unwrap(), live::UiMsg::Watched(panes)
            if panes == &vec![(seats[0], view(seats[0], 2))])
        );
        queue_pending(&mut pending, live::UiMsg::Watched(vec![])).unwrap();
        assert_eq!(pending.len(), 2);
        assert!(
            matches!(pending.front().unwrap(), live::UiMsg::Input { bytes, .. } if bytes == b"kept")
        );
        assert!(matches!(pending.back().unwrap(), live::UiMsg::Watched(panes) if panes.is_empty()));
    }

    #[test]
    fn ten_minute_disconnect_bounds_admission_and_drains_accepted_input_in_order() {
        let seats = [SeatId::from_u128(42), SeatId::from_u128(43)];
        let mut pending = VecDeque::new();
        let mut refused = AdmissionRefusals::default();
        let mut expected = Vec::new();
        let (sender, mut receiver) = tokio::sync::mpsc::channel(1);
        // 600 simulated seconds, each with 100 input bursts of64 bytes.
        // No wall-clock sleeps: the disconnected consumer never drains.
        for second in 0..600 {
            let focused = second % 2;
            let panes = [focused, 1 - focused]
                .map(|index| {
                    let seat = seats[index];
                    (
                        seat,
                        View {
                            seat: bbt_mux::Ulid::from(seat.0.0),
                            generation: 7,
                            view_generation: bbt_mux::Ulid::from(second as u128 + 1),
                        },
                    )
                })
                .to_vec();
            queue_pending(&mut pending, live::UiMsg::Watched(panes)).unwrap();
            for (index, seat) in seats.into_iter().enumerate() {
                queue_pending(
                    &mut pending,
                    live::UiMsg::Resize {
                        seat,
                        generation: 7,
                        cols: 80 + (second % 20) as u16 + index as u16,
                        rows: 24,
                    },
                )
                .unwrap();
            }
            if let Err(kind) = queue_pending(&mut pending, live::UiMsg::SpawnZsh) {
                refused.record(kind);
            }
            for key in 0..100 {
                let ordinal = second * 100 + key;
                let bytes = vec![(ordinal % 251) as u8; 64];
                match queue_pending(
                    &mut pending,
                    input(seats[focused], ordinal as u128 + 1, bytes.clone()),
                ) {
                    Ok(()) => expected.extend_from_slice(&bytes),
                    Err(kind) => refused.record(kind),
                }
                let inputs: Vec<_> = pending
                    .iter()
                    .filter_map(|message| match message {
                        live::UiMsg::Input { bytes, .. } => Some(bytes),
                        _ => None,
                    })
                    .collect();
                assert!(inputs.len() <= PENDING_INPUT_ENTRIES);
                assert!(
                    inputs.iter().map(|bytes| bytes.len()).sum::<usize>() <= PENDING_INPUT_BYTES
                );
                assert!(pending.len() <= PENDING_INPUT_ENTRIES + PENDING_SPAWNS + seats.len() + 1);
            }
            flush_pending(&sender, &mut pending, true).unwrap();
            assert!(receiver.try_recv().is_err());
        }
        assert_eq!(expected.len(), PENDING_INPUT_BYTES);
        assert_eq!(refused.input, 60_000 - (PENDING_INPUT_BYTES / 64) as u64);
        assert_eq!(refused.spawn, 600 - PENDING_SPAWNS as u64);

        let mut delivered = Vec::new();
        let mut sizes = BTreeMap::new();
        let mut watched = Vec::new();
        let mut spawns = 0;
        while !pending.is_empty() {
            flush_pending(&sender, &mut pending, false).unwrap();
            match receiver
                .try_recv()
                .expect("capacity-one reconnect must make progress")
            {
                live::UiMsg::Input {
                    generation, bytes, ..
                } => {
                    assert_eq!(generation, 7);
                    delivered.extend(bytes);
                }
                live::UiMsg::Resize {
                    seat, cols, rows, ..
                } => {
                    sizes.insert(seat, (cols, rows));
                }
                live::UiMsg::Watched(panes) => watched = panes,
                live::UiMsg::SpawnZsh
                | live::UiMsg::Spawn { .. }
                | live::UiMsg::SpawnSpec { .. } => spawns += 1,
                live::UiMsg::ConsumeSpawn { .. }
                | live::UiMsg::Scroll { .. }
                | live::UiMsg::ArtifactImage { .. }
                | live::UiMsg::DocumentRead { .. }
                | live::UiMsg::ConsumeDocument { .. } => {}
                live::UiMsg::BrowserWindow(_)
                | live::UiMsg::OpenArtifact { .. }
                | live::UiMsg::CloseArtifact { .. }
                | live::UiMsg::OpenMovement { .. }
                | live::UiMsg::CloseMovement { .. }
                | live::UiMsg::NewSwarm(_)
                | live::UiMsg::SidebarMove(_)
                | live::UiMsg::ConfigureRoles { .. }
                | live::UiMsg::SwarmWorkdir { .. }
                | live::UiMsg::SwarmRename { .. }
                | live::UiMsg::SwarmArchive { .. }
                | live::UiMsg::SwarmLaunchDefaults { .. }
                | live::UiMsg::Close(_)
                | live::UiMsg::UndoClose { .. }
                | live::UiMsg::Messaging { .. }
                | live::UiMsg::GetAttention { .. }
                | live::UiMsg::SetAttention { .. }
                | live::UiMsg::PluginControl { .. }
                | live::UiMsg::KnowledgeControl { .. }
                | live::UiMsg::IdentityControl { .. }
                | live::UiMsg::SeatControl { .. }
                | live::UiMsg::Task { .. }
                | live::UiMsg::InboxPage(_)
                | live::UiMsg::InboxAnswer { .. }
                | live::UiMsg::EventPage { .. }
                | live::UiMsg::EventCursor { .. }
                | live::UiMsg::AttentionFocus { .. }
                | live::UiMsg::MarkEventsRead { .. }
                | live::UiMsg::Focused { .. }
                | live::UiMsg::UiReply { .. }
                | live::UiMsg::WindowState(..)
                | live::UiMsg::AppReply { .. }
                | live::UiMsg::HistoryMetrics { .. }
                | live::UiMsg::Captured { .. } => {
                    panic!("pane admission fixture produced a messaging intent")
                }
            }
        }
        assert_eq!(delivered, expected);
        assert_eq!(spawns, PENDING_SPAWNS);
        assert_eq!(
            sizes,
            BTreeMap::from([(seats[0], (99, 24)), (seats[1], (100, 24))])
        );
        assert_eq!(watched.len(), 2);
        assert_eq!(watched[0].0, seats[1]);
        assert!(
            watched
                .iter()
                .all(|(_, view)| view.view_generation == bbt_mux::Ulid::from(600))
        );
        assert!(receiver.try_recv().is_err());
        eprintln!(
            "PASS600 simulated seconds:60000 input bursts,{} accepted bytes,{}, ordered reconnect drain",
            delivered.len(),
            refused.report()
        );
    }

    #[test]
    fn text_bursts_keep_byte_order_first_id_and_generation_boundaries() {
        let seat = SeatId::from_u128(42);
        let first = bbt_mux::Ulid::new();
        let mut pending = VecDeque::new();
        for (generation, id, bytes) in [
            (7, first, b"echo ".to_vec()),
            (7, bbt_mux::Ulid::new(), b"hi\r".to_vec()),
            (8, bbt_mux::Ulid::new(), b"new".to_vec()),
        ] {
            queue_pending(
                &mut pending,
                live::UiMsg::Input {
                    seat,
                    generation,
                    id,
                    bytes,
                },
            )
            .unwrap();
        }
        assert_eq!(pending.len(), 2);
        assert!(
            matches!(pending.pop_front().unwrap(), live::UiMsg::Input { generation: 7, id, bytes, .. } if id == first && bytes == b"echo hi\r")
        );
        assert!(
            matches!(pending.pop_front().unwrap(), live::UiMsg::Input { generation: 8, bytes, .. } if bytes == b"new")
        );
    }
    #[test]
    fn input_queued_while_backend_is_lost_survives_resume_and_a_full_queue() {
        let (sender, mut receiver) = tokio::sync::mpsc::channel(1);
        let seat = SeatId::from_u128(42);
        let ids = [bbt_mux::Ulid::new(), bbt_mux::Ulid::new()];
        let mut pending = VecDeque::new();
        for (id, bytes) in ids.into_iter().zip([b"first".to_vec(), b"second".to_vec()]) {
            pending.push_back(live::UiMsg::Input {
                seat,
                generation: 7,
                id,
                bytes,
            });
        }
        flush_pending(&sender, &mut pending, true).unwrap();
        assert_eq!(pending.len(), 2);
        assert!(receiver.try_recv().is_err());
        flush_pending(&sender, &mut pending, false).unwrap();
        assert_eq!(pending.len(), 1);
        assert!(
            matches!(receiver.try_recv().unwrap(), live::UiMsg::Input { generation: 7, id, bytes, .. } if id == ids[0] && bytes == b"first")
        );
        flush_pending(&sender, &mut pending, false).unwrap();
        assert!(pending.is_empty());
        assert!(
            matches!(receiver.try_recv().unwrap(), live::UiMsg::Input { generation: 7, id, bytes, .. } if id == ids[1] && bytes == b"second")
        );
    }
    #[test]
    fn operator_keys_use_pty_bytes_and_keep_command_shortcuts_out_of_the_shell() {
        let plain = ModifiersState::empty();
        assert_eq!(
            terminal_input(&Key::Named(NamedKey::Enter), None, plain),
            Some(vec![b'\r'])
        );
        assert_eq!(
            terminal_input(&Key::Named(NamedKey::Space), Some(" "), plain),
            Some(vec![b' '])
        );
        assert_eq!(
            terminal_input(&Key::Named(NamedKey::Backspace), None, plain),
            Some(vec![0x7f])
        );
        assert_eq!(
            terminal_input(
                &Key::Character("c".into()),
                Some("c"),
                ModifiersState::CONTROL
            ),
            Some(vec![3])
        );
        assert_eq!(
            terminal_input(&Key::Character("界".into()), Some("界"), plain),
            Some("界".as_bytes().to_vec())
        );
        assert_eq!(
            terminal_input(&Key::Named(NamedKey::ArrowLeft), None, plain),
            Some(b"\x1b[D".to_vec())
        );
        assert_eq!(
            terminal_input(
                &Key::Character("t".into()),
                Some("t"),
                ModifiersState::SUPER
            ),
            None
        );
    }
}

#[cfg(test)]
mod scroll_input_tests {
    use super::*;

    #[test]
    fn admitted_input_resets_a_queued_scroll_anchor_and_refusal_does_not() {
        let seat = SeatId::from_u128(1);
        let scroll = |request| live::UiMsg::Scroll {
            seat,
            generation: 1,
            request,
        };
        let input = |bytes: Vec<u8>| live::UiMsg::Input {
            seat,
            generation: 1,
            id: bbt_mux::Ulid::new(),
            bytes,
        };
        let mut pending = VecDeque::new();
        queue_pending(&mut pending, scroll(ScrollRequest::top())).unwrap();
        queue_pending(&mut pending, input(b"x".to_vec())).unwrap();
        queue_pending(&mut pending, scroll(ScrollRequest::lines(1))).unwrap();
        assert_eq!(pending.len(), 2);
        assert!(matches!(pending.front(),Some(live::UiMsg::Input {bytes,..}) if bytes==b"x"));
        assert!(
            matches!(pending.back(),Some(live::UiMsg::Scroll {request,..}) if *request==ScrollRequest::lines(1)),
            "a post-key wheel step starts behind live, not at an older Top anchor"
        );
        pending.clear();
        queue_pending(&mut pending, scroll(ScrollRequest::top())).unwrap();
        assert_eq!(
            queue_pending(&mut pending, input(vec![0; PENDING_INPUT_BYTES + 1])),
            Err(AdmissionRefused::Input)
        );
        assert!(
            matches!(pending.front(),Some(live::UiMsg::Scroll {request,..}) if *request==ScrollRequest::top()),
            "a refused key must not alter the pending viewport intent"
        );
    }

    #[test]
    fn scroll_shortcuts_stay_local_for_repeats_and_kitty_releases() {
        for (key, physical, motion) in [
            (NamedKey::PageUp, KeyCode::PageUp, ScrollKey::PageUp),
            (NamedKey::PageDown, KeyCode::PageDown, ScrollKey::PageDown),
            (NamedKey::Home, KeyCode::Home, ScrollKey::Top),
            (NamedKey::End, KeyCode::End, ScrollKey::Live),
        ] {
            let mut state = keyboard::State::default();
            let mut input = keyboard::Input {
                logical_key: Key::Named(key),
                unmodified_key: Key::Named(key),
                physical_key: PhysicalKey::Code(physical),
                text: None,
                text_all_modifiers: None,
                location: winit::keyboard::KeyLocation::Standard,
                state: ElementState::Pressed,
                repeat: false,
                modifiers: keyboard::Modifiers {
                    state: ModifiersState::SHIFT,
                    locks: Default::default(),
                },
            };
            assert_eq!(
                route_input(&mut state, &input, 31 << 18, None),
                RoutedKey::Scroll(motion)
            );
            input.repeat = true;
            assert_eq!(
                route_input(&mut state, &input, 31 << 18, None),
                RoutedKey::Scroll(motion)
            );
            input.state = ElementState::Released;
            input.modifiers.state = ModifiersState::empty();
            assert_eq!(
                route_input(&mut state, &input, 31 << 18, None),
                RoutedKey::Local
            );
        }
    }

    #[test]
    fn ten_minutes_of_scroll_pressure_keep_one_composed_intent_per_pane() {
        let seat = SeatId::from_u128(1);
        let mut pending = VecDeque::new();
        let scroll = |generation, request| live::UiMsg::Scroll {
            seat,
            generation,
            request,
        };
        queue_pending(&mut pending, scroll(1, ScrollRequest::top())).unwrap();
        for _ in 0..60_000 {
            queue_pending(&mut pending, scroll(1, ScrollRequest::lines(-1))).unwrap();
            assert_eq!(pending.len(), 1);
        }
        assert!(
            matches!(pending.front(), Some(live::UiMsg::Scroll {request, ..})
            if request.anchor == bboxy450_term::scrollback::Anchor::Top && request.lines == -60_000)
        );
        queue_pending(&mut pending, scroll(2, ScrollRequest::lines(3))).unwrap();
        assert!(
            matches!(pending.front(), Some(live::UiMsg::Scroll {generation: 2,request, ..})
            if *request == ScrollRequest::lines(3))
        );
        queue_pending(&mut pending, scroll(2, ScrollRequest::live())).unwrap();
        queue_pending(&mut pending, scroll(2, ScrollRequest::lines(1))).unwrap();
        assert!(
            matches!(pending.front(), Some(live::UiMsg::Scroll {request, ..})
            if request.anchor == bboxy450_term::scrollback::Anchor::Live && request.lines == 1)
        );
        queue_pending(&mut pending, live::UiMsg::Watched(vec![])).unwrap();
        assert_eq!(pending.len(), 1);
        assert!(matches!(pending.front(), Some(live::UiMsg::Watched(_))));
    }
}

#[cfg(test)]
mod layout_shortcut_tests {
    use super::*;

    fn character(
        logical: &'static str,
        unmodified: &str,
        physical: KeyCode,
        native_text: Option<&'static str>,
        modifiers: ModifiersState,
    ) -> keyboard::Input<'static> {
        let mut input = test_key(
            &Key::Character(logical.into()),
            PhysicalKey::Code(physical),
            Some(logical),
            modifiers,
            false,
        );
        input.unmodified_key = Key::Character(unmodified.into());
        input.text_all_modifiers = native_text;
        input
    }

    #[test]
    fn programmer_dvorak_command_t_uses_the_layout_not_the_us_position() {
        let command_t = character("t", "t", KeyCode::KeyK, Some("t"), ModifiersState::SUPER);
        assert_eq!(route_key(&command_t, 0, None), RoutedKey::OpenLauncher);
        let physical_t = character("y", "y", KeyCode::KeyT, Some("y"), ModifiersState::SUPER);
        assert_eq!(route_key(&physical_t, 0, None), RoutedKey::Local);
    }

    #[test]
    fn terminal_font_shortcuts_follow_layout_in_every_context_and_keep_shell_input() {
        for (logical, base, physical, modifiers, delta) in [
            ("-", "-", KeyCode::Quote, ModifiersState::SUPER, -1),
            ("=", "=", KeyCode::BracketRight, ModifiersState::SUPER, 1),
            (
                "+",
                "=",
                KeyCode::Equal,
                ModifiersState::SUPER | ModifiersState::SHIFT,
                1,
            ),
            ("+", "+", KeyCode::Digit1, ModifiersState::SUPER, 1),
            (
                "+",
                "]",
                KeyCode::BracketRight,
                ModifiersState::SUPER | ModifiersState::SHIFT,
                1,
            ),
            (
                "-",
                "[",
                KeyCode::BracketLeft,
                ModifiersState::SUPER | ModifiersState::SHIFT,
                -1,
            ),
        ] {
            let mut input = character(logical, base, physical, Some(logical), modifiers);
            for routed in [
                route_key(&input, 0, None),
                route_key(&input, 0, Some("claude")),
                route_composer(&input, 0, ComposeField::Body),
                route_local_page(&input, 0),
                route_settings(&input, 0, true),
                route_document(&input, 0),
            ] {
                assert_eq!(routed, RoutedKey::TerminalFont(delta));
            }
            input.repeat = true;
            assert_eq!(route_key(&input, 0, None), RoutedKey::TerminalFont(delta));
            input.modifiers.state = ModifiersState::empty();
            input.repeat = false;
            assert_eq!(
                route_key(&input, 0, None),
                RoutedKey::Terminal(logical.as_bytes().to_vec())
            );
            for modifier in [ModifiersState::ALT, ModifiersState::CONTROL] {
                input.modifiers.state = modifiers | modifier;
                assert!(!matches!(
                    route_key(&input, 0, None),
                    RoutedKey::TerminalFont(_)
                ));
            }
        }
        let underscore = character(
            "_",
            "-",
            KeyCode::Minus,
            Some("_"),
            ModifiersState::SUPER | ModifiersState::SHIFT,
        );
        assert!(!matches!(
            route_key(&underscore, 0, None),
            RoutedKey::TerminalFont(_)
        ));
        let mut input = character(
            "+",
            "=",
            KeyCode::Equal,
            Some("+"),
            ModifiersState::SUPER | ModifiersState::SHIFT,
        );
        let mut state = keyboard::State::default();
        assert_eq!(
            route_input(&mut state, &input, 0, None),
            RoutedKey::TerminalFont(1)
        );
        input.modifiers.state = ModifiersState::empty();
        input.repeat = true;
        assert_eq!(route_input(&mut state, &input, 0, None), RoutedKey::Local);
        input.repeat = false;
        input.state = ElementState::Released;
        assert_eq!(route_input(&mut state, &input, 0, None), RoutedKey::Local);
        for (key, delta) in [
            ("cmd-minus", -1),
            ("cmd-equal", 1),
            ("cmd-plus", 1),
            ("cmd-shift-equal", 1),
            ("cmd-shift-plus", 1),
        ] {
            assert_eq!(
                route_key(&chrome_input(key).unwrap(), 0, None),
                RoutedKey::TerminalFont(delta)
            );
        }
    }

    #[test]
    fn close_shortcut_follows_layout_suppresses_repeat_and_preserves_page_context() {
        let mut input = character("w", "w", KeyCode::KeyJ, Some("w"), ModifiersState::SUPER);
        assert_eq!(route_key(&input, 0, None), RoutedKey::CloseFocusedSeat);
        assert_eq!(
            route_key(&input, 0, Some("claude")),
            RoutedKey::CloseFocusedSeat
        );
        assert_eq!(
            route_composer(&input, 0, ComposeField::Body),
            RoutedKey::CloseFocusedSeat
        );
        for routed in [
            route_local_page(&input, 0),
            route_settings(&input, 0, true),
            route_document(&input, 0),
        ] {
            assert_eq!(routed, RoutedKey::LocalPage(PageCommand::Close));
        }
        input.repeat = true;
        assert_eq!(route_key(&input, 0, None), RoutedKey::Local);
        input.repeat = false;
        for modifiers in [
            ModifiersState::SUPER | ModifiersState::SHIFT,
            ModifiersState::SUPER | ModifiersState::ALT,
            ModifiersState::SUPER | ModifiersState::CONTROL,
        ] {
            input.modifiers.state = modifiers;
            assert_ne!(route_key(&input, 0, None), RoutedKey::CloseFocusedSeat);
        }
    }

    #[test]
    fn quit_and_hard_quit_follow_the_layout_in_every_chrome_context() {
        for (mods, expected) in [
            (ModifiersState::SUPER, RoutedKey::Quit),
            (
                ModifiersState::SUPER | ModifiersState::ALT,
                RoutedKey::HardQuit,
            ),
        ] {
            let input = character("Q", "q", KeyCode::KeyX, Some("Q"), mods);
            assert_eq!(route_key(&input, 0, None), expected);
            assert_eq!(route_key(&input, 0, Some("query")), expected);
            assert_eq!(route_local_page(&input, 0), expected);
            assert_eq!(route_settings(&input, 0, true), expected);
            assert_eq!(route_document(&input, 0), expected);
            assert_eq!(route_composer(&input, 0, ComposeField::Body), expected);
        }
        for mods in [
            ModifiersState::SUPER | ModifiersState::SHIFT,
            ModifiersState::SUPER | ModifiersState::ALT | ModifiersState::SHIFT,
            ModifiersState::SUPER | ModifiersState::CONTROL,
        ] {
            let input = character("Q", "q", KeyCode::KeyX, Some("Q"), mods);
            for routed in [
                route_key(&input, 0, None),
                route_key(&input, 0, Some("query")),
                route_local_page(&input, 0),
                route_settings(&input, 0, true),
                route_document(&input, 0),
                route_composer(&input, 0, ComposeField::Body),
            ] {
                assert!(
                    !matches!(routed, RoutedKey::Quit | RoutedKey::HardQuit),
                    "reserved system shortcut"
                );
            }
        }
    }

    #[test]
    fn character_shortcuts_and_chrome_edits_use_the_unmodified_layout() {
        for (logical, base, expected) in [
            ("Q", "q", RoutedKey::Quit),
            ("g", "g", RoutedKey::OpenGraph),
            (",", ",", RoutedKey::OpenSettings),
            ("z", "z", RoutedKey::UndoClose),
            ("m", "m", RoutedKey::MuteFocused),
            ("w", "w", RoutedKey::CloseFocusedSeat),
        ] {
            let key = character(
                logical,
                base,
                KeyCode::KeyJ,
                Some(logical),
                ModifiersState::SUPER,
            );
            assert_eq!(route_key(&key, 0, None), expected, "{base}");
        }
        let hud = character(
            "ƒ",
            "f",
            KeyCode::KeyY,
            Some("ƒ"),
            ModifiersState::SUPER | ModifiersState::ALT,
        );
        assert_eq!(route_key(&hud, 0, None), RoutedKey::ToggleHud);
        let close = character("w", "w", KeyCode::Comma, Some("w"), ModifiersState::SUPER);
        assert_eq!(
            route_local_page(&close, 0),
            RoutedKey::LocalPage(PageCommand::Close)
        );
        let reload = character("r", "r", KeyCode::KeyO, Some("r"), ModifiersState::SUPER);
        assert_eq!(
            route_settings(&reload, 0, false),
            RoutedKey::SettingsKey(SettingsKey::Reload)
        );
        let select = character(
            "å",
            "a",
            KeyCode::KeyJ,
            Some("å"),
            ModifiersState::SUPER | ModifiersState::ALT,
        );
        assert_eq!(
            route_key(&select, 0, Some("query")),
            RoutedKey::Launcher(LauncherCommand::SelectAll)
        );
        assert_eq!(
            route_composer(&select, 0, ComposeField::Body),
            RoutedKey::Composer(ComposeCommand::Edit(EditCommand::SelectAll))
        );
        assert_eq!(
            route_key(&reload, 0, Some("query")),
            RoutedKey::Launcher(LauncherCommand::Reroll)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn russian_command_shortcuts_use_the_native_ascii_command_translation() {
        // ЙЦУКЕН: physical T is е without modifiers; macOS Command translates it to t.
        let command_t = character("е", "е", KeyCode::KeyT, Some("t"), ModifiersState::SUPER);
        assert_eq!(route_key(&command_t, 0, None), RoutedKey::OpenLauncher);
        // The same native fallback reaches editing commands, not just global chords.
        let select = character("ф", "ф", KeyCode::KeyA, Some("a"), ModifiersState::SUPER);
        assert_eq!(
            route_composer(&select, 0, ComposeField::Body),
            RoutedKey::Composer(ComposeCommand::Edit(EditCommand::SelectAll))
        );
        let plain = character("е", "е", KeyCode::KeyT, Some("е"), ModifiersState::empty());
        assert_eq!(
            route_key(&plain, 0, None),
            RoutedKey::Terminal("е".as_bytes().to_vec())
        );
    }

    #[test]
    fn typing_and_chrome_text_keep_layout_resolved_unicode() {
        for (text, base, physical) in [
            ("y", "y", KeyCode::KeyT),
            ("Y", "y", KeyCode::KeyT),
            ("ж", "ж", KeyCode::Semicolon),
        ] {
            let input = character(text, base, physical, Some(text), ModifiersState::empty());
            assert_eq!(
                route_key(&input, 0, None),
                RoutedKey::Terminal(text.as_bytes().to_vec())
            );
            assert_eq!(
                route_key(&input, 0, Some("query")),
                RoutedKey::Launcher(LauncherCommand::Insert(text.into()))
            );
            assert_eq!(
                route_composer(&input, 0, ComposeField::Body),
                RoutedKey::Composer(ComposeCommand::Edit(EditCommand::Insert(text.into())))
            );
            assert_eq!(
                route_settings(&input, 0, true),
                RoutedKey::SettingsKey(SettingsKey::Edit(EditCommand::Insert(text.into())))
            );
        }
    }

    #[test]
    fn dvorak_split_shortcuts_reach_every_native_focus_context() {
        for (mods, side) in [
            (ModifiersState::SUPER, bbt_proto::seat_state::Side::Right),
            (
                ModifiersState::SUPER | ModifiersState::SHIFT,
                bbt_proto::seat_state::Side::Bottom,
            ),
        ] {
            let key = character("D", "d", KeyCode::KeyH, Some("D"), mods);
            let expected = RoutedKey::SplitLauncher(side);
            assert_eq!(route_key(&key, 0, None), expected);
            assert_eq!(route_key(&key, 0, Some("query")), expected);
            assert_eq!(route_local_page(&key, 0), expected);
            assert_eq!(route_settings(&key, 0, true), expected);
            assert_eq!(route_composer(&key, 0, ComposeField::Body), expected);
        }
    }

    #[test]
    fn layout_shortcut_suppresses_its_original_physical_repeat_and_release() {
        let mut input = character("t", "t", KeyCode::KeyK, Some("t"), ModifiersState::SUPER);
        let mut state = keyboard::State::default();
        assert_eq!(
            route_input(&mut state, &input, 0, None),
            RoutedKey::OpenLauncher
        );
        input.modifiers.state = ModifiersState::empty();
        input.repeat = true;
        assert_eq!(route_input(&mut state, &input, 0, None), RoutedKey::Local);
        input.repeat = false;
        input.state = ElementState::Released;
        assert_eq!(route_input(&mut state, &input, 0, None), RoutedKey::Local);
        input.state = ElementState::Pressed;
        assert_eq!(
            route_input(&mut state, &input, 0, None),
            RoutedKey::Terminal(b"t".to_vec())
        );
    }
}

#[cfg(test)]
mod launcher_host_tests {
    use super::*;
    use bbt_ui_model::{Axis, Seat, SplitNode, Swarm, SwarmId, Tab, TabId};

    #[test]
    fn ime_preedit_converts_utf8_cursor_bytes_to_utf16_without_committing() {
        assert_eq!(
            preedit_command("A😀界".into(), Some((5, 5))),
            LauncherCommand::Preedit {
                text: "A😀界".into(),
                caret: Some(3)
            }
        );
        assert_eq!(
            preedit_command("😀".into(), Some((1, 1))),
            LauncherCommand::Preedit {
                text: "😀".into(),
                caret: None
            }
        );
    }

    fn fixture() -> UiModel {
        let swarm = SwarmId::from_u128(1);
        UiModel::new(
            vec![Swarm::new(
                swarm,
                "swarm",
                vec![
                    Tab::new(
                        TabId::from_u128(1),
                        "split",
                        SplitNode::split(
                            Axis::Row,
                            0.5,
                            SplitNode::Leaf(SeatId::from_u128(1)),
                            SplitNode::Leaf(SeatId::from_u128(2)),
                        ),
                    ),
                    Tab::new(
                        TabId::from_u128(2),
                        "other",
                        SplitNode::Leaf(SeatId::from_u128(3)),
                    ),
                ],
            )],
            (1..=3)
                .map(|id| {
                    Seat::new(
                        SeatId::from_u128(id),
                        swarm,
                        [id as u8; 32],
                        format!("seat{id}"),
                        "zsh",
                    )
                })
                .collect(),
        )
        .unwrap()
    }
    fn route(key: Key, mods: ModifiersState, repeat: bool, query: Option<&str>) -> RoutedKey {
        route_key(
            &test_key(&key, PhysicalKey::Code(KeyCode::Space), None, mods, repeat),
            0,
            query,
        )
    }
    #[test]
    fn document_return_anchor_survives_refresh_and_reconciles_a_removed_seat() {
        let model = fixture();
        let mut focus = FocusState::default();
        focus.reconcile(None, &model);
        focus
            .apply(
                &model,
                FocusAction::Activate(SeatId::from_u128(2), FocusOrigin::Row),
                &[],
                Instant::now(),
            )
            .unwrap();
        let anchor = focus.stage.clone().unwrap();
        let mut next = model.clone();
        next.seats.get_mut(&SeatId::from_u128(2)).unwrap().title = "updated while reading".into();
        focus.restore(anchor.clone(), &next);
        assert_eq!(
            focus.stage.as_ref().unwrap().focused,
            Some(SeatId::from_u128(2))
        );
        next.apply(bbt_ui_model::event::Update::SeatClosedByDaemon {
            seat: SeatId::from_u128(2),
        })
        .unwrap();
        focus.restore(anchor, &next);
        let focused = focus.stage.as_ref().unwrap().focused;
        assert_ne!(focused, Some(SeatId::from_u128(2)));
        assert!(focused.is_some_and(|id| next.seats.contains_key(&id)));
    }
    #[test]
    fn document_keys_never_navigate_the_covered_pane_and_balance_prior_pty_releases() {
        let mut state = keyboard::State::default();
        let mut letter = test_key(
            &Key::Character("a".into()),
            PhysicalKey::Code(KeyCode::KeyA),
            Some("a"),
            ModifiersState::empty(),
            false,
        );
        assert!(matches!(
            route_input(&mut state, &letter, 3 << 18, None),
            RoutedKey::Terminal(_)
        ));
        letter.state = ElementState::Released;
        let routed = route_document(&letter, 3 << 18);
        assert!(matches!(
            finish_route(&mut state, &letter, routed),
            RoutedKey::Terminal(_)
        ));
        letter.state = ElementState::Pressed;
        let routed = route_document(&letter, 3 << 18);
        assert_eq!(finish_route(&mut state, &letter, routed), RoutedKey::Local);
        letter.state = ElementState::Released;
        let routed = route_document(&letter, 3 << 18);
        assert_eq!(finish_route(&mut state, &letter, routed), RoutedKey::Local);
        let navigation = test_key(
            &Key::Named(NamedKey::ArrowLeft),
            PhysicalKey::Code(KeyCode::ArrowLeft),
            None,
            ModifiersState::SUPER | ModifiersState::ALT,
            false,
        );
        assert_eq!(route_document(&navigation, 0), RoutedKey::Local);
        let down = test_key(
            &Key::Named(NamedKey::PageDown),
            PhysicalKey::Code(KeyCode::PageDown),
            None,
            ModifiersState::empty(),
            false,
        );
        assert_eq!(
            route_document(&down, 0),
            RoutedKey::LocalPage(PageCommand::PageDown)
        );
    }
    #[test]
    fn graph_navigation_is_local_and_global_shortcuts_still_reach_the_app() {
        let graph = test_key(
            &Key::Character("g".into()),
            PhysicalKey::Code(KeyCode::KeyG),
            Some("g"),
            ModifiersState::SUPER,
            false,
        );
        assert_eq!(route_key(&graph, 0, None), RoutedKey::OpenGraph);
        assert_eq!(
            route_composer(&graph, 0, ComposeField::Body),
            RoutedKey::OpenGraph
        );
        let down = test_key(
            &Key::Named(NamedKey::ArrowDown),
            PhysicalKey::Code(KeyCode::ArrowDown),
            None,
            ModifiersState::empty(),
            true,
        );
        assert_eq!(
            route_local_page(&down, 0),
            RoutedKey::LocalPage(PageCommand::Down)
        );
        let escape = test_key(
            &Key::Named(NamedKey::Escape),
            PhysicalKey::Code(KeyCode::Escape),
            None,
            ModifiersState::empty(),
            false,
        );
        assert_eq!(
            route_local_page(&escape, 0),
            RoutedKey::LocalPage(PageCommand::Close)
        );
        let launcher = test_key(
            &Key::Character("t".into()),
            PhysicalKey::Code(KeyCode::KeyT),
            Some("t"),
            ModifiersState::SUPER,
            false,
        );
        assert_eq!(route_local_page(&launcher, 0), RoutedKey::OpenLauncher);
        let navigate = test_key(
            &Key::Named(NamedKey::ArrowLeft),
            PhysicalKey::Code(KeyCode::ArrowLeft),
            None,
            ModifiersState::SUPER | ModifiersState::ALT,
            false,
        );
        assert_eq!(
            route_local_page(&navigate, 0),
            RoutedKey::Pane(Navigation::Direction(Direction::Left))
        );
    }
    #[test]
    fn a_graph_press_never_reaches_the_pty_but_an_earlier_pty_press_gets_its_release() {
        let mut state = keyboard::State::default();
        let mut letter = test_key(
            &Key::Character("a".into()),
            PhysicalKey::Code(KeyCode::KeyA),
            Some("a"),
            ModifiersState::empty(),
            false,
        );
        assert!(matches!(
            route_input(&mut state, &letter, 3 << 18, None),
            RoutedKey::Terminal(_)
        ));
        letter.state = ElementState::Released;
        let route = route_local_page(&letter, 3 << 18);
        assert_eq!(
            finish_route(&mut state, &letter, route),
            RoutedKey::Terminal(b"\x1b[97;1:3u".to_vec())
        );
        letter.state = ElementState::Pressed;
        let route = route_local_page(&letter, 3 << 18);
        assert_eq!(finish_route(&mut state, &letter, route), RoutedKey::Local);
        letter.state = ElementState::Released;
        let route = route_local_page(&letter, 3 << 18);
        assert_eq!(finish_route(&mut state, &letter, route), RoutedKey::Local);
        letter.state = ElementState::Pressed;
        assert!(matches!(
            route_input(&mut state, &letter, 3 << 18, None),
            RoutedKey::Terminal(_)
        ));
    }
    #[test]
    fn terminal_keys_stay_byte_exact_while_explicit_chords_move_focus() {
        let plain = ModifiersState::empty();
        for (key, mods, bytes) in [
            (Key::Named(NamedKey::Tab), plain, b"\t".to_vec()),
            (
                Key::Named(NamedKey::Tab),
                ModifiersState::SHIFT,
                b"\x1b[Z".to_vec(),
            ),
            (Key::Named(NamedKey::ArrowLeft), plain, b"\x1b[D".to_vec()),
            (
                Key::Named(NamedKey::ArrowUp),
                ModifiersState::ALT,
                b"\x1b\x1b[A".to_vec(),
            ),
            (Key::Character("c".into()), ModifiersState::CONTROL, vec![3]),
            (Key::Character("界".into()), plain, "界".as_bytes().to_vec()),
            (Key::Named(NamedKey::Enter), plain, b"\r".to_vec()),
        ] {
            assert_eq!(
                route(key.clone(), mods, false, None),
                RoutedKey::Terminal(bytes.clone())
            );
            assert_eq!(route(key, mods, true, None), RoutedKey::Terminal(bytes));
        }
        let nav = ModifiersState::SUPER | ModifiersState::ALT;
        assert_eq!(
            route(Key::Named(NamedKey::ArrowLeft), nav, true, None),
            RoutedKey::Pane(Navigation::Direction(Direction::Left))
        );
        assert_eq!(
            route(
                Key::Named(NamedKey::Tab),
                nav | ModifiersState::SHIFT,
                false,
                None
            ),
            RoutedKey::Pane(Navigation::Cycle { backwards: true })
        );
    }
    #[test]
    fn terminal_route_uses_live_modes_and_forwards_only_requested_releases() {
        let mut input = test_key(
            &Key::Named(NamedKey::Escape),
            PhysicalKey::Code(KeyCode::Escape),
            None,
            ModifiersState::empty(),
            false,
        );
        assert_eq!(route_key(&input, 0, None), RoutedKey::Terminal(vec![27]));
        assert_eq!(
            route_key(&input, 1 << 18, None),
            RoutedKey::Terminal(b"\x1b[27u".to_vec())
        );
        input.state = ElementState::Released;
        assert_eq!(route_key(&input, 1 << 18, None), RoutedKey::Local);
        assert_eq!(
            route_key(&input, 3 << 18, None),
            RoutedKey::Terminal(b"\x1b[27;1:3u".to_vec())
        );
        assert_eq!(route_key(&input, 31 << 18, Some("")), RoutedKey::Local);
        input.state = ElementState::Pressed;
        input.repeat = true;
        assert_eq!(
            route_key(&input, 3 << 18, None),
            RoutedKey::Terminal(b"\x1b[27;1:2u".to_vec())
        );
        // A local Cmd chord stays local after Cmd is released ahead of its key.
        let mut state = keyboard::State::default();
        let physical = PhysicalKey::Code(KeyCode::KeyT);
        let command = test_key(
            &Key::Character("t".into()),
            physical,
            Some("t"),
            ModifiersState::SUPER,
            false,
        );
        assert_eq!(route_key(&command, 31 << 18, None), RoutedKey::OpenLauncher);
        state.consumed(physical, ElementState::Pressed);
        assert!(state.suppressed(physical, ElementState::Pressed, true));
        assert!(state.suppressed(physical, ElementState::Released, false));
    }
    #[test]
    fn consumed_local_presses_keep_local_repeats_without_leaking_into_the_pty() {
        let mut state = keyboard::State::default();
        let mut arrow = test_key(
            &Key::Named(NamedKey::ArrowLeft),
            PhysicalKey::Code(KeyCode::ArrowLeft),
            None,
            ModifiersState::SUPER | ModifiersState::ALT,
            false,
        );
        let navigation = RoutedKey::Pane(Navigation::Direction(Direction::Left));
        assert_eq!(route_input(&mut state, &arrow, 31 << 18, None), navigation);
        arrow.repeat = true;
        assert_eq!(route_input(&mut state, &arrow, 31 << 18, None), navigation);
        arrow.modifiers.state = ModifiersState::empty();
        assert_eq!(
            route_input(&mut state, &arrow, 31 << 18, None),
            RoutedKey::Local
        );
        arrow.state = ElementState::Released;
        arrow.repeat = false;
        assert_eq!(
            route_input(&mut state, &arrow, 31 << 18, None),
            RoutedKey::Local
        );
        arrow.state = ElementState::Pressed;
        assert_eq!(
            route_input(&mut state, &arrow, 31 << 18, None),
            RoutedKey::Terminal(b"\x1b[D".to_vec())
        );

        let mut letter = test_key(
            &Key::Character("a".into()),
            PhysicalKey::Code(KeyCode::KeyA),
            Some("a"),
            ModifiersState::empty(),
            false,
        );
        assert_eq!(
            route_input(&mut state, &letter, 0, Some("z")),
            RoutedKey::Launcher(LauncherCommand::Insert("a".into()))
        );
        letter.repeat = true;
        assert_eq!(
            route_input(&mut state, &letter, 0, Some("za")),
            RoutedKey::Launcher(LauncherCommand::Insert("a".into()))
        );
        assert_eq!(
            route_input(&mut state, &letter, 31 << 18, None),
            RoutedKey::Local
        );
    }
    #[test]
    fn modal_input_never_reaches_a_pty_and_picks_do_not_repeat() {
        let plain = ModifiersState::empty();
        assert_eq!(
            route(Key::Named(NamedKey::Tab), plain, false, Some("")),
            RoutedKey::Launcher(LauncherCommand::Down)
        );
        assert_eq!(
            route(
                Key::Named(NamedKey::ArrowLeft),
                ModifiersState::SUPER | ModifiersState::ALT,
                false,
                Some("")
            ),
            RoutedKey::Launcher(LauncherCommand::Left)
        );
        assert_eq!(
            route(
                Key::Character("c".into()),
                ModifiersState::CONTROL,
                false,
                Some("zsh")
            ),
            RoutedKey::Local
        );
        for key in [
            Key::Named(NamedKey::Enter),
            Key::Named(NamedKey::Escape),
            Key::Character("5".into()),
        ] {
            assert_eq!(route(key, plain, true, Some("")), RoutedKey::Local);
        }
        assert_eq!(
            route(Key::Named(NamedKey::Enter), plain, false, Some("zsh")),
            RoutedKey::Launcher(LauncherCommand::Activate(Modifiers::default()))
        );
        assert_eq!(
            route(Key::Character("界".into()), plain, false, Some("z")),
            RoutedKey::Launcher(LauncherCommand::Insert("界".into()))
        );
        assert_eq!(
            route(Key::Named(NamedKey::Backspace), plain, true, Some("z界")),
            RoutedKey::Launcher(LauncherCommand::Backspace)
        );
        assert_eq!(
            route_key(
                &test_key(
                    &Key::Character("t".into()),
                    PhysicalKey::Code(KeyCode::KeyT),
                    Some("t"),
                    ModifiersState::SUPER,
                    false
                ),
                0,
                None
            ),
            RoutedKey::OpenLauncher
        );
        assert_eq!(
            route_key(
                &test_key(
                    &Key::Character("t".into()),
                    PhysicalKey::Code(KeyCode::KeyT),
                    Some("t"),
                    ModifiersState::SUPER,
                    true
                ),
                0,
                None
            ),
            RoutedKey::Local
        );
    }
    #[test]
    fn actual_controller_filters_picks_climbs_and_preserves_the_named_gaps() {
        let mut launcher = new_launcher(None, 0);
        launcher.handle(LauncherCommand::Query("zsh".into()));
        assert_eq!(
            launcher.handle(LauncherCommand::Activate(Modifiers::default())),
            LauncherOutcome::Pick {
                id: "zsh".into(),
                modifiers: Modifiers::default()
            }
        );
        assert!(
            matches!(default_spawn("zsh", Modifiers::default(), None), Some(live::UiMsg::Spawn { harness_kind, .. }) if harness_kind == "zsh")
        );
        for id in [
            "settings",
            "zsh:right",
            "ssh:rig:zsh",
            "anything labelled zsh",
        ] {
            assert!(default_spawn(id, Modifiers::default(), None).is_none());
        }
        assert!(
            default_spawn(
                "zsh",
                Modifiers {
                    command: true,
                    ..Default::default()
                },
                None
            )
            .is_none()
        );
        assert_eq!(
            launcher.handle(LauncherCommand::Right),
            LauncherOutcome::Parameters { id: "zsh".into() }
        );
        assert!(launcher.open_parameters("zsh", vec![]));
        assert_eq!(
            launcher.handle(LauncherCommand::Escape),
            LauncherOutcome::Changed
        );
        assert_eq!(
            launcher.handle(LauncherCommand::Escape),
            LauncherOutcome::Close
        );
        let mut capped = new_launcher(None, PENDING_SPAWNS);
        capped.handle(LauncherCommand::Query("zsh".into()));
        assert_eq!(
            capped.handle(LauncherCommand::Activate(Modifiers::default())),
            LauncherOutcome::Capped
        );
    }
    #[test]
    fn metadata_in_flight_does_not_undo_an_admitted_empty_swarm_selection() {
        let mut model = fixture();
        let id = bbt_ui_model::SwarmId::from_u128(999);
        let selected = Stage {
            swarm: Some(id),
            tab: None,
            focused: None,
        };
        let mut focus = FocusState {
            stage: Some(selected.clone()),
            pending_swarm: Some(id),
            ..Default::default()
        };
        focus.reconcile(None, &model);
        assert_eq!(focus.stage.as_ref(), Some(&selected));
        model
            .window
            .sidebar
            .swarms
            .push(bbt_ui_model::Swarm::new(id, "empty", vec![]));
        focus.reconcile(None, &model);
        assert_eq!(focus.stage.as_ref(), Some(&selected));
        assert!(focus.pending_swarm.is_none());
    }

    #[test]
    fn published_screens_do_not_undo_local_focus_or_create_locate() {
        let model = fixture();
        let mut focus = FocusState::default();
        focus.reconcile(None, &model);
        focus
            .apply(
                &model,
                FocusAction::Navigate(Navigation::Cycle { backwards: false }),
                &[],
                Instant::now(),
            )
            .unwrap();
        assert_eq!(
            focus.stage.as_ref().unwrap().focused,
            Some(SeatId::from_u128(2))
        );
        let mut next = model.clone();
        next.seats.get_mut(&SeatId::from_u128(1)).unwrap().title = "fresh terminal title".into();
        focus.reconcile(Some(&model), &next);
        assert_eq!(
            focus.stage.as_ref().unwrap().focused,
            Some(SeatId::from_u128(2))
        );
        assert!(!focus.pending_layout);
        assert!(focus.layout_ready(&next, &[]).is_empty());
        let mut scene = scene::Scene::live();
        scene.set_model(
            &bboxy450_term::model::Model {
                ui: next.clone(),
                ..Default::default()
            },
            focus.stage.as_ref().unwrap(),
        );
        assert_eq!(scene.focused(), Some(SeatId::from_u128(2)));
        next.apply(bbt_ui_model::event::Update::SeatClosedByDaemon {
            seat: SeatId::from_u128(2),
        })
        .unwrap();
        focus.reconcile(Some(&model), &next);
        assert_eq!(
            focus.stage.as_ref().unwrap().focused,
            Some(SeatId::from_u128(1))
        );
    }
    #[test]
    fn cold_notification_waits_for_its_exact_seat_and_never_selects_a_substitute() {
        let seat = SeatId::from_u128(3);
        let now = Instant::now();
        let mut model = bboxy450_term::model::Model::default();
        assert_eq!(
            notification_target(seat, now, now, None, false, None),
            NotificationTarget::Pending
        );
        model.metadata_initialized = true;
        assert_eq!(
            notification_target(seat, now, now, Some(&model), true, None),
            NotificationTarget::Pending
        );
        model.ui = fixture();
        let stage = model.ui.window.stage.clone();
        assert_eq!(
            notification_target(seat, now, now, Some(&model), false, None),
            NotificationTarget::Pending
        );
        assert_eq!(
            notification_target(seat, now, now, Some(&model), true, None),
            NotificationTarget::Ready
        );
        assert_eq!(
            model.ui.window.stage, stage,
            "readiness and native responses only emit an explicit focus intent"
        );
        assert!(matches!(
            notification_target(
                seat,
                now,
                now + Duration::from_secs(30),
                Some(&model),
                true,
                None
            ),
            NotificationTarget::Refused(_)
        ));
        model.ui.seats.get_mut(&seat).unwrap().lifecycle = bbt_ui_model::Lifecycle::ClosedRetained;
        assert_eq!(
            notification_target(seat, now, now, Some(&model), true, None),
            NotificationTarget::Refused("seat is closed")
        );
    }

    #[test]
    fn notification_click_cannot_handle_a_replacement_question_or_process() {
        let seat = SeatId::from_u128(1);
        let now = Instant::now();
        let mut model = bboxy450_term::model::Model {
            ui: fixture(),
            ..Default::default()
        };
        let generation = model.ui.seats[&seat].process_generation;
        let episode = bboxy450_term::attention::EpisodeKey {
            epoch: bbt_mux::Ulid(41),
            generation,
            ordinal: 1,
        };
        let mut current = bbt_proto::GuiSeat {
            rich_socket: None,
            notification_episode: Some(episode),
            attention: None,
            record: bbt_proto::registry::SeatRecord::new(
                bbt_mux::Ulid(1),
                bbt_mux::Ulid(2),
                "fixture",
                "codex",
            ),
            state: bbt_proto::SeatState {
                generation,
                process: bbt_proto::ProcessStatus::Running { pid: 9 },
                activity: bbt_proto::Activity::Waiting(bbt_proto::WaitKind::Question),
                grade: bbt_proto::Grade::Shim,
                title: String::new(),
                detail: None,
                stale: false,
                turn_open: true,
                observed_ms: 10,
                subagents: vec![],
            },
        };
        current.record.generation = generation;
        assert_eq!(
            notification_target(seat, now, now, Some(&model), true, Some(episode)),
            NotificationTarget::Pending,
        );
        model.observe_attention(&current, now);
        assert_eq!(
            notification_target(seat, now, now, Some(&model), true, Some(episode)),
            NotificationTarget::Ready,
        );
        current.notification_episode = Some(bboxy450_term::attention::EpisodeKey {
            ordinal: 2,
            ..episode
        });
        model.observe_attention(&current, now);
        assert_eq!(
            notification_target(seat, now, now, Some(&model), true, Some(episode)),
            NotificationTarget::Refused("question changed"),
        );
        model.ui.seats.get_mut(&seat).unwrap().process_generation += 1;
        assert_eq!(
            notification_target(seat, now, now, Some(&model), true, Some(episode)),
            NotificationTarget::Refused("seat generation changed"),
        );
    }

    #[test]
    fn stage_switch_waits_for_the_new_outer_pane_before_locate_once() {
        let model = fixture();
        let mut focus = FocusState::default();
        focus.reconcile(None, &model);
        let events = focus
            .apply(
                &model,
                FocusAction::Activate(SeatId::from_u128(3), FocusOrigin::Row),
                &[],
                Instant::now(),
            )
            .unwrap();
        assert_eq!(focus.stage.as_ref().unwrap().tab, Some(TabId::from_u128(2)));
        assert!(
            events
                .iter()
                .all(|e| !matches!(e, InputEvent::Locate { .. }))
        );
        assert!(
            focus
                .layout_ready(
                    &model,
                    &[(SeatId::from_u128(1), Rect::new(0., 0., 100., 100.))]
                )
                .is_empty()
        );
        assert!(focus.pending_layout);
        let pane = [(SeatId::from_u128(3), Rect::new(310., 40., 600., 500.))];
        assert!(
            matches!(focus.layout_ready(&model, &pane).as_slice(), [InputEvent::Locate { seat, .. }] if *seat == SeatId::from_u128(3))
        );
        assert!(focus.layout_ready(&model, &pane).is_empty());
    }
}

#[cfg(test)]
mod spawn_admission_tests {
    use super::*;

    #[test]
    fn local_launch_rows_offer_placement_then_parameters_with_role_in_the_form() {
        let items = launcher_items(None);
        for (id, role) in [
            ("claude", "oracle"),
            ("codex", "executor"),
            ("zsh", "shell"),
        ] {
            let item = items.iter().find(|item| item.id == id).unwrap();
            assert!(item.enter_picks);
            let children = item.children.as_ref().unwrap();
            assert_eq!(children.len(), 3);
            assert!(children.iter().all(|child| child.kind == "Placement"
                && child.parameters
                && child.role.as_deref() == Some(role)));
        }
        for (harness, role) in [
            ("codex", "oracle"),
            ("pi", "architect"),
            ("zsh", "Reviewer Δ"),
        ] {
            assert!(matches!(
                spawn_pick(&format!("{harness}:as:{role}"), Default::default(), None, None),
                Some(live::UiMsg::Spawn { harness_kind, role: Some(selected), .. })
                    if harness_kind == harness && selected == role
            ));
        }
    }

    #[test]
    fn existing_oracle_note_uses_the_displayed_swarm_and_never_blocks_the_default() {
        use bbt_ui_model::{Role, RoleClass, Seat, SwarmId};
        let mut model = bboxy450_term::model::Model::default();
        let mut seat = Seat::new(
            SeatId::from_u128(11),
            SwarmId::from_u128(1),
            [0; 32],
            "Existing Oracle",
            "claude",
        );
        seat.role = Some(Role {
            name: "oracle".into(),
            class: RoleClass::Oracle,
        });
        model.ui.seats.insert(seat.id, seat);
        let mut stage = Stage {
            swarm: Some(SwarmId::from_u128(1)),
            ..Default::default()
        };
        let items = launcher_items_for(Some(&model), Some(&stage));
        let claude = items.iter().find(|item| item.id == "claude").unwrap();
        assert!(
            claude
                .sub
                .ends_with("this swarm already has an Oracle: Existing Oracle")
        );
        assert!(claude.enter_picks);
        assert!(claude.parameters);
        assert_eq!(claude.role.as_deref(), Some("oracle"));
        assert!(spawn_pick("claude", Default::default(), Some(&model), Some(&stage)).is_some());
        assert!(
            claude
                .children
                .as_ref()
                .unwrap()
                .iter()
                .all(|row| row.kind == "Placement")
        );
        stage.swarm = Some(SwarmId::from_u128(2));
        let items = launcher_items_for(Some(&model), Some(&stage));
        assert_eq!(
            items.iter().find(|item| item.id == "claude").unwrap().sub,
            "oracle by default"
        );
    }

    fn generic() -> live::UiMsg {
        live::UiMsg::Spawn {
            id: bbt_mux::Ulid::new(),
            swarm: None,
            placement: None,
            harness_kind: "codex".into(),
            name: Some("named seat".into()),
            role: None,
            location: bbt_proto::Where::Local,
        }
    }
    fn captured() -> live::UiMsg {
        live::UiMsg::SpawnSpec {
            id: bbt_mux::Ulid::new(),
            spec: Box::new(bbt_proto::SpawnSpec {
                via: None,
                args: Vec::new(),
                env: Vec::new(),
                command: None,
                swarm: bbt_proto::SwarmId::from_u128(1),
                harness_kind: "zsh".into(),
                name: None,
                role: None,
                cwd: "/fixture".into(),
                location: bbt_proto::Where::Local,
                resume: None,
                placement: Some(bbt_proto::seat_state::Placement::NewTab {
                    tab: bbt_proto::TabId::from_u128(1),
                }),
            }),
        }
    }
    #[test]
    fn generic_and_legacy_spawns_share_the_same_cap() {
        let mut pending = VecDeque::new();
        for n in 0..PENDING_SPAWNS {
            queue_pending(
                &mut pending,
                match n % 3 {
                    0 => generic(),
                    1 => live::UiMsg::SpawnZsh,
                    _ => captured(),
                },
            )
            .unwrap();
        }
        assert_eq!(
            queue_pending(&mut pending, generic()),
            Err(AdmissionRefused::Spawn)
        );
        assert_eq!(
            queue_pending(&mut pending, live::UiMsg::SpawnZsh),
            Err(AdmissionRefused::Spawn)
        );
        assert_eq!(
            queue_pending(&mut pending, captured()),
            Err(AdmissionRefused::Spawn)
        );
        assert_eq!(pending.len(), PENDING_SPAWNS);
        assert!(pending.iter().all(live::UiMsg::is_spawn));
        queue_pending(&mut pending, live::UiMsg::Watched(vec![])).unwrap();
        assert_eq!(pending.len(), PENDING_SPAWNS + 1);
        assert!(!pending.back().unwrap().is_spawn());
    }
}

#[cfg(test)]
mod default_spawn_tests {
    use super::*;

    #[test]
    fn default_picks_are_keyed_by_id_and_leave_placement_and_navigation_deferred() {
        for (kind, _, _, _, _) in launchables() {
            assert!(
                matches!(default_spawn(kind, Modifiers::default(), None), Some(live::UiMsg::Spawn { harness_kind, name: None, location: bbt_proto::Where::Local, .. }) if harness_kind == kind)
            );
            for place in ["tab", "right", "bottom"] {
                assert!(
                    default_spawn(&format!("{kind}:{place}"), Modifiers::default(), None).is_none()
                );
            }
        }
        for id in ["settings", "graph", "seat:zsh", "something labelled zsh"] {
            assert!(default_spawn(id, Modifiers::default(), None).is_none());
        }
        for modifiers in [
            Modifiers {
                command: true,
                ..Default::default()
            },
            Modifiers {
                alt: true,
                ..Default::default()
            },
            Modifiers {
                shift: true,
                ..Default::default()
            },
        ] {
            assert!(default_spawn("zsh", modifiers, None).is_none());
        }
        let rows = launcher_items(None);
        assert_eq!(
            rows.iter().find(|row| row.id == "claude").unwrap().sub,
            "oracle by default"
        );
    }

    #[test]
    fn configured_machine_rows_launch_and_disable_without_a_provider_snapshot() {
        let mut items = launcher_items(None);
        let machines = std::collections::BTreeMap::from([(
            "ssh:fixture".into(),
            bbt_ui::modules::settings::Machine {
                connect: "user@fixture.invalid".into(),
                ..Default::default()
            },
        )]);
        configure_machine_items(&mut items, &machines);
        let hosts = items
            .iter()
            .find(|item| item.id == "ssh")
            .unwrap()
            .children
            .as_ref()
            .unwrap();
        assert_eq!(hosts.len(), 1);
        // A machine offers one thing: bboxy450-harness here, its agent there.
        let choices = hosts[0].children.as_ref().unwrap();
        assert_eq!(choices.len(), 1);
        let harness = &choices[0];
        assert_eq!(harness.id, "ssh:fixture:bboxy450-harness");
        assert!(harness.parameters);
        assert_eq!(
            bboxy450_term::spawn_params::machine_target(&harness.id, &machines),
            Some(("bboxy450-harness".into(), "ssh:fixture".into()))
        );
        settings_destinations::filter(
            &mut items,
            &std::collections::BTreeSet::from(["ssh:fixture".into()]),
            &[],
        );
        assert!(!items.iter().any(|item| item.id == "ssh"));
    }

    #[test]
    fn host_picks_preserve_structured_location_without_parsing_labels() {
        let mut model = bboxy450_term::model::Model::default();
        for location in [
            bbt_proto::Where::Ssh { host: "rig".into() },
            bbt_proto::Where::Cloud {
                provider: "cloud:one".into(),
                host: "worker:two".into(),
            },
        ] {
            model.hosts = vec![bbt_proto::GuiHost {
                location: location.clone(),
                provider: "fixture".into(),
                label: "a label is not an executable".into(),
                address: None,
                region: None,
                state: bbt_proto::HostState::Connected { rtt_ms: 4 },
            }];
            let host = bboxy450_term::hosts::key(&location);
            let id = format!("{host}:codex");
            assert!(
                matches!(default_spawn(&id, Modifiers::default(), Some(&model)), Some(live::UiMsg::Spawn { harness_kind, name: None, location: actual, .. }) if harness_kind == "codex" && actual == location)
            );
            assert!(
                default_spawn(&format!("{id}:right"), Modifiers::default(), Some(&model)).is_none()
            );
            let root = if matches!(location, bbt_proto::Where::Ssh { .. }) {
                "ssh"
            } else {
                "cloud"
            };
            let rows = launcher_items(Some(&model));
            let host_row = rows
                .iter()
                .find(|row| row.id == root)
                .unwrap()
                .children
                .as_ref()
                .unwrap()
                .iter()
                .find(|row| row.id == host)
                .unwrap();
            let codex = host_row
                .children
                .as_ref()
                .unwrap()
                .iter()
                .find(|row| row.id == id)
                .unwrap();
            assert!(codex.enter_picks);
            assert_eq!(
                codex.parameters,
                matches!(location, bbt_proto::Where::Ssh { .. })
            );
            let mut controller = new_launcher(Some(&model), 0);
            controller.launcher.path = vec![root.into(), host.clone()];
            controller.handle(LauncherCommand::Query("codex".into()));
            if matches!(location, bbt_proto::Where::Ssh { .. }) {
                assert_eq!(
                    controller.handle(LauncherCommand::Right),
                    LauncherOutcome::Parameters { id: id.clone() }
                );
            } else {
                assert_eq!(
                    controller.handle(LauncherCommand::Right),
                    LauncherOutcome::Changed
                );
                assert_eq!(controller.launcher.path.last(), Some(&id));
            }
            assert!(controller.launcher.params.is_none());
            assert!(
                codex
                    .children
                    .as_ref()
                    .unwrap()
                    .iter()
                    .any(|row| row.id == format!("{id}:right"))
            );
            let claude = host_row
                .children
                .as_ref()
                .unwrap()
                .iter()
                .find(|row| row.id == format!("{host}:claude"))
                .unwrap();
            assert_eq!(claude.role.as_deref(), Some("oracle"));
            assert!(
                claude.children.as_ref().unwrap().iter().all(|row| {
                    row.kind == "Placement" && row.role.as_deref() == Some("oracle")
                })
            );
        }
        assert!(default_spawn("ssh:missing:codex", Modifiers::default(), Some(&model)).is_none());
    }
}

#[cfg(test)]
mod placement_tests {
    use super::*;
    use bbt_ui_model::{Axis, Seat, SplitNode, Swarm, SwarmId, Tab, TabId};

    fn model() -> bboxy450_term::model::Model {
        let swarm = SwarmId::from_u128(1);
        let mut a = Seat::new(SeatId::from_u128(2), swarm, [0; 32], "first", "zsh");
        a.process_generation = 7;
        let mut b = Seat::new(SeatId::from_u128(3), swarm, [1; 32], "second", "zsh");
        b.process_generation = 11;
        let tree = SplitNode::split(Axis::Row, 0.5, SplitNode::Leaf(a.id), SplitNode::Leaf(b.id));
        bboxy450_term::model::Model {
            ui: UiModel::new(
                vec![Swarm::new(
                    swarm,
                    "swarm",
                    vec![Tab::new(TabId::from_u128(4), "tab", tree)],
                )],
                vec![a, b],
            )
            .unwrap(),
            ..Default::default()
        }
    }

    #[test]
    fn spawn_pick_uses_ui_focus_and_only_known_catalogue_ids() {
        let model = model();
        let mut stage = model.ui.window.stage.clone();
        stage.focused = Some(SeatId::from_u128(3));
        let live::UiMsg::Spawn {
            id,
            swarm,
            placement,
            harness_kind,
            ..
        } = spawn_pick(
            "codex:bottom",
            Default::default(),
            Some(&model),
            Some(&stage),
        )
        .unwrap()
        else {
            panic!("spawn intent")
        };
        assert_ne!(id, bbt_mux::Ulid::nil());
        assert_eq!(swarm, stage.swarm);
        assert_eq!(harness_kind, "codex");
        assert_eq!(
            placement,
            Some(bbt_proto::seat_state::Placement::Split {
                tab: stage.tab.unwrap(),
                target: SeatId::from_u128(3),
                target_generation: 11,
                side: bbt_proto::seat_state::Side::Bottom,
            })
        );
        for unknown in ["graph", "settings", "something labelled zsh", "zsh:invalid"] {
            assert!(spawn_pick(unknown, Default::default(), Some(&model), Some(&stage)).is_none());
        }
    }

    #[test]
    fn new_membership_does_not_focus_without_a_matching_spawn_result() {
        let before = model();
        let mut focus = FocusState::default();
        focus.reconcile(None, &before.ui);
        let added = Seat::new(
            SeatId::from_u128(5),
            SwarmId::from_u128(1),
            [2; 32],
            "unrelated",
            "zsh",
        );
        let mut next = before.ui.clone();
        next.seats.insert(added.id, added);
        let next = bbt_ui_model::place(
            &next,
            SeatId::from_u128(5),
            bbt_ui_model::Placement::Split {
                target: SeatId::from_u128(2),
                side: bbt_ui_model::Side::Right,
            },
        )
        .unwrap();
        focus.reconcile(Some(&before.ui), &next);
        assert_eq!(
            focus.stage.as_ref().unwrap().focused,
            Some(SeatId::from_u128(2))
        );
        focus
            .apply(
                &next,
                FocusAction::Activate(SeatId::from_u128(5), FocusOrigin::Keyboard),
                &[],
                Instant::now(),
            )
            .unwrap();
        assert_eq!(
            focus.stage.as_ref().unwrap().focused,
            Some(SeatId::from_u128(5))
        );
    }
}

#[cfg(test)]
mod composer_host_tests {
    use super::*;
    #[test]
    fn terminal_paste_shortcut_keeps_composer_routing_and_owns_repeat_and_release() {
        let mut input = chrome_input("cmd-v").unwrap();
        let mut keyboard = keyboard::State::default();
        assert_eq!(
            route_input(&mut keyboard, &input, 31 << 18, None),
            RoutedKey::TerminalPaste
        );
        assert_eq!(
            route_composer(&input, 0, ComposeField::Body),
            RoutedKey::ComposerPaste
        );
        input.repeat = true;
        assert_eq!(
            route_input(&mut keyboard, &input, 31 << 18, None),
            RoutedKey::Local
        );
        input.repeat = false;
        input.state = ElementState::Released;
        input.modifiers.state = ModifiersState::empty();
        assert_eq!(
            route_input(&mut keyboard, &input, 31 << 18, None),
            RoutedKey::Local
        );
        input.state = ElementState::Pressed;
        input.modifiers.state = ModifiersState::CONTROL;
        assert!(!matches!(
            route_key(&input, 0, None),
            RoutedKey::TerminalPaste
        ));
    }
    #[test]
    fn image_paste_shortcut_is_owned_by_composer_and_repeat_is_suppressed() {
        let v = Key::Character("v".into());
        let input = test_key(
            &v,
            PhysicalKey::Code(KeyCode::KeyV),
            Some("v"),
            ModifiersState::SUPER,
            false,
        );
        assert_eq!(
            route_composer(&input, 0, ComposeField::Body),
            RoutedKey::ComposerPaste
        );
        let mut repeat = input.clone();
        repeat.repeat = true;
        assert_eq!(
            route_composer(&repeat, 0, ComposeField::Body),
            RoutedKey::Local
        );
        assert!(!matches!(
            route_key(&input, 0, None),
            RoutedKey::ComposerPaste
        ));
    }

    #[test]
    fn composer_enter_sends_shift_enter_adds_a_line_and_terminal_keys_remain_local() {
        let enter = Key::Named(NamedKey::Enter);
        let input = test_key(
            &enter,
            PhysicalKey::Code(KeyCode::Enter),
            None,
            ModifiersState::SUPER,
            false,
        );
        assert_eq!(
            route_composer(&input, 0, ComposeField::Body),
            RoutedKey::Composer(ComposeCommand::Send)
        );
        assert!(!matches!(
            route_key(&input, 0, None),
            RoutedKey::Composer(_)
        ));
        let plain = test_key(
            &enter,
            PhysicalKey::Code(KeyCode::Enter),
            None,
            ModifiersState::empty(),
            false,
        );
        assert_eq!(
            route_composer(&plain, 0, ComposeField::Body),
            RoutedKey::Composer(ComposeCommand::Send)
        );
        assert_eq!(
            route_composer(&plain, 0, ComposeField::Address),
            RoutedKey::Composer(ComposeCommand::ChooseSelected)
        );
        let shifted = test_key(
            &enter,
            PhysicalKey::Code(KeyCode::Enter),
            None,
            ModifiersState::SHIFT,
            false,
        );
        assert_eq!(
            route_composer(&shifted, 0, ComposeField::Body),
            RoutedKey::Composer(ComposeCommand::Edit(EditCommand::Insert("\n".into())))
        );
        let mut repeat = plain.clone();
        repeat.repeat = true;
        assert_eq!(
            route_composer(&repeat, 0, ComposeField::Body),
            RoutedKey::Local
        );
        assert_eq!(
            route_key(&plain, 0, None),
            RoutedKey::Terminal(b"\r".to_vec())
        );
        let tab = test_key(
            &Key::Named(NamedKey::Tab),
            PhysicalKey::Code(KeyCode::Tab),
            None,
            ModifiersState::empty(),
            false,
        );
        assert_eq!(
            route_composer(&tab, 0, ComposeField::Body),
            RoutedKey::Composer(ComposeCommand::Focus(ComposeField::Address))
        );
        assert_eq!(
            route_key(&tab, 0, None),
            RoutedKey::Terminal(b"\t".to_vec())
        );
    }
    #[test]
    fn consumed_composer_press_never_leaks_a_kitty_release_after_focus_changes() {
        let mut state = keyboard::State::default();
        let mut input = test_key(
            &Key::Character("x".into()),
            PhysicalKey::Code(KeyCode::KeyX),
            Some("x"),
            ModifiersState::empty(),
            false,
        );
        let routed = route_composer(&input, 3 << 18, ComposeField::Body);
        assert!(matches!(
            finish_route(&mut state, &input, routed),
            RoutedKey::Composer(_)
        ));
        input.state = ElementState::Released;
        assert!(matches!(
            route_key(&input, 3 << 18, None),
            RoutedKey::Terminal(_)
        ));
        assert_eq!(
            route_input(&mut state, &input, 3 << 18, None),
            RoutedKey::Local
        );
    }
    #[test]
    fn operation_admission_is_bounded_without_consuming_terminal_input_capacity() {
        let mut pending = VecDeque::new();
        let operation = || live::UiMsg::Task {
            scope: None,
            id: bbt_mux::Ulid::new(),
            request: bbt_proto::messaging::TaskRequest::List {
                unassigned: false,
                include_unassigned: false,
                swarm_id: None,
                status: None,
                assignee: None,
                after: None,
                limit: Some(1),
            },
        };
        for _ in 0..PENDING_OPERATIONS {
            queue_pending(&mut pending, operation()).unwrap();
        }
        assert_eq!(
            queue_pending(&mut pending, operation()),
            Err(AdmissionRefused::Operation)
        );
        queue_pending(
            &mut pending,
            live::UiMsg::Input {
                seat: SeatId::from_u128(1),
                generation: 1,
                id: bbt_mux::Ulid::new(),
                bytes: b"x".to_vec(),
            },
        )
        .unwrap();
        assert_eq!(pending.len(), PENDING_OPERATIONS + 1);
    }
    #[test]
    fn settings_keyboard_routes_edits_and_balances_only_the_prior_pty_release() {
        let comma = test_key(
            &Key::Character(",".into()),
            PhysicalKey::Code(KeyCode::Comma),
            Some(","),
            ModifiersState::SUPER,
            false,
        );
        assert_eq!(route_key(&comma, 0, None), RoutedKey::OpenSettings);
        let mut repeat = comma.clone();
        repeat.repeat = true;
        assert_eq!(route_key(&repeat, 0, None), RoutedKey::Local);
        let letter = test_key(
            &Key::Character("x".into()),
            PhysicalKey::Code(KeyCode::KeyX),
            Some("x"),
            ModifiersState::empty(),
            false,
        );
        let mut state = keyboard::State::default();
        let routed = route_settings(&letter, 3 << 18, true);
        assert!(
            matches!(&routed,RoutedKey::SettingsKey(SettingsKey::Edit(EditCommand::Insert(s))) if s=="x")
        );
        finish_route(&mut state, &letter, routed);
        let mut release = letter.clone();
        release.state = ElementState::Released;
        let routed = route_settings(&release, 3 << 18, true);
        assert_eq!(finish_route(&mut state, &release, routed), RoutedKey::Local);
        let mut state = keyboard::State::default();
        let routed = route_settings(&release, 3 << 18, false);
        assert!(matches!(
            finish_route(&mut state, &release, routed),
            RoutedKey::Terminal(_)
        ));
        let mute = test_key(
            &Key::Character("m".into()),
            PhysicalKey::Code(KeyCode::KeyM),
            Some("m"),
            ModifiersState::SUPER,
            false,
        );
        assert_eq!(route_key(&mute, 0, None), RoutedKey::MuteFocused);
        let mut repeat = mute.clone();
        repeat.repeat = true;
        assert_eq!(route_key(&repeat, 0, None), RoutedKey::Local);
    }
    #[test]
    fn settings_mute_requires_a_visible_real_focused_seat_and_awaits_metadata() {
        let id = SeatId::from_u128(1);
        let swarm = bbt_ui_model::SwarmId::from_u128(2);
        let mut model = bboxy450_term::model::Model::default();
        model.ui.seats.insert(
            id,
            bbt_ui_model::Seat::new(id, swarm, [0; 32], "real", "codex"),
        );
        let stage = Stage {
            swarm: Some(swarm),
            tab: None,
            focused: Some(id),
        };
        let panes = vec![(id, Rect::new(0., 0., 100., 100.))];
        assert!(mute_command(Some(&model), Some(&stage), &panes, false).is_none());
        assert!(mute_command(Some(&model), Some(&stage), &[], true).is_none());
        assert!(
            matches!(mute_command(Some(&model),Some(&stage),&panes,true),Some(live::UiMsg::Messaging {request:bbt_proto::messaging::Request::Mute {seat,muted:true},..}) if seat.0==id.0.0)
        );
        assert!(!model.ui.seats[&id].muted);
        model.ui.seats.get_mut(&id).unwrap().muted = true;
        assert!(matches!(
            mute_command(Some(&model), Some(&stage), &panes, true),
            Some(live::UiMsg::Messaging {
                request: bbt_proto::messaging::Request::Mute { muted: false, .. },
                ..
            })
        ));
    }
    #[test]
    fn t7_command_z_is_local_once_and_control_z_remains_terminal_input() {
        let logical = Key::Character("z".into());
        let press = test_key(
            &logical,
            PhysicalKey::Code(KeyCode::KeyZ),
            Some("z"),
            ModifiersState::SUPER,
            false,
        );
        let mut keyboard = keyboard::State::default();
        assert_eq!(
            route_input(&mut keyboard, &press, 3 << 18, None),
            RoutedKey::UndoClose
        );
        let mut repeat = press.clone();
        repeat.repeat = true;
        assert_eq!(
            route_input(&mut keyboard, &repeat, 3 << 18, None),
            RoutedKey::Local
        );
        let mut release = press.clone();
        release.state = ElementState::Released;
        assert_eq!(
            route_input(&mut keyboard, &release, 3 << 18, None),
            RoutedKey::Local
        );
        let control = test_key(
            &logical,
            PhysicalKey::Code(KeyCode::KeyZ),
            Some("z"),
            ModifiersState::CONTROL,
            false,
        );
        assert_eq!(route_key(&control, 0, None), RoutedKey::Terminal(vec![26]));
        assert_ne!(
            route_composer(&press, 0, ComposeField::Body),
            RoutedKey::UndoClose
        );
        assert_ne!(route_settings(&press, 0, true), RoutedKey::UndoClose);
        assert_ne!(route_key(&press, 0, Some("")), RoutedKey::UndoClose);
    }
}

#[cfg(test)]
mod ctl_ui_layout_tests {
    use super::*;

    // keeps: spec ctl-cli §1a (the visible Graph read stays inside its reply bound)
    #[test]
    fn a_full_graph_has_a_bounded_visible_layout_projection() {
        let scene = scene::Scene::new();
        let graph = e2e_checklist::Graph::new(vec![], vec![]).unwrap();
        let page = scene
            .graph_page_layout([1500., 900.], 240., &graph.checklist, 0.)
            .unwrap();
        assert!(page.max_scroll > 0.);
        let mut nodes = 4096;
        let mut text = 16 * 1024;
        let chrome = scene.local_page_chrome([1500., 900.], 240.).unwrap();
        let projected: Vec<_> = chrome
            .iter()
            .chain(std::iter::once(&page.layout))
            .map(|root| ui_layout_node(root, &mut nodes, &mut text).unwrap())
            .collect();
        let bytes = serde_json::to_vec(&projected).unwrap();
        eprintln!("Graph and chrome projection: {} bytes", bytes.len());
        assert!(
            bytes.len() <= 128 * 1024,
            "Graph layout exceeds its read bound: {} bytes",
            bytes.len()
        );
    }

    // keeps: ICD ctl-app #347 (visible scroll children and their ancestors)
    #[test]
    fn a_scroll_projection_keeps_visible_geometry_and_omits_offscreen_children() {
        use bbt_ui::components::{Layout, LayoutKind};
        let leaf = |name: &str, y| Layout {
            rect: Rect::new(10., y, 20., 10.),
            baseline: 0.,
            kind: LayoutKind::Named(name.into()),
            children: vec![],
        };
        let scroll = Layout {
            rect: Rect::new(0., 0., 100., 100.),
            baseline: 0.,
            kind: LayoutKind::ScrollView {
                content: [100., 300.],
                offset: [0., 0.],
            },
            children: vec![leaf("visible", 10.), leaf("offscreen", 200.)],
        };
        let mut nodes = 4096;
        let mut text = 16 * 1024;
        let projected = ui_layout_node(&scroll, &mut nodes, &mut text).unwrap();
        assert_eq!(projected.rect, [0., 0., 100., 100.]);
        assert_eq!(projected.children.len(), 1);
        assert_eq!(projected.children[0].kind, "named:visible");
        assert_eq!(projected.children[0].rect, [10., 10., 20., 10.]);
    }
}

#[cfg(test)]
mod ctl_ui_key_tests {
    use super::*;
    #[test]
    fn document_feed_rejects_a_replaced_harness_and_unavailable_queue_without_closing() {
        if crate::lazy_projection_tests::isolated_ui_case(
            "ctl_ui_key_tests::document_feed_rejects_a_replaced_harness_and_unavailable_queue_without_closing",
        ) {
            return;
        }
        use bbt_ui::modules::document_modal::controller::Action;
        let (mut app, _) = crate::lazy_projection_tests::fixture();
        app.test_account = true;
        let seat = SeatId::from_u128(1);
        let record = bbt_proto::SeatRecord::new(
            bbt_mux::Ulid(1),
            bbt_mux::Ulid(90),
            "original harness",
            "zsh",
        );
        let mut model = bboxy450_term::model::build_at(
            &[record],
            &bboxy450_term::grids::Grids::new(),
            &Default::default(),
            Instant::now(),
            1000,
        );
        let mut screen = bbt_proto::Screen::from_term(
                &bbt_core::Term::new(40, 10, 0),
                String::new(),
                None,
                None,
        );
        screen.modes |= u64::from(bbt_core::term::TermMode::BRACKETED_PASTE.bits());
        model.screens.insert(seat, Arc::new(screen));
        app.focus.stage = Some(model.ui.window.stage.clone());
        app.live_state = Some(Arc::new(model));
        app.open_document_bound("#1".into(), Ok(None));
        let captured = app.document_recipient.unwrap();
        let markdown = bbt_doc::parse("**exact body** 日本語\n");
        app.document.error = None;
        app.document.prepared = Some(Arc::new(bboxy450_term::documents::Prepared {
            reference: bbt_mux::knowledge::data_source::RecordRef {
                id: "id".into(),
                number: Some(1),
                slug: "doc".into(),
                path: "notes/doc.md".into(),
                digest: "digest".into(),
                external_id: None,
                updated_at: None,
            },
            etag: Some("etag".into()),
            document: markdown.document("notes/doc.md"),
            markdown,
            targets: vec![],
            follows_artifact: false,
            images: vec![],
        }));
        for generation in [captured.1 + 1, captured.1 + 2] {
            Arc::make_mut(app.live_state.as_mut().unwrap())
                .ui
                .seats
                .get_mut(&seat)
                .unwrap()
                .process_generation = generation;
            app.document_action(Action::Feed);
            assert!(app.document.open);
            assert!(app.document.notice.as_deref().unwrap().contains("changed"));
            assert!(app.pending_commands.is_empty());
        }
        app.document_recipient = Some((seat, captured.1 + 2));
        app.document_action(Action::Feed);
        assert!(app.document.open);
        assert!(app.document.notice.as_deref().unwrap().contains("queue"));
        app.document_action(Action::Copy);
        assert_eq!(
            app.private_clipboard.as_deref(),
            Some("**exact body** 日本語\n")
        );
        app.document_action(Action::Close);
        assert!(!app.document.open);
        assert!(app.document_recipient.is_none());
    }

    #[test]
    fn structured_key_lifecycle_keeps_local_repeat_and_release_owned() {
        let mut state = keyboard::State::default();
        let parse = |event: &str, command: bool| {
            serde_json::from_value::<bbt_proto::gui::UiInput>(serde_json::json!({
            "kind":"key","logical":"ArrowRight","unmodified":"ArrowRight","physical":"ArrowRight",
            "event":event,"modifiers":{"command":command,"alt":command}
        })).unwrap()
        };
        for (event, command) in [("press", true), ("repeat", false), ("release", false)] {
            let value = parse(event, command);
            let input = state.structured(&value).unwrap();
            let routed = route_input(&mut state, &input, 11 << 18, None);
            assert!(!matches!(routed, RoutedKey::Terminal(_)), "{event}");
        }
        let value = parse("press", false);
        let input = state.structured(&value).unwrap();
        assert!(matches!(
            route_input(&mut state, &input, 11 << 18, None),
            RoutedKey::Terminal(_)
        ));
    }

    #[test]
    fn terminal_font_receipts_reject_stale_resize_and_mixed_produced_geometry() {
        let desired = [72, 48];
        let cell = [9, 17];
        assert!(
            !terminal_font_geometry_ready(desired, [65, 43], [65, 43], [65, 43], [585, 731], cell),
            "font16 viewport cannot acknowledge font15 geometry"
        );
        assert!(
            !terminal_font_geometry_ready(desired, desired, desired, [72, 43], [648, 731], cell),
            "independently coherent old source is not the current viewport"
        );
        assert!(terminal_font_geometry_ready(
            desired,
            desired,
            desired,
            desired,
            [648, 816],
            cell
        ));
        let seat = SeatId::from_u128(1);
        let mut display = bboxy450_term::terminal_selection::Display {
            seat,
            view: View {
                seat: bbt_mux::Ulid(1),
                generation: 1,
                view_generation: bbt_mux::Ulid(2),
            },
            screen: Arc::new(bbt_proto::Screen::from_term(
                &bbt_core::Term::new(72, 43, 0),
                String::new(),
                None,
                None,
            )),
            rect: Rect::new(1., 2., 648., 731.),
            cell: [9., 17.],
            historical_row: Some(10),
        };
        let mut pane = bbt_proto::gui::UiPane {
            seat: bbt_mux::Ulid(1),
            rect: [1., 2., 665., 829.],
            cols: 81,
            rows: 48,
            focused: true,
            scroll: Default::default(),
            rendered: None,
            historical: None,
        };
        assert!(
            !terminal_font_display_ready(&display, &pane, cell, 1.),
            "the failing648x731 /81x48 receipt must be rejected"
        );
        pane.cols = 72;
        assert!(
            !terminal_font_display_ready(&display, &pane, cell, 1.),
            "fresh pane counts cannot hide the old43-row drawn source"
        );
        display.screen = Arc::new(bbt_proto::Screen::from_term(
            &bbt_core::Term::new(72, 48, 0),
            String::new(),
            None,
            None,
        ));
        display.rect.h = 816.;
        assert!(
            terminal_font_display_ready(&display, &pane, cell, 1.),
            "historical panes are proven by the actual drawn source without a live rendered payload"
        );
        display.cell = [8., 15.];
        assert!(!terminal_font_display_ready(&display, &pane, cell, 1.));
    }

    #[test]
    fn terminal_selection_copy_classifier_is_lazy_and_keeps_ctrl_c_as_terminal_input() {
        let mut input = chrome_input("cmd-c").unwrap();
        assert!(terminal_copy_chord(&input, || true));
        assert!(!terminal_copy_chord(&input, || false));
        input.modifiers.state = ModifiersState::CONTROL;
        assert!(!terminal_copy_chord(&input, || panic!(
            "Ctrl-C must not inspect selection"
        )));
        assert_eq!(route_key(&input, 0, None), RoutedKey::Terminal(vec![3]));
        input.modifiers.state = ModifiersState::SUPER;
        input.state = ElementState::Released;
        assert!(!terminal_copy_chord(&input, || panic!(
            "release must not inspect selection"
        )));
        input.state = ElementState::Pressed;
        input.logical_key = Key::Character("x".into());
        input.unmodified_key = Key::Character("x".into());
        assert!(!terminal_copy_chord(&input, || panic!(
            "another key must not inspect selection"
        )));
    }
    #[test]
    #[allow(
        clippy::disallowed_methods,
        reason = "private subprocess owns this fixture's process-wide UI thread registration"
    )]
    fn terminal_font_and_selection_native_menu_owns_kitty_release_after_command_is_released() {
        const CHILD: &str = "BBOXY_TERMINAL_FONT_MENU_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let home = tempfile::tempdir().unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "ctl_ui_key_tests::terminal_font_and_selection_native_menu_owns_kitty_release_after_command_is_released",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(CHILD, "1")
                .env("HOME", home.path())
                .env("ZDOTDIR", home.path())
                .output()
                .unwrap();
            assert!(
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed;"),
                "isolated native menu fixture {:?}:\n{}\n{}",
                output.status,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        use bboxy450_term_desktop::Action;
        use winit::platform::scancode::PhysicalKeyExtScancode;
        struct QuietWake;
        impl bbt_rt::Waker for QuietWake {
            fn wake(&self) {}
        }
        let inbox = bbt_rt::init_ui(QuietWake);
        let updates = Arc::new(Latest::new(inbox.dirty.paint_source(5)));
        let mut app = App::owner(
            UiProxy::Headless(Arc::new(|_| {})),
            inbox,
            log::Logger::new(),
            updates,
            &["--headless".into()],
            Verify::default(),
        );
        for (name, action) in [
            ("cmd-equal", Action::IncreaseTerminalFont),
            ("cmd-minus", Action::DecreaseTerminalFont),
            ("cmd-c", Action::Copy),
            ("cmd-v", Action::Paste),
        ] {
            let mut input = chrome_input(name).unwrap();
            let scancode = input.physical_key.to_scancode().unwrap();
            input.state = ElementState::Released;
            input.modifiers.state = ModifiersState::empty();
            assert!(
                keyboard::encode(&input, 31 << 18).is_some(),
                "fixture must exercise a reportable Kitty release"
            );
            app.consume_desktop_font_key(action, Some(scancode));
            assert_eq!(
                route_input(&mut app.keyboard, &input, 31 << 18, None),
                RoutedKey::Local
            );
            // Clicking or programmatically activating a menu item owns no physical key.
            app.consume_desktop_font_key(action, None);
            assert!(matches!(
                route_input(&mut app.keyboard, &input, 31 << 18, None),
                RoutedKey::Terminal(_)
            ));
        }
    }

    #[test]
    fn virtual_chords_leave_native_pressed_keys_and_releases_alone() {
        struct QuietWake;
        impl bbt_rt::Waker for QuietWake {
            fn wake(&self) {}
        }
        let inbox = bbt_rt::init_ui(QuietWake);
        let updates = Arc::new(Latest::new(inbox.dirty.paint_source(5)));
        let mut app = App::owner(
            UiProxy::Headless(Arc::new(|_| {})),
            inbox,
            log::Logger::new(),
            updates,
            &["--headless".into()],
            Verify::default(),
        );
        let key = PhysicalKey::Code(KeyCode::KeyT);
        let input = chrome_input("cmd-t").unwrap();
        // A real local press still owns its later release after a ctl chord.
        app.keyboard.consumed(key, ElementState::Pressed);
        let routed = app.route_chrome(&input, 0);
        assert!(app.dispatch_chrome(routed).is_none());
        assert!(app.keyboard.suppressed(key, ElementState::Released, false));
        app.close_launcher();
        // A ctl chord cannot suppress a release for an earlier PTY press.
        let routed = app.route_chrome(&input, 0);
        assert!(app.dispatch_chrome(routed).is_none());
        assert!(!app.keyboard.suppressed(key, ElementState::Released, false));
    }
    #[test]
    fn every_advertised_chrome_key_uses_the_native_input_boundary() {
        for key in bbt_proto::gui::UI_KEYS {
            let input = chrome_input(key).unwrap_or_else(|error| panic!("{key}: {error}"));
            assert_eq!(input.state, ElementState::Pressed);
            assert!(input.text.is_none());
        }
        assert_eq!(
            route_key(&chrome_input("cmd-t").unwrap(), 0, None),
            RoutedKey::OpenLauncher
        );
        assert_eq!(
            route_key(&chrome_input("cmd-g").unwrap(), 0, None),
            RoutedKey::OpenGraph
        );
        assert_eq!(
            route_key(&chrome_input("cmd-m").unwrap(), 0, None),
            RoutedKey::MuteFocused
        );
        assert!(matches!(
            route_key(&chrome_input("cmd-alt-tab").unwrap(), 0, None),
            RoutedKey::Pane(_)
        ));
    }
}

#[cfg(test)]
mod harness_branding_tests;
