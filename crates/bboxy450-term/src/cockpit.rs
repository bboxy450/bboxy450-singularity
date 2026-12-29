// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! App-owned child processes and the single, admitted GUI connection.
//!
//! Everything in this module runs on bbt-io or in a private non-UI process.
//! Capabilities travel over inherited pipes and private run owner records, never argv or logs.

use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use bbt_mux::{
    logic::{Logic, LogicConfig, SocketSupervisor},
    seat_socket::read_line,
    store::{Result, invalid},
};
use bbt_proto::{GuiAction, GuiIdentity, GuiReply, GuiRequest, GuiSeat, SeatId, View};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncWrite, AsyncWriteExt, BufReader},
    net::{UnixStream, unix::OwnedReadHalf, unix::OwnedWriteHalf},
    process::Command,
    sync::mpsc,
};

#[cfg(feature = "desktop")]
pub mod desktop;
#[cfg(test)]
mod environment_tests;
mod fixture_hosts;
pub mod gui_handoff;
pub mod node;
mod owners;
mod shell_path;
pub mod startup;
use owners::ManagedChild as Child;
pub use owners::{Exit as ProcessExit, Process};
use startup::{Phase, Progress};

/// A read-only lock observation for ctl's local launcher, not backend discovery.
pub fn frontend_running(run_dir: &std::path::Path) -> Result<Option<bool>> {
    bbt_rt::assert_not_ui_thread();
    owners::frontend_running(run_dir)
}

const STARTUP_TIMEOUT: Duration = Duration::from_secs(180);
const RECOVERY_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const GUI_WRITE_CAPACITY: usize = 64;

/// App-defined, bounded UI-to-IO messages. A full sender returns ownership to
/// the UI for retry; no socket or process operation runs in the window handler.
#[cfg(feature = "desktop")]
pub enum UiMsg {
    BrowserWindow(bbt_proto::gui::BrowserWindow),
    ArtifactImage {
        id: bbt_mux::Ulid,
        revision: Option<u64>,
        scope: bbt_proto::gui::SwarmScope,
        reply: tokio::sync::oneshot::Sender<
            bbt_mux::knowledge::data_source::Result<bbt_mux::artifact_images::Resolved>,
        >,
    },
    InboxPage(Option<bbt_proto::gui::QuestionCursor>),
    InboxAnswer {
        seat: bbt_mux::Ulid,
        generation: u64,
        item: bbt_mux::Ulid,
        op_id: bbt_mux::Ulid,
        reply: serde_json::Value,
    },
    OpenArtifact {
        pane: bbt_proto::SeatId,
        source: crate::artifact_pane::Source,
        placement: bbt_ui_model::Placement,
    },
    CloseArtifact {
        pane: bbt_proto::SeatId,
    },
    OpenMovement {
        pane: bbt_proto::SeatId,
        swarm: bbt_ui_model::SwarmId,
        placement: bbt_ui_model::Placement,
    },
    CloseMovement {
        pane: bbt_proto::SeatId,
    },
    ConfigureRoles {
        id: bbt_mux::Ulid,
        catalog: bbt_proto::gui::RoleCatalog,
    },
    NewSwarm(bbt_proto::SwarmId),
    /// Sidebar drag and drop, applied to the live layout model.
    SidebarMove(bbt_ui_model::SidebarMove),
    SwarmRename {
        id: bbt_mux::Ulid,
        swarm: bbt_proto::SwarmId,
        name: String,
    },
    SwarmWorkdir {
        swarm: bbt_proto::SwarmId,
        path: Option<String>,
    },
    /// Delete an empty swarm from the sidebar; the backend keeps its history.
    SwarmArchive {
        swarm: bbt_proto::SwarmId,
    },
    SwarmLaunchDefaults {
        swarm: bbt_proto::SwarmId,
        directory: String,
        environment: Vec<(String, String)>,
    },
    /// Latest durable layout intent from a produced GUI frame.
    WindowState(bbt_proto::gui::WindowState),
    UiReply {
        id: bbt_mux::Ulid,
        result: Box<std::result::Result<bbt_proto::gui::UiLayout, String>>,
    },
    GetAttention {
        id: bbt_mux::Ulid,
        seat: bbt_mux::Ulid,
        generation: u64,
    },
    SetAttention {
        id: bbt_mux::Ulid,
        seat: bbt_mux::Ulid,
        edit: bbt_proto::gui::AttentionEdit,
    },
    PluginControl {
        id: bbt_mux::Ulid,
        request: bbt_proto::gui::PluginRequest,
    },
    KnowledgeControl {
        id: bbt_mux::Ulid,
        request: bbt_proto::gui::KnowledgeRequest,
    },
    IdentityControl {
        id: bbt_mux::Ulid,
        request: bbt_proto::identity::IdentityRequest,
    },
    /// Declarative launch inputs only. IO supplies cwd, swarm and backend role
    /// defaults before using the existing GUI Spawn action.
    Spawn {
        id: bbt_mux::Ulid,
        swarm: Option<bbt_proto::SwarmId>,
        placement: Option<bbt_proto::seat_state::Placement>,
        harness_kind: String,
        name: Option<String>,
        role: Option<String>,
        location: bbt_proto::Where,
    },
    /// An operator's full inputs and placement captured by the GUI owner.
    SpawnSpec {
        id: bbt_mux::Ulid,
        spec: Box<bbt_proto::SpawnSpec>,
    },
    /// Compatibility for the existing verification and default-shell callers.
    SpawnZsh,
    Close(crate::close::Intent),
    UndoClose {
        seat: bbt_proto::SeatId,
    },
    /// UI consumed this retained result; no additional GUI socket RPC.
    ConsumeSpawn {
        id: bbt_mux::Ulid,
    },
    Messaging {
        id: bbt_mux::Ulid,
        swarm_id: bbt_proto::SwarmId,
        request: bbt_proto::messaging::Request,
    },
    Task {
        id: bbt_mux::Ulid,
        scope: Option<bbt_proto::gui::SwarmScope>,
        request: bbt_proto::messaging::TaskRequest,
    },
    SeatControl {
        id: bbt_mux::Ulid,
        seat: bbt_mux::Ulid,
        generation: u64,
        command: bbt_proto::gui::SeatControl,
    },
    Input {
        seat: SeatId,
        generation: u64,
        id: bbt_mux::Ulid,
        bytes: Vec<u8>,
    },
    Resize {
        seat: SeatId,
        generation: u64,
        cols: u16,
        rows: u16,
    },
    /// Local history navigation; IO fetches capture pages without changing Watch.
    Scroll {
        seat: SeatId,
        generation: u64,
        request: crate::scrollback::Request,
    },
    /// Explicit history hydration; transport delivery does not mark it read.
    EventPage {
        stream: String,
        after: u64,
        limit: usize,
    },
    EventCursor {
        stream: String,
    },
    /// View/mark-read intent, separate from a transport acknowledgement.
    MarkEventsRead {
        stream: String,
        sequence: u64,
    },
    /// Local attention handling, not a GUI socket RPC or a read watermark.
    AttentionFocus {
        seat: SeatId,
        generation: u64,
        episode: Option<crate::attention::EpisodeKey>,
        landed: Option<crate::model::FocusSwell>,
    },
    DocumentRead {
        id: bbt_mux::Ulid,
        scope: Option<bbt_proto::gui::SwarmScope>,
        read: crate::documents::Read,
    },
    ConsumeDocument {
        id: bbt_mux::Ulid,
    },
    Watched(Vec<(SeatId, View)>),
    /// The window's answer to a capture asked on the operator's behalf.
    Captured {
        id: bbt_mux::Ulid,
        error: Option<String>,
        frame: bbt_proto::gui::CaptureFrame,
    },
    Focused {
        id: bbt_mux::Ulid,
        result: std::result::Result<bbt_proto::gui::FocusFrame, String>,
    },
    /// The GUI owner's public lifecycle answer; never process credentials.
    AppReply {
        id: bbt_mux::Ulid,
        status: bbt_proto::gui::AppStatus,
    },
    HistoryMetrics {
        id: bbt_mux::Ulid,
        status: bbt_proto::gui::AppStatus,
    },
}
#[cfg(feature = "desktop")]
impl UiMsg {
    /// All launches share one admission budget, including legacy callers.
    pub fn is_spawn(&self) -> bool {
        matches!(
            self,
            Self::Spawn { .. } | Self::SpawnSpec { .. } | Self::SpawnZsh
        )
    }
}

/// IO bootstrap settings shared with this app's private child processes.
#[derive(Clone, Serialize, Deserialize)]
pub struct Config {
    pub executable: PathBuf,
    pub socket: PathBuf,
    pub run_dir: PathBuf,
    pub repository: PathBuf,
    /// Optional inherited ZDOTDIR; tests use an empty directory.
    pub shell_config: Option<PathBuf>,
    /// Open the operator's `ctl` door (decision #260): off unless asked for with `--ctl`.
    #[serde(default)]
    pub ctl: bool,
    /// Explicit throwaway root/device custody, persisted across logic restarts.
    #[serde(default)]
    pub test_account: Option<PathBuf>,
}
impl Config {
    /// An explicit repository is never silently replaced with another workspace.
    pub fn repository_from_args(args: &[String]) -> Result<Option<PathBuf>> {
        let mut selected = None;
        for (index, arg) in args.iter().enumerate() {
            let path = if arg == "--repository" {
                args.get(index + 1)
                    .filter(|path| !path.starts_with('-'))
                    .map(String::as_str)
                    .ok_or_else(|| invalid("--repository needs a directory"))?
            } else if let Some(path) = arg.strip_prefix("--repository=") {
                path
            } else {
                continue;
            };
            if selected.is_some() || path.is_empty() {
                return Err(invalid("--repository needs one directory"));
            }
            selected = Some(PathBuf::from(path));
        }
        Ok(selected)
    }

    /// Parse the selector before any backend opens. Invalid input never falls
    /// through to the real account's native custody.
    pub fn test_account_from_args(args: &[String]) -> Result<Option<PathBuf>> {
        let mut selected = None;
        for (index, arg) in args.iter().enumerate() {
            let path = if arg == "--test-account" {
                args.get(index + 1)
                    .map(String::as_str)
                    .ok_or_else(|| invalid("--test-account needs an absolute private directory"))?
            } else if let Some(path) = arg.strip_prefix("--test-account=") {
                path
            } else {
                if arg.starts_with("--test-account")
                    || (arg.starts_with("--unattended") && arg != "--unattended")
                {
                    return Err(invalid(
                        "invalid custody selector; use --test-account <absolute private directory>",
                    ));
                }
                continue;
            };
            let path = PathBuf::from(path);
            if selected.is_some()
                || !path.is_absolute()
                || path
                    .components()
                    .any(|part| matches!(part, std::path::Component::ParentDir))
            {
                return Err(invalid(
                    "--test-account needs one absolute private directory",
                ));
            }
            selected = Some(path);
        }
        if args.iter().any(|arg| arg == "--unattended") && selected.is_none() {
            return Err(invalid(
                "unattended requires --test-account; no production automation identity is provisioned",
            ));
        }
        Ok(selected)
    }
    /// Resolve the executable, repository and local control endpoint on IO.
    pub fn discover(run_dir: Option<PathBuf>) -> Result<Self> {
        bbt_rt::assert_not_ui_thread();
        let args: Vec<_> = std::env::args().skip(1).collect();
        let test_account = Self::test_account_from_args(&args)?;
        let selected = Self::repository_from_args(&args)?;
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let repository = resolve_repository(
            selected.as_deref(),
            std::env::current_dir(),
            home.as_deref(),
        )?;
        let run_dir = run_dir.or_else(|| test_account.as_ref().map(|root| root.join("run")));
        let socket = match run_dir.as_ref() {
            Some(root) => root.join("mux.sock"),
            None => bbt_mux::transport::default_socket_path()?,
        };
        let run_dir = socket
            .parent()
            .ok_or_else(|| invalid("supervisor socket has no parent"))?
            .into();
        Ok(Self {
            executable: std::env::current_exe()?,
            socket,
            run_dir,
            repository,
            shell_config: std::env::var_os("ZDOTDIR").map(PathBuf::from),
            ctl: false,
            test_account,
        })
    }
}

fn checked_repository(path: &Path) -> Result<PathBuf> {
    let check = || -> std::io::Result<PathBuf> {
        let path = path.canonicalize()?;
        if path.parent().is_none() || !path.is_dir() {
            return Err(std::io::Error::other(
                "choose a directory other than the filesystem root",
            ));
        }
        // Probe real filesystem permissions (including ACLs), without leaving a
        // file behind. An existing read-only .bboxy is unusable even if cwd is writable.
        let _probe = tempfile::Builder::new()
            .prefix(".bboxy-write-")
            .tempfile_in(&path)?;
        let records = path.join(".bboxy");
        if records.try_exists()? {
            if !records.is_dir() {
                return Err(std::io::Error::other(".bboxy is not a directory"));
            }
            let _probe = tempfile::Builder::new()
                .prefix(".bboxy-write-")
                .tempfile_in(records)?;
        }
        Ok(path)
    };
    check().map_err(|error| invalid(format!("repository_unavailable: {}: {error}; choose a writable directory with --repository PATH", path.display())))
}

fn resolve_repository(
    selected: Option<&Path>,
    cwd: std::io::Result<PathBuf>,
    home: Option<&Path>,
) -> Result<PathBuf> {
    if let Some(path) = selected {
        return checked_repository(path);
    }
    if let Ok(cwd) = cwd
        && let Ok(repository) = checked_repository(&cwd)
    {
        return Ok(repository);
    }
    let home = home.ok_or_else(|| invalid("repository_unavailable: HOME is unavailable for the default workspace; use --repository PATH"))?;
    let path = home.join("Library/Application Support/bboxy450-term/workspace");
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&path)
        .map_err(|error| {
            invalid(format!(
                "repository_unavailable: {}: {error}; use --repository PATH",
                path.display()
            ))
        })?;
    checked_repository(&path)
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "private filesystem-permission fixtures run outside the UI owner"
)]
mod repository_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    // keeps: release #54 (explicit repository parsing never silently falls back).
    #[test]
    fn repository_arguments_accept_both_forms_and_reject_missing_or_duplicate_paths() {
        for args in [
            vec!["--repository", "somewhere"],
            vec!["--repository=somewhere"],
        ] {
            let args = args.into_iter().map(str::to_owned).collect::<Vec<_>>();
            assert_eq!(
                Config::repository_from_args(&args).unwrap(),
                Some("somewhere".into())
            );
        }
        for args in [
            vec!["--repository"],
            vec!["--repository", "--headless"],
            vec!["--repository="],
            vec!["--repository=a", "--repository=b"],
        ] {
            let args = args.into_iter().map(str::to_owned).collect::<Vec<_>>();
            assert!(Config::repository_from_args(&args).is_err());
        }
    }

    // keeps: release #54 (Finder cwd and unavailable cwd use a private writable workspace).
    #[test]
    fn finder_and_unavailable_working_directories_use_the_app_workspace() {
        let home = tempfile::tempdir().unwrap();
        let expected = home
            .path()
            .join("Library/Application Support/bboxy450-term/workspace");
        for cwd in [
            Ok(PathBuf::from("/")),
            Err(std::io::Error::from(std::io::ErrorKind::NotFound)),
        ] {
            let selected = resolve_repository(None, cwd, Some(home.path())).unwrap();
            assert_eq!(selected, expected.canonicalize().unwrap());
            assert!(selected.is_dir());
        }
        let cwd = tempfile::tempdir().unwrap();
        assert_eq!(
            resolve_repository(None, Ok(cwd.path().into()), Some(home.path())).unwrap(),
            cwd.path().canonicalize().unwrap()
        );
    }

    // keeps: release #54 (implicit read-only roots fall back; explicit roots are refused).
    #[test]
    fn readonly_repository_or_existing_records_are_never_passed_to_logic() {
        let home = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let records = root.path().join(".bboxy");
        std::fs::create_dir(&records).unwrap();
        for readonly in [root.path(), records.as_path()] {
            std::fs::set_permissions(readonly, std::fs::Permissions::from_mode(0o500)).unwrap();
            let implicit = resolve_repository(None, Ok(root.path().into()), Some(home.path()));
            let explicit =
                resolve_repository(Some(root.path()), Ok(home.path().into()), Some(home.path()));
            std::fs::set_permissions(readonly, std::fs::Permissions::from_mode(0o700)).unwrap();
            assert_eq!(
                implicit.unwrap(),
                home.path()
                    .join("Library/Application Support/bboxy450-term/workspace")
                    .canonicalize()
                    .unwrap()
            );
            assert!(
                explicit
                    .unwrap_err()
                    .to_string()
                    .starts_with("repository_unavailable:")
            );
        }
        assert_eq!(
            resolve_repository(Some(root.path()), Ok(PathBuf::from("/")), Some(home.path()))
                .unwrap(),
            root.path().canonicalize().unwrap()
        );
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct SupervisorReady {
    socket: PathBuf,
    capability: [u8; 32],
    /// Every seat descends from this process; `ctl` refuses its descendants (decision #260).
    #[serde(default)]
    pid: u32,
}
#[derive(Serialize, Deserialize)]
struct LogicBootstrap {
    config: Config,
    supervisor: SupervisorReady,
    #[serde(default)]
    recover_seats: bool,
    /// The idle smoke has finite local inputs, without timed remote-link faults.
    #[serde(default = "fixture_hosts_default")]
    fixture_hosts: bool,
}
fn fixture_hosts_default() -> bool {
    true
}
// MCP control schema/grants; logical UI input is versioned independently.
// MA-10 sender resolution must activate even when the retained owner is healthy.
// Typed wake causes run in retained logic; a new GUI must activate that producer.
// Current private test-run identity is typed; refresh retained owners before observing documents.
// Provider status and matching source context must also reach retained owners (#78).
// Original-operation recovery must reach a healthy retained logic owner (#74).
// Own-seat diagnostic paging must reach a healthy retained logic owner (#75).
// Bounded JSONL repair must replace a blocking retained owner without replacing PTYs.
// Guarded Python dispatch and managed workspace admission require refreshed logic.
const MCP_CONTROL_VERSION: u16 = 21;
/// The one-line private startup reply. Never log its capability.
#[derive(Clone, Serialize, Deserialize)]
pub struct LogicReady {
    /// Refresh an older control service on UI reattach without replacing PTYs.
    #[serde(default)]
    pub mcp_control_version: u16,
    #[serde(default)]
    pub gui_state_version: u16,
    /// New metadata verbs need a fresh logic owner even with the same crate version.
    #[serde(default)]
    pub swarm_metadata_version: u16,
    #[serde(default)]
    pub ui_control_version: u16,

    /// Scoped records/tasks need a root-aware owner even on the same layout wire.
    #[serde(default)]
    pub swarm_workspace_version: u16,
    /// Private environment compatibility hint; never exports the environment.
    #[serde(default)]
    pub launch_path_fingerprint: Option<String>,
    pub root: PathBuf,
    pub capability: [u8; 32],
    pub identity: GuiIdentity,
    #[serde(default)]
    pub generation: u64,
    #[serde(default = "unknown_custody")]
    pub custody_backend: String,
    #[serde(default)]
    pub account_root: Option<String>,
    #[serde(skip)]
    pub window: Option<bbt_proto::gui::WindowSnapshot>,
}
fn unknown_custody() -> String {
    "unknown".into()
}

fn json_frame(value: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(value)?;
    if bytes.len() >= 1024 * 1024 {
        return Err(invalid("GUI request exceeds 1 MiB framing bound"));
    }
    bytes.push(b'\n');
    Ok(bytes)
}
async fn write_frame(writer: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(2), writer.write_all(bytes)).await??;
    writer.flush().await?;
    Ok(())
}
async fn write_json(writer: &mut (impl AsyncWrite + Unpin), value: &impl Serialize) -> Result<()> {
    write_frame(writer, &json_frame(value)?).await
}

/// The bounded GUI writer is full. The caller retains the original action and
/// retries it while continuing to drain replies; no socket write was attempted.
#[derive(Debug)]
pub struct Busy;
impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Busy: GUI writer queue is full")
    }
}
impl std::error::Error for Busy {}

// Both directions must progress independently. A peer may write a burst before
// reading requests; awaiting a write on the reply-draining task deadlocks it.
struct GuiIo {
    capability: [u8; 32],
    outgoing: mpsc::Sender<Vec<u8>>,
    incoming: mpsc::Receiver<Result<GuiReply>>,
    reader_task: tokio::task::JoinHandle<()>,
    writer_task: tokio::task::JoinHandle<Result<()>>,
    disconnected: bool,
}
impl GuiIo {
    fn new(stream: UnixStream, capability: [u8; 32]) -> Self {
        let (read, writer) = stream.into_split();
        let (sender, incoming) = mpsc::channel(8);
        let reader_task = tokio::spawn(read_replies(read, sender));
        let (outgoing, requests) = mpsc::channel(GUI_WRITE_CAPACITY);
        let writer_task = tokio::spawn(write_requests(writer, requests));
        Self {
            capability,
            outgoing,
            incoming,
            reader_task,
            writer_task,
            disconnected: false,
        }
    }
    fn try_send(&self, action: GuiAction) -> Result<()> {
        if self.disconnected {
            return Err(invalid("GUI connection closed"));
        }
        let bytes = json_frame(&GuiRequest {
            version: bbt_proto::gui::VERSION,
            capability: self.capability,
            action,
        })?;
        match self.outgoing.try_send(bytes) {
            Ok(()) => Ok(()),
            Err(mpsc::error::TrySendError::Full(_)) => Err(Box::new(Busy)),
            Err(mpsc::error::TrySendError::Closed(_)) => Err(invalid("GUI writer stopped")),
        }
    }
    fn writer_ready(&self) -> impl std::future::Future<Output = Result<()>> + Send + use<> {
        let outgoing = self.outgoing.clone();
        async move {
            drop(
                outgoing
                    .reserve_owned()
                    .await
                    .map_err(|_| invalid("GUI writer stopped"))?,
            );
            Ok(())
        }
    }
    async fn event(&mut self) -> Event {
        tokio::select! {
            reply=self.incoming.recv(), if !self.disconnected => {
                match reply {
                    Some(Ok(reply)) => Event::Reply(Box::new(reply)),
                    other => {
                        self.disconnected = true;
                        self.writer_task.abort();
                        Event::Disconnected(match other {
                            Some(Err(error)) => error.to_string(),
                            _ => "GUI connection closed".into(),
                        })
                    }
                }
            }
            result=&mut self.writer_task, if !self.disconnected => {
                self.disconnected = true;
                self.reader_task.abort();
                Event::Disconnected(match result {
                    Ok(Err(error)) => format!("GUI writer stopped: {error}"),
                    Err(error) => format!("GUI writer task stopped: {error}"),
                    Ok(Ok(())) => "GUI writer stopped".into(),
                })
            }
            else => std::future::pending().await,
        }
    }
}
impl Drop for GuiIo {
    fn drop(&mut self) {
        self.reader_task.abort();
        self.writer_task.abort();
    }
}
async fn write_requests(
    mut writer: OwnedWriteHalf,
    mut requests: mpsc::Receiver<Vec<u8>>,
) -> Result<()> {
    while let Some(bytes) = requests.recv().await {
        write_frame(&mut writer, &bytes).await?;
    }
    Ok(())
}

/// Dispatch before creating winit or registering a UI thread. Each private
/// process initializes its own process-wide bbt-rt runtime.
#[allow(
    clippy::disallowed_methods,
    reason = "private non-UI process entry point"
)]
pub fn private_entry(args: &[String]) -> Option<Result<()>> {
    match args.first().map(String::as_str) {
        #[cfg(feature = "desktop")]
        Some("desktop") => Some(desktop::run()),
        Some("supervisor") => Some(bbt_rt::handle().block_on(supervisor_main())),
        Some("logic") => Some(bbt_rt::handle().block_on(logic_main())),
        _ => None,
    }
}

// EOF is not an instruction to kill seats after a GUI crash. An explicit stop
// is used on orderly app shutdown; Session owns child restart/reconnection.
async fn wait_for_stop(reader: &mut BufReader<tokio::io::Stdin>) -> Result<()> {
    loop {
        match read_line(reader).await? {
            Some(line) if line == b"stop" => return Ok(()),
            Some(_) => return Err(invalid("unknown private child control")),
            None => std::future::pending().await,
        }
    }
}

async fn supervisor_main() -> Result<()> {
    let mut input = BufReader::new(tokio::io::stdin());
    let line = read_line(&mut input)
        .await?
        .ok_or_else(|| invalid("missing supervisor bootstrap"))?;
    let config: Config = serde_json::from_slice(&line)?;
    bbt_rt::error_journal::configure(&config.run_dir);
    let supervisor = bbt_mux::Supervisor::start(bbt_mux::Config {
        socket_path: Some(config.socket.clone()),
        input_probes: vec![b"\x1b]7501;?\x07".to_vec(), b"\x1b]7501;?\x1b\\".to_vec()],
        journal_directory: Some({
            use std::os::unix::fs::DirBuilderExt;
            // Prepare the private socket parent before object_dir can create
            // it with the default mode. Existing parents are still validated
            // by the supervisor's socket admission check.
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&config.run_dir)?;
            bbt_mux::store::object_dir(&config.run_dir, "supervisor")?.join("journal")
        }),
        ..Default::default()
    })?;
    let ready = SupervisorReady {
        socket: config.socket.clone(),
        capability: supervisor.socket_capability(),
        pid: std::process::id(),
    };
    owners::write(&config, "supervisor", &ready)?;
    write_json(&mut tokio::io::stdout(), &ready).await?;
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate())?;
    tokio::select! {
        stopped = wait_for_stop(&mut input) => stopped?,
        _ = terminate.recv() => eprintln!("supervisor: SIGTERM"),
    }
    eprintln!("supervisor: orderly shutdown requested");
    supervisor.shutdown()?;
    owners::retire(&config, "supervisor")?;
    eprintln!("supervisor: shutdown completed");
    Ok(())
}

async fn logic_main() -> Result<()> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut input = BufReader::new(tokio::io::stdin());
    let line = read_line(&mut input)
        .await?
        .ok_or_else(|| invalid("missing logic bootstrap"))?;
    let bootstrap: LogicBootstrap = serde_json::from_slice(&line)?;
    let config = bootstrap.config.clone();
    bbt_rt::error_journal::configure(&config.run_dir);
    let connection = SocketSupervisor::connect(
        &bootstrap.supervisor.socket,
        bootstrap.supervisor.capability,
    )?;
    let run_dir = bootstrap.config.run_dir.clone();
    let store = bootstrap
        .config
        .test_account
        .as_ref()
        .map(|directory| {
            bbt_mux::identity::TestAccount::open(directory, &bootstrap.config.run_dir)
                .map(|account| account.key_store())
        })
        .transpose()?;
    #[cfg(target_os = "linux")]
    let store = match store {
        Some(store) => Some(store),
        None => Some(std::sync::Arc::new(bbt_mux::identity::FileDeviceKeys::open(
            &run_dir.canonicalize()?.join("device-keys"),
        )?)
            as std::sync::Arc<
                dyn bbt_mux::identity::DeviceKeyStore + Send + Sync,
            >),
    };
    #[cfg(feature = "desktop")]
    let observer_config = bootstrap.config.clone();
    let logic_config = LogicConfig {
        run_dir: bootstrap.config.run_dir,
        repository: bootstrap.config.repository,
        ring: Default::default(),
    };
    let emit = |stream: &str, verified, total, restoring| {
        use std::io::Write;
        let record = startup::ProgressLine {
            startup_progress: startup::HistoryProgress {
                stream: stream.into(),
                verified,
                total,
                restoring,
            },
        };
        if let Ok(bytes) = serde_json::to_vec(&record) {
            let mut output = std::io::stdout().lock();
            let _ = output
                .write_all(&bytes)
                .and_then(|_| output.write_all(b"\n"))
                .and_then(|_| output.flush());
        }
    };
    let logic = Logic::start_custodied_with_progress(
        connection,
        logic_config,
        store,
        bootstrap.fixture_hosts,
        bbt_rt::handle(),
        &mut |stream, verified, total| emit(stream, verified, total, false),
        &mut |operation, completed, total| emit(operation, completed, total, true),
    )?;
    logic
        .client
        .set_ctl_runner(crate::ctl::execute_sudo_ctl)
        .await?;
    if bootstrap.recover_seats {
        logic
            .client
            .recover_seats_with_progress(|completed, total| {
                emit("Resuming saved sessions", completed, total, true);
            })
            .await?;
    }
    #[cfg(feature = "desktop")]
    {
        let observer_supervisor = bootstrap.supervisor.pid;
        logic
            .client
            .set_attention_observer_guard(std::sync::Arc::new(move |pid| {
                desktop::admit_observer(&observer_config, pid, observer_supervisor)
            }));
    }
    // The operator's ctl door, only when asked for (decision #260, invariant #261): the
    // window is logic's parent, and the supervisor names whose descendants are seats.
    emit("Opening control endpoint", 0, 0, true);
    let door = if bootstrap.config.ctl {
        let peers = bbt_mux::ctl_door::Peers {
            supervisor: bootstrap.supervisor.pid,
            gui: std::os::unix::process::parent_id(),
        };
        Some(bbt_mux::ctl_door::open(&logic.client, &run_dir, peers).await?)
    } else {
        None
    };
    let endpoint = logic.client.gui_endpoint().await?;
    let status = logic.client.identity_status().await?;
    let ready = LogicReady {
        mcp_control_version: MCP_CONTROL_VERSION,
        gui_state_version: bbt_proto::gui::WINDOW_STATE_VERSION,
        swarm_metadata_version: bbt_proto::gui::SWARM_METADATA_VERSION,
        ui_control_version: bbt_proto::gui::UI_CONTROL_VERSION,

        swarm_workspace_version: bbt_proto::gui::SWARM_WORKSPACE_VERSION,
        launch_path_fingerprint: std::env::var_os("PATH")
            .as_deref()
            .map(shell_path::fingerprint),
        root: endpoint
            .path
            .parent()
            .ok_or_else(|| invalid("GUI endpoint has no root"))?
            .into(),
        capability: endpoint.capability,
        identity: logic.client.gui_identity().await?,
        generation: endpoint.generation,
        custody_backend: serde_json::to_value(status.custody)?
            .as_str()
            .unwrap_or("unknown")
            .into(),
        account_root: status.root_fingerprint,
        window: None,
    };
    owners::write(&config, "logic", &ready)?;
    write_json(&mut tokio::io::stdout(), &ready).await?;
    bbt_mux::store::events::verify_history_after_ready(&run_dir, bbt_rt::handle());
    // SIGTERM and SIGINT stop logic in order too, so the ctl door closes and its
    // gui.endpoint is removed (invariant #261), as on the window's stop.
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    tokio::select! {
        stopped = wait_for_stop(&mut input) => stopped?,
        _ = terminate.recv() => eprintln!("logic: SIGTERM"),
        _ = interrupt.recv() => eprintln!("logic: SIGINT"),
    }
    eprintln!("logic: orderly shutdown requested");
    drop(door);
    logic.shutdown()?;
    owners::retire(&config, "logic")?;
    eprintln!("logic: shutdown completed");
    Ok(())
}

/// Public kernel identities only; capabilities remain in product-owned custody.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendIdentity {
    supervisor: owners::ProcessIdentity,
    logic: owners::ProcessIdentity,
}
impl BackendIdentity {
    fn current(config: &Config) -> Result<Self> {
        if !owners::supervisor_held(config)? {
            return Err(invalid(
                "preserve_backend: live supervisor required; cold startup refused",
            ));
        }
        Ok(Self {
            supervisor: owners::read::<SupervisorReady>(config, "supervisor")?
                .ok_or_else(|| invalid("preserve_backend: supervisor owner unavailable"))?
                .process,
            logic: owners::read::<LogicReady>(config, "logic")?
                .ok_or_else(|| invalid("preserve_backend: live Logic owner required"))?
                .process,
        })
    }
    fn check(&self, config: &Config) -> Result<()> {
        if Self::current(config)? != *self {
            return Err(invalid("preserve_backend: backend owner changed"));
        }
        Ok(())
    }
}
fn logic_compatible(ready: &LogicReady, launch_path: &std::ffi::OsStr) -> bool {
    ready.mcp_control_version == MCP_CONTROL_VERSION
        && ready.gui_state_version == bbt_proto::gui::WINDOW_STATE_VERSION
        && ready.swarm_metadata_version == bbt_proto::gui::SWARM_METADATA_VERSION
        && ready.ui_control_version == bbt_proto::gui::UI_CONTROL_VERSION
        && ready.swarm_workspace_version == bbt_proto::gui::SWARM_WORKSPACE_VERSION
        && ready.launch_path_fingerprint.as_deref()
            == Some(shell_path::fingerprint(launch_path).as_str())
}
/// Read-only compatibility/non-claiming handshake before the old GUI is detached.
pub async fn preserve_backend_preflight(config: &Config) -> Result<BackendIdentity> {
    let identity = BackendIdentity::current(config)?;
    let path = shell_path::load(config).await;
    let mut ready = owners::read::<LogicReady>(config, "logic")?
        .ok_or_else(|| invalid("preserve_backend: Logic owner unavailable"))?
        .ready;
    if !logic_compatible(&ready, &path) {
        return Err(invalid(gui_handoff::incompatibility(&ready, &path)));
    }
    let io = tokio::time::timeout(
        Duration::from_secs(5),
        attach_gui(config, &mut ready, false),
    )
    .await
    .map_err(|_| invalid("preserve_backend: non-claiming attach timed out"))??;
    drop(io);
    identity.check(config)?;
    Ok(identity)
}

/// The IO owner, never stored on or dropped from the UI thread.
pub struct Session {
    preserved_backend: Option<BackendIdentity>,
    #[cfg(feature = "desktop")]
    refresh_desktop: bool,
    pub supervisor: Process,
    pub desktop_supervisor: std::sync::Arc<std::sync::atomic::AtomicU32>,
    pub logic: Process,
    _frontend: owners::FrontendLock,
    pub endpoint: LogicReady,
    config: Config,
    launch_path: std::ffi::OsString,
    supervisor_ready: SupervisorReady,
    // Child::wait closes Child.stdin on its first poll, even when cancelled.
    supervisor_control: Option<tokio::process::ChildStdin>,
    logic_control: Option<tokio::process::ChildStdin>,
    io: GuiIo,
    watches: BTreeMap<SeatId, View>,
    restoring: VecDeque<GuiAction>,
    deferred: VecDeque<Event>,
    // Startup belongs to this task, never to a cancellable event() future.
    recovery: Option<tokio::task::JoinHandle<Result<Recovered>>>,
    // The pending recovery reattaches to the retained logic rather than replacing it.
    reattaching: bool,
    recovery_failed: bool,
    supervisor_exited: bool,
    logic_exited: bool,
    disconnected: bool,
    progress: Progress,
    reconnect_attempt: u32,
}
struct StartedSupervisor {
    child: Child,
    control: Option<tokio::process::ChildStdin>,
    ready: SupervisorReady,
}
struct StartedLogic {
    child: Child,
    control: Option<tokio::process::ChildStdin>,
    endpoint: LogicReady,
    io: GuiIo,
}
struct Recovered {
    supervisor: Option<StartedSupervisor>,
    /// `None` when the GUI reattached to the retained logic owner.
    logic: Option<(Child, Option<tokio::process::ChildStdin>)>,
    endpoint: LogicReady,
    io: GuiIo,
    seats: Vec<GuiSeat>,
    browser_panes: Vec<bbt_proto::gui::BrowserPane>,
    watches: BTreeMap<SeatId, View>,
}
/// Socket and process notifications consumed by the app's IO owner.
pub enum Event {
    Reply(Box<GuiReply>),
    Exited {
        process: &'static str,
        status: ProcessExit,
    },
    Disconnected(String),
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Some(task) = &self.recovery {
            task.abort();
        }
    }
}
impl Session {
    pub fn run_dir(&self) -> &std::path::Path {
        &self.config.run_dir
    }

    /// Spawn both private processes and connect their admitted GUI endpoint.
    pub async fn start(config: Config) -> Result<Self> {
        Self::start_with_progress(config, std::sync::Arc::new(|_| {})).await
    }
    pub async fn start_with_progress(config: Config, progress: Progress) -> Result<Self> {
        let args: Vec<_> = std::env::args().skip(1).collect();
        let (preserve, expected) = gui_handoff::preservation(&args)?;
        Self::start_policy(config, progress, preserve, expected, true).await
    }
    pub async fn start_preserving_backend(
        config: Config,
        expected: BackendIdentity,
    ) -> Result<Self> {
        Self::start_policy(
            config,
            std::sync::Arc::new(|_| {}),
            true,
            Some(expected),
            true,
        )
        .await
    }
    async fn start_policy(
        mut config: Config,
        progress: Progress,
        preserve: bool,
        expected: Option<BackendIdentity>,
        refresh_desktop: bool,
    ) -> Result<Self> {
        #[cfg(not(feature = "desktop"))]
        let _ = refresh_desktop;
        bbt_rt::assert_not_ui_thread();
        progress(Phase::StartingSupervisor);
        // Refuse before any custody or child process opens, including direct callers.
        config.repository = checked_repository(&config.repository)?;
        if let Some(directory) = &config.test_account {
            bbt_mux::identity::TestAccount::prepare_directory(directory)?;
        }
        let preserved_backend = if preserve {
            let current = preserve_backend_preflight(&config).await?;
            if expected
                .as_ref()
                .is_some_and(|expected| *expected != current)
            {
                return Err(invalid("preserve_backend: preflight owner changed"));
            }
            Some(current)
        } else {
            None
        };
        let claimed = owners::FrontendLock::claim_within(&config, Duration::from_secs(2)).await?;
        let frontend = match claimed {
            Some(lock) => lock,
            None => {
                if let Some(record) = owners::read::<LogicReady>(&config, "logic")? {
                    let mut endpoint = record.ready.clone();
                    if let Ok(mut io) = attach_gui(&config, &mut endpoint, false).await {
                        let id = bbt_mux::Ulid::new();
                        io.try_send(GuiAction::App {
                            id,
                            request: bbt_proto::gui::AppRequest::Activate,
                        })?;
                        let _ = tokio::time::timeout(Duration::from_secs(2), async {
                            loop {if matches!(io.event().await,Event::Reply(reply) if matches!(*reply,GuiReply::App {op,..} if op==id)) {break;}}
                        }).await;
                    }
                }
                return Err(invalid(
                    "app_already_running: another GUI owns this run; activation attempted",
                ));
            }
        };
        let launch_path = shell_path::load(&config).await;
        let (mut supervisor, supervisor_control, supervisor_ready, attached) =
            if owners::supervisor_held(&config)? {
                let record = owners::read::<SupervisorReady>(&config, "supervisor")?
                .ok_or_else(|| invalid("live supervisor has no matching private run owner record; no second supervisor started"))?;
                let mut ready = record.ready.clone();
                ready.pid = record.process.pid();
                progress(Phase::AdoptingSupervisor(ready.pid));
                (
                    Process::adopted(&config, "supervisor", record),
                    None,
                    ready,
                    true,
                )
            } else {
                if preserve {
                    return Err(invalid(
                        "preserve_backend: supervisor disappeared; startup forbidden",
                    ));
                }
                let owner = start_supervisor(&config, &launch_path).await?;
                (
                    Process::Child(owner.child),
                    owner.control,
                    owner.ready,
                    false,
                )
            };
        let mut existing = owners::read::<LogicReady>(&config, "logic")?.filter(|_| attached);
        if existing
            .as_ref()
            .is_some_and(|record| !logic_compatible(&record.ready, &launch_path))
        {
            if preserve {
                return Err(invalid(
                    "preserve_backend: incompatible Logic; refresh forbidden",
                ));
            }
            progress(Phase::RefreshingLogic(
                "Control service, launch environment or GUI schema changed".into(),
            ));
            let record = existing.take().unwrap();
            let mut old_logic = Process::adopted(&config, "logic", record);
            // Refresh logic only: the supervisor retains every live PTY and process.
            stop_logic_for_refresh(&mut old_logic, &mut None).await?;
            eprintln!(
                "control service, launch environment or GUI schema changed; refreshed logic, retained supervisor and seats"
            );
        }
        let (mut logic, logic_control, endpoint, io) = if let Some(record) = existing {
            let mut endpoint = record.ready.clone();
            let mut process = Process::adopted(&config, "logic", record);
            progress(Phase::AttachingGui);
            match attach_gui(&config, &mut endpoint, true).await {
                Ok(io) => (process, None, endpoint, io),
                Err(error) => {
                    if preserve {
                        return Err(invalid(format!(
                            "preserve_backend: GUI attach failed; refresh forbidden: {error}"
                        )));
                    }
                    progress(Phase::RefreshingLogic(error.to_string()));
                    eprintln!(
                        "logic endpoint unavailable: {error}; refreshing logic, retaining supervisor and seats"
                    );
                    stop_logic_for_refresh(&mut process, &mut None).await?;
                    let owner =
                        start_logic(&config, &supervisor_ready, false, &launch_path, &progress)
                            .await?;
                    (
                        Process::Child(owner.child),
                        owner.control,
                        owner.endpoint,
                        owner.io,
                    )
                }
            }
        } else {
            if preserve {
                return Err(invalid(
                    "preserve_backend: Logic owner disappeared; startup forbidden",
                ));
            }
            let owner =
                start_logic(&config, &supervisor_ready, false, &launch_path, &progress).await?;
            (
                Process::Child(owner.child),
                owner.control,
                owner.endpoint,
                owner.io,
            )
        };
        supervisor.preserve_on_drop();
        logic.preserve_on_drop();
        if let Some(identity) = &preserved_backend {
            identity.check(&config)?;
        }
        Ok(Self {
            preserved_backend,
            #[cfg(feature = "desktop")]
            refresh_desktop,
            config,
            launch_path,
            _frontend: frontend,
            desktop_supervisor: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(
                supervisor_ready.pid,
            )),
            supervisor_ready,
            supervisor,
            supervisor_control,
            logic,
            logic_control,
            endpoint,
            io,
            watches: BTreeMap::new(),
            restoring: VecDeque::new(),
            deferred: VecDeque::new(),
            recovery: None,
            reattaching: false,
            recovery_failed: false,
            supervisor_exited: false,
            logic_exited: false,
            disconnected: false,
            progress,
            reconnect_attempt: 0,
        })
    }

    /// Non-blocking enqueue; Busy retains the caller's action and input ID.
    /// Recovery never writes on the task which drains incoming replies.
    pub async fn send(&mut self, action: GuiAction) -> Result<()> {
        if self.disconnected || self.recovery.is_some() {
            return Err(invalid("backend reconnecting; retain request"));
        }
        if self.flush_restoring()? {
            return Err(Box::new(Busy));
        }
        let result = self.io.try_send(action.clone());
        if result.is_ok() {
            match action {
                GuiAction::Watch { seat, view } => {
                    self.watches.insert(seat, view);
                }
                GuiAction::Unwatch { seat } => {
                    self.watches.remove(&seat);
                }
                _ => {}
            }
        } else if self.io.disconnected || self.io.outgoing.is_closed() {
            self.gui_lost("GUI writer closed".into());
        }
        result
    }
    /// Owned capacity notification; event() and close remain polled alongside it.
    pub fn writer_ready(&self) -> impl std::future::Future<Output = Result<()>> + Send + use<> {
        self.io.writer_ready()
    }
    // One finite restoration diff, bounded by the last watched pane set. Drain
    // it through the existing bounded writer before admitting later UI actions.
    fn flush_restoring(&mut self) -> Result<bool> {
        while let Some(action) = self.restoring.front() {
            match self.io.try_send(action.clone()) {
                Ok(()) => {
                    self.restoring.pop_front();
                }
                Err(error) if error.is::<Busy>() => return Ok(true),
                Err(error) => {
                    self.gui_lost(error.to_string());
                    return Err(error);
                }
            }
        }
        Ok(false)
    }
    pub async fn receive(&mut self) -> Result<GuiReply> {
        loop {
            match self.event().await? {
                Event::Reply(reply) => return Ok(*reply),
                Event::Disconnected(reason) if self.recovery_failed => return Err(invalid(reason)),
                _ => {}
            }
        }
    }
    /// Test fixture: close only the GUI socket, as logic does when a reply
    /// write misses its deadline. Both process owners stay running.
    #[doc(hidden)]
    pub fn drop_gui_connection(&mut self) {
        self.io.reader_task.abort();
        self.io.writer_task.abort();
    }
    /// Cancellation leaves the stored recovery task and its handshake alive.
    pub async fn event(&mut self) -> Result<Event> {
        if let Some(event) = self.deferred.pop_front() {
            return Ok(event);
        }
        self.next_event().await
    }
    fn close_io(&mut self) {
        self.disconnected = true;
        self.io.disconnected = true;
        self.io.reader_task.abort();
        self.io.writer_task.abort();
    }
    /// The supervisor is gone, so logic must be replaced with it.
    fn disconnect(&mut self) -> Result<()> {
        self.close_io();
        if !self.logic_exited && self.preserved_backend.is_none() {
            self.logic.start_kill()?;
        }
        Ok(())
    }
    /// Only the GUI connection was lost. Logic owns every seat's hooks and MCP,
    /// so reattach to it; it is replaced only when reattachment fails (#79).
    fn gui_lost(&mut self, reason: String) {
        self.close_io();
        if self.logic_exited || self.supervisor_exited || self.recovery.is_some() {
            return;
        }
        let config = self.config.clone();
        let endpoint = self.endpoint.clone();
        let watches = self.watches.clone();
        self.reattaching = true;
        self.reconnect_attempt += 1;
        (self.progress)(Phase::Reconnecting {
            attempt: self.reconnect_attempt,
            reason,
        });
        let progress = self.progress.clone();
        let preserved = self.preserved_backend.clone();
        self.recovery = Some(tokio::spawn(async move {
            if let Some(identity) = &preserved {
                identity.check(&config)?;
            }
            let result = tokio::time::timeout(
                STARTUP_TIMEOUT,
                reattach(config.clone(), endpoint, watches, progress),
            )
            .await
            .map_err(|_| invalid("GUI reattach timed out"))??;
            if let Some(identity) = &preserved {
                identity.check(&config)?;
            }
            Ok(result)
        }));
    }
    fn restart_if_ready(&mut self) {
        if self.preserved_backend.is_some() {
            if self.logic_exited || self.supervisor_exited {
                self.recovery_failed = true;
            }
            return;
        }
        if !self.logic_exited || self.recovery.is_some() || self.recovery_failed {
            return;
        }
        self.reattaching = false;
        let config = self.config.clone();
        let launch_path = self.launch_path.clone();
        let ready = self.supervisor_ready.clone();
        let replace_supervisor = self.supervisor_exited;
        let watches = self.watches.clone();
        let progress = self.progress.clone();
        self.recovery = Some(tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            recover(
                config,
                ready,
                replace_supervisor,
                watches,
                launch_path,
                progress,
            )
            .await
        }));
    }
    /// Retry a failed recovery without abandoning retained owners or watches.
    pub fn retry_startup(&mut self) {
        if self.recovery_failed {
            self.recovery_failed = false;
            self.restart_if_ready();
        }
    }
    async fn next_event(&mut self) -> Result<Event> {
        loop {
            self.restart_if_ready();
            let writer_blocked = if self.disconnected {
                false
            } else {
                self.flush_restoring()?
            };
            let writer_ready = self.io.writer_ready();
            return tokio::select! {
                biased;
                status=self.supervisor.wait(), if !self.supervisor_exited => {
                    self.supervisor_exited = true;
                    if let Some(task) = self.recovery.take() { task.abort(); }
                    self.reattaching = false;
                    (self.progress)(Phase::Reconnecting { attempt: self.reconnect_attempt.saturating_add(1), reason: "Supervisor exited".into() });
                    self.disconnect()?;
                    self.restart_if_ready();
                    Ok(Event::Exited {process:"supervisor",status:status?})
                }
                status=self.logic.wait(), if !self.logic_exited => {
                    self.logic_exited = true;
                    self.disconnected = true;
                    self.io.disconnected = true;
                    self.io.reader_task.abort();
                    self.io.writer_task.abort();
                    (self.progress)(Phase::RefreshingLogic("Logic exited".into()));
                    self.restart_if_ready();
                    Ok(Event::Exited {process:"logic",status:status?})
                }
                result=async { self.recovery.as_mut().unwrap().await }, if self.recovery.is_some() => {
                    self.recovery = None;
                    let reattached = std::mem::take(&mut self.reattaching);
                    match result.unwrap_or_else(|error| Err(invalid(format!("recovery task stopped: {error}")))) {
                        Ok(recovered) => {
                            if let Some(supervisor) = recovered.supervisor {
                                self.supervisor = Process::Child(supervisor.child);
                                self.supervisor.preserve_on_drop();
                                self.supervisor_control = supervisor.control;
                                self.supervisor_ready = supervisor.ready;
                                self.desktop_supervisor.store(self.supervisor_ready.pid, std::sync::atomic::Ordering::Release);
                                #[cfg(feature = "desktop")]
                                if self.refresh_desktop {
                                    desktop::refresh(self.config.clone());
                                }
                            }
                            if let Some((child, control)) = recovered.logic {
                                self.logic = Process::Child(child);
                                self.logic.preserve_on_drop();
                                self.logic_control = control;
                            }
                            self.endpoint = recovered.endpoint;
                            self.io = recovered.io;
                            self.watches = recovered.watches;
                            self.restoring = self.watches.iter().map(|(seat,view)| GuiAction::Watch {seat:*seat,view:*view}).collect();
                            // A reattach keeps any exit observed while it ran;
                            // restart then follows from the new connection's loss.
                            if !reattached {
                                self.supervisor_exited = false;
                                self.logic_exited = false;
                            }
                            self.disconnected = false;
                            self.deferred.push_back(Event::Reply(Box::new(GuiReply::Identity(self.endpoint.identity.clone()))));
                            if cfg!(all(feature = "browser", target_os = "macos")) {
                                self.deferred.push_back(Event::Reply(Box::new(GuiReply::BrowserPanes(recovered.browser_panes))));
                            }
                            Ok(Event::Reply(Box::new(GuiReply::Seats(recovered.seats))))
                        }
                        // Fall back to replacing logic; restart follows its observed exit.
                        Err(error) if reattached && self.preserved_backend.is_some() => {
                            self.recovery_failed = true;
                            (self.progress)(Phase::Failed(format!("preserve_backend: GUI reattach failed: {error}")));
                            Ok(Event::Disconnected(format!("preserve_backend: GUI reattach failed; owners retained: {error}")))
                        }
                        Err(error) if reattached => {
                            (self.progress)(Phase::RefreshingLogic(format!("GUI reattach failed: {error}")));
                            if !self.logic_exited {
                                self.logic.start_kill()?;
                            }
                            Ok(Event::Disconnected(format!("GUI reattach failed: {error}; replacing logic")))
                        }
                        Err(error) => {
                            self.recovery_failed = true;
                            (self.progress)(Phase::Failed(format!("Recovery failed: {error}")));
                            Ok(Event::Disconnected(format!("recovery failed: {error}")))
                        }
                    }
                }
                ready=writer_ready, if writer_blocked && !self.disconnected => { ready?; continue; }
                event=self.io.event(), if !self.disconnected => {
                    if let Event::Disconnected(reason) = &event { self.gui_lost(reason.clone()); }
                    Ok(event)
                }
                else => std::future::pending().await,
            };
        }
    }
    /// List seats before any views are watched.
    pub async fn list(&mut self) -> Result<Vec<GuiSeat>> {
        self.list_with_browser_panes().await.map(|(seats, _)| seats)
    }

    /// Read the browser snapshot that precedes the seat list for window restore.
    pub async fn list_with_browser_panes(
        &mut self,
    ) -> Result<(Vec<GuiSeat>, Vec<bbt_proto::gui::BrowserPane>)> {
        self.send(GuiAction::ListSeats).await?;
        let mut events = VecDeque::new();
        let mut bytes = 0;
        let mut browser_panes = Vec::new();
        loop {
            match self.receive().await? {
                GuiReply::Seats(seats) => {
                    self.deferred.extend(events);
                    return Ok((seats, browser_panes));
                }
                GuiReply::BrowserPanes(panes) => browser_panes = panes,
                reply @ (GuiReply::Event { .. }
                | GuiReply::Gap { .. }
                | GuiReply::Events { .. }
                | GuiReply::EventCursor { .. }
                | GuiReply::EventStatus { .. }
                | GuiReply::UiAsk { .. }
                | GuiReply::AppAsk { .. }
                | GuiReply::AppStopping { .. }) => {
                    bytes += serde_json::to_vec(&reply)?.len();
                    if events.len() == 128 || bytes > 256 * 1024 {
                        return Err(invalid(
                            "startup event staging bound reached; events remain unacknowledged",
                        ));
                    }
                    events.push_back(Event::Reply(Box::new(reply)));
                }
                GuiReply::Identity(identity) => self.endpoint.identity = identity,
                GuiReply::Error { reason, .. } => return Err(invalid(reason)),
                GuiReply::WindowSaved { .. }
                | GuiReply::Swarm { .. }
                | GuiReply::Swarms { .. }
                | GuiReply::GuiHello { .. }
                | GuiReply::Seat(_)
                | GuiReply::Spawned { .. }
                | GuiReply::Update { .. }
                | GuiReply::Ok { .. }
                | GuiReply::CaptureAsk { .. }
                | GuiReply::OperatorSpawned { .. }
                | GuiReply::Screen { .. }
                | GuiReply::EventsRead { .. }
                | GuiReply::OperatorClose { .. }
                | GuiReply::OperatorUndoClose { .. }
                | GuiReply::EventsStreams { .. }
                | GuiReply::Plugin { .. }
                | GuiReply::Debug { .. }
                | GuiReply::OperatorFocus { .. }
                | GuiReply::Focused { .. }
                | GuiReply::Hosts(_)
                | GuiReply::HostState { .. } => {}
                _ => return Err(invalid("unexpected GUI startup reply")),
            }
        }
    }
    /// Save the last window frame and release only the GUI attachment.
    /// Backend owners and their PTYs remain available to the next UI.
    pub async fn detach(mut self, state: Option<bbt_proto::gui::WindowState>) -> Result<()> {
        self.supervisor.preserve_on_drop();
        self.logic.preserve_on_drop();
        let result = tokio::time::timeout(STARTUP_TIMEOUT, async {
            while self.recovery.is_some() {
                self.event().await?;
                self.supervisor.preserve_on_drop();
                self.logic.preserve_on_drop();
            }
            // Owners are preserved either way; only the window frame save needs
            // a connection. Closing must not fail on a lost backend (#82).
            if let Some(state) = state.filter(|_| !self.disconnected) {
                let epoch = self
                    .endpoint
                    .window
                    .as_ref()
                    .ok_or_else(|| invalid("GUI detach has no window epoch"))?
                    .epoch;
                let id = bbt_mux::Ulid::new();
                let action = GuiAction::WindowSave { id, epoch, state };
                loop {
                    match self.send(action.clone()).await {
                        Ok(()) => break,
                        Err(error) if error.is::<Busy>() => self.writer_ready().await?,
                        Err(error) => return Err(error),
                    }
                }
                loop {
                    if let GuiReply::WindowSaved { op, error } = self.receive().await?
                        && op == id
                    {
                        if let Some(error) = error {
                            return Err(invalid(error));
                        }
                        break;
                    }
                }
            }
            Ok(())
        })
        .await
        .map_err(|_| invalid("GUI detach state-save timed out"))?;
        self.supervisor.preserve_on_drop();
        self.logic.preserve_on_drop();
        result
    }

    /// Explicit hard quit: stop and reap both backend owners and their seats.
    pub async fn shutdown(mut self) -> Result<()> {
        if self.preserved_backend.is_some() {
            self.close_io();
            return Err(invalid(
                "preserve_backend: backend shutdown forbidden; GUI detached",
            ));
        }
        if let Some(task) = self.recovery.take() {
            task.abort();
            if let Ok(Ok(recovered)) = task.await {
                if let Some((child, mut control)) = recovered.logic {
                    let _ = stop_child(&mut Process::Child(child), &mut control, "logic").await;
                }
                if let Some(mut supervisor) = recovered.supervisor {
                    let _ = stop_child(
                        &mut Process::Child(supervisor.child),
                        &mut supervisor.control,
                        "supervisor",
                    )
                    .await;
                }
            }
        }
        let logic = stop_child(&mut self.logic, &mut self.logic_control, "logic").await;
        let supervisor = stop_child(
            &mut self.supervisor,
            &mut self.supervisor_control,
            "supervisor",
        )
        .await;
        logic.and(supervisor)
    }
}

async fn attach_gui(config: &Config, endpoint: &mut LogicReady, claim: bool) -> Result<GuiIo> {
    attach_gui_mode(config, endpoint, claim, false).await
}

#[cfg(feature = "desktop")]
async fn attach_attention(config: &Config, endpoint: &mut LogicReady) -> Result<GuiIo> {
    attach_gui_mode(config, endpoint, false, true).await
}

async fn attach_gui_mode(
    config: &Config,
    endpoint: &mut LogicReady,
    claim: bool,
    observer: bool,
) -> Result<GuiIo> {
    let stream = UnixStream::connect(endpoint.root.join("gui.sock")).await?;
    let mut io = GuiIo::new(stream, endpoint.capability);
    let id = bbt_mux::Ulid::new();
    io.try_send(GuiAction::GuiHello {
        id,
        claim,
        observer,
    })?;
    tokio::time::timeout(STARTUP_TIMEOUT, async {
        loop {
            match io.event().await {
                Event::Reply(reply) => match *reply {
                    GuiReply::GuiHello { op, hello } if op == id => {
                        if hello.run_dir != config.run_dir
                            || hello.account_root != endpoint.account_root
                        {
                            return Err(invalid("GUI hello account/run mismatch"));
                        }
                        endpoint.window = hello.window;
                        return Ok(());
                    }
                    GuiReply::Identity(identity) => endpoint.identity = identity,
                    GuiReply::Error { reason, .. } => return Err(invalid(reason)),
                    _ => {}
                },
                Event::Disconnected(reason) => return Err(invalid(reason)),
                _ => {}
            }
        }
    })
    .await
    .map_err(|_| invalid("GUI hello deadline elapsed"))??;
    Ok(io)
}

async fn start_supervisor(
    config: &Config,
    launch_path: &std::ffi::OsStr,
) -> Result<StartedSupervisor> {
    let mut child = child(config, "supervisor", launch_path)?;
    write_json(child.stdin.as_mut().unwrap(), config).await?;
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let line = tokio::time::timeout(STARTUP_TIMEOUT, read_line(&mut output))
        .await
        .map_err(|_| invalid("supervisor startup timed out waiting for its readiness line"))??
        .ok_or_else(|| invalid("supervisor exited during startup"))?;
    let ready = serde_json::from_slice(&line)?;
    let control = child.stdin.take();
    Ok(StartedSupervisor {
        child,
        control,
        ready,
    })
}
async fn start_logic(
    config: &Config,
    ready: &SupervisorReady,
    recover_seats: bool,
    launch_path: &std::ffi::OsStr,
    progress: &Progress,
) -> Result<StartedLogic> {
    progress(Phase::StartingLogic);
    let mut child = child(config, "logic", launch_path)?;
    let fixture_hosts = fixture_hosts::enabled(
        std::env::args().any(|arg| arg == "--smoke"),
        config.test_account.is_some(),
    );
    write_json(
        child.stdin.as_mut().unwrap(),
        &LogicBootstrap {
            config: config.clone(),
            supervisor: ready.clone(),
            recover_seats: recover_seats || std::env::args().any(|arg| arg == "--recover-seats"),
            fixture_hosts,
        },
    )
    .await?;
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut quiet_timeout = STARTUP_TIMEOUT;
    let mut deadline = tokio::time::Instant::now() + quiet_timeout;
    let mut last_progress: Option<startup::HistoryProgress> = None;
    let mut endpoint: LogicReady = loop {
        let line = tokio::time::timeout_at(deadline, read_line(&mut output))
            .await
            .map_err(|_| {
                invalid(format!(
                    "Startup timed out: no progress for {} min",
                    quiet_timeout.as_secs() / 60
                ))
            })??
            .ok_or_else(|| invalid("logic exited during startup"))?;
        if let Ok(record) = serde_json::from_slice::<startup::ProgressLine>(&line) {
            let p = record.startup_progress;
            if p.verified > p.total {
                return Err(invalid("invalid logic startup progress"));
            }
            if p.advances(last_progress.as_ref()) {
                quiet_timeout = if p.restoring {
                    RECOVERY_TIMEOUT
                } else {
                    STARTUP_TIMEOUT
                };
                deadline = tokio::time::Instant::now() + quiet_timeout;
                progress(if p.restoring {
                    Phase::RestoringState {
                        operation: p.stream.clone(),
                        completed: p.verified,
                        total: p.total,
                    }
                } else {
                    Phase::VerifyingHistory {
                        stream: p.stream.clone(),
                        verified: p.verified,
                        total: p.total,
                    }
                });
                last_progress = Some(p);
            }
            continue;
        }
        break serde_json::from_slice(&line)?;
    };
    progress(Phase::AttachingGui);
    let io = attach_gui(config, &mut endpoint, true).await?;
    let control = child.stdin.take();
    Ok(StartedLogic {
        child,
        control,
        endpoint,
        io,
    })
}
async fn recover(
    config: Config,
    ready: SupervisorReady,
    replace_supervisor: bool,
    watches: BTreeMap<SeatId, View>,
    launch_path: std::ffi::OsString,
    progress: Progress,
) -> Result<Recovered> {
    let supervisor = if replace_supervisor {
        progress(Phase::StartingSupervisor);
        Some(start_supervisor(&config, &launch_path).await?)
    } else {
        None
    };
    let ready = supervisor
        .as_ref()
        .map_or(&ready, |supervisor| &supervisor.ready);
    let mut logic =
        start_logic(&config, ready, replace_supervisor, &launch_path, &progress).await?;
    let (seats, browser_panes, watches) = tokio::time::timeout(
        STARTUP_TIMEOUT,
        catalogue(&mut logic.io, &mut logic.endpoint, watches),
    )
    .await
    .map_err(|_| invalid("GUI catalogue timed out"))??;
    Ok(Recovered {
        supervisor,
        logic: Some((logic.child, logic.control)),
        endpoint: logic.endpoint,
        io: logic.io,
        seats,
        browser_panes,
        watches,
    })
}
async fn reattach(
    config: Config,
    mut endpoint: LogicReady,
    watches: BTreeMap<SeatId, View>,
    progress: Progress,
) -> Result<Recovered> {
    progress(Phase::AttachingGui);
    let mut io = attach_gui(&config, &mut endpoint, true).await?;
    let (seats, browser_panes, watches) = catalogue(&mut io, &mut endpoint, watches).await?;
    Ok(Recovered {
        supervisor: None,
        logic: None,
        endpoint,
        io,
        seats,
        browser_panes,
        watches,
    })
}
type Catalogue = (
    Vec<GuiSeat>,
    Vec<bbt_proto::gui::BrowserPane>,
    BTreeMap<SeatId, View>,
);

/// Re-read the seat catalogue and fresh view generations for retained watches.
async fn catalogue(
    io: &mut GuiIo,
    endpoint: &mut LogicReady,
    watches: BTreeMap<SeatId, View>,
) -> Result<Catalogue> {
    io.try_send(GuiAction::ListSeats)?;
    let mut browser_panes = Vec::new();
    let seats = loop {
        match io.event().await {
            Event::Reply(reply) => match *reply {
                GuiReply::Seats(seats) => break seats,
                GuiReply::BrowserPanes(panes) => browser_panes = panes,
                GuiReply::Identity(identity) => endpoint.identity = identity,
                GuiReply::Error { reason, .. } => return Err(invalid(reason)),
                _ => {}
            },
            Event::Disconnected(reason) => return Err(invalid(reason)),
            Event::Exited { process, status } => {
                return Err(invalid(format!("{process} exited: {status}")));
            }
        }
    };
    let watches = watches
        .keys()
        .filter_map(|seat| {
            let record = &seats
                .iter()
                .find(|item| item.record.id.0 == seat.0.0)?
                .record;
            Some((
                *seat,
                View {
                    seat: record.id,
                    generation: record.generation,
                    view_generation: bbt_mux::Ulid::new(),
                },
            ))
        })
        .collect();
    Ok((seats, browser_panes, watches))
}

async fn read_replies(read: OwnedReadHalf, sender: mpsc::Sender<Result<GuiReply>>) {
    let mut reader = BufReader::new(read);
    loop {
        let reply = match bbt_mux::seat_socket::read_gui_line(&mut reader).await {
            Ok(Some(line)) => serde_json::from_slice(&line).map_err(Into::into),
            Ok(None) => return,
            Err(error) => Err(error),
        };
        let failed = reply.is_err();
        let waited = std::time::Instant::now();
        if sender.send(reply).await.is_err() || failed {
            return;
        }
        // Logic drops a GUI whose reply write stalls 2 s (#79); record the
        // consumer lag that causes it while the connection still works.
        let waited = waited.elapsed();
        if waited >= Duration::from_secs(1) {
            eprintln!("GUI reply consumer stalled {waited:?} with a full reply queue");
        }
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "child bootstrap opens its private stderr file on IO, guarded off the UI thread"
)]
fn child(config: &Config, entry: &str, launch_path: &std::ffi::OsStr) -> Result<Child> {
    bbt_rt::assert_not_ui_thread();
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&config.run_dir)?;
    let stderr = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(config.run_dir.join(format!("{entry}.log")))?;
    let mut command = Command::new(&config.executable);
    command
        .env("BBOXY_RUN_DIR", &config.run_dir)
        .env("PATH", launch_path);
    if let Some(root) = &config.shell_config {
        command.env("ZDOTDIR", root);
    }
    bbt_mux::adapters::guard::environment::scrub_command(command.as_std_mut());
    Ok(command
        .arg(entry)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(stderr))
        .kill_on_drop(false)
        .spawn()
        .map(Child::new)
        .inspect_err(|e| {
            bbt_rt::error_journal::report(bbt_rt::error_journal::Failure::new("spawn", entry, e));
        })?)
}
/// A broken adopted logic owner may exit without retiring its record. Only
/// confirmed process departure permits replacement; live owners still refuse.
async fn stop_logic_for_refresh(
    child: &mut Process,
    control: &mut Option<tokio::process::ChildStdin>,
) -> Result<()> {
    match stop_child(child, control, "logic").await {
        Ok(()) => Ok(()),
        Err(error) => {
            if child.try_wait()?.is_none() {
                return Err(error);
            }
            eprintln!(
                "previous logic departed during refresh: {error}; retaining supervisor and seats"
            );
            Ok(())
        }
    }
}

async fn stop_child(
    child: &mut Process,
    control: &mut Option<tokio::process::ChildStdin>,
    name: &str,
) -> Result<()> {
    // A previously observed death is not a failure of this shutdown request.
    if child.try_wait()?.is_some() {
        return Ok(());
    }
    child.request_stop()?;
    if let Some(mut input) = control.take() {
        let _ = input.write_all(b"stop\n").await;
        let _ = input.shutdown().await;
    }
    match tokio::time::timeout(Duration::from_secs(5), child.wait()).await {
        Ok(status) => {
            let status = status?;
            if !status.success() {
                return Err(invalid(format!("{name} failed during shutdown: {status}")));
            }
        }
        Err(_) => {
            child.kill().await?;
            child.wait().await?;
            return Err(invalid(format!(
                "{name} shutdown timed out; child was killed"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "headless GUI transport fixtures own their Tokio runtime"
)]
mod gui_io_tests {
    use super::*;

    #[test]
    fn guarded_python_dispatch_refreshes_legacy_logic_without_changing_supervisor_policy() {
        let path = std::ffi::OsStr::new("/private/python-fixture/bin:/usr/bin");
        let mut ready:LogicReady=serde_json::from_value(serde_json::json!({
            "root":"/private/fixture","capability":vec![0;32],"identity":{"state":"held","reason":"private fixture"},
            "mcp_control_version":20,"gui_state_version":bbt_proto::gui::WINDOW_STATE_VERSION,
            "swarm_metadata_version":bbt_proto::gui::SWARM_METADATA_VERSION,"ui_control_version":bbt_proto::gui::UI_CONTROL_VERSION,
            "swarm_workspace_version":bbt_proto::gui::SWARM_WORKSPACE_VERSION,"launch_path_fingerprint":shell_path::fingerprint(path)
        })).unwrap();
        assert!(!logic_compatible(&ready, path));
        ready.mcp_control_version = MCP_CONTROL_VERSION;
        assert!(logic_compatible(&ready, path));
    }

    #[test]
    fn legacy_logic_ready_defaults_swarm_api_marker_and_accepts_additive_fields() {
        let mut value = serde_json::json!({
            "root":"/private/fixture",
            "capability":vec![0;32],
            "identity":{"state":"held","reason":"private fixture"},
            "mcp_control_version":MCP_CONTROL_VERSION,
            "gui_state_version":bbt_proto::gui::WINDOW_STATE_VERSION
        });
        let legacy: LogicReady = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(legacy.swarm_metadata_version, 0);
        assert_eq!(legacy.ui_control_version, 0);
        value["swarm_metadata_version"] = serde_json::json!(bbt_proto::gui::SWARM_METADATA_VERSION);
        value["ui_control_version"] = serde_json::json!(bbt_proto::gui::UI_CONTROL_VERSION);

        assert_eq!(legacy.swarm_workspace_version, 0);
        value["swarm_workspace_version"] =
            serde_json::json!(bbt_proto::gui::SWARM_WORKSPACE_VERSION);
        value["future_ready_hint"] = serde_json::json!(true);
        let current: LogicReady = serde_json::from_value(value).unwrap();
        assert_eq!(
            current.ui_control_version,
            bbt_proto::gui::UI_CONTROL_VERSION
        );
        assert_eq!(
            current.swarm_metadata_version,
            bbt_proto::gui::SWARM_METADATA_VERSION
        );
        assert_eq!(
            current.swarm_workspace_version,
            bbt_proto::gui::SWARM_WORKSPACE_VERSION
        );
    }

    // keeps: spec mux-daemon; a failed logic shutdown cannot require a second UI launch
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "real process shutdown boundary; make test-boundaries"]
    async fn refresh_replaces_a_confirmed_failed_process_without_requiring_clean_shutdown() {
        let native = Command::new("/bin/sh")
            .args(["-c", "read -r line; exit 7"])
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut child = Child::new(native);
        let mut control = child.stdin.take();
        let mut process = Process::Child(child);
        stop_logic_for_refresh(&mut process, &mut control)
            .await
            .unwrap();
        assert!(
            process
                .try_wait()
                .unwrap()
                .is_some_and(|exit| !exit.success())
        );
    }

    // keeps: spec c1-live-seats §2a (bounded GUI transport)
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn full_duplex_bursts_keep_all_replies_and_inputs_in_order_without_write_deadline() {
        const COUNT: usize = 1000;
        let (stream, peer) = UnixStream::pair().unwrap();
        let capability = [17; 32];
        let mut io = GuiIo::new(stream, capability);
        let started = std::time::Instant::now();
        let (release_reader, reader_ready) = tokio::sync::oneshot::channel();
        let mut release_reader = Some(release_reader);
        let peer = tokio::spawn(async move {
            let (read, mut write) = peer.into_split();
            // Exceed the socket buffers and bounded reply queue while both
            // fake-peer halves progress independently under backpressure.
            let replies = async {
                for index in 0..COUNT {
                    let frame = json_frame(&GuiReply::Error {
                        op: bbt_mux::Ulid::from(index as u128 + 1),
                        reason: format!("reply-{index}:{}", "x".repeat(4096)),
                    })
                    .unwrap();
                    // This peer measures ordering/backpressure, not the
                    // product startup writer's real-time two-second budget.
                    write.write_all(&frame).await.unwrap();
                }
            };
            let inputs = async {
                // Force queue pressure before allowing the concurrent drain.
                reader_ready.await.unwrap();
                let mut reader = BufReader::new(read);
                for index in 0..COUNT {
                    let bytes = read_line(&mut reader).await.unwrap().unwrap();
                    let request: GuiRequest = serde_json::from_slice(&bytes).unwrap();
                    assert_eq!(
                        (request.version, request.capability),
                        (bbt_proto::gui::VERSION, capability)
                    );
                    let GuiAction::Input {
                        seat,
                        generation,
                        id,
                        bytes,
                    } = request.action
                    else {
                        panic!("unexpected action")
                    };
                    assert_eq!(seat, SeatId::from_u128(7));
                    assert_eq!(generation, 7);
                    assert_eq!(id, bbt_mux::Ulid::from(index as u128 + 1));
                    assert_eq!(bytes.len(), 4096);
                    assert_eq!(&bytes[..8], &(index as u64).to_le_bytes());
                }
            };
            tokio::join!(replies, inputs);
        });
        let (mut sent, mut received, mut busy) = (0, 0, 0);
        {
            while sent < COUNT || received < COUNT {
                while sent < COUNT {
                    let mut bytes = vec![b'a'; 4096];
                    bytes[..8].copy_from_slice(&(sent as u64).to_le_bytes());
                    match io.try_send(GuiAction::Input {
                        seat: SeatId::from_u128(7),
                        generation: 7,
                        id: bbt_mux::Ulid::from(sent as u128 + 1),
                        bytes,
                    }) {
                        Ok(()) => sent += 1,
                        Err(error) if error.is::<Busy>() => {
                            busy += 1;
                            if let Some(release) = release_reader.take() {
                                release.send(()).unwrap();
                            }
                            break;
                        }
                        Err(error) => panic!("enqueue failed: {error}"),
                    }
                }
                if sent == COUNT && received == COUNT {
                    break;
                }
                // Retain the unsent action while still draining inbound data.
                // Capacity notification is only a test wake; production's IO
                // owner keeps the command in its existing bounded retry queue.
                let writable = io.writer_ready();
                tokio::select! {
                    event=io.event(), if received < COUNT => {
                        let Event::Reply(reply) = event else {panic!("transport disconnected before the burst completed")};
                        let GuiReply::Error {op, reason} = *reply else {panic!("reply kind changed")};
                        assert_eq!(op, bbt_mux::Ulid::from(received as u128 + 1));
                        assert!(reason.starts_with(&format!("reply-{received}:")));
                        received += 1;
                    }
                    ready=writable, if sent < COUNT => {ready.unwrap();}
                }
            }
            peer.await.unwrap();
        }
        assert!(busy > 0, "fixture did not fill the bounded writer queue");
        println!(
            "full-duplex: {sent} inputs / {received} replies, ordered; Busy {busy}; no write deadline; elapsed {:?}",
            started.elapsed()
        );
    }

    // keeps: spec c1-live-seats §2a (bounded GUI transport)
    #[tokio::test(start_paused = true)]
    async fn startup_write_deadline_is_two_seconds_of_controlled_time() {
        use std::future::{Future, poll_fn};
        use std::task::Poll;

        let (mut writer, _peer) = tokio::io::duplex(1);
        writer.write_all(b"x").await.unwrap();
        let started = tokio::time::Instant::now();
        let write = write_frame(&mut writer, b"blocked");
        tokio::pin!(write);
        // Poll once to arm the real product timeout against the paused clock.
        assert!(
            poll_fn(|cx| Poll::Ready(write.as_mut().poll(cx)))
                .await
                .is_pending()
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(
            poll_fn(|cx| Poll::Ready(write.as_mut().poll(cx)))
                .await
                .is_pending()
        );
        let error = tokio::time::timeout(Duration::from_millis(1100), write)
            .await
            .expect("product writer exceeded its controlled two-second deadline")
            .unwrap_err();
        assert!(error.is::<tokio::time::error::Elapsed>());
        // Tokio's timer wheel has millisecond granularity. This bounds virtual
        // time only; scheduler wall time is not part of the assertion.
        let elapsed = tokio::time::Instant::now() - started;
        assert!(
            (Duration::from_secs(2)..=Duration::from_millis(2002)).contains(&elapsed),
            "unexpected controlled deadline: {elapsed:?}"
        );
    }

    // keeps: spec c1-live-seats §2a (bounded GUI transport)
    #[tokio::test]
    async fn writer_task_death_is_disconnected_even_while_the_reader_stays_connected() {
        let (stream, _peer) = UnixStream::pair().unwrap();
        let mut io = GuiIo::new(stream, [18; 32]);
        io.writer_task.abort();
        // Notification determines success; this is only the policy's hang guard.
        let event = tokio::time::timeout(Duration::from_secs(30), io.event())
            .await
            .expect("writer death did not notify the IO owner");
        let Event::Disconnected(reason) = event else {
            panic!("writer death must disconnect the public transport");
        };
        assert!(!reason.is_empty(), "disconnection must explain itself");
        assert!(io.try_send(GuiAction::ListSeats).is_err());
    }

    // keeps: spec c1-live-seats §2a (bounded GUI transport)
    #[tokio::test]
    async fn oversized_request_is_rejected_before_enqueue_without_stopping_the_writer() {
        let (stream, peer) = UnixStream::pair().unwrap();
        let io = GuiIo::new(stream, [19; 32]);
        let error = io
            .try_send(GuiAction::Input {
                seat: SeatId::from_u128(7),
                generation: 7,
                id: bbt_mux::Ulid::new(),
                bytes: vec![255; 300_000],
            })
            .unwrap_err();
        assert!(error.to_string().contains("1 MiB"));
        let mut reader = BufReader::new(peer);
        for _ in 0..2 {
            io.try_send(GuiAction::ListSeats).unwrap();
            let line = read_line(&mut reader).await.unwrap().unwrap();
            let request: GuiRequest = serde_json::from_slice(&line).unwrap();
            assert!(matches!(request.action, GuiAction::ListSeats));
        }
    }
}
