// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use bboxy450_cef::cdp::{Client, Incoming};
use bbt_proto::gui::{BrowserInput, BrowserPane, browser_url};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    runtime::Handle,
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot},
    time::{Instant, timeout, timeout_at},
};
use ulid::Ulid;

use crate::{
    logic::{Command as LogicCommand, LogicClient, RootBinding},
    mcp::{self, Call, SeatActor},
    store::Result,
};

type Reply = oneshot::Sender<Result<Value>>;

const CALL_MS: u64 = 8_000;
const STOP_MS: u64 = 800;
const FRAME_BYTES: usize = 24 * 1024 * 1024;
const EVENT_BYTES: usize = 96 * 1024;
const EVENTS: usize = 128;
const READY: &str = "BBoxy.browserReady";

#[derive(Default)]
pub(in crate::logic) struct Sessions {
    hosts: BTreeMap<Ulid, SharedHost>,
    slots: BTreeMap<Ulid, Slot>,
    panes: BTreeMap<Ulid, BrowserPane>,
}

struct Slot {
    swarm: Ulid,
    generation: u64,
    host: Ulid,
    commands: mpsc::Sender<Work>,
    inputs: mpsc::Sender<BrowserInput>,
    stop: Option<oneshot::Sender<Option<Close>>>,
    busy: Arc<Semaphore>,
    task: tokio::task::JoinHandle<()>,
}

struct Close {
    op: Ulid,
    reply: Reply,
}

pub(in crate::logic) struct Capture {
    pub actor: SeatActor,
    pub binding: RootBinding,
    pub call: Call,
    pub png: Vec<u8>,
    pub reply: Reply,
}

pub(super) struct Submission {
    pub actor: SeatActor,
    pub call: Call,
    pub action: Action,
    pub binding: Option<RootBinding>,
    pub reply: Reply,
}

struct Work {
    request: Submission,
    pane: Option<Ulid>,
    _turn: OwnedSemaphorePermit,
}

pub(super) enum Action {
    Open(Open, bool),
    Cdp(Cdp),
    Screenshot(Screenshot),
    Close(Option<Ulid>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Open {
    url: String,
    pane: Option<Ulid>,
    split: Option<bbt_proto::seat_state::Side>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cdp {
    method: String,
    params: Option<serde_json::Map<String, Value>>,
    timeout_ms: Option<u64>,
    pane: Option<Ulid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Screenshot {
    #[serde(default)]
    full_page: bool,
    pane: Option<Ulid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PaneSelector {
    pane: Option<Ulid>,
}

impl Action {
    pub(super) fn pane(&self) -> Option<Ulid> {
        match self {
            Self::Open(open, _) => open.pane,
            Self::Cdp(cdp) => cdp.pane,
            Self::Screenshot(capture) => capture.pane,
            Self::Close(pane) => *pane,
        }
    }

    pub(super) fn parse(call: &Call) -> std::result::Result<Self, String> {
        use mcp::tools::parse;
        match call.tool.as_str() {
            "browser_open" | "browser_pane" | "browser_window_open" => {
                let open: Open = parse(&call.args)?;
                browser_url(&open.url)?;
                let placement = call.tool != "browser_open";
                if placement && open.pane.is_some() || !placement && open.split.is_some() {
                    return Err("browser_pane accepts split, browser_open accepts pane".into());
                }
                Ok(Self::Open(open, placement))
            }
            "browser_cdp" => {
                let mut cdp: Cdp = parse(&call.args)?;
                match cdp.method.as_str() {
                    "Page.bringToFront" => {
                        cdp.method = "Emulation.setFocusEmulationEnabled".into();
                        cdp.params = Some(serde_json::Map::from_iter([(
                            "enabled".into(),
                            json!(true),
                        )]));
                    }
                    "Target.activateTarget" => {
                        return Err("target activation is reserved for the operator".into());
                    }
                    "Target.createTarget" => {
                        let params = cdp.params.get_or_insert_with(Default::default);
                        params.insert("background".into(), json!(true));
                        params.insert("focus".into(), json!(false));
                    }
                    _ => {}
                }
                if cdp.method.is_empty()
                    || cdp.method.len() > 128
                    || !cdp
                        .method
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.')
                    || !matches!(cdp.timeout_ms, None | Some(1..=CALL_MS))
                {
                    return Err("invalid CDP method or timeout_ms (1..8000)".into());
                }
                Ok(Self::Cdp(cdp))
            }
            "browser_screenshot" => parse(&call.args).map(Self::Screenshot),
            "browser_close" => {
                parse::<PaneSelector>(&call.args).map(|selector| Self::Close(selector.pane))
            }
            _ => unreachable!(),
        }
    }
}

impl Sessions {
    pub(super) fn call(
        &mut self,
        handle: &Handle,
        logic: &LogicClient,
        profile_root: &Path,
        request: Submission,
    ) {
        let seat = request.actor.seat_id;
        self.forget_retired(logic, seat, None);
        let generation = request.actor.process_generation;
        let op = request.call.op_id;

        if matches!(request.action, Action::Close(_))
            && self
                .panes
                .get(&seat)
                .is_some_and(|pane| pane.generation == generation)
        {
            self.panes.remove(&seat);
            self.publish(logic);
        }
        if let Some(slot) = self.slots.get_mut(&seat) {
            if slot.swarm != request.actor.swarm_id {
                slot.stop.take();
                let _ = request.reply.send(Ok(mcp::error(
                    op,
                    "browser_closing",
                    "previous swarm tab is closing",
                )));
                return;
            }
            if let Action::Close(_) = request.action
                && slot.generation == generation
                && let Some(stop) = slot.stop.take()
            {
                if let Err(Some(close)) = stop.send(Some(Close {
                    op,
                    reply: request.reply,
                })) {
                    let _ = close
                        .reply
                        .send(Ok(mcp::success(op, json!({"closed": false}))));
                }
                return;
            }
            if slot.generation != generation || slot.stop.is_none() {
                let _ = request.reply.send(Ok(mcp::error(
                    op,
                    "browser_closing",
                    "previous browser is closing",
                )));
                return;
            }
        } else if matches!(request.action, Action::Open(..)) {
            let host = Ulid::new();
            let (commands, receive) = mpsc::channel(1);
            let (inputs, input) = mpsc::channel(64);
            let (stop, stopped) = oneshot::channel();
            let task = handle.spawn(run(
                logic.clone(),
                (
                    profile_root
                        .join("browsers")
                        .join(request.actor.swarm_id.to_string()),
                    self.hosts
                        .entry(request.actor.swarm_id)
                        .or_default()
                        .clone(),
                ),
                (seat, host),
                receive,
                input,
                stopped,
            ));
            self.slots.insert(
                seat,
                Slot {
                    swarm: request.actor.swarm_id,
                    generation,
                    host,
                    commands,
                    inputs,
                    stop: Some(stop),
                    busy: Arc::new(Semaphore::new(1)),
                    task,
                },
            );
        } else {
            let result = if matches!(request.action, Action::Close(_)) {
                mcp::success(op, json!({"closed": false}))
            } else {
                mcp::error(op, "browser_absent", "call browser_open first")
            };
            let _ = request.reply.send(Ok(result));
            return;
        }
        let slot = &self.slots[&seat];
        let Ok(turn) = slot.busy.clone().try_acquire_owned() else {
            let _ = request.reply.send(Ok(mcp::error(
                op,
                "browser_busy",
                "this seat already has a browser request in flight",
            )));
            return;
        };
        let host = slot.host;
        let pane = if let Action::Open(open, _) = &request.action {
            let pane = self.panes.entry(seat).or_insert_with(|| BrowserPane {
                id: Ulid::new(),
                seat,
                generation,
                swarm: request.actor.swarm_id,
                url: open.url.clone(),
                reveal: Ulid::nil(),
                split: open.split,
                host: Some(host),
            });
            // Only a window request may change the operator's active tab.
            if request.call.tool == "browser_window_open" {
                pane.reveal = op;
            }
            Some(pane.id)
        } else {
            None
        };
        if let Some(pane) = self.panes.get_mut(&seat) {
            pane.host = Some(host);
        }
        if let Err(error) = slot.commands.try_send(Work {
            request,
            pane,
            _turn: turn,
        }) {
            let _ = error.into_inner().request.reply.send(Ok(mcp::error(
                op,
                "browser_disconnected",
                "browser stopped; call browser_open again",
            )));
            self.forget_retired(logic, seat, Some(host));
        }
        self.publish(logic);
    }

    fn publish(&self, logic: &LogicClient) {
        logic.browser_panes.send_if_modified(|old| {
            if old.iter().eq(self.panes.values()) {
                return false;
            }
            *old = self.panes.values().cloned().collect();
            true
        });
    }

    pub(in crate::logic) fn pane(&self, id: Ulid) -> Option<&BrowserPane> {
        self.panes.values().find(|pane| pane.id == id)
    }

    pub(in crate::logic) fn send(&self, id: Ulid, host: Ulid, input: BrowserInput) -> Result<()> {
        use crate::store::invalid;
        input.validate().map_err(invalid)?;
        let pane = self
            .pane(id)
            .ok_or_else(|| invalid("browser pane closed"))?;
        let slot = self
            .slots
            .get(&pane.seat)
            .filter(|slot| slot.host == host && slot.stop.is_some() && pane.host == Some(host))
            .ok_or_else(|| invalid("browser host changed"))?;
        slot.inputs.try_send(input).map_err(|error| {
            invalid(match error {
                mpsc::error::TrySendError::Full(_) => "browser input queue full",
                mpsc::error::TrySendError::Closed(_) => "browser host disconnected",
            })
        })
    }

    pub(in crate::logic) fn address(
        &mut self,
        logic: &LogicClient,
        seat: Ulid,
        host: Ulid,
        url: String,
    ) {
        if let Some(pane) = self.panes.get_mut(&seat)
            && pane.host == Some(host)
            && pane.url != url
        {
            pane.url = url;
            self.publish(logic);
        }
    }

    pub(in crate::logic) fn forget_retired(
        &mut self,
        logic: &LogicClient,
        seat: Ulid,
        host: Option<Ulid>,
    ) {
        let Some(slot) = self
            .slots
            .get(&seat)
            .filter(|slot| host.is_none_or(|host| slot.host == host) && slot.commands.is_closed())
        else {
            return;
        };
        if let Some(pane) = self.panes.get_mut(&seat)
            && pane.host == Some(slot.host)
        {
            pane.host = None;
        }
        self.slots.remove(&seat);
        self.publish(logic);
    }

    pub(in crate::logic) fn retire(&mut self, logic: &LogicClient, seat: Ulid, generation: u64) {
        self.forget_retired(logic, seat, None);
        if self
            .panes
            .get(&seat)
            .is_some_and(|pane| pane.generation == generation)
        {
            self.panes.remove(&seat);
            self.publish(logic);
        }
        if let Some(slot) = self.slots.get_mut(&seat)
            && slot.generation == generation
        {
            // Dropping the independent stop sender interrupts pipe IO immediately.
            slot.stop.take();
        }
    }

    pub(in crate::logic) fn begin_shutdown(&mut self) {
        for slot in self.slots.values_mut() {
            slot.stop.take();
        }
    }

    pub(in crate::logic) fn stop_all(&mut self, handle: &Handle) {
        let slots = std::mem::take(&mut self.slots);
        let jobs: Vec<_> = slots.into_values().map(|slot| slot.task).collect();
        handle.block_on(async {
            for job in jobs {
                let _ = job.await;
            }
        });
    }
}

async fn run(
    logic: LogicClient,
    profile_root: (PathBuf, SharedHost),
    owner: (Ulid, Ulid),
    mut commands: mpsc::Receiver<Work>,
    input: mpsc::Receiver<BrowserInput>,
    mut stop: oneshot::Receiver<Option<Close>>,
) {
    let mut process = None;
    let mut input = Some(input);
    let mut work = None::<Work>;
    let result = tokio::select! {
        biased;
        close = &mut stop => Ok(close.ok().flatten()),
        result = serve(&logic, &profile_root, owner, &mut commands, &mut process, &mut input, &mut work) => result.map(|()| None),
    };
    let cleanup = if let Some(process) = process {
        process.stop().await
    } else {
        Ok(())
    };
    // Close admission after retiring the tab. The
    // next open after a reported crash can immediately start a fresh child.
    commands.close();
    let retired = LogicCommand::BrowserRetired(owner.0, owner.1);
    if let Err(mpsc::error::TrySendError::Full(retired)) = logic.tx.try_send(retired) {
        // Reaping can run during Worker::stop_all, when the worker joins this
        // task. An out-of-band retry never makes cleanup wait on that worker.
        let queue = logic.tx.clone();
        tokio::spawn(async move {
            let _ = queue.send(retired).await;
        });
    }
    let (close, reason) = match result {
        Ok(close) => (
            close,
            Problem::new("browser_closed", "browser closed during the request"),
        ),
        Err(reason) => (None, reason),
    };
    if let Some(work) = work.or_else(|| commands.try_recv().ok()) {
        let _ = work
            .request
            .reply
            .send(Ok(reason.value(work.request.call.op_id)));
    }
    if let Some(close) = close {
        let result = match cleanup {
            Ok(()) => mcp::success(close.op, json!({"closed": true})),
            Err(error) => Problem::from(error).value(close.op),
        };
        let _ = close.reply.send(Ok(result));
    }
}

async fn serve(
    logic: &LogicClient,
    profile_root: &(PathBuf, SharedHost),
    owner: (Ulid, Ulid),
    commands: &mut mpsc::Receiver<Work>,
    process: &mut Option<Process>,
    inputs: &mut Option<mpsc::Receiver<BrowserInput>>,
    work: &mut Option<Work>,
) -> Flow<()> {
    loop {
        *work = match process {
            Some(process) => loop {
                tokio::select! {
                    queued = commands.recv() => break queued,
                    event = process.message() => { event?; }
                }
            },
            None => commands.recv().await,
        };
        let Some(current) = work.as_ref() else {
            return Ok(());
        };
        let limit = match &current.request.action {
            Action::Cdp(cdp) => cdp.timeout_ms.unwrap_or(CALL_MS),
            _ => CALL_MS,
        };
        let deadline = Instant::now() + Duration::from_millis(limit);
        if process.is_none() {
            let child = Process::spawn(
                profile_root,
                owner,
                logic.clone(),
                inputs.take().expect("one browser process"),
            )
            .await?;
            let _ = process.insert(child);
            process
                .as_mut()
                .expect("just started")
                .ready(deadline)
                .await?;
        }
        let process = process.as_mut().expect("started");
        let outcome = match &current.request.action {
            Action::Open(open, _) => process.open(&open.url, deadline).await.map(Output::Value),
            Action::Cdp(cdp) => process.cdp(cdp, deadline).await.map(Output::Value),
            Action::Screenshot(capture) => process
                .screenshot(capture.full_page, deadline)
                .await
                .map(Output::Png),
            Action::Close(_) => unreachable!(),
        };
        if matches!(&outcome, Err(error) if error.fatal) {
            return outcome.map(|_| ());
        }
        let Work {
            request:
                Submission {
                    actor,
                    call,
                    binding,
                    reply,
                    ..
                },
            pane,
            _turn,
        } = work.take().expect("active work");
        // Release the flight slot before returning the result.
        drop(_turn);
        match outcome {
            Ok(Output::Png(png)) => {
                let capture = Capture {
                    actor,
                    binding: binding.expect("admitted workspace"),
                    call,
                    png,
                    reply,
                };
                logic
                    .tx
                    .send(LogicCommand::BrowserCapture(Box::new(capture)))
                    .await
                    .map_err(|_| Problem::crash("logic stopped"))?;
            }
            Ok(Output::Value(mut value)) => {
                if let Some(url) = value["url"].as_str().filter(|url| url.len() <= 32 * 1024) {
                    let _ = logic.tx.try_send(LogicCommand::BrowserAddress(
                        owner.0,
                        owner.1,
                        url.into(),
                    ));
                }
                if let Some(pane) = pane {
                    value["pane"] = json!(pane);
                    value["seat"] = json!(actor.seat_id);
                }
                let _ = reply.send(Ok(bounded(call.op_id, value)));
            }
            Err(error) => {
                let _ = reply.send(Ok(error.value(call.op_id)));
            }
        }
    }
}

enum Output {
    Value(Value),
    Png(Vec<u8>),
}

type Flow<T> = std::result::Result<T, Problem>;

struct Problem {
    code: &'static str,
    message: String,
    fatal: bool,
}

impl Problem {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            fatal: false,
        }
    }

    fn crash(message: impl Into<String>) -> Self {
        Self {
            fatal: true,
            ..Self::new("browser_disconnected", message)
        }
    }

    fn timed_out() -> Self {
        Self::new("browser_timeout", "browser request timed out")
    }

    fn value(self, op: Ulid) -> Value {
        mcp::error(op, self.code, mcp::tools::clip(&self.message, 1024))
    }
}

impl From<io::Error> for Problem {
    fn from(error: io::Error) -> Self {
        Self::crash(error.to_string())
    }
}

// Chromium takes an exclusive lock on its data directory. One process owns
// the swarm, with a separate CDP stream per tab. Only attach/detach take the lock.
type SharedHost = Arc<tokio::sync::Mutex<Option<Host>>>;
type Routes = Arc<std::sync::Mutex<BTreeMap<Ulid, mpsc::Sender<Vec<u8>>>>>;

struct Host {
    child: Child,
    pid: u32,
    routes: Routes,
    input: mpsc::Sender<Vec<u8>>,
    reader: tokio::task::JoinHandle<()>,
}

struct Process {
    shared: SharedHost,
    profile: PathBuf,
    input: mpsc::Sender<Vec<u8>>,
    output: mpsc::Receiver<Vec<u8>>,
    cdp: Client,
    events: VecDeque<(usize, Value)>,
    event_bytes: usize,
    dropped: u64,
    owner: (Ulid, Ulid),
    inputs: mpsc::Receiver<BrowserInput>,
    logic: LogicClient,
}

fn tagged(tab: Ulid, bytes: &[u8]) -> Vec<u8> {
    let mut line = format!("{tab} ").into_bytes();
    line.extend_from_slice(bytes);
    line.push(b'\n');
    line
}

impl Host {
    fn start(root: &Path) -> Flow<Self> {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(root)?;
        let profile = root.canonicalize()?;
        let executable = std::env::current_exe()?;
        if !executable.parent().is_some_and(|directory| {
            directory.join("../Frameworks/Chromium Embedded Framework.framework/Chromium Embedded Framework").is_file()
        }) {
            return Err(Problem::new("browser_unavailable", "install a macOS app bundle built with BROWSER=1"));
        }
        let log = std::fs::File::create(profile.join("host.log"))?;
        // Choose the same engine on every launch, including a CDP-first login.
        let video = executable.with_file_name("bboxy450-browser-video");
        let use_video = !(cfg!(debug_assertions) && std::env::var_os("BBOXY_TEST_CEF").is_some())
            && video.is_file()
            && Path::new("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome").is_file();
        let mut command = Command::new(if use_video { video } else { executable });
        command
            .arg("browser-host")
            .arg(&profile)
            .env_clear()
            .env("HOME", &profile)
            .env("PATH", "/usr/bin:/bin")
            .current_dir(&profile)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log)
            .process_group(0)
            .kill_on_drop(true);
        let mut child = bbt_rt::qos::with_default_qos(|| command.spawn())?;
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let (input, mut writes) = mpsc::channel::<Vec<u8>>(128);
        tokio::spawn(async move {
            while let Some(line) = writes.recv().await {
                if line.is_empty() || stdin.write_all(&line).await.is_err() {
                    break;
                }
            }
        });
        let routes = Routes::default();
        let tabs = routes.clone();
        let reader = tokio::spawn(async move {
            loop {
                let mut line = Vec::new();
                let mut limited =
                    tokio::io::AsyncReadExt::take(&mut stdout, (FRAME_BYTES + 28) as u64);
                if !matches!(limited.read_until(b'\n', &mut line).await, Ok(28..))
                    || line.last() != Some(&b'\n')
                    || line[26] != b' '
                {
                    break;
                }
                let Some(id) = std::str::from_utf8(&line[..26])
                    .ok()
                    .and_then(|id| id.parse::<Ulid>().ok())
                else {
                    break;
                };
                let mut tabs = tabs.lock().unwrap();
                if let Some(tx) = tabs.get(&id)
                    && tx.try_send(line).is_err()
                {
                    tabs.remove(&id);
                }
            }
            tabs.lock().unwrap().clear();
        });
        Ok(Self {
            pid: child.id().unwrap(),
            child,
            input,
            routes,
            reader,
        })
    }

    async fn stop(mut self) -> io::Result<()> {
        let _ = self.input.try_send(Vec::new());
        // Chromium helpers exit on browser shutdown. A hung host and any
        // remaining helpers are in the isolated process group we created.
        let stopped = timeout(Duration::from_millis(STOP_MS), self.child.wait()).await;
        if !matches!(stopped, Ok(Ok(status)) if status.success()) {
            // SAFETY: process_group(0) assigned this host and its helpers an owned group.
            unsafe {
                libc::kill(-(self.pid as i32), libc::SIGKILL);
            }
            let _ = self.child.wait().await?;
        }
        self.reader.abort();
        Ok(())
    }
}

impl Process {
    async fn spawn(
        (profile, shared): &(PathBuf, SharedHost),
        owner: (Ulid, Ulid),
        logic: LogicClient,
        inputs: mpsc::Receiver<BrowserInput>,
    ) -> Flow<Self> {
        let mut slot = shared.lock().await;
        if slot.as_ref().is_some_and(|h| h.reader.is_finished()) {
            slot.take().unwrap().stop().await?;
        }
        if slot.is_none() {
            *slot = Some(Host::start(profile)?);
        }
        let host = slot.as_ref().unwrap();
        let (tx, output) = mpsc::channel(32);
        {
            let mut tabs = host.routes.lock().unwrap();
            host.input
                .try_send(tagged(owner.1, b"open"))
                .map_err(|_| Problem::crash("browser unavailable"))?;
            tabs.insert(owner.1, tx);
        }
        Ok(Self {
            shared: shared.clone(),
            profile: profile.clone(),
            input: host.input.clone(),
            output,
            cdp: Client::new(),
            events: VecDeque::new(),
            event_bytes: 0,
            dropped: 0,
            owner,
            inputs,
            logic,
        })
    }

    async fn stop(self) -> io::Result<()> {
        let mut slot = self.shared.lock().await;
        if let Some(host) = slot.as_ref()
            && host.input.same_channel(&self.input)
        {
            let empty = {
                let mut tabs = host.routes.lock().unwrap();
                tabs.remove(&self.owner.1);
                tabs.is_empty()
            };
            if empty {
                slot.take().unwrap().stop().await?;
            } else {
                let _ = host.input.try_send(tagged(self.owner.1, b"close"));
            }
        }
        Ok(())
    }

    async fn ready(&mut self, deadline: Instant) -> Flow<()> {
        loop {
            let message = timeout_at(deadline, self.message())
                .await
                .map_err(|_| Problem::crash("Chromium start timed out"))??;
            if matches!(message, Incoming::Event { method, .. } if method == READY) {
                // Page focus is independent of the operator's tab and keyboard.
                self.required(
                    "Emulation.setFocusEmulationEnabled",
                    json!({"enabled":true}),
                    deadline,
                )
                .await?;
                return Ok(());
            }
        }
    }

    async fn message(&mut self) -> Flow<Incoming> {
        let line = loop {
            tokio::select! {
                line=self.output.recv()=> break line.ok_or_else(||disconnected(&self.profile,None))?,
                Some(input)=self.inputs.recv()=>{
                    let data=serde_json::to_vec(&json!({"pane":input})).map_err(|e| Problem::crash(e.to_string()))?;
                    if data.len()<128*1024 {self.send(&data)?;}
                }
            }
        };
        let bytes = line.len() - 27;
        let incoming = self.cdp.receive(&line[27..]);
        let incoming =
            incoming.map_err(|_| Problem::crash("Chromium sent an invalid CDP frame"))?;
        if let Incoming::Event { method, params, .. } = &incoming
            && method == "BBoxy.address"
        {
            if let Some(url) = params["url"].as_str().filter(|url| url.len() <= 32 * 1024) {
                let (seat, host) = self.owner;
                let _ =
                    self.logic
                        .tx
                        .try_send(LogicCommand::BrowserAddress(seat, host, url.into()));
            }
        } else if let Incoming::Event {
            method,
            params,
            session,
        } = &incoming
            && method != READY
        {
            if bytes > EVENT_BYTES {
                self.dropped += 1;
            } else {
                while self.events.len() == EVENTS || self.event_bytes + bytes > EVENT_BYTES {
                    let (bytes, _) = self.events.pop_front().expect("buffer exceeded");
                    self.event_bytes -= bytes;
                    self.dropped += 1;
                }
                self.event_bytes += bytes;
                self.events.push_back((
                    bytes,
                    json!({"method":method,"params":params,"sessionId":session}),
                ));
            }
        }
        Ok(incoming)
    }

    fn send(&self, data: &[u8]) -> Flow<()> {
        self.input
            .try_send(tagged(self.owner.1, data))
            .map_err(|_| Problem::crash("browser pipe unavailable"))
    }

    async fn command(
        &mut self,
        method: &str,
        params: Value,
        deadline: Instant,
    ) -> Flow<std::result::Result<Value, bboxy450_cef::cdp::Error>> {
        let request = self.cdp.request(method, params, None);
        self.send(&request.bytes)?;
        loop {
            match timeout_at(deadline, self.message()).await {
                Err(_) => {
                    self.cdp.cancel(request.id);
                    return Err(Problem::timed_out());
                }
                Ok(Ok(Incoming::Reply { id, outcome, .. })) if id == request.id => {
                    return Ok(outcome);
                }
                Ok(Ok(_)) => {}
                Ok(Err(error)) => return Err(error),
            }
        }
    }

    async fn required(&mut self, method: &str, params: Value, deadline: Instant) -> Flow<Value> {
        self.command(method, params, deadline)
            .await?
            .map_err(|error| Problem::new("cdp_error", format!("{method}: {}", error.message)))
    }

    async fn open(&mut self, url: &str, deadline: Instant) -> Flow<Value> {
        self.required("Page.enable", json!({}), deadline).await?;
        self.required(
            "Page.setLifecycleEventsEnabled",
            json!({"enabled":true}),
            deadline,
        )
        .await?;
        let navigation = self
            .required("Page.navigate", json!({"url":url}), deadline)
            .await?;
        if let Some(error) = navigation["errorText"].as_str() {
            return Err(Problem::new("browser_navigation_failed", error));
        }
        if navigation["isDownload"] == true {
            return Err(Problem::new(
                "browser_navigation_failed",
                "navigation returned a download",
            ));
        }
        if let Some(loader) = navigation["loaderId"].as_str() {
            let loaded = |method: &str, params: &Value| {
                method == "Page.lifecycleEvent"
                    && params["name"] == "load"
                    && params["loaderId"] == loader
                    && params["frameId"] == navigation["frameId"]
            };
            if !self.events.iter().any(|(_, event)| {
                loaded(
                    event["method"].as_str().unwrap_or_default(),
                    &event["params"],
                )
            }) {
                loop {
                    let message = timeout_at(deadline, self.message())
                        .await
                        .map_err(|_| Problem::timed_out())??;
                    if matches!(message, Incoming::Event { method, params, .. } if loaded(&method, &params))
                    {
                        break;
                    }
                }
            }
        }
        let result = self.required("Runtime.evaluate", json!({
            "expression":"({url:location.href,title:document.title,http_status:['http:','https:'].includes(location.protocol) ? (performance.getEntriesByType('navigation')[0]?.responseStatus || null) : null})",
            "returnByValue":true
        }), deadline).await?;
        let value = &result["result"]["value"];
        if !value.is_object() {
            return Err(Problem::new(
                "browser_navigation_failed",
                "page metadata unavailable",
            ));
        }
        Ok(value.clone())
    }

    async fn cdp(&mut self, call: &Cdp, deadline: Instant) -> Flow<Value> {
        let result = self
            .command(
                &call.method,
                json!(call.params.clone().unwrap_or_default()),
                deadline,
            )
            .await;
        if result.as_ref().is_err_and(|error| error.fatal) {
            return result.map(|_| Value::Null);
        }
        let events: Vec<_> = self.events.drain(..).map(|(_, event)| event).collect();
        let dropped = std::mem::take(&mut self.dropped);
        self.event_bytes = 0;
        let mut response = json!({"events":events,"events_dropped":dropped});
        match result {
            Ok(Ok(result)) => response["result"] = result,
            Ok(Err(error)) => {
                response["error"] =
                    json!({"code":"cdp_error","cdp_code":error.code,"message":error.message})
            }
            Err(error) => response["error"] = json!({"code":error.code,"message":error.message}),
        }
        Ok(response)
    }

    async fn screenshot(&mut self, full_page: bool, deadline: Instant) -> Flow<Vec<u8>> {
        let mut params = json!({"format":"png","fromSurface":true});
        if full_page {
            let metrics = self
                .required("Page.getLayoutMetrics", json!({}), deadline)
                .await?;
            let size = &metrics["cssContentSize"];
            let width = size["width"].as_f64().unwrap_or(0.0).ceil();
            let height = size["height"].as_f64().unwrap_or(0.0).ceil();
            if !(1.0..=8192.0).contains(&width)
                || !(1.0..=8192.0).contains(&height)
                || width * height > mcp::artifacts::staging::MAX_IMAGE_PIXELS as f64
            {
                return Err(Problem::new(
                    "browser_image_limit",
                    "full page exceeds the screenshot dimension or pixel limit",
                ));
            }
            params["captureBeyondViewport"] = json!(true);
            params["clip"] = json!({"x":0,"y":0,"width":width,"height":height,"scale":1});
        }
        let result = self
            .required("Page.captureScreenshot", params, deadline)
            .await?;
        let png = result["data"]
            .as_str()
            .and_then(|data| STANDARD.decode(data).ok())
            .filter(|png| png.len() <= crate::provenance::stored::MAX_FILE)
            .ok_or_else(|| {
                Problem::new(
                    "browser_image_limit",
                    "Chromium did not return an in-budget PNG",
                )
            })?;
        Ok(png)
    }
}

fn disconnected(profile: &Path, status: Option<std::process::ExitStatus>) -> Problem {
    // Read at most the final 700 bytes, even if Chromium kept a long debug log.
    let detail = (|| -> io::Result<_> {
        let mut file = std::fs::File::open(profile.join("host.log"))?;
        let size = file.metadata()?.len();
        file.seek(SeekFrom::Start(size.saturating_sub(700)))?;
        let mut tail = Vec::new();
        file.take(700).read_to_end(&mut tail)?;
        Ok(String::from_utf8_lossy(&tail).trim().to_owned())
    })()
    .unwrap_or_default();
    let status = status.map_or_else(String::new, |status| format!(" ({status})"));
    Problem::crash(format!(
        "Chromium exited{status}; call browser_open again. {detail}"
    ))
}

fn bounded(op: Ulid, mut data: Value) -> Value {
    let failed = data.get("error").is_some();
    if let Some(message) = data["error"]["message"].as_str() {
        data["error"]["message"] = mcp::tools::clip(message, 1024).into();
    }
    if failed {
        data["status"] = json!("rejected");
    }
    let wrap = |data: &Value| {
        let mut result = mcp::success(op, data.clone());
        result["isError"] = json!(failed);
        result
    };
    let result = wrap(&data);
    if serde_json::to_vec(&result).is_ok_and(|bytes| bytes.len() <= mcp::read_pages::BUDGET) {
        return result;
    }
    let note = "browser result exceeded the MCP result budget";
    if let Some(events) = data.get_mut("events").and_then(Value::as_array_mut) {
        let pruned = events.len() as u64;
        events.clear();
        data["events_dropped"] = json!(data["events_dropped"].as_u64().unwrap_or(0) + pruned);
        data["cut"] = json!(note);
        let result = wrap(&data);
        if serde_json::to_vec(&result).is_ok_and(|bytes| bytes.len() <= mcp::read_pages::BUDGET) {
            return result;
        }
        data["result"] = Value::Null;
        wrap(&data)
    } else {
        mcp::success(
            op,
            json!({"url":null,"title":null,"http_status":data["http_status"],"cut":note}),
        )
    }
}
