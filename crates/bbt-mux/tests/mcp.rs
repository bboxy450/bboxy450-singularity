// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#![allow(clippy::disallowed_methods)] // Controlled blocking IO/process fixtures.

use crate::common;
use bbt_mux::messaging::wire::EnvelopeExt;
#[cfg(feature = "artifact-image")]
#[path = "mcp/artifacts.rs"]
mod artifacts;
#[path = "mcp/den_records.rs"]
mod den_records;
#[path = "mcp/harness_status.rs"]
mod harness_status;
#[path = "mcp/knowledge_types.rs"]
mod knowledge_types_tests;
#[path = "mcp/launch.rs"]
mod launch_tests;
#[path = "mcp/live_catalogue.rs"]
mod live_catalogue_tests;
#[path = "mcp/oracle_hints.rs"]
mod oracle_hint_tests;
#[path = "mcp/python_execution.rs"]
mod python_execution_tests;
#[path = "common/record_supervisor.rs"]
mod record_supervisor;
#[path = "mcp/workspaces.rs"]
mod workspace_tests;
use record_supervisor::RecordLink;
use std::io::{Cursor, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use bbt_mux::logic::{Logic, LogicConfig};
use bbt_mux::mcp::{
    Call,
    bridge::{Bridge, Config as BridgeConfig, read_frame},
};
use bbt_mux::registry::{Class, Registry, SeatRecord};
use bbt_mux::store::{Events, Store, events::EventLog, sqlite::SqliteStore};
use bbt_mux::{LaunchSpec, Supervisor, Ulid};
use ed25519_dalek::SigningKey;
use serde_json::{Value, json};

type NativeRuntimes = std::sync::Arc<
    std::sync::Mutex<std::collections::BTreeMap<Ulid, bbt_supervisor::protocol::CompanionInfo>>,
>;

struct Fixture {
    runtime: tokio::runtime::Runtime,
    logic: Option<Logic>,
    supervisor: Option<Supervisor>,
    record_link: Option<RecordLink>,
    config: LogicConfig,
    own: SeatRecord,
    peer: SeatRecord,
    oracle: SeatRecord,
    outside: SeatRecord,
    task: Ulid,
    foreign_task: Ulid,
    input_attempts: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pty_bytes: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    history_gap: std::sync::Arc<std::sync::atomic::AtomicBool>,
    native_runtime: NativeRuntimes,
    _temp: tempfile::TempDir,
}
impl Fixture {
    fn new() -> Self {
        Self::open(false, false)
    }
    fn real() -> Self {
        Self::open(true, false)
    }
    fn with_lost_input_receipt(lose: bool) -> Self {
        Self::open(true, lose)
    }
    fn open(real: bool, lose: bool) -> Self {
        Self::open_seeded(real, lose, |_, _| {})
    }
    fn open_seeded(
        real: bool,
        lose: bool,
        seed: impl FnOnce(&std::path::Path, &SeatRecord),
    ) -> Self {
        Self::open_repository(real, lose, None, seed)
    }
    fn open_repository(
        real: bool,
        lose: bool,
        repository: Option<PathBuf>,
        seed: impl FnOnce(&std::path::Path, &SeatRecord),
    ) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let repository = repository.unwrap_or_else(|| temp.path().join("repository"));
        std::fs::create_dir_all(repository.join(".bboxy/tasks")).unwrap();
        let swarm = Ulid::new();
        let task = Ulid::new();
        let foreign_task = Ulid::new();
        let mut own = SeatRecord::new(Ulid::new(), swarm, "Own", "zsh");
        own.tasks.push(task);
        let peer = SeatRecord::new(Ulid::new(), swarm, "Peer", "zsh");
        let mut oracle = SeatRecord::new(Ulid::new(), swarm, "Oracle", "zsh");
        oracle.role.name = "oracle".into();
        oracle.role.class = Class::Oracle;
        let outside = SeatRecord::new(Ulid::new(), Ulid::new(), "Outside", "zsh");
        for (number, (id, seat, title)) in [
            (task, own.id, "Own fixture task"),
            (foreign_task, outside.id, "Foreign fixture task"),
        ]
        .into_iter()
        .enumerate()
        {
            let number = number + 1;
            std::fs::write(repository.join(format!(".bboxy/tasks/{id}.md")),format!("---\nid: {id}\ntype: task\nnumber: {number}\ntitle: {title}\nstatus: running\nassignee: {seat}\nverify: 'true'\n---\nSynthetic fixture brief only.\n")).unwrap();
        }
        seed(&repository, &own);
        let config = LogicConfig {
            run_dir: temp.path().join("run"),
            repository,
            ring: Default::default(),
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let supervisor =
            real.then(|| Supervisor::start(common::capture_config(temp.path())).unwrap());
        let record_link = (!real).then(RecordLink::default);
        let input_attempts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let pty_bytes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let history_gap = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let native_runtime =
            std::sync::Arc::new(std::sync::Mutex::new(std::collections::BTreeMap::new()));
        let logic = Logic::start(
            LostInputReceipt {
                client: match &record_link {
                    Some(link) => Connection::Records(link.clone()),
                    None => Connection::Real(supervisor.as_ref().unwrap().connect().unwrap()),
                },
                lose,
                attempts: input_attempts.clone(),
                pty_bytes: pty_bytes.clone(),
                history_gap: history_gap.clone(),
                native_runtime: native_runtime.clone(),
            },
            config.clone(),
            key(),
            runtime.handle(),
        )
        .unwrap();
        for record in [&own, &peer, &oracle, &outside] {
            let mut spec = LaunchSpec::new("/bin/zsh", temp.path());
            spec.seat = record.id;
            spec.generation = record.generation;
            spec.args = vec![
                "-f".into(),
                "-c".into(),
                "while IFS= read -r line; do :; done".into(),
            ];
            runtime
                .block_on(logic.client.spawn(record.clone(), spec))
                .unwrap();
        }
        Self {
            runtime,
            logic: Some(logic),
            supervisor,
            record_link,
            config,
            own,
            peer,
            oracle,
            outside,
            task,
            foreign_task,
            input_attempts,
            pty_bytes,
            history_gap,
            native_runtime,
            _temp: temp,
        }
    }
    fn connection(&self) -> Connection {
        match &self.record_link {
            Some(link) => Connection::Records(link.clone()),
            None => Connection::Real(self.supervisor.as_ref().unwrap().connect().unwrap()),
        }
    }
    fn client(&self) -> &bbt_mux::logic::LogicClient {
        &self.logic.as_ref().unwrap().client
    }
    fn bridge(&self, seat: Ulid) -> Bridge {
        let info = self.runtime.block_on(self.client().endpoint(seat)).unwrap();
        Bridge::new(BridgeConfig {
            socket: info.path,
            seat,
            generation: info.generation,
            capability: info.capability,
        })
    }
    fn call(&self, seat: Ulid, op_id: Ulid, tool: &str, args: Value) -> Value {
        let call = Call {
            op_id,
            tool: tool.into(),
            args,
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let value = self
                .runtime
                .block_on(self.client().control_call(seat, 1, call.clone()))
                .unwrap();
            if value["structuredContent"]["error"]["code"] != "workspace_pending"
                && value["structuredContent"]["tasks"]["availability"] != "workspace_pending"
            {
                return value;
            }
            assert!(
                Instant::now() < deadline,
                "workspace never settled: {value}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn registry(&self) -> Registry {
        Registry::new(SqliteStore::open(&self.config.run_dir.join("account")).unwrap())
    }
    fn mutate(&self, seat: Ulid, op_id: Ulid, tool: &str, args: Value) -> Value {
        self.mutate_at("mutation", seat, op_id, tool, args)
    }
    fn mutate_at(
        &self,
        phase: &str,
        seat: Ulid,
        op_id: Ulid,
        tool: &str,
        mut args: Value,
    ) -> Value {
        let started = Instant::now();
        if tool == "task_import" {
            eprintln!("import call started: tool={tool}, phase={phase}, op={op_id}");
        }
        args["op_id"] = json!(op_id);
        let mut bridge = self.bridge(seat);
        initialize(&mut bridge);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let reply = rpc(
                &mut bridge,
                2,
                "tools/call",
                json!({"name":tool,"arguments":args}),
            );
            if reply.get("error").is_some() {
                // Inspect this exact operation without calling it again. Opening the
                // existing private database read-only cannot create/admit an effect.
                let retained = self.original_operation(seat, op_id);
                panic!(
                    "MCP mutation failed: tool={tool}, phase={phase}, op={op_id}, elapsed_ms={}, original_reply={reply}, read_only_original_operation={retained}",
                    started.elapsed().as_millis()
                );
            }
            let value = reply["result"].clone();
            if value["structuredContent"]["error"]["code"] != "workspace_pending" {
                if tool == "task_import" {
                    eprintln!(
                        "import call: tool={tool}, phase={phase}, op={op_id}, elapsed_ms={}, status={}, error_code={}",
                        started.elapsed().as_millis(),
                        value["structuredContent"]["status"],
                        value["structuredContent"]["error"]["code"]
                    );
                }
                return value;
            }
            assert!(
                Instant::now() < deadline,
                "workspace never settled: {value}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn original_operation(&self, seat: Ulid, op_id: Ulid) -> Value {
        let journal = self
            .config
            .run_dir
            .join(format!("seat-{seat}/object.sqlite"));
        rusqlite::Connection::open_with_flags(&journal, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .and_then(|db| {
                db.query_row(
                    "SELECT value FROM kv WHERE key=?1",
                    [format!("control/op/{op_id}")],
                    |row| row.get::<_, Vec<u8>>(0),
                )
            })
            .map(|bytes| {
                let entry: Value = serde_json::from_slice(&bytes).unwrap();
                json!({"tool":entry["tool"],"status":entry["result"]["structuredContent"]["status"],
                    "error_code":entry["result"]["structuredContent"]["error"]["code"],
                    "source_records":entry["result"]["structuredContent"]["source_records"]})
            })
            .unwrap_or_else(|error| json!({"read_only_query":format!("{error:?}")}))
    }
    fn audits(&self, seat: Ulid, count: usize) -> Vec<bbt_mux::store::events::Envelope> {
        let until = Instant::now() + Duration::from_secs(120);
        loop {
            let log = EventLog::open(&self.config.run_dir.join(format!("seat-{seat}"))).unwrap();
            let events: Vec<_> = log
                .after(0, 128)
                .unwrap()
                .into_iter()
                .filter(|event| event.event.subject == format!("seat/{seat}/control"))
                .collect();
            if events.len() >= count {
                return events;
            }
            assert!(Instant::now() < until, "audit not published");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn restart(&mut self) {
        self.logic.take().unwrap().shutdown().unwrap();
        self.start_logic();
    }
    fn start_logic(&mut self) {
        self.logic = Some(
            Logic::start(
                LostInputReceipt {
                    client: self.connection(),
                    lose: false,
                    attempts: self.input_attempts.clone(),
                    pty_bytes: self.pty_bytes.clone(),
                    history_gap: self.history_gap.clone(),
                    native_runtime: self.native_runtime.clone(),
                },
                self.config.clone(),
                key(),
                self.runtime.handle(),
            )
            .unwrap(),
        );
    }
}
enum Connection {
    Real(bbt_mux::Client),
    Records(RecordLink),
}
impl bbt_mux::logic::SupervisorConnection for Connection {
    fn request(&mut self, action: bbt_mux::Action) -> bbt_mux::store::Result<bbt_mux::Reply> {
        match self {
            Self::Real(client) => client.request(action),
            Self::Records(client) => client.request(action),
        }
    }
    fn receive(&mut self, timeout: Duration) -> bbt_mux::store::Result<Option<bbt_mux::Event>> {
        match self {
            Self::Real(client) => client.receive(timeout),
            Self::Records(client) => client.receive(timeout),
        }
    }
}
struct LostInputReceipt {
    client: Connection,
    lose: bool,
    attempts: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pty_bytes: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    history_gap: std::sync::Arc<std::sync::atomic::AtomicBool>,
    native_runtime: NativeRuntimes,
}
impl bbt_mux::logic::SupervisorConnection for LostInputReceipt {
    fn request(&mut self, action: bbt_mux::Action) -> bbt_mux::store::Result<bbt_mux::Reply> {
        let input = matches!(action, bbt_mux::Action::GuardedInput { .. });
        let mut result = self.client.request(action)?;
        if let bbt_mux::Reply::Input { receipt } = &result {
            self.pty_bytes
                .fetch_add(receipt.bytes_written, std::sync::atomic::Ordering::SeqCst);
        }
        // This RPC fixture hosts its native server in the test process. Supply
        // its explicit host facts at the existing fake transport boundary; real
        // companion subprocess ownership/reaping is checked in supervisor tests.
        let runtimes = self.native_runtime.lock().unwrap();
        match &mut result {
            bbt_mux::Reply::Spawned { info } => {
                info.companion = runtimes.get(&info.seat).cloned().or(info.companion.take());
            }
            bbt_mux::Reply::Seats { seats } => {
                for info in seats {
                    info.companion = runtimes.get(&info.seat).cloned().or(info.companion.take());
                }
            }
            _ => (),
        }
        drop(runtimes);

        if let bbt_mux::Reply::RingHistory { history } = &mut result
            && self
                .history_gap
                .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            history.records.clear();
            history.next = None;
            history.gap = Some(bbt_mux::ring::HistoryGap {
                requested_from: 1,
                requested_to: 10,
                retained_from: None,
                retained_to: None,
                reason: "fixture capture unavailable".into(),
            });
        }
        if input {
            self.attempts
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if std::mem::take(&mut self.lose) {
                return Err(bbt_mux::store::invalid("fixture lost the write receipt"));
            }
        }
        Ok(result)
    }
    fn receive(&mut self, timeout: Duration) -> bbt_mux::store::Result<Option<bbt_mux::Event>> {
        bbt_mux::logic::SupervisorConnection::receive(&mut self.client, timeout)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(logic) = self.logic.take() {
            let _ = logic.shutdown();
        }
        if let Some(supervisor) = self.supervisor.take() {
            let _ = supervisor.shutdown();
        }
    }
}
fn key() -> SigningKey {
    SigningKey::from_bytes(&[53; 32])
}

impl Fixture {
    fn prepare_operator(&self) -> Ulid {
        struct Provided(SigningKey);
        impl bbt_mux::identity::DeviceKeyStore for Provided {
            fn custody(&self) -> bbt_mux::identity::Custody {
                bbt_mux::identity::Custody::Memory
            }
            fn load(&self, _: Ulid) -> bbt_mux::identity::Result<Option<SigningKey>> {
                Ok(Some(self.0.clone()))
            }
            fn create(&self, _: Ulid, _: &SigningKey) -> bbt_mux::identity::Result<()> {
                Err(bbt_mux::identity::PendingReason::JournalConflict)
            }
        }
        assert!(matches!(
            bbt_mux::identity::local_dev_issuer_with_store(&self.config.run_dir, &Provided(key())),
            bbt_mux::identity::LocalIssuerOutcome::Ready(_)
        ));
        self.runtime
            .block_on(self.client().identity_status())
            .unwrap()
            .device_id
            .unwrap()
    }
    fn gui(&self, id: Ulid, action: bbt_proto::GuiAction) -> bbt_proto::GuiReply {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let reply = self.gui_once(id, action.clone());
            if !matches!(&reply,bbt_proto::GuiReply::Error{reason,..} if reason.starts_with("workspace_pending:"))
            {
                return reply;
            }
            assert!(
                Instant::now() < deadline,
                "workspace never settled: {reply:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn gui_once(&self, id: Ulid, action: bbt_proto::GuiAction) -> bbt_proto::GuiReply {
        let endpoint = self.runtime.block_on(self.client().gui_endpoint()).unwrap();
        let mut socket = UnixStream::connect(endpoint.path).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(120)))
            .unwrap();
        let mut bytes = serde_json::to_vec(&bbt_proto::GuiRequest {
            version: bbt_proto::gui::VERSION,
            capability: endpoint.capability,
            action,
        })
        .unwrap();
        bytes.push(b'\n');
        socket.write_all(&bytes).unwrap();
        let mut read = std::io::BufReader::new(socket);
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            assert!(Instant::now() < deadline, "GUI operation {id} timed out");
            let bytes = read_frame(&mut read)
                .unwrap()
                .expect("admitted GUI stays open");
            let reply: bbt_proto::GuiReply = serde_json::from_slice(&bytes).unwrap();
            let matched = match &reply {
                bbt_proto::GuiReply::Messaging { op, .. }
                | bbt_proto::GuiReply::Task { op, .. }
                | bbt_proto::GuiReply::Error { op, .. } => *op == id,
                _ => false,
            };
            if matched {
                return reply;
            }
        }
    }
    fn gui_task(&self, request: bbt_proto::messaging::TaskRequest) -> bbt_proto::GuiReply {
        let id = Ulid::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let reply = self.gui(
                id,
                bbt_proto::GuiAction::Task {
                    scope: None,
                    id,
                    request: request.clone(),
                },
            );
            if !matches!(&reply,bbt_proto::GuiReply::Error{reason,..} if reason.starts_with("workspace_pending:"))
            {
                return reply;
            }
            assert!(
                Instant::now() < deadline,
                "workspace never settled: {reply:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[test]
fn queued_attention_operator_creates_one_claimed_task_per_submission() {
    use bbt_proto::GuiReply;
    use bbt_proto::messaging::{TaskRequest, TaskResponse};
    let f = Fixture::new();
    let device = f.prepare_operator();
    let text = "Inspect this change\nPreserve the draft.";
    let request = |generation| TaskRequest::Queue {
        seat_id: f.own.id,
        generation,
        text: text.into(),
    };
    assert!(matches!(
        f.gui_task(request(f.own.generation + 1)),
        GuiReply::Error { .. }
    ));
    for _ in 0..2 {
        let response = f.gui_task(request(f.own.generation));
        let GuiReply::Task {
            op,
            response: TaskResponse::Applied,
        } = response
        else {
            panic!("queue refused: {response:?}");
        };
        let result = f.gui_task(TaskRequest::Status {
            task_path: None,
            task_id: Some(op),
        });
        let GuiReply::Task {
            response: TaskResponse::Item { item },
            ..
        } = result
        else {
            panic!("task missing: {result:?}");
        };
        assert_eq!(item.metadata["delegated_by"], format!("operator:{device}"));
        assert_eq!(item.metadata["assignee"], format!("seat:{}", f.own.id));
        assert_eq!(item.metadata["status"], "claimed");
        assert_eq!(item.metadata["queued_by_user"], true);
        assert!(item.body.contains(text));
    }
}

// keeps: decision #28
#[test]
fn gui_operator_dm_replays_once_and_tasks_share_mcp_verification() {
    use bbt_proto::messaging::{AuthorKind, Request, Response, TaskRequest, TaskResponse};
    use bbt_proto::{GuiAction, GuiReply, SwarmId};
    let mut f = Fixture::new();
    let device = f.prepare_operator();
    let id = Ulid::new();
    let mut message = bbt_mux::messaging::SendRequest::text(
        format!("seats/{}/inbox", f.own.id),
        "GUI operator fixture DM",
    );
    message.id = id;
    let action = GuiAction::Messaging {
        id,
        swarm_id: SwarmId::from_u128(f.own.swarm.0),
        request: Request::Send { message },
    };
    let first = f.gui(id, action.clone());
    let GuiReply::Messaging {
        response: Response::Stored { message },
        ..
    } = &first
    else {
        panic!("{first:?}")
    };
    assert_eq!(
        message.envelope().expect("signed fixture envelope").seat,
        Ulid::nil()
    );
    assert_eq!(
        message
            .envelope()
            .expect("signed fixture envelope")
            .process_generation,
        0
    );
    assert_eq!(
        message
            .envelope()
            .expect("signed fixture envelope")
            .role
            .name,
        "operator"
    );
    assert_eq!(
        message
            .envelope()
            .expect("signed fixture envelope")
            .role
            .class,
        Class::Oracle
    );
    assert_eq!(
        message.envelope().expect("signed fixture envelope").author,
        message.envelope().expect("signed fixture envelope").device
    );
    message
        .envelope()
        .expect("signed fixture envelope")
        .verify_signature()
        .unwrap();
    let account = SqliteStore::open(&f.config.run_dir.join("account")).unwrap();
    let local_issuer = account.get("identity/local-issuer").unwrap().unwrap();
    assert_eq!(
        message
            .envelope()
            .expect("signed fixture envelope")
            .role_grant_id,
        bbt_mux::store::digest(&local_issuer)
    );
    let local_issuer: Value = serde_json::from_slice(&local_issuer).unwrap();
    assert_eq!(
        json!(
            message
                .envelope()
                .expect("signed fixture envelope")
                .role_epoch
                .to_string()
        ),
        local_issuer["epoch"]
    );
    assert_eq!(
        serde_json::to_value(f.gui(id, action.clone())).unwrap(),
        serde_json::to_value(&first).unwrap()
    );
    f.restart();
    assert_eq!(
        serde_json::to_value(f.gui(id, action.clone())).unwrap(),
        serde_json::to_value(&first).unwrap()
    );
    let mut different = action;
    if let GuiAction::Messaging {
        request: Request::Send { message },
        ..
    } = &mut different
    {
        message.text = "reused id must not send".into();
    }
    assert!(
        matches!(f.gui(id,different), GuiReply::Error {reason,..} if reason.contains("different arguments"))
    );
    let message_count: i64 =
        SqliteStore::open(&f.config.run_dir.join(format!("swarm-{}", f.own.swarm)))
            .unwrap()
            .connection()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM msg_messages WHERE id=?1",
                [id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
    assert_eq!(message_count, 1);
    let entry: Value =
        serde_json::from_slice(&account.get(&format!("control/op/{id}")).unwrap().unwrap())
            .unwrap();
    // This fixture installs the device after Logic::start. Its already-minted
    // account-local messaging principal survives that later enrolment.
    let reference: bbt_proto::messaging::OperatorReference = serde_json::from_slice(
        &account
            .get("messaging/operator-reference")
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        reference.kind,
        bbt_proto::messaging::OperatorReferenceKind::OperatorLocal
    );
    assert_ne!(reference.id, device);
    assert_eq!(entry["actor"]["reference"], json!(reference));
    assert!(entry["actor"].get("device_id").is_none());
    assert_eq!(entry["tool"], "gui_messaging");
    let inbox = f.call(f.own.id, Ulid::new(), "message_list", json!({"limit":128}));
    assert!(!inbox["isError"].as_bool().unwrap(), "{inbox}");
    assert!(inbox.to_string().contains("GUI operator fixture DM"));
    let ack = f.mutate(f.own.id, Ulid::new(), "message_ack", json!({"message":id}));
    assert_eq!(ack["isError"], false, "{ack}");
    let receipt_op = Ulid::new();
    let receipts = f.gui(
        receipt_op,
        GuiAction::Messaging {
            id: receipt_op,
            swarm_id: SwarmId::from_u128(f.own.swarm.0),
            request: Request::Receipts {
                message: id,
                after: 0,
                limit: 128,
            },
        },
    );
    let GuiReply::Messaging {
        response: Response::Receipts { page },
        ..
    } = receipts
    else {
        panic!("{receipts:?}")
    };
    assert!(page.items.iter().any(|receipt| receipt.evidence == bbt_mux::adapters::Evidence::ApplicationAcknowledged));
    let published = Instant::now() + Duration::from_secs(120);
    let row = loop {
        let row = f
            .runtime
            .block_on(f.client().gui_message_row(f.own.swarm, id))
            .unwrap();
        let log = EventLog::open(&f.config.run_dir.join(format!("swarm-{}", f.own.swarm))).unwrap();
        let ack_published = log.after(0, 128).unwrap().iter().any(|event| {
            event.event.subject == "operator/inbox/receipt"
                && event.event.payload["message"] == json!(id)
                && event.event.payload["evidence"] == "application-acknowledged"
        });
        if row.bus.is_some() && ack_published {
            break row;
        }
        assert!(
            Instant::now() < published,
            "operator receipt or message bus position not published"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(row.author.kind, AuthorKind::OperatorLocal);
    assert_eq!(row.author.id, reference.id.to_string());
    assert_eq!(
        row.issuer_kind,
        Some(bbt_mux::messaging::wire::IssuerKind::LocalDev)
    );
    assert_eq!(row.receipts.acked, 1);
    assert_eq!(
        row.bus.as_ref().unwrap().stream,
        format!("swarm-{}", f.own.swarm)
    );
    let wrong = Ulid::new();
    let mut bad =
        bbt_mux::messaging::SendRequest::text(format!("seats/{}/inbox", f.own.id), "wrong swarm");
    bad.id = wrong;
    assert!(
        matches!(f.gui(wrong,GuiAction::Messaging {id:wrong,swarm_id:SwarmId::from_u128(f.outside.swarm.0),
        request:Request::Send {message:bad}}),GuiReply::Error {reason,..} if reason.contains("swarm mismatch"))
    );
    let wrong = Ulid::new();
    let mut bad = bbt_mux::messaging::SendRequest::text(
        format!("swarms/{}/**", f.outside.swarm),
        "wrong swarm path",
    );
    bad.id = wrong;
    bad.kind = bbt_mux::messaging::MessageKind::Decision;
    assert!(matches!(f.gui(wrong,GuiAction::Messaging {
        id:wrong,swarm_id:SwarmId::from_u128(f.own.swarm.0),request:Request::Send {message:bad}
    }),GuiReply::Error {reason,..} if reason.contains("swarm mismatch")));
    let wrong = Ulid::new();
    assert!(matches!(f.gui(wrong,GuiAction::Messaging {
        id:wrong,swarm_id:SwarmId::from_u128(f.outside.swarm.0),request:Request::Receipts {message:id,after:0,limit:128}
    }),GuiReply::Error {reason,..} if reason.contains("requested swarm")));

    assert!(matches!(
        f.gui_task(TaskRequest::Delegate {
            task_path: f.task_path(),
            seat_id: f.own.id,
            role: None
        }),
        GuiReply::Task {
            response: TaskResponse::Applied,
            ..
        }
    ));
    assert_eq!(
        f.task_document().metadata["delegated_by"],
        format!("operator:{device}")
    );
    let report = f.mutate(
        f.own.id,
        Ulid::new(),
        "task_report",
        json!({"task_path":f.task_path(),"summary":"reported without verification"}),
    );
    assert_eq!(report["isError"], false, "{report}");
    let refused = f.gui_task(TaskRequest::Accept {
        task_path: f.task_path(),
    });
    assert!(
        matches!(refused,GuiReply::Error {reason,..} if reason.contains("recorded verify_result"))
    );
    assert_eq!(f.task_document().metadata["status"], "reported");
    let report = f.report(verification("true", 0, json!([])));
    assert_eq!(report["isError"], false, "{report}");
    let accept_id = Ulid::new();
    let accept = GuiAction::Task {
        scope: None,
        id: accept_id,
        request: TaskRequest::Accept {
            task_path: f.task_path(),
        },
    };
    let accepted = f.gui(accept_id, accept.clone());
    assert!(matches!(
        accepted,
        GuiReply::Task {
            response: TaskResponse::Applied,
            ..
        }
    ));
    assert_eq!(
        serde_json::to_value(f.gui(accept_id, accept)).unwrap(),
        serde_json::to_value(accepted).unwrap()
    );
    let document = f.task_document();
    assert_eq!(document.metadata["status"], "accepted");
    assert_eq!(
        document.metadata["authorship"]["signer"],
        format!("device:{device}")
    );
    assert_eq!(document.metadata["authorship"]["kind"], "local-dev");
    let listed = f.gui_task(TaskRequest::List {
        unassigned: false,
        include_unassigned: false,
        swarm_id: Some(f.own.swarm),
        status: Some("accepted".into()),
        assignee: None,
        after: None,
        limit: Some(128),
    });
    let GuiReply::Task {
        response: TaskResponse::Items { items, .. },
        ..
    } = listed
    else {
        panic!("{listed:?}")
    };
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, f.task);
    assert_eq!(items[0].delegated_by, Some(format!("operator:{device}")));
    assert_eq!(items[0].verify.as_ref().unwrap().exit_code, 0);
    let status = f.gui_task(TaskRequest::Status {
        task_path: None,
        task_id: Some(f.task),
    });
    assert!(
        matches!(status,GuiReply::Task {response:TaskResponse::Item {item},..} if item.metadata["status"] == "accepted")
    );
    let subjects = f
        .runtime
        .block_on(f.client().gui_messaging_subjects())
        .unwrap();
    assert!(subjects.contains(&"operator/inbox/receipt".to_string()));
    assert!(subjects.contains(&format!("swarms/{}/message", f.own.swarm)));
    assert!(subjects.iter().all(|subject| !subject.contains(['*', '>'])));
}

impl Fixture {
    fn target(&self, seat: Ulid) -> Value {
        json!({"seat_id":seat,"expected_process_generation":"1"})
    }
    fn spawn_fixture(&self, kind: &str, script: &str) -> SeatRecord {
        self.spawn_native_fixture(kind, script, None)
    }
    fn spawn_native_fixture(
        &self,
        kind: &str,
        script: &str,
        runtime: Option<bbt_supervisor::protocol::CompanionInfo>,
    ) -> SeatRecord {
        let mut record = SeatRecord::new(Ulid::new(), self.own.swarm, "Controlled target", kind);
        record.harness_session_id = Some(format!("fixture-{}", record.id));
        if let Some(runtime) = runtime {
            self.native_runtime
                .lock()
                .unwrap()
                .insert(record.id, runtime);
        }
        let mut spec = LaunchSpec::new("/bin/zsh", self._temp.path());
        spec.seat = record.id;
        spec.generation = record.generation;
        spec.args = vec!["-f".into(), "-c".into(), script.into()];
        self.runtime
            .block_on(self.client().spawn(record.clone(), spec))
            .unwrap();
        record
    }
    fn screen(&self, seat: Ulid) -> String {
        let snapshot = self
            .runtime
            .block_on(self.client().snapshot(seat, 1))
            .unwrap();
        snapshot
            .screen
            .cells
            .iter()
            .map(|row| row.iter().map(|c| c.c).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn wait_screen(&self, seat: Ulid, text: &str) {
        let until = Instant::now() + Duration::from_secs(120);
        loop {
            if self.screen(seat).contains(text) {
                return;
            }
            assert!(
                Instant::now() < until,
                "missing {text:?}: {}",
                self.screen(seat)
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn wait_input_ready(&self, seat: Ulid) {
        let mut observed = None;
        let ready = self.runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(120), async {
                let mut quiet = None::<(u64, Instant)>;
                loop {
                    let status = self.client().adapter_status(seat, 1).await.unwrap();
                    let snapshot = self.client().snapshot(seat, 1).await.unwrap();
                    let prompt = status.state == bbt_mux::adapters::State::Idle
                        && status.source == "133"
                        && status.sequence == snapshot.sequence;
                    observed = Some((status, snapshot.sequence));
                    // The banner precedes OSC 133 B. Wait for that actual
                    // prompt and the guard's 50 ms settled-view condition.
                    if prompt {
                        match quiet {
                            Some((sequence, since))
                                if sequence == snapshot.sequence
                                    && since.elapsed() >= Duration::from_millis(50) =>
                            {
                                return;
                            }
                            Some((sequence, _)) if sequence == snapshot.sequence => {}
                            _ => quiet = Some((snapshot.sequence, Instant::now())),
                        }
                    } else {
                        quiet = None;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
        });
        assert!(ready.is_ok(), "input readiness not observed: {observed:?}");
    }
    fn input_args(&self, seat: Ulid, text: &str, submit: bool) -> Value {
        let mut args = self.target(seat);
        args["text"] = json!(text);
        args["submit"] = json!(submit);
        args
    }
    fn epoch(&self, seat: Ulid) -> String {
        // Resolve policy through the production authority path before reading its version.
        let _ = self.call(seat, Ulid::new(), "self_status", json!({}));
        let store = SqliteStore::open(&self.config.run_dir.join("account")).unwrap();
        let epoch: i64 = store
            .connection()
            .unwrap()
            .query_row(
                "SELECT epoch FROM msg_policies WHERE seat=?1",
                [seat.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        epoch.to_string()
    }
}

fn refused(value: Value, fragment: &str) -> Value {
    assert_eq!(value["isError"], true, "{value}");
    assert!(
        value.to_string().contains(fragment),
        "expected {fragment:?}: {value}"
    );
    value["structuredContent"].clone()
}

// keeps: spec mcp-control-plane
#[test]
fn reactive_bus_reaches_an_oracle_through_the_live_bridge() {
    let f = Fixture::new();
    let mut bridge = f.bridge(f.oracle.id);
    initialize(&mut bridge);
    let list = rpc(&mut bridge, 1, "tools/list", json!({}));
    assert!(list["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "event_wait"));
    let topic = "ext/check/build";
    let first = rpc(&mut bridge, 2, "tools/call", json!({"name":"event_wait","arguments":{"topic":topic}}));
    let cursor = data(first["result"].clone())["cursor"].as_u64().unwrap();
    let event = f.runtime.block_on(f.client().bus.publish("account",
        bbt_mux::store::events::Draft::new(format!("plugin/check/ext/{}/build", f.oracle.swarm),
            "plugin:check", json!({"private":"never in wake"})))).unwrap();
    let reply = rpc(&mut bridge, 3, "tools/call", json!({"name":"event_wait",
        "arguments":{"topic":topic,"after":cursor,"wait_ms":0}}));
    let page = data(reply["result"].clone());
    assert_eq!(page["events"][0]["id"], json!(event.event.id), "{page}");
    assert!(!page.to_string().contains("never in wake"));
    let denied = f.call(f.own.id, Ulid::new(), "event_wait", json!({"topic":topic}));
    assert_eq!(denied["structuredContent"]["error"]["code"], "forbidden", "{denied}");
}

#[test]
fn reactive_broadcast_task_is_create_once() {
    let f = Fixture::new();
    let path = format!("tasks/2026-12-27-broadcast-{}.den", Ulid::new());
    let mut args = json!({"path":path,"frontmatter":{"type":"task","title":"broadcast","verify":"true"},
        "body":"original brief"});
    let first = data(f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", args.clone()));
    args["body"] = json!("replacement brief");
    let duplicate = f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", args);
    assert_eq!(duplicate["isError"], true, "{duplicate}");
    let retained = data(knowledge_fetch(&f, f.oracle.id, &path));
    assert_eq!(retained["id"], first["record"]["id"]);
    assert!(retained["body"].as_str().unwrap().contains("original brief"));
}

#[test]
fn mcp_seat_controls_enforce_catalogue_scope_generation_and_strict_arguments() {
    let f = Fixture::new();
    let controls = [
        "seat_input_text",
        "seat_spawn",
        "seat_split",
        "seat_focus",
        "seat_close",
        "layout_read",
        "ctl",
        "seat_mute",
        "seat_unmute",
        "seat_interrupt",
    ];
    for (caller, visible) in [(f.own.id, false), (f.oracle.id, true)] {
        let catalogue = f
            .runtime
            .block_on(f.client().control_catalogue(caller, 1))
            .unwrap();
        for name in controls {
            assert_eq!(
                catalogue["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["name"] == name),
                visible
            );
        }
    }
    for tool in controls {
        refused(
            f.call(f.own.id, Ulid::new(), tool, f.target(f.peer.id)),
            "oracle-class",
        );
    }
    assert_eq!(
        f.audits(f.own.id, controls.len())
            .iter()
            .filter(|event| controls.contains(&event.event.payload["tool"].as_str().unwrap_or("")))
            .count(),
        controls.len()
    );
    for tool in ["screen_read", "history_read"] {
        assert_eq!(
            data(f.call(f.own.id, Ulid::new(), tool, f.target(f.own.id)))["seat_id"],
            json!(f.own.id)
        );
        refused(
            f.call(f.own.id, Ulid::new(), tool, f.target(f.peer.id)),
            "own seat",
        );
        refused(
            f.call(f.oracle.id, Ulid::new(), tool, f.target(f.outside.id)),
            "outside caller swarm",
        );
        let mut stale = f.target(f.peer.id);
        stale["expected_process_generation"] = json!("2");
        refused(
            f.call(f.oracle.id, Ulid::new(), tool, stale),
            "stale target process generation",
        );
        for revision in [
            json!(1),
            json!("0"),
            json!("01"),
            json!("18446744073709551616"),
        ] {
            let mut args = f.target(f.own.id);
            args["expected_process_generation"] = revision;
            refused(f.call(f.own.id, Ulid::new(), tool, args), "tool schema");
        }
        let mut spoof = f.target(f.own.id);
        spoof["operator"] = json!(true);
        refused(f.call(f.own.id, Ulid::new(), tool, spoof), "tool schema");
    }
    let no_proof = refused(
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "seat_input_text",
            f.input_args(f.peer.id, "DO-NOT-WRITE", true),
        ),
        "not ready: no positive readiness",
    );
    assert_eq!(no_proof["error"]["code"], "not_submitted");
    assert_eq!(no_proof["cause"], "composer-readiness-missing");
    assert!(!f.screen(f.peer.id).contains("DO-NOT-WRITE"));
    let mut interrupt = f.target(f.peer.id);
    interrupt["text"] = json!("native only");
    refused(
        f.mutate(f.oracle.id, Ulid::new(), "seat_interrupt", interrupt),
        "interrupt unavailable for zsh",
    );
    assert!(
        f.runtime
            .block_on(f.client().snapshot(f.peer.id, 1))
            .is_ok()
    );
    let mut control_bytes = f.input_args(f.peer.id, "\u{3}", true);
    refused(
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "seat_input_text",
            control_bytes.clone(),
        ),
        "terminal control bytes",
    );
    control_bytes["text"] = json!("safe");
    control_bytes["caller"] = json!(f.oracle.id);
    refused(
        f.mutate(f.oracle.id, Ulid::new(), "seat_input_text", control_bytes),
        "tool schema",
    );
}

const ONE_INPUT_SHELL: &str = "stty icanon echo; printf 'FIXTURE-READY\\n'; printf '\\033]133;B\\007'; if IFS= read -r line; then printf '\\033]133;C\\007'; printf 'OBSERVED:%s\\n' \"$line\"; fi; while IFS= read -r line; do :; done";

// keeps: spec mcp-control-plane
#[test]
#[ignore = "#327 B2/B4: real terminal/native boundary; scripts/night-test-boundaries.sh"]
fn mcp_seat_input_consumes_readiness_and_enter_is_explicit() {
    // A single prompt keeps consumed readiness consumed, and the completed
    // read stays active until teardown rather than rearming after a sleep.
    let mut f = Fixture::real();
    let target = f.spawn_fixture("zsh", ONE_INPUT_SHELL);
    f.wait_screen(target.id, "FIXTURE-READY");
    f.wait_input_ready(target.id);
    let op = Ulid::new();
    let args = f.input_args(target.id, "ONE-PASTE", true);
    let first = f.mutate(f.oracle.id, op, "seat_input_text", args.clone());
    assert_eq!(data(first.clone())["evidence"], "native-written");
    f.wait_screen(target.id, "OBSERVED:ONE-PASTE");
    assert_eq!(
        f.mutate(f.oracle.id, op, "seat_input_text", args.clone()),
        first
    );
    refused(
        f.mutate(
            f.oracle.id,
            op,
            "seat_input_text",
            f.input_args(target.id, "DIFFERENT", true),
        ),
        "op_id_reused",
    );
    refused(
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "seat_input_text",
            f.input_args(target.id, "BUSY-PASTE", true),
        ),
        "not ready",
    );
    f.restart();
    assert_eq!(f.mutate(f.oracle.id, op, "seat_input_text", args), first);
    assert_eq!(f.screen(target.id).matches("OBSERVED:ONE-PASTE").count(), 1);
    assert!(!f.screen(target.id).contains("BUSY-PASTE"));

    let draft = f.spawn_fixture("zsh", ONE_INPUT_SHELL);
    f.wait_screen(draft.id, "FIXTURE-READY");
    f.wait_input_ready(draft.id);
    assert_eq!(
        data(f.mutate(
            f.oracle.id,
            Ulid::new(),
            "seat_input_text",
            f.input_args(draft.id, "DRAFT-ONLY", false)
        ))["status"],
        "applied"
    );
    f.wait_screen(draft.id, "DRAFT-ONLY");
    assert!(!f.screen(draft.id).contains("OBSERVED:DRAFT-ONLY"));
    refused(
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "seat_input_text",
            f.input_args(draft.id, "SECOND", true),
        ),
        "not ready",
    );
    // The fixture's operator, rather than another automatic paste, submits the draft.
    f.runtime
        .block_on(f.client().gui_input(draft.id, 1, Ulid::new(), vec![b'\r']))
        .unwrap();
    f.wait_screen(draft.id, "OBSERVED:DRAFT-ONLY");
    assert!(!f.screen(draft.id).contains("SECOND"));
}

// keeps: spec mcp-control-plane
#[test]
#[ignore = "#327 B2/B4: real terminal/native boundary; scripts/night-test-boundaries.sh"]
fn mcp_seat_input_lost_receipt_is_unknown_and_never_repeated_after_restart() {
    let mut f = Fixture::with_lost_input_receipt(true);
    let target = f.spawn_fixture("zsh", ONE_INPUT_SHELL);
    f.wait_screen(target.id, "FIXTURE-READY");
    f.wait_input_ready(target.id);
    let op = Ulid::new();
    let args = f.input_args(target.id, "UNKNOWN-PASTE", true);
    let first = f.mutate(f.oracle.id, op, "seat_input_text", args.clone());
    refused(first.clone(), "unknown");
    f.wait_screen(target.id, "OBSERVED:UNKNOWN-PASTE");
    assert_eq!(
        f.mutate(f.oracle.id, op, "seat_input_text", args.clone()),
        first
    );
    assert_eq!(
        f.input_attempts.load(std::sync::atomic::Ordering::SeqCst),
        1
    );
    f.restart();
    assert_eq!(f.mutate(f.oracle.id, op, "seat_input_text", args), first);
    assert_eq!(
        f.screen(target.id)
            .matches("OBSERVED:UNKNOWN-PASTE")
            .count(),
        1
    );
}

// keeps: spec mcp-control-plane
#[test]
#[ignore = "#327 B2/B4: real terminal/native boundary; scripts/night-test-boundaries.sh"]
fn mcp_seat_reads_page_real_capture_and_refuse_stale_view_cursors() {
    use base64::Engine;
    let f = Fixture::real();
    for text in ["CAPTURE-ONE\r", "CAPTURE-TWO\r", "CAPTURE-THREE\r"] {
        f.runtime
            .block_on(
                f.client()
                    .gui_input(f.own.id, 1, Ulid::new(), text.as_bytes().to_vec()),
            )
            .unwrap();
        f.wait_screen(f.own.id, text.trim_end_matches('\r'));
    }
    let mut args = f.target(f.own.id);
    args["limit_rows"] = json!(2);
    let page = data(f.call(f.own.id, Ulid::new(), "screen_read", args.clone()));
    assert_eq!(page["rows"].as_array().unwrap().len(), 2);
    assert!(page["next"].is_string());
    args["view_cursor"] = page["next"].clone();
    assert_eq!(
        data(f.call(f.own.id, Ulid::new(), "screen_read", args.clone()))["row_start"],
        2
    );
    f.runtime
        .block_on(
            f.client()
                .gui_input(f.own.id, 1, Ulid::new(), b"CHANGED\r".to_vec()),
        )
        .unwrap();
    f.wait_screen(f.own.id, "CHANGED");
    refused(
        f.call(f.own.id, Ulid::new(), "screen_read", args),
        "stale viewport cursor",
    );
    for (tool, limit) in [
        ("screen_read", "limit_rows"),
        ("history_read", "limit_records"),
    ] {
        for value in [0, 129] {
            let mut args = f.target(f.own.id);
            args[limit] = json!(value);
            refused(f.call(f.own.id, Ulid::new(), tool, args), "limit");
        }
    }
    let mut args = f.target(f.own.id);
    args["limit_records"] = json!(1);
    let mut output = Vec::new();
    let mut last = 0;
    let mut pages = 0;
    loop {
        let page = data(f.call(f.own.id, Ulid::new(), "history_read", args.clone()));
        assert_eq!(page["format"], "capture_records");
        assert!(page["gaps"].as_array().unwrap().is_empty());
        assert!(page["records"].as_array().unwrap().len() <= 1);
        for record in page["records"].as_array().unwrap() {
            let seq: u64 = record["sequence"].as_str().unwrap().parse().unwrap();
            assert!(seq > last);
            last = seq;
            if record["kind"] == "output" {
                assert_eq!(record["encoding"], "base64");
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(record["bytes"].as_str().unwrap())
                    .unwrap();
                assert_eq!(
                    bytes.len(),
                    record["byte_length"].as_u64().unwrap() as usize
                );
                output.extend(bytes);
            }
        }
        pages += 1;
        assert!(pages < 64, "capture cursor did not advance");
        if page["next"].is_null() {
            break;
        }
        args["cursor"] = page["next"].clone();
    }
    assert!(String::from_utf8(output).unwrap().contains("CAPTURE-THREE"));
    f.history_gap
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let gap = data(f.call(f.own.id, Ulid::new(), "history_read", f.target(f.own.id)));
    assert!(gap["records"].as_array().unwrap().is_empty());
    assert_eq!(gap["gaps"][0]["reason"], "fixture capture unavailable");
    assert!(gap["next"].is_null());
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_seat_mute_is_epoch_checked_signed_and_preserves_read_access() {
    let f = Fixture::new();
    let mut args = f.target(f.peer.id);
    let old_epoch = f.epoch(f.peer.id);
    args["expected_policy_epoch"] = json!(old_epoch);
    let op = Ulid::new();
    let first = f.mutate(f.oracle.id, op, "seat_mute", args.clone());
    let muted = data(first.clone());
    assert_eq!(muted["muted"], true);
    assert_ne!(muted["policy_epoch"], args["expected_policy_epoch"]);
    assert_eq!(f.mutate(f.oracle.id, op, "seat_mute", args.clone()), first);
    refused(
        f.mutate(f.oracle.id, Ulid::new(), "seat_unmute", args.clone()),
        "stale target policy epoch",
    );
    assert!(f.registry().get(f.peer.id).unwrap().muted);
    refused(
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "seat_input_text",
            f.input_args(f.peer.id, "NOT-WRITTEN", true),
        ),
        "muted target",
    );
    assert_eq!(
        data(f.call(f.peer.id, Ulid::new(), "screen_read", f.target(f.peer.id)))["seat_id"],
        json!(f.peer.id)
    );
    args["expected_policy_epoch"] = muted["policy_epoch"].clone();
    let already = data(f.mutate(f.oracle.id, Ulid::new(), "seat_mute", args.clone()));
    assert_eq!(already["notice_id"], muted["notice_id"]);
    let clear = data(f.mutate(f.oracle.id, Ulid::new(), "seat_unmute", args));
    assert_eq!(clear["muted"], false);
    assert_ne!(clear["notice_id"], muted["notice_id"]);

    let response = f
        .runtime
        .block_on(f.client().messaging(
            f.oracle.id,
            1,
            bbt_mux::messaging::api::Request::List {
                thread: None,
                channel: None,
                after: 0,
                limit: 128,
            },
        ))
        .unwrap();
    let bbt_mux::messaging::api::Response::Messages { page } = response else {
        panic!("messages expected");
    };
    let notices: Vec<_> = page
        .items
        .iter()
        .filter(|message| {
            message.envelope().expect("signed fixture envelope").seat == f.peer.id
                && matches!(
                    message.envelope().expect("signed fixture envelope").body,
                    bbt_mux::messaging::wire::Body::Presence { .. }
                )
        })
        .collect();
    assert_eq!(notices.len(), 2);
    for notice in notices {
        notice
            .envelope()
            .expect("signed fixture envelope")
            .verify_signature()
            .unwrap();
    }

    let mut self_mute = f.target(f.oracle.id);
    self_mute["expected_policy_epoch"] = json!(f.epoch(f.oracle.id));
    let result = data(f.mutate(f.oracle.id, Ulid::new(), "seat_mute", self_mute.clone()));
    refused(
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "seat_input_text",
            f.input_args(f.peer.id, "DENIED", true),
        ),
        "muted caller",
    );
    refused(
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "seat_spawn",
            json!({"swarm_id":f.own.swarm,"approved_profile":"zsh","cwd":f._temp.path()}),
        ),
        "muted caller",
    );
    assert_eq!(
        data(f.call(f.oracle.id, Ulid::new(), "screen_read", f.target(f.peer.id)))["seat_id"],
        json!(f.peer.id)
    );
    self_mute["expected_policy_epoch"] = result["policy_epoch"].clone();
    assert_eq!(
        data(f.mutate(f.oracle.id, Ulid::new(), "seat_unmute", self_mute))["muted"],
        false
    );
}
fn data(value: Value) -> Value {
    assert_eq!(value["isError"], false, "{value}");
    value["structuredContent"].clone()
}
fn rpc(bridge: &mut Bridge, id: u64, method: &str, params: Value) -> Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let value = bridge
            .handle(
                &serde_json::to_vec(
                    &json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
                )
                .unwrap(),
            )
            .unwrap();
        if value["result"]["structuredContent"]["error"]["code"] != "workspace_pending"
            && value["result"]["structuredContent"]["tasks"]["availability"] != "workspace_pending"
        {
            return value;
        }
        assert!(
            Instant::now() < deadline,
            "workspace never settled: {value}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn initialize(bridge: &mut Bridge) {
    let value = rpc(
        bridge,
        1,
        "initialize",
        json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"fixture","version":"1"},"capabilities":{}}),
    );
    assert_eq!(value["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(
        value["result"]["capabilities"]["tools"]["listChanged"],
        true
    );
    assert!(
        bridge
            .handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .is_none()
    );
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_four_methods_forward_to_logic_and_explicit_metadata_replays_the_original_result() {
    let fixture = Fixture::new();
    let mut bridge = fixture.bridge(fixture.own.id);
    assert_eq!(
        rpc(&mut bridge, 0, "tools/list", json!({}))["error"]["code"],
        -32002
    );
    assert_eq!(rpc(&mut bridge, 0, "ping", json!({}))["result"], json!({}));
    initialize(&mut bridge);
    let list = rpc(&mut bridge, 2, "tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    let names: std::collections::BTreeSet<_> = tools.iter().map(|tool| tool["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), tools.len(), "MCP tool names must be unique");
    for name in [
        "provenance_search",
        "provenance_get",
        "provenance_lineage",
        "provenance_history",
        "provenance_verify",
    ] {
        let tool = tools
            .iter()
            .find(|tool| tool["name"] == name)
            .expect("provenance lookup advertised");
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["annotations"]["openWorldHint"], false);
    }
    assert!(tools.iter().any(|tool| tool["name"] == "harness_profiles"));
    assert!(tools.iter().any(|tool| tool["name"] == "usage_read"
        && tool["annotations"]["readOnlyHint"] == true));
    assert!(tools.iter().any(|tool| tool["name"] == "knowledge_status"));
    assert!(
        tools
            .iter()
            .filter(|tool| matches!(
                tool["name"].as_str(),
                Some(
                    "orient"
                        | "self_status"
                        | "seat_list"
                        | "seat_get"
                        | "graph_read"
                        | "knowledge_status"
                )
            ))
            .all(|tool| tool["annotations"]["readOnlyHint"] == true)
    );
    let op_id = Ulid::new();
    let params = json!({"name":"orient","arguments":{},"_meta":{"bboxy450/op_id":op_id}});
    let first = rpc(&mut bridge, 4, "tools/call", params.clone());
    assert_eq!(first["result"]["isError"], false);
    let data = &first["result"]["structuredContent"];
    assert_eq!(data["actor"]["seat_id"], json!(fixture.own.id));
    assert_eq!(data["hints"][0]["params"]["name"], "knowledge_orient");
    let text: Value = serde_json::from_str(first["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(&text, data, "structured and text consumers must see the same guidance");

    assert_eq!(data["actor"]["process_generation"], 1);
    assert_eq!(data["actor"]["role"]["class"], "worker");
    assert_eq!(data["actor"]["role"]["name"], "executor");
    assert_eq!(data["tasks"]["items"][0]["id"], json!(fixture.task));
    assert_eq!(data["tasks"]["items"][0]["verify"], "true");
    assert_eq!(data["unread"], json!({"count":0,"basis":"no_cursor_yet"}));
    assert_eq!(data["pending_ack"]["count"], 0);
    assert_eq!(data["pending_ack"]["ids"], json!([]));
    let second = rpc(&mut bridge, 5, "tools/call", params);
    assert_eq!(first["result"], second["result"]);
    let audit = fixture.audits(fixture.own.id, 2);
    assert_eq!(audit[0].event.payload["tool"], "orient");
    assert_eq!(audit[0].event.generation, Some(1));
    assert_eq!(audit[1].event.payload["outcome"], "replay");
    let own = rpc(
        &mut bridge,
        20,
        "tools/call",
        json!({"name":"provenance_get","arguments":{"locator":fixture.task}}),
    );
    assert_eq!(own["result"]["isError"], false, "{own}");
    assert_eq!(
        own["result"]["structuredContent"]["entity"]["id"],
        fixture.task.to_string()
    );
    let foreign = rpc(
        &mut bridge,
        21,
        "tools/call",
        json!({"name":"provenance_get","arguments":{"locator":fixture.foreign_task}}),
    );
    assert_eq!(foreign["result"]["isError"], true, "{foreign}");
    assert_eq!(foreign["result"]["structuredContent"]["error"]["code"], "not_found");


    let minted = rpc(&mut bridge, 6, "tools/call", json!({"name":"self_status"}));
    assert!(
        minted["result"]["structuredContent"]["op_id"]
            .as_str()
            .unwrap()
            .parse::<Ulid>()
            .is_ok()
    );
}

// keeps: plugin-host — discover exact instructions through the admitted root;
// instructions and cached replies confer no additional authority.
#[test]
fn mcp_skills_and_resources_share_exact_root_bound_instructions_and_recheck_admission() {
    let fixture = Fixture::new();
    let mut bridge = fixture.bridge(fixture.own.id);
    for (method, params) in [
        ("resources/list", json!({})),
        ("skills/list", json!({})),
        ("skills/get", json!({"uri":"skill://not-initialized/SKILL.md"})),
        ("resources/directory/read", json!({"uri":"skill://not-initialized"})),
        (
            "resources/read",
            json!({"uri":"bboxy://skills/not-initialized"}),
        ),
    ] {
        assert_eq!(rpc(&mut bridge, 0, method, params)["error"]["code"], -32002);
    }
    let initialized = rpc(
        &mut bridge,
        1,
        "initialize",
        json!({
            "protocolVersion":"2025-11-25","clientInfo":{"name":"skills-fixture","version":"1"},"capabilities":{}
        }),
    );
    assert_eq!(
        initialized["result"]["capabilities"]["resources"],
        json!({"listChanged":false,"subscribe":false})
    );
    // SEP-2640: the extension is declared, with directory reads.
    assert_eq!(
        initialized["result"]["capabilities"]["extensions"],
        json!({"io.modelcontextprotocol/skills":{"directoryRead":true}})
    );
    let catalogue = rpc(&mut bridge, 3, "tools/list", json!({}));
    for surface in [&initialized["result"]["instructions"], &catalogue["result"]["tools"]] {
        assert!(!surface.to_string().to_ascii_lowercase().contains("canvas"));
    }
    for name in ["skill_list", "skill_read"] {
        let tool = catalogue["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == name)
            .unwrap();
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
    }
    // Settle the fixture's real workspace through the ordinary authenticated port.
    let list = data(fixture.call(fixture.own.id, Ulid::new(), "skill_list", json!({})));
    assert!(list["provider_error"].is_null());
    let skills = list["skills"].as_array().unwrap();
    assert_eq!(
        skills.len(),
        2,
        "only the bundled skills a worker sees exist in this private root (conflict-of-thought is oracle-only)"
    );
    let wire_list = rpc(
        &mut bridge,
        4,
        "tools/call",
        json!({"name":"skill_list","arguments":{}}),
    );
    assert_eq!(data(wire_list["result"].clone())["skills"], list["skills"]);
    let resources = rpc(&mut bridge, 5, "resources/list", json!({}));
    assert_eq!(
        resources["result"]["resources"].as_array().unwrap().len(),
        skills.len()
    );
    let served = rpc(&mut bridge, 13, "skills/list", json!({}));
    assert_eq!(served["result"]["resultType"], "complete");
    assert_eq!(
        served["result"]["skills"].as_array().unwrap().len(),
        skills.len()
    );
    assert_eq!(
        rpc(&mut bridge, 14, "skills/list", json!({"cursor":"x"}))["error"]["code"],
        -32602
    );
    for (method, uri) in [
        ("skills/get", "skill://bboxy450-term/workflow/unknown/SKILL.md"),
        // A SKILL.md is a file, and an unknown prefix has no children.
        ("resources/directory/read", "skill://bboxy450-term/workflow/bboxy450/SKILL.md"),
        ("resources/directory/read", "skill://bboxy450-term/unknown"),
    ] {
        assert_eq!(
            rpc(&mut bridge, 15, method, json!({"uri":uri}))["error"]["code"],
            -32602,
            "{method} {uri}"
        );
    }
    assert_eq!(
        rpc(
            &mut bridge,
            16,
            "resources/directory/read",
            json!({"uri":"skill://bboxy450-term/workflow"})
        )["result"]["resources"],
        json!([{"uri":"skill://bboxy450-term/workflow/bboxy450","name":"bboxy450","mimeType":"inode/directory"}])
    );
    let mut saved_read = None;
    for metadata in skills {
        let uri = metadata["uri"].as_str().unwrap();
        // The last skill-path segment is the skill's name; the origin is the prefix.
        assert_eq!(
            uri,
            format!(
                "skill://{}/{}/SKILL.md",
                metadata["origin"].as_str().unwrap(),
                metadata["name"].as_str().unwrap()
            )
        );
        let entry = json!({"uri":uri,"frontmatter":metadata["frontmatter"],
            "resources":[{"uri":uri,"digest":metadata["digest"],"size":metadata["size"]}]});
        assert_eq!(entry["frontmatter"]["name"], metadata["name"]);
        assert_eq!(entry["frontmatter"]["description"], metadata["description"]);
        assert!(
            served["result"]["skills"]
                .as_array()
                .unwrap()
                .contains(&entry),
            "{served}"
        );
        assert_eq!(
            rpc(&mut bridge, 17, "skills/get", json!({"uri":uri}))["result"],
            json!({"resultType":"complete","skill":entry})
        );
        assert!(!metadata["root_id"].as_str().unwrap().is_empty());
        assert!(!metadata["origin"].as_str().unwrap().is_empty());
        let resource = resources["result"]["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|resource| resource["uri"] == uri)
            .unwrap();
        assert_eq!(resource["name"], metadata["name"]);
        assert_eq!(resource["description"], metadata["description"]);
        assert_eq!(resource["mimeType"], "text/markdown");
        let expected = match metadata["name"].as_str().unwrap() {
            // Served as `adapters::launch::workflow_skill`: the skill, then the reply-style rules.
            "bboxy450" => format!(
                "{}\n\n{}",
                bboxy450_harness_wake_up::launch::render_skill(
                    include_str!("../src/adapters/skills/bboxy450/SKILL.md"),
                    &serde_json::to_string(&fixture.own.role.name).unwrap(),
                    &serde_json::to_string(&fixture.own.role.class).unwrap(),
                )
                .trim_end(),
                bbt_ui_model::emphasis::guidance()
            ),
            "knowledge-base" => {
                include_str!("../src/knowledge/skills/knowledge-base/SKILL.md").into()
            }
            "conflict-of-thought" => include_str!("../src/adapters/skills/conflict-of-thought/SKILL.md").into(),
            name => panic!("unexpected host guide {name}"),
        };
        assert_eq!(metadata["size"], expected.len());
        assert_eq!(
            metadata["digest"],
            format!("sha256:{}", bbt_mux::store::digest(expected.as_bytes()))
        );
        let op = Ulid::new();
        let params =
            json!({"name":"skill_read","arguments":{"uri":uri},"_meta":{"bboxy450/op_id":op}});
        let read = rpc(&mut bridge, 6, "tools/call", params.clone());
        let content = data(read["result"].clone())["skill"].clone();
        assert_eq!(content["content"], expected);
        let mut returned_metadata = content;
        returned_metadata.as_object_mut().unwrap().remove("content");
        assert_eq!(&returned_metadata, metadata);
        assert_eq!(
            rpc(&mut bridge, 7, "tools/call", params.clone())["result"],
            read["result"]
        );
        let resource_read = rpc(&mut bridge, 8, "resources/read", json!({"uri":uri}));
        assert_eq!(
            resource_read["result"]["contents"],
            json!([{"uri":uri,"mimeType":"text/markdown","text":expected}])
        );
        saved_read = Some((uri.to_owned(), params));
    }
    for uri in [
        "file:///etc/passwd",
        "skill://bboxy450-term/workflow/../../SKILL.md",
        "skill://bboxy450-term/unknown/SKILL.md",
    ] {
        let refused = rpc(
            &mut bridge,
            9,
            "tools/call",
            json!({"name":"skill_read","arguments":{"uri":uri}}),
        );
        assert_eq!(refused["result"]["isError"], true);
        assert!(
            refused["result"]["structuredContent"]
                .get("skill")
                .is_none()
        );
        assert_eq!(
            rpc(&mut bridge, 10, "resources/read", json!({"uri":uri}))["error"]["code"],
            -32002
        );
    }
    let (uri, cached) = saved_read.unwrap();
    // Another private swarm's new root has its own host guides. Identity is the
    // server plus the URI: the same URI there reads that root, never this one.
    let other = fixture._temp.path().join("other-skills-root");
    std::fs::create_dir_all(other.join(".bboxy")).unwrap();
    fixture
        .registry()
        .update_swarm_workdir(fixture.outside.swarm, Some(other.to_str().unwrap()))
        .unwrap();
    let outside = data(fixture.call(fixture.outside.id, Ulid::new(), "skill_list", json!({})));
    assert_ne!(outside["skills"][0]["root_id"], skills[0]["root_id"]);
    assert_eq!(
        data(fixture.call(
            fixture.outside.id,
            Ulid::new(),
            "skill_read",
            json!({"uri":uri})
        ))["skill"]["root_id"],
        outside["skills"][0]["root_id"]
    );
    fixture
        .registry()
        .update(fixture.own.id, |seat| {
            // UI lifecycle is not process authority. Advance the authority
            // generation so this already-admitted bridge is actually stale.
            seat.generation += 1;
            Ok(())
        })
        .unwrap();
    let refused = rpc(&mut bridge, 11, "tools/call", cached);
    assert!(
        refused.get("error").is_some() || refused["result"]["isError"] == true,
        "revoked admission returned cached instructions: {refused}"
    );
    assert!(
        refused["result"]["structuredContent"]
            .get("skill")
            .is_none()
    );
    let refused = rpc(&mut bridge, 12, "resources/read", json!({"uri":uri}));
    assert!(
        refused.get("error").is_some(),
        "revoked resource admission returned instructions: {refused}"
    );
    assert!(refused["result"].get("contents").is_none());
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_role_scope_and_schema_cannot_be_spoofed_and_graph_reads_hide_foreign_items() {
    let fixture = Fixture::new();
    let own = fixture.own.id;
    let list = fixture
        .runtime
        .block_on(fixture.client().control_catalogue(own, 1))
        .unwrap();
    let graph = list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "graph_read")
        .unwrap();
    assert_eq!(
        graph["inputSchema"]["properties"]["graph"]["enum"],
        json!(["task", "markdown"])
    );
    for (tool, args) in [
        ("seat_list", json!({"scope":"account"})),
        ("seat_get", json!({"seat_id":fixture.outside.id})),
        ("graph_read", json!({"graph":"execution"})),
        ("self_status", json!({"caller_role":"oracle"})),
        ("seat_input_text", json!({"text":"must never be typed"})),
        ("task_delegate", json!({})),
    ] {
        assert_eq!(fixture.call(own, Ulid::new(), tool, args)["isError"], true);
    }
    let peers = fixture.call(own, Ulid::new(), "seat_list", json!({}));
    assert_eq!(
        peers["structuredContent"]["items"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let peer = fixture.call(
        own,
        Ulid::new(),
        "seat_get",
        json!({"seat_id":fixture.peer.id}),
    );
    assert_eq!(peer["isError"], false);
    for graph in ["task", "markdown"] {
        let data = fixture.call(own, Ulid::new(), "graph_read", json!({"graph":graph}));
        let text = data.to_string();
        assert!(text.contains(&fixture.task.to_string()));
        assert!(!text.contains(&fixture.foreign_task.to_string()));
    }
    let all = fixture.call(
        fixture.oracle.id,
        Ulid::new(),
        "seat_list",
        json!({"scope":"account"}),
    );
    assert_eq!(
        all["structuredContent"]["items"].as_array().unwrap().len(),
        4
    );
    let execution = fixture.call(
        fixture.oracle.id,
        Ulid::new(),
        "graph_read",
        json!({"graph":"execution"}),
    );
    assert_eq!(execution["isError"], false);
    assert!(
        execution
            .to_string()
            .contains(&fixture.foreign_task.to_string())
    );
    let audit = fixture.audits(own, 6);
    assert_eq!(
        audit
            .iter()
            .filter(|e| e.event.payload["outcome"] == "rejected")
            .count(),
        6
    );
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_journal_survives_logic_restart_and_never_replays_a_result_under_changed_authority() {
    let mut fixture = Fixture::new();
    let own = fixture.own.id;
    let op = Ulid::new();
    let first = fixture.call(own, op, "self_status", json!({}));
    fixture
        .registry()
        .update(own, |record| {
            record.name = "Changed".into();
            Ok(())
        })
        .unwrap();
    let repeated = fixture.call(own, op, "self_status", json!({}));
    assert_eq!(first, repeated);
    let store = SqliteStore::open(&fixture.config.run_dir.join(format!("seat-{own}"))).unwrap();
    let bytes = store.get(&format!("control/op/{op}")).unwrap().unwrap();
    let conflict = fixture.call(own, op, "seat_get", json!({"seat_id":own}));
    assert_eq!(
        conflict["structuredContent"]["error"]["code"],
        "op_id_reused"
    );
    assert_eq!(
        store.get(&format!("control/op/{op}")).unwrap().unwrap(),
        bytes
    );
    fixture.audits(own, 3);
    fixture.restart();
    assert_eq!(fixture.call(own, op, "self_status", json!({})), first);
    let oracle = fixture.oracle.id;
    let privileged = Ulid::new();
    assert_eq!(
        fixture.call(
            oracle,
            privileged,
            "graph_read",
            json!({"graph":"execution"})
        )["isError"],
        false
    );
    fixture
        .registry()
        .update(oracle, |record| {
            record.role.class = Class::Worker;
            record.role.name = "oracle".into();
            Ok(())
        })
        .unwrap();
    let old = fixture.call(
        oracle,
        privileged,
        "graph_read",
        json!({"graph":"execution"}),
    );
    assert_eq!(old["isError"], true);
    assert_eq!(old["structuredContent"]["error"]["code"], "op_id_reused");
    assert_eq!(
        fixture.call(
            oracle,
            Ulid::new(),
            "graph_read",
            json!({"graph":"execution"})
        )["isError"],
        true
    );
}

// keeps: spec mcp-control-plane
#[test]
fn running_mcp_bridge_survives_logic_restart_with_the_same_generation_admission() {
    let mut fixture = Fixture::new();
    let seat = fixture.own.id;
    let old = fixture
        .runtime
        .block_on(fixture.client().endpoint(seat))
        .unwrap();
    let mut bridge = fixture.bridge(seat);
    initialize(&mut bridge);
    let call = |bridge: &mut Bridge, id| {
        rpc(
            bridge,
            id,
            "tools/call",
            json!({"name":"orient","arguments":{}}),
        )
    };
    assert!(call(&mut bridge, 2).get("error").is_none());
    fixture.restart();
    let after = call(&mut bridge, 3);
    assert!(
        after.get("error").is_none(),
        "surviving MCP bridge: {after}"
    );
    assert_eq!(after["result"]["isError"], false, "{after}");
    let current = fixture
        .runtime
        .block_on(fixture.client().endpoint(seat))
        .unwrap();
    assert_eq!(current.path, old.path);
    assert_eq!(current.generation, old.generation);
    assert!(
        current.capability == old.capability,
        "same generation admission changed"
    );

    for (claimed_seat, generation, capability) in [
        (fixture.peer.id, old.generation, old.capability),
        (seat, old.generation + 1, old.capability),
        (seat, old.generation, [0; 32]),
    ] {
        let mut foreign = Bridge::new(BridgeConfig {
            socket: old.path.clone(),
            seat: claimed_seat,
            generation,
            capability,
        });
        initialize(&mut foreign);
        assert!(call(&mut foreign, 4).get("error").is_some());
    }
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_socket_refuses_bad_capabilities_and_generations_and_audit_does_not_store_arguments() {
    let fixture = Fixture::new();
    let own = fixture.own.id;
    let endpoint = fixture
        .runtime
        .block_on(fixture.client().endpoint(own))
        .unwrap();
    for (capability, generation) in [([0; 32], 1), (endpoint.capability, 2)] {
        for action in [
            bbt_mux::seat_socket::Action::Catalogue,
            bbt_mux::seat_socket::Action::Call {
                call: Call {
                    op_id: Ulid::new(),
                    tool: "message_send".into(),
                    args: json!({"destination":format!("seats/{}/inbox",fixture.peer.id),"text":"must not execute"}),
                },
                attribution: Default::default(),
            },
        ] {
            let mut stream = UnixStream::connect(&endpoint.path).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(120)))
                .unwrap();
            let request = bbt_mux::seat_socket::Request {
                version: 1,
                capability,
                seat: own,
                generation,
                action,
            };
            let mut bytes = serde_json::to_vec(&request).unwrap();
            bytes.push(b'\n');
            stream.write_all(&bytes).unwrap();
            let mut out = Vec::new();
            let result = stream.read_to_end(&mut out);
            assert!(out.is_empty(), "unauthorized response bytes");
            assert!(
                matches!(result, Ok(0))
                    || result
                        .as_ref()
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionReset),
                "admission did not close the connection: {result:?}"
            );
        }
    }
    assert!(
        fixture
            .runtime
            .block_on(fixture.client().control_call(
                own,
                2,
                Call {
                    op_id: Ulid::new(),
                    tool: "orient".into(),
                    args: json!({})
                }
            ))
            .is_err()
    );
    for (tool, args) in [("bad\nname", json!({})), ("orient", json!([]))] {
        assert!(
            fixture
                .runtime
                .block_on(fixture.client().control_call(
                    own,
                    1,
                    Call {
                        op_id: Ulid::new(),
                        tool: tool.into(),
                        args
                    }
                ))
                .is_err()
        );
    }
    let marker = "DO_NOT_PERSIST_CONTROL_ARGUMENT_PAYLOAD";
    assert_eq!(
        fixture.call(own, Ulid::new(), "self_status", json!({"extra":marker}))["isError"],
        true
    );
    let audit = fixture.audits(own, 1);
    let encoded = serde_json::to_string(&audit).unwrap();
    assert!(!encoded.contains(marker));
    assert!(
        audit[0].event.payload["args_digest"]
            .as_str()
            .unwrap()
            .len()
            == 64
    );
    audit[0].verify().unwrap();
}

// keeps: decision #266
#[test]
fn mcp_orient_unread_has_a_basis_and_acknowledgement_remains_separate() {
    use bbt_mux::messaging::{api, wire::SendRequest};
    let fixture = Fixture::new();
    let own = fixture.own.id;
    let send = SendRequest::text(format!("seats/{own}/inbox"), "Synthetic MCP count fixture");
    let message = send.id;
    fixture
        .runtime
        .block_on(fixture.client().messaging(
            fixture.oracle.id,
            1,
            api::Request::Send { message: send },
        ))
        .unwrap();
    let first = fixture.call(own, Ulid::new(), "orient", json!({}));
    assert_eq!(
        first["structuredContent"]["unread"],
        json!({"count":1,"basis":"no_cursor_yet"})
    );
    assert_eq!(first["structuredContent"]["pending_ack"]["count"], 1);
    assert_eq!(
        first["structuredContent"]["pending_ack"]["ids"],
        json!([message])
    );
    fixture
        .runtime
        .block_on(fixture.client().messaging(
            own,
            1,
            api::Request::Acknowledge {
                message,
                agent: None,
            },
        ))
        .unwrap();
    let second = fixture.call(own, Ulid::new(), "orient", json!({}));
    assert_eq!(
        second["structuredContent"]["unread"],
        json!({"count":1,"basis":"no_cursor_yet"})
    );
    assert_eq!(second["structuredContent"]["pending_ack"]["count"], 0);
    assert_eq!(second["structuredContent"]["pending_ack"]["ids"], json!([]));
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_framing_is_bounded_and_protocol_errors_never_echo_input() {
    assert_eq!(
        read_frame(&mut Cursor::new(b"{}\nnext\n")).unwrap(),
        Some(b"{}".to_vec())
    );
    assert!(read_frame(&mut Cursor::new(b"truncated")).is_err());
    assert!(
        read_frame(&mut Cursor::new(vec![
            b'x';
            bbt_mux::mcp::bridge::MAX_FRAME + 1
        ]))
        .is_err()
    );
    let mut bridge = Bridge::new(BridgeConfig {
        socket: PathBuf::from("/does/not/exist"),
        seat: Ulid::new(),
        generation: 1,
        capability: [0; 32],
    });
    let secret = b"secret input that is not JSON";
    let error = bridge.handle(secret).unwrap();
    assert_eq!(error["error"]["code"], -32700);
    assert!(!error.to_string().contains("secret input"));
    assert_eq!(bridge.handle(b"[]").unwrap()["error"]["code"], -32600);
    initialize(&mut bridge);
    assert_eq!(
        rpc(
            &mut bridge,
            4,
            "tools/call",
            json!({"name":"orient","_meta":{"bboxy450/op_id":"invalid"}})
        )["error"]["code"],
        -32602
    );
    let unavailable = rpc(&mut bridge, 5, "tools/call", json!({"name":"orient"}));
    assert_eq!(unavailable["error"]["code"], -32001);
    assert_eq!(unavailable["error"]["data"]["status"], "unknown");
    assert_eq!(
        unavailable["error"]["data"]["transport"]["phase"],
        "connect"
    );
    assert_eq!(
        unavailable["error"]["data"]["transport"]["kind"],
        "NotFound"
    );
    assert!(unavailable["error"]["data"]["transport"]["elapsed_ms"].is_u64());
    assert!(!unavailable.to_string().contains("/does/not/exist"));
    assert_ne!(
        unavailable["error"]["data"]["op_id"]
            .as_str()
            .unwrap()
            .parse::<Ulid>()
            .unwrap(),
        Ulid::nil()
    );
    let original = Ulid::new();
    assert_eq!(
        rpc(
            &mut bridge,
            6,
            "tools/call",
            json!({"name":"orient", "_meta":{"bboxy450/op_id":original}})
        )["error"]["data"]["op_id"],
        original.to_string()
    );
    for args in [
        json!({"name":"bad\nname"}),
        json!({"name":"orient","arguments":[]}),
    ] {
        assert_eq!(
            rpc(&mut bridge, 7, "tools/call", args)["error"]["code"],
            -32602
        );
    }
}

/// Real installed clients under a private HOME need a test credential; unproven.
/// This driver never inherits the operator's client account or copies a credential.
// keeps: spec mcp-control-plane
#[test]
#[ignore = "real installed clients need a private test credential; unproven; never inherit operator HOME"]
fn mcp_installed_claude_and_codex_call_orient() {
    use std::process::{Command, Stdio};
    let private_home = tempfile::Builder::new()
        .prefix("bbt-mcp-private-home-")
        .tempdir()
        .unwrap();
    let fixture = Fixture::new();
    let exe = std::env::var("BBOXY_TEST_EXE").expect("set BBOXY_TEST_EXE to the built app");
    let cwd = fixture._temp.path().join("client-repo");
    std::fs::create_dir(&cwd).unwrap();
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(&cwd)
            .status()
            .unwrap()
            .success()
    );
    let mcp_config = cwd.join("mcp-fixture.json");
    std::fs::write(
        &mcp_config,
        json!({"mcpServers":{"bboxy":{"command":exe,"args":["mcp"]}}}).to_string(),
    )
    .unwrap();
    let before = configuration_digests(private_home.path());
    let prompt = "This is a synthetic MCP interop fixture. Call the bboxy orient tool exactly once, then say the role name and class it returns. Use no other tools, read no files, and change no settings.";
    for (program, seat) in [("claude", fixture.own.id), ("codex", fixture.peer.id)] {
        let endpoint = fixture
            .runtime
            .block_on(fixture.client().endpoint(seat))
            .unwrap();
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("HOME", private_home.path())
            .env("CLAUDE_CONFIG_DIR", private_home.path().join(".claude"))
            .env("CODEX_HOME", private_home.path().join(".codex"))
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .current_dir(&cwd)
            .stdin(Stdio::null());
        for name in [
            "CLAUDECODE",
            "CLAUDE_CODE_SESSION_ID",
            "CLAUDE_SESSION_ID",
            "CODEX_THREAD_ID",
            "CODEX_SESSION_ID",
            "CODEX_TURN_ID",
            "ICQ_SESSION_ID",
            "ICQ_SESSION_KEY",
        ] {
            command.env_remove(name);
        }
        let admission = tempfile::tempdir_in(private_home.path()).unwrap();
        let capability_file =
            bboxy450_harness_wake_up::capability::create(admission.path(), &endpoint.capability)
                .unwrap();
        command
            .env("BBOXY_SOCK", &endpoint.path)
            .env("BBOXY_SEAT_ID", seat.to_string())
            .env("BBOXY_GENERATION", endpoint.generation.to_string())
            .env("BBOXY_CAPABILITY_FILE", capability_file);
        if program == "claude" {
            command
                .args([
                    "-p",
                    prompt,
                    "--no-session-persistence",
                    "--tools",
                    "",
                    "--allowedTools",
                    "mcp__bboxy__orient",
                    "--permission-prompts",
                    "none",
                    "--output-format",
                    "json",
                    "--mcp-config",
                ])
                .arg(&mcp_config);
        } else {
            command.args(["exec","--ephemeral","--json","-s","read-only","-c","approval_policy=\"never\"","-c"])
                .arg(format!("mcp_servers.bboxy.command={}",json!(exe)))
                .args(["-c","mcp_servers.bboxy.args=[\"mcp\"]","-c","mcp_servers.bboxy.env_vars=[\"BBOXY_SOCK\",\"BBOXY_CAPABILITY_FILE\",\"BBOXY_SEAT_ID\",\"BBOXY_GENERATION\"]","-c","mcp_servers.bboxy.enabled_tools=[\"orient\"]"])
                .arg(prompt);
        }
        let (status, out, err) = bounded_client(command, Duration::from_secs(120), &private_home);
        let diagnostics = String::from_utf8_lossy(&err).to_ascii_lowercase();
        assert!(
            status.success(),
            "real installed clients under a private HOME need a test credential; unproven: {program} exit={status}; stdout_bytes={} stderr_bytes={} trust_text={} config_text={}",
            out.len(),
            err.len(),
            diagnostics.contains("trust"),
            diagnostics.contains("config")
        );
        let role_spoken = if program == "claude" {
            let result: Value = serde_json::from_slice(&out).expect("Claude JSON result");
            result["result"]
                .as_str()
                .is_some_and(|s| s.to_ascii_lowercase().contains("executor"))
        } else {
            out.split(|b| *b == b'\n')
                .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
                .any(|event| {
                    event["type"] == "item.completed"
                        && event["item"]["type"] == "agent_message"
                        && event["item"]["text"]
                            .as_str()
                            .is_some_and(|s| s.to_ascii_lowercase().contains("executor"))
                })
        };
        assert!(
            role_spoken,
            "{program} final output did not report the returned role"
        );
        let audits = fixture.audits(seat, 1);
        let orient = audits
            .iter()
            .find(|event| event.event.payload["tool"] == "orient")
            .unwrap();
        assert_eq!(orient.event.seat, Some(seat));
        assert_eq!(orient.event.generation, Some(1));
        assert_eq!(orient.event.payload["actor"]["role"]["class"], "worker");
        orient.verify().unwrap();
        println!(
            "client={program} exit=0 tool=orient seat={seat} generation=1 role=executor class=worker audit={} seq={} final_role_verified=true stdout_bytes={} stderr_bytes={} (raw outputs discarded)",
            orient.event.id,
            orient.seq,
            out.len(),
            err.len()
        );
    }
    assert_eq!(
        configuration_digests(private_home.path()),
        before,
        "named user config files changed during interop"
    );
    println!(
        "named Claude/Codex settings/config/hooks hashes unchanged; no secret/config values exported"
    );
}

fn bounded_client(
    mut command: std::process::Command,
    timeout: Duration,
    private_home: &tempfile::TempDir,
) -> (std::process::ExitStatus, Vec<u8>, Vec<u8>) {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    use tokio::io::AsyncReadExt;
    require_private_client_home(&command, private_home).expect(
        "NEVER BLOCK SWARM: refuse inherited HOME; use only a throwaway HOME created by this test",
    );
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let mut child = tokio::process::Command::from(command).kill_on_drop(true).spawn().expect("start private client/fixture");
        let pid = child.id().unwrap();
        eprintln!("owned private child PID {pid}, process group {pid}");
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let out = tokio::spawn(async move {
            let mut bytes = Vec::new();
            stdout.take(1024 * 1024).read_to_end(&mut bytes).await.unwrap();
            bytes
        });
        let err = tokio::spawn(async move {
            let mut bytes = Vec::new();
            stderr.take(256 * 1024).read_to_end(&mut bytes).await.unwrap();
            bytes
        });
        let status = tokio::time::timeout(timeout, child.wait()).await;
        // Only the new disposable child's own group. End a pipe-holding helper
        // before waiting for its stdout/stderr readers, on both result paths.
        // SAFETY: process_group(0) created this owned group immediately above.
        unsafe { libc::kill(-(pid as i32), libc::SIGKILL); }
        match status {
            Ok(status) => (status.unwrap(), out.await.unwrap(), err.await.unwrap()),
            Err(_) => {
                let status = child.wait().await.unwrap();
                let out = out.await.unwrap();
                let err = err.await.unwrap();
                panic!("client hang guard, status={status}, stdout_bytes={}, stderr_bytes={}; raw outputs discarded", out.len(), err.len());
            }
        }
    })
}

fn require_private_client_home(
    command: &std::process::Command,
    private_home: &tempfile::TempDir,
) -> std::io::Result<()> {
    let explicit_home = command
        .get_envs()
        .find(|(name, _)| *name == std::ffi::OsStr::new("HOME"))
        .and_then(|(_, value)| value);
    if explicit_home != Some(private_home.path().as_os_str()) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "inherited or foreign HOME is forbidden for installed-client interop",
        ));
    }
    Ok(())
}

// keeps: invariant never-block-swarm, Oracle b4760d4a requires a pre-spawn private-HOME guard.
#[test]
fn installed_client_guard_refuses_inherited_or_foreign_home_before_spawn() {
    let private_home = tempfile::tempdir().unwrap();
    let foreign_home = tempfile::tempdir().unwrap();
    let mut command = std::process::Command::new("never-executed-client-fixture");
    for home in [None, Some(foreign_home.path())] {
        if let Some(home) = home {
            command.env("HOME", home);
        }
        assert_eq!(
            require_private_client_home(&command, &private_home)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::PermissionDenied
        );
    }
    command.env_clear().env("HOME", private_home.path());
    require_private_client_home(&command, &private_home).unwrap();
}

fn configuration_digests(
    home: &std::path::Path,
) -> std::collections::BTreeMap<PathBuf, Option<String>> {
    [
        ".claude/settings.json",
        ".claude/settings.local.json",
        ".codex/config.toml",
        ".codex/hooks.json",
    ]
    .into_iter()
    .map(|path| {
        let path = home.join(path);
        let digest = match std::fs::read(&path) {
            Ok(bytes) => Some(bbt_mux::store::digest(&bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => panic!("cannot hash named config: {error}"),
        };
        (path, digest)
    })
    .collect()
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_messages_bind_the_sender_retry_once_reply_list_and_ack_through_w24() {
    let mut f = Fixture::new();
    let own = f.own.id;
    let peer = f.peer.id;
    let destination = format!("seats/{peer}/inbox");
    let op = Ulid::new();
    let args = json!({"destination":destination,"text":"private fixture payload","priority":9,"attachments":["[[fixture-artifact]]"]});
    let first = f.mutate(own, op, "message_send", args.clone());
    let sent = data(first.clone());
    assert_eq!(sent["status"], "accepted");
    assert_eq!(sent["kind"], "stored");
    let envelope = &sent["message"]["envelope"];
    assert_eq!(envelope["id"], op.to_string());
    assert_eq!(envelope["seat"], own.to_string());
    assert_eq!(envelope["role"]["class"], "worker");
    assert_eq!(envelope["priority_class"], "worker");
    assert_eq!(f.mutate(own, op, "message_send", args.clone()), first);
    let changed = f.mutate(
        own,
        op,
        "message_send",
        json!({"destination":destination,"text":"changed"}),
    );
    assert_eq!(
        changed["structuredContent"]["error"]["code"],
        "op_id_reused"
    );
    f.restart();
    assert_eq!(f.mutate(own, op, "message_send", args), first);
    let inbox = data(f.call(peer, Ulid::new(), "message_list", json!({})));
    assert_eq!(inbox["page"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(inbox["page"]["items"][0]["envelope"]["id"], op.to_string());
    let receipts = data(f.call(own, Ulid::new(), "message_receipts", json!({"message":op})));
    assert_ne!(
        receipts["page"]["items"][0]["evidence"],
        json!(bbt_mux::adapters::Evidence::ApplicationAcknowledged)
    );
    assert_eq!(
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "message_ack",
            json!({"message":op})
        )["isError"],
        true
    );
    let acknowledged = data(f.mutate(peer, Ulid::new(), "message_ack", json!({"message":op})));
    assert_eq!(acknowledged["status"], "applied");
    let receipts = data(f.call(own, Ulid::new(), "message_receipts", json!({"message":op})));
    assert_eq!(
        receipts["page"]["items"][0]["evidence"],
        json!(bbt_mux::adapters::Evidence::ApplicationAcknowledged)
    );
    let reply = data(f.mutate(
        peer,
        Ulid::new(),
        "message_send",
        json!({"destination":format!("seats/{own}/inbox"),"text":"reply","reply_to":op}),
    ));
    assert_eq!(
        reply["message"]["envelope"]["thread_id"],
        envelope["thread_id"]
    );
    let thread = data(f.call(
        own,
        Ulid::new(),
        "message_list",
        json!({"thread":envelope["thread_id"],"limit":1}),
    ));
    assert_eq!(thread["page"]["items"].as_array().unwrap().len(), 1);
    let next = thread["page"]["next"].as_u64().unwrap();
    let second = data(f.call(
        own,
        Ulid::new(),
        "message_list",
        json!({"thread":envelope["thread_id"],"after":next,"limit":1}),
    ));
    assert_eq!(second["page"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        second["page"]["items"][0]["envelope"]["body"]["text"],
        "reply"
    );
    let audits = f.audits(own, 7);
    let serialized = serde_json::to_string(&audits).unwrap();
    assert!(!serialized.contains("private fixture payload"));
    assert!(!serialized.contains("fixture-artifact"));
    assert!(
        audits
            .iter()
            .any(|event| event.event.payload["outcome"] == "admitted")
    );
    assert!(
        audits
            .iter()
            .any(|event| event.event.payload["outcome"] == "replay")
    );
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_channel_tools_keep_worker_links_and_recheck_revoked_reads_before_cached_results() {
    let f = Fixture::new();
    let own = f.own.id;
    let oracle = f.oracle.id;
    let folder = "channels/fixture";
    data(f.mutate(
        oracle,
        Ulid::new(),
        "ch_link",
        json!({"node":{"path":folder,"kind":"folder"}}),
    ));
    data(f.mutate(
        oracle,
        Ulid::new(),
        "ch_grant",
        json!({"path":folder,"seat":own,"rights":["read","write","link"]}),
    ));
    let path = format!("{folder}/private-node-marker");
    data(f.mutate(own,Ulid::new(),"ch_subscribe",json!({"folder":folder,"name":"private-node-marker","filter":{"kinds":["chunk"]},"rate":{"batch_ms":100,"coalesce":true}})));
    let read_op = Ulid::new();
    let before = data(f.call(own, read_op, "ch_ls", json!({"path":folder})));
    let node = &before["nodes"][0];
    assert_eq!(node["path"], path);
    assert_eq!(node["target"], format!("seats/{own}/inbox"));
    assert_eq!(node["filter"]["kinds"], json!(["chunk"]));
    assert_eq!(node["filter"]["classes"], json!([]));
    assert_eq!(node["rate"]["batch_ms"], 100);
    data(f.mutate(
        oracle,
        Ulid::new(),
        "ch_pause",
        json!({"path":path,"paused":true}),
    ));
    assert_eq!(
        data(f.call(own, Ulid::new(), "ch_ls", json!({"path":folder})))["nodes"][0]["paused"],
        true
    );
    data(f.mutate(
        oracle,
        Ulid::new(),
        "ch_pause",
        json!({"path":path,"paused":false}),
    ));
    let worker = f
        .runtime
        .block_on(f.client().control_catalogue(own, 1))
        .unwrap();
    let admin = f
        .runtime
        .block_on(f.client().control_catalogue(oracle, 1))
        .unwrap();
    // Assert the authority boundary directly; adding a permitted read must
    // not require a stale magic tool count or hide duplicate registrations.
    let names = |value: &Value| {
        value["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let worker_names = names(&worker);
    let admin_names = names(&admin);
    assert_eq!(
        worker_names.len(),
        worker["tools"].as_array().unwrap().len()
    );
    assert_eq!(admin_names.len(), admin["tools"].as_array().unwrap().len());
    assert!(worker_names.is_subset(&admin_names));
    for name in [
        "workspace_prepare",
        "workspace_list",
        "workspace_release",
        "seat_spawn",
        "ch_grant",
    ] {
        assert!(
            !worker_names.contains(name),
            "worker unexpectedly gained {name}"
        );
        assert!(admin_names.contains(name), "Oracle lost {name}");
    }
    for name in [
        "workspace_get",
        "workspace_orient",
        "knowledge_types",
        "knowledge_orient",
    ] {
        assert!(worker_names.contains(name));
        assert!(admin_names.contains(name));
    }
    for catalogue in [&worker, &admin] {
        let status = catalogue["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == "knowledge_status")
            .unwrap();
        assert_eq!(status["annotations"]["readOnlyHint"], true);
    }
    for tool in [
        "ch_link",
        "ch_pause",
        "ch_grant",
        "seat_input_text",
        "task_delegate",
        "task_import_context",
        "task_import",
        "task_reconcile",
        "seat_mute",
        "seat_unmute",
    ] {
        assert!(
            !worker["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["name"] == tool)
        );
        assert_eq!(f.call(own, Ulid::new(), tool, json!({}))["isError"], true);
    }
    let others = format!("swarms/{}/{}", f.own.swarm, f.peer.id);
    assert_eq!(
        f.mutate(own, Ulid::new(), "ch_unsubscribe", json!({"path":others}))["isError"],
        true
    );
    let invalid = f.mutate(
        own,
        Ulid::new(),
        "ch_subscribe",
        json!({"folder":folder,"name":"../escape"}),
    );
    assert_eq!(invalid["isError"], true);
    let epoch =
        data(f.call(own, Ulid::new(), "self_status", json!({})))["actor"]["grant_epoch"].clone();
    data(f.mutate(
        oracle,
        Ulid::new(),
        "ch_grant",
        json!({"path":folder,"seat":own,"rights":[]}),
    ));
    assert_eq!(
        data(f.call(own, Ulid::new(), "self_status", json!({})))["actor"]["grant_epoch"],
        epoch
    );
    let denied = f.call(own, read_op, "ch_ls", json!({"path":folder}));
    assert_eq!(denied["isError"], true);
    assert!(
        !denied.to_string().contains("private-node-marker"),
        "cached authorized read escaped current grants"
    );
    assert_eq!(
        f.mutate(
            own,
            Ulid::new(),
            "message_send",
            json!({"destination":format!("{folder}/*"),"text":"revoked","kind":"chunk"})
        )["isError"],
        true
    );
    data(f.mutate(
        oracle,
        Ulid::new(),
        "ch_grant",
        json!({"path":folder,"seat":own,"rights":["read","write","link"]}),
    ));
    data(f.mutate(own, Ulid::new(), "ch_unsubscribe", json!({"path":path})));
    assert!(
        data(f.call(own, Ulid::new(), "ch_ls", json!({"path":folder})))["nodes"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_message_visibility_and_receipt_pages_preserve_current_w24_scope() {
    let f = Fixture::new();
    let own = f.own.id;
    let peer = f.peer.id;
    let oracle = f.oracle.id;
    let private = data(f.mutate(
        oracle,
        Ulid::new(),
        "message_send",
        json!({"destination":format!("seats/{peer}/inbox"),"text":"third party private payload"}),
    ));
    let private_id = private["message"]["envelope"]["id"].clone();
    assert!(
        data(f.call(own, Ulid::new(), "message_list", json!({})))["page"]["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        f.call(
            own,
            Ulid::new(),
            "message_receipts",
            json!({"message":private_id})
        )["isError"],
        true
    );
    assert_eq!(
        f.call(
            f.outside.id,
            Ulid::new(),
            "message_receipts",
            json!({"message":private_id})
        )["isError"],
        true
    );
    let admin_page = data(f.call(
        oracle,
        Ulid::new(),
        "message_list",
        json!({"channel":format!("seats/{peer}/inbox")}),
    ));
    assert_eq!(admin_page["page"]["items"].as_array().unwrap().len(), 1);
    let broadcast = data(f.mutate(
        own,
        Ulid::new(),
        "message_send",
        json!({"destination":format!("swarms/{}/*",f.own.swarm),"kind":"chunk","text":"chunk"}),
    ));
    let broadcast_id = broadcast["message"]["envelope"]["id"].clone();
    let recipient = data(f.call(
        peer,
        Ulid::new(),
        "message_receipts",
        json!({"message":broadcast_id}),
    ));
    assert_eq!(recipient["page"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(recipient["page"]["items"][0]["recipient"], peer.to_string());
    let mut cursor = 0;
    let mut count = 0;
    loop {
        let page = data(f.call(
            own,
            Ulid::new(),
            "message_receipts",
            json!({"message":broadcast_id,"after":cursor,"limit":1}),
        ));
        count += page["page"]["items"].as_array().unwrap().len();
        if let Some(next) = page["page"]["next"].as_u64() {
            assert!(next > cursor);
            cursor = next;
        } else {
            break;
        }
    }
    assert_eq!(count, 3);
    assert_eq!(
        data(f.call(
            oracle,
            Ulid::new(),
            "message_receipts",
            json!({"message":broadcast_id})
        ))["page"]["items"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    data(f.mutate(
        oracle,
        Ulid::new(),
        "ch_grant",
        json!({"path":format!("seats/{peer}/inbox"),"seat":own,"rights":[]}),
    ));
    let denied = f.mutate(
        own,
        Ulid::new(),
        "message_send",
        json!({"destination":format!("seats/{peer}/inbox"),"text":"explicitly revoked DM"}),
    );
    assert_eq!(denied["isError"], true);
    assert!(denied.to_string().contains("write"));
    // Even a controller-created foreign sink in this tree cannot bypass the
    // registry's swarm fence at the W2.4 send boundary.
    let foreign_folder = format!("seats/{}", f.outside.id);
    data(f.mutate(
        oracle,
        Ulid::new(),
        "ch_link",
        json!({"node":{"path":foreign_folder,"kind":"folder"}}),
    ));
    let foreign_sink = format!("{foreign_folder}/inbox");
    data(f.mutate(
        oracle,
        Ulid::new(),
        "ch_link",
        json!({"node":{"path":foreign_sink,"kind":"sink"}}),
    ));
    let foreign = f.mutate(
        own,
        Ulid::new(),
        "message_send",
        json!({"destination":foreign_sink,"text":"no cross-swarm delivery"}),
    );
    assert_eq!(foreign["isError"], true);
    assert!(foreign.to_string().contains("swarm"));
    assert!(
        data(f.call(f.outside.id, Ulid::new(), "message_list", json!({})))["page"]["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        f.mutate(
            oracle,
            Ulid::new(),
            "ch_grant",
            json!({"path":format!("swarms/{}",f.own.swarm),"seat":f.outside.id,"rights":["write"]})
        )["isError"],
        true
    );
}

// keeps: decision #266
#[test]
fn mcp_mutation_argument_ids_are_visible_retryable_and_cannot_spoof_authority() {
    let f = Fixture::new();
    let own = f.own.id;
    let mut bridge = f.bridge(own);
    initialize(&mut bridge);
    let args = json!({"destination":format!("seats/{}/inbox",f.peer.id),"text":"fixture"});
    let minted = rpc(
        &mut bridge,
        2,
        "tools/call",
        json!({"name":"message_send","arguments":args}),
    );
    assert_eq!(minted["result"]["isError"], false);
    let op = minted["result"]["structuredContent"]["op_id"]
        .as_str()
        .unwrap()
        .parse::<Ulid>()
        .unwrap();
    assert_ne!(op, Ulid::nil());
    for invalid_id in [json!("not-a-ulid"), json!(Ulid::nil()), json!("#1")] {
        let mut invalid = args.clone();
        invalid["op_id"] = invalid_id;
        assert_eq!(
            rpc(
                &mut bridge,
                2,
                "tools/call",
                json!({"name":"message_send","arguments":invalid})
            )["error"]["code"],
            -32602
        );
    }
    let mut original = args.clone();
    original["op_id"] = json!(op);
    let first = rpc(
        &mut bridge,
        3,
        "tools/call",
        json!({"name":"message_send","arguments":original}),
    );
    assert_eq!(first["result"]["isError"], false);
    assert_eq!(first["result"], minted["result"]);
    let compatible = rpc(
        &mut bridge,
        4,
        "tools/call",
        json!({"name":"message_send","arguments":args,"_meta":{"bboxy450/op_id":op}}),
    );
    assert_eq!(compatible["result"], first["result"]);
    let reordered = rpc(
        &mut bridge,
        4,
        "tools/call",
        json!({"name":"message_send","arguments":{
            "text":"fixture","op_id":op,"destination":args["destination"]
        }}),
    );
    assert_eq!(reordered["result"], first["result"]);
    let changed = rpc(
        &mut bridge,
        4,
        "tools/call",
        json!({"name":"message_send","arguments":{
            "op_id":op,"destination":args["destination"],"text":"different"
        }}),
    );
    assert_eq!(changed["result"]["isError"], true);
    assert_eq!(
        changed["result"]["structuredContent"]["error"]["code"],
        "op_id_reused"
    );
    let mismatch = rpc(
        &mut bridge,
        5,
        "tools/call",
        json!({"name":"message_send","arguments":original,"_meta":{"bboxy450/op_id":Ulid::new()}}),
    );
    assert_eq!(mismatch["error"]["code"], -32602);
    assert!(
        mismatch["error"]["message"]
            .as_str()
            .unwrap()
            .contains("mismatch")
    );
    for (field, value) in [
        ("sender", json!(f.oracle.id)),
        ("role", json!("oracle")),
        ("operator", json!(true)),
        ("swarm_id", json!(f.outside.swarm)),
        ("process_generation", json!(2)),
    ] {
        let mut forged = args.clone();
        forged[field] = value;
        assert_eq!(
            f.mutate(own, Ulid::new(), "message_send", forged)["isError"],
            true
        );
    }
    for extra in [
        json!({"kind":"task"}),
        json!({"kind":"presence"}),
        json!({"text":"x".repeat(16385)}),
        json!({"text":"\u{1b}[escape"}),
    ] {
        let mut invalid = args.clone();
        invalid
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert_eq!(
            f.mutate(own, Ulid::new(), "message_send", invalid)["isError"],
            true
        );
    }
    assert_eq!(
        f.mutate(
            own,
            Ulid::new(),
            "message_send",
            json!({"destination":format!("swarms/{}/*",f.own.swarm),"text":"plain progress"})
        )["isError"],
        true
    );
    for (tool, args) in [
        ("message_list", json!({"limit":129})),
        ("message_receipts", json!({"message":op,"limit":0})),
        ("ch_ls", json!({"path":"../escape"})),
    ] {
        assert_eq!(f.call(own, Ulid::new(), tool, args)["isError"], true);
    }
    assert_eq!(
        data(f.call(own, Ulid::new(), "message_list", json!({})))["page"]["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn browser_pane_placement_is_explicit_in_tools_list() {
    let f = Fixture::new();
    for seat in [f.own.id, f.oracle.id] {
        let mut bridge = f.bridge(seat);
        initialize(&mut bridge);
        let catalogue = rpc(&mut bridge, 2, "tools/list", json!({}));
        let tools = catalogue["result"]["tools"].as_array().unwrap();
        let pane = tools.iter().find(|tool| tool["name"] == "browser_pane").unwrap();
        let help = pane["description"].as_str().unwrap();
        assert!(help.contains("new tab") && help.contains("same window"));
        assert!(help.contains("reuse") && help.contains("agent seat"));
        let split = &pane["inputSchema"]["properties"]["split"];
        assert_eq!(split["enum"], json!(["right", "bottom"]));
        let choices = split["description"].as_str().unwrap();
        assert!(choices.contains("side by side") && choices.contains("below"));
    }
}

#[cfg(not(all(feature = "browser", target_os = "macos")))]
#[test]
fn mcp_browser_tools_are_advertised_and_name_the_missing_build_flag() {
    let fixture = Fixture::new();
    for seat in [fixture.own.id, fixture.oracle.id] {
        let mut bridge = fixture.bridge(seat);
        initialize(&mut bridge);
        let catalogue = rpc(&mut bridge, 2, "tools/list", json!({}));
        let tools = catalogue["result"]["tools"].as_array().unwrap();
        for (name, arguments) in [
            ("browser_open", json!({"url":"about:blank"})),
            ("browser_pane", json!({"url":"about:blank"})),
            ("browser_cdp", json!({"method":"Runtime.evaluate"})),
            ("browser_screenshot", json!({})),
            ("browser_close", json!({})),
        ] {
            assert!(tools.iter().any(|tool| tool["name"] == name));
            let response = fixture.call(seat, Ulid::new(), name, arguments);
            assert_eq!(response["isError"], true);
            let error = &response["structuredContent"]["error"];
            assert_eq!(error["code"], "browser_unavailable");
            assert!(error["message"].as_str().unwrap().contains("BROWSER=1"));
        }
    }
}

// keeps: decision #266
#[test]
fn mcp_minted_read_ids_are_retryable_and_every_catalogue_explains_optional_ids() {
    let f = Fixture::new();
    for seat in [f.own.id, f.oracle.id] {
        let mut bridge = f.bridge(seat);
        initialize(&mut bridge);
        let catalogue = rpc(&mut bridge, 2, "tools/list", json!({}));
        for tool in catalogue["result"]["tools"].as_array().unwrap() {
            let schema = &tool["inputSchema"];
            let guidance = schema["properties"]["op_id"]["description"].as_str().unwrap();
            if matches!(tool["name"].as_str(), Some("browser_open" | "browser_pane" | "browser_cdp" | "browser_close")) {
                assert!(guidance.contains("correlation ID"));
            } else {
                assert!(guidance.contains("retry"));
            }
            assert!(
                schema["required"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|field| field != "op_id")
            );
        }
        let first = rpc(
            &mut bridge,
            3,
            "tools/call",
            json!({"name":"self_status","arguments":{}}),
        );
        assert_eq!(first["result"]["isError"], false);
        let id = first["result"]["structuredContent"]["op_id"]
            .as_str()
            .unwrap()
            .parse::<Ulid>()
            .unwrap();
        assert_ne!(id, Ulid::nil());
        let retry = rpc(
            &mut bridge,
            4,
            "tools/call",
            json!({"name":"self_status","arguments":{"op_id":id}}),
        );
        assert_eq!(retry["result"], first["result"]);
        let different_tool = rpc(
            &mut bridge,
            5,
            "tools/call",
            json!({"name":"seat_list","arguments":{"op_id":id}}),
        );
        assert_eq!(different_tool["result"]["isError"], true);
        assert_eq!(
            different_tool["result"]["structuredContent"]["error"]["code"],
            "op_id_reused"
        );
    }
}

// keeps: decision #266
#[test]
fn mcp_list_and_graph_pages_explain_authenticated_scope_and_empty_views() {
    let f = Fixture::new();
    let mut bridge = f.bridge(f.peer.id);
    initialize(&mut bridge);
    let expected = json!({
        "seat":f.peer.id,"role":f.peer.role.name,"class":f.peer.role.class
    });
    for (tool, args, reason) in [
        ("task_list", json!({}), "nothing_assigned"),
        ("graph_read", json!({"graph":"task"}), "nothing_assigned"),
        (
            "graph_read",
            json!({"graph":"markdown"}),
            "not_visible_to_role",
        ),
        ("message_list", json!({}), "nothing_yet"),
        (
            "seat_list",
            json!({"after":Ulid::from(u128::MAX)}),
            "nothing_yet",
        ),
    ] {
        let response = rpc(
            &mut bridge,
            2,
            "tools/call",
            json!({"name":tool,"arguments":args}),
        );
        assert_eq!(response["result"]["isError"], false, "{tool}: {response}");
        let value = &response["result"]["structuredContent"];
        assert_eq!(value["scope"], expected, "{tool}");
        assert_eq!(value["empty_reason"], reason, "{tool}");
        let line = value["empty_message"].as_str().unwrap();
        assert!(!line.is_empty() && !line.contains('\n'));
    }
    for (tool, args, collection) in [
        ("seat_list", json!({"limit":1}), "items"),
        (
            "ch_ls",
            json!({"path":format!("seats/{}/inbox",f.peer.id)}),
            "nodes",
        ),
        (
            "screen_read",
            json!({"seat_id":f.peer.id,"expected_process_generation":"1","limit_rows":1}),
            "rows",
        ),
        (
            "history_read",
            json!({"seat_id":f.peer.id,"expected_process_generation":"1","limit_records":1}),
            "records",
        ),
    ] {
        let response = rpc(
            &mut bridge,
            3,
            "tools/call",
            json!({"name":tool,"arguments":args}),
        );
        assert_eq!(response["result"]["isError"], false, "{tool}: {response}");
        let value = &response["result"]["structuredContent"];
        assert_eq!(value["scope"], expected, "{tool}");
        if value[collection].as_array().unwrap().is_empty() {
            assert_eq!(value["empty_reason"], "nothing_yet");
        } else {
            assert!(value.get("empty_reason").is_none());
        }
    }
    let denied = rpc(
        &mut bridge,
        4,
        "tools/call",
        json!({"name":"graph_read","arguments":{"graph":"execution"}}),
    );
    assert_eq!(denied["result"]["isError"], true);
    let mut oracle = f.bridge(f.oracle.id);
    initialize(&mut oracle);
    let folder = rpc(
        &mut oracle,
        5,
        "tools/call",
        json!({"name":"ch_ls","arguments":{"path":"channels"}}),
    );
    assert_eq!(folder["result"]["isError"], false);
    let folder = &folder["result"]["structuredContent"];
    assert_eq!(folder["nodes"], json!([]));
    assert_eq!(
        folder["scope"],
        json!({"seat":f.oracle.id,"role":"oracle","class":Class::Oracle})
    );
    assert_eq!(folder["empty_reason"], "nothing_yet");
}

// keeps: decision #266
#[test]
fn mcp_counts_have_a_basis_and_ack_ids_without_equating_acknowledgement_with_reading() {
    let f = Fixture::new();
    let mut sender = f.bridge(f.peer.id);
    let mut receiver = f.bridge(f.own.id);
    initialize(&mut sender);
    initialize(&mut receiver);
    let mut ids = Vec::new();
    for text in ["first", "second"] {
        let response = rpc(
            &mut sender,
            2,
            "tools/call",
            json!({"name":"message_send","arguments":{
                "destination":format!("seats/{}/inbox",f.own.id),"text":text
            }}),
        );
        assert_eq!(response["result"]["isError"], false);
        ids.push(response["result"]["structuredContent"]["message"]["envelope"]["id"].clone());
    }
    let first = rpc(
        &mut receiver,
        3,
        "tools/call",
        json!({"name":"message_list","arguments":{}}),
    );
    assert_eq!(first["result"]["isError"], false);
    let first = &first["result"]["structuredContent"];
    assert_eq!(first["unread"], json!({"count":2,"basis":"no_cursor_yet"}));
    assert_eq!(first["pending_ack"]["count"], 2);
    assert_eq!(first["pending_ack"]["ids"], json!(ids));
    assert_eq!(first["pending_ack"]["ids_truncated"], false);
    assert_eq!(
        first["pending_ack"]["action"],
        "call message_ack for each id listed"
    );
    let ack = rpc(
        &mut receiver,
        4,
        "tools/call",
        json!({"name":"message_ack","arguments":{"message":ids[0]}}),
    );
    assert_eq!(ack["result"]["isError"], false);
    let after = rpc(
        &mut receiver,
        5,
        "tools/call",
        json!({"name":"message_list","arguments":{}}),
    );
    let after = &after["result"]["structuredContent"];
    assert_eq!(after["unread"], json!({"count":2,"basis":"no_cursor_yet"}));
    assert_eq!(after["pending_ack"]["count"], 1);
    assert_eq!(after["pending_ack"]["ids"], json!([ids[1]]));
    let outbox = rpc(
        &mut sender,
        6,
        "tools/call",
        json!({"name":"message_list","arguments":{}}),
    );
    let outbox = &outbox["result"]["structuredContent"];
    assert_eq!(outbox["unread"], json!({"count":0,"basis":"no_cursor_yet"}));
    assert_eq!(outbox["pending_ack"]["count"], 0);
    let receipts = rpc(
        &mut sender,
        7,
        "tools/call",
        json!({"name":"message_receipts","arguments":{"message":ids[1]}}),
    );
    let receipts = &receipts["result"]["structuredContent"];
    assert_eq!(receipts["scope"]["seat"], json!(f.peer.id));
    assert!(receipts.get("empty_reason").is_none());
}

// keeps: decision #266
// Every tool takes `intent`: why the caller makes this call. It is recorded
// beside the call's audit and never reaches the tool, its result or its retry
// identity (operator, 2026-11-13).
#[test]
fn intent_is_recorded_beside_the_call_and_never_reaches_the_tool() {
    let f = Fixture::new();
    let mut bridge = f.bridge(f.own.id);
    initialize(&mut bridge);
    let catalogue = rpc(&mut bridge, 2, "tools/list", json!({}));
    for tool in catalogue["result"]["tools"].as_array().unwrap() {
        let schema = &tool["inputSchema"];
        assert_eq!(schema["properties"]["intent"]["type"], "string", "{}", tool["name"]);
        assert!(
            !schema["required"].as_array().unwrap().contains(&json!("intent")),
            "{} never requires it",
            tool["name"]
        );
    }
    let op = Ulid::new();
    let call = |intent: Value| json!({"name":"self_status","arguments":{"op_id":op,"intent":intent}});
    let first = rpc(&mut bridge, 3, "tools/call", call(json!("  check   my own\nrole before acting ")));
    assert_eq!(first["result"]["isError"], false, "{first}");
    // A retry worded differently is the same operation.
    let again = rpc(&mut bridge, 4, "tools/call", call(json!("same call, new words")));
    assert_eq!(again["result"]["isError"], false, "{again}");
    assert_eq!(
        again["result"]["structuredContent"]["seat"],
        first["result"]["structuredContent"]["seat"]
    );
    // Not a string, or empty: ignored, never a refusal.
    for odd in [json!(7), json!(""), json!(null)] {
        let reply = rpc(&mut bridge, 5, "tools/call", json!({"name":"self_status","arguments":{"intent":odd}}));
        assert_eq!(reply["result"]["isError"], false, "{reply}");
    }
    let long = rpc(&mut bridge, 6, "tools/call", json!({"name":"self_status","arguments":{"intent":"x".repeat(500)}}));
    assert_eq!(long["result"]["isError"], false, "{long}");
    let intents: Vec<Value> = f
        .audits(f.own.id, 9)
        .into_iter()
        .filter(|event| event.event.payload["kind"] == "intent")
        .map(|event| event.event.payload)
        .collect();
    assert_eq!(intents.len(), 3, "{intents:?}");
    assert_eq!(intents[0], json!({"kind":"intent","op_id":op,"tool":"self_status","intent":"check my own role before acting"}));
    assert_eq!(intents[1]["intent"], "same call, new words");
    assert_eq!(intents[2]["intent"].as_str().unwrap().chars().count(), 160);
}

// orient stays the size of the live swarm (specs/gaps-and-improvements #2): a
// closed seat's destinations are counted, not listed, and tools are names only.
#[test]
fn orient_lists_tool_names_only_and_counts_closed_seats_destinations() {
    let f = Fixture::new();
    let peer = f.peer.id.to_string();
    let before = data(f.call(f.own.id, Ulid::new(), "orient", json!({})));
    let listed = |orient: &Value| {
        orient["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["path"].as_str().unwrap().contains(&peer))
            .count()
    };
    assert!(listed(&before) > 0, "{before}");
    assert_eq!(before["closed_seat_destinations_omitted"], 0);
    assert!(
        before["tools"].as_array().unwrap().iter().all(|tool| tool
            .as_object()
            .unwrap()
            .keys()
            .eq(["name"])),
        "{}",
        before["tools"]
    );
    f.registry()
        .update(f.peer.id, |r| {
            r.lifecycle = bbt_mux::registry::Lifecycle::ClosedRetained;
            Ok(())
        })
        .unwrap();
    let after = data(f.call(f.own.id, Ulid::new(), "orient", json!({})));
    assert_eq!(listed(&after), 0, "{after}");
    assert_eq!(after["closed_seat_destinations_omitted"], listed(&before));
}

#[test]
fn mcp_destinations_explain_rights_and_write_only_reads_without_expanding_grants() {
    let f = Fixture::new();
    f.prepare_operator();
    operator_dm(&f, f.peer.id, "operator fixture asks");
    data(f.mutate(
        f.peer.id,
        Ulid::new(),
        "message_send",
        json!({"destination":"operator/inbox","text":"operator-only fixture"}),
    ));
    for seat in [f.oracle.id, f.own.id] {
        let mut bridge = f.bridge(seat);
        initialize(&mut bridge);
        let orient = rpc(&mut bridge, 2, "tools/call", json!({"name":"orient"}));
        assert_eq!(orient["result"]["isError"], false, "{orient}");
        let rows = orient["result"]["structuredContent"]["destinations"]
            .as_array()
            .unwrap();
        let rights =
            |path: &str| rows.iter().find(|row| row["path"] == path).unwrap()["rights"].clone();
        assert_eq!(rights("operator/inbox"), json!(["write-only"]));
        assert_eq!(
            rights(&format!("seats/{seat}/inbox")),
            json!(["read", "post"])
        );
        assert!(!rows.iter().any(|row| {
            row["path"]
                .as_str()
                .unwrap()
                .contains(&f.outside.id.to_string())
        }));
        for path in ["operator/inbox", "operator"] {
            for (tool, args) in [
                ("ch_ls", json!({"path":path})),
                ("message_list", json!({"channel":path})),
            ] {
                let denied = rpc(
                    &mut bridge,
                    3,
                    "tools/call",
                    json!({"name":tool,"arguments":args}),
                );
                assert_eq!(denied["result"]["isError"], true, "{tool}: {denied}");
                assert!(
                    denied["result"]["structuredContent"]["error"]["message"]
                        .as_str()
                        .unwrap()
                        .contains("write-only; it is in your destinations"),
                    "{denied}"
                );
            }
        }
    }
    assert!(
        operator_inbox(&f)
            .iter()
            .any(|text| text.contains("operator-only fixture"))
    );
    let mut worker = f.bridge(f.own.id);
    initialize(&mut worker);
    let peer = format!("seats/{}/inbox", f.peer.id);
    let first = rpc(&mut worker, 4, "tools/call", json!({"name":"orient"}));
    let rows = first["result"]["structuredContent"]["destinations"]
        .as_array()
        .unwrap();
    assert_eq!(
        rows.iter().find(|row| row["path"] == peer).unwrap()["rights"],
        json!(["write-only"])
    );
    let denied = rpc(
        &mut worker,
        5,
        "tools/call",
        json!({"name":"ch_ls","arguments":{"path":peer}}),
    );
    assert_eq!(denied["result"]["isError"], true);
    assert!(
        denied["result"]["structuredContent"]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("write-only; it is in your destinations")
    );
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "ch_grant",
        json!({"path":peer,"seat":f.own.id,"rights":[]}),
    ));
    let changed = rpc(&mut worker, 6, "tools/call", json!({"name":"orient"}));
    assert_eq!(changed["result"]["isError"], false);
    assert!(
        !changed["result"]["structuredContent"]["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["path"] == peer)
    );
    let send = rpc(
        &mut worker,
        7,
        "tools/call",
        json!({"name":"message_send","arguments":{"destination":peer,"text":"refused after revocation"}}),
    );
    assert_eq!(send["result"]["isError"], true);
    let page = data(f.call(f.peer.id, Ulid::new(), "message_list", json!({})));
    assert!(!texts(&page).contains("refused after revocation"));
    // The hint must not advertise a posting grant that was explicitly revoked.
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "ch_grant",
        json!({"path":"operator","seat":f.own.id,"rights":[]}),
    ));
    let changed = rpc(&mut worker, 8, "tools/call", json!({"name":"orient"}));
    assert_eq!(changed["result"]["isError"], false);
    assert!(
        changed["result"]["structuredContent"]["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["path"] != "operator/inbox")
    );
    let denied = rpc(
        &mut worker,
        9,
        "tools/call",
        json!({"name":"ch_ls","arguments":{"path":"operator/inbox"}}),
    );
    assert_eq!(denied["result"]["isError"], true);
    assert!(
        denied["result"]["structuredContent"]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("no posting grant")
    );
}

// keeps: decision #266
#[test]
fn mcp_orient_cold_start_names_identity_allowed_tools_tasks_counts_and_actions() {
    let f = Fixture::new();
    for record in [&f.own, &f.peer, &f.oracle] {
        let mut bridge = f.bridge(record.id);
        initialize(&mut bridge);
        let catalogue = rpc(&mut bridge, 2, "tools/list", json!({}));
        let response = rpc(&mut bridge, 3, "tools/call", json!({"name":"orient"}));
        assert_eq!(response["result"]["isError"], false, "{response}");
        let value = &response["result"]["structuredContent"];
        let agent = &value["agent"];
        let node = &agent["nodes"][0];
        assert_eq!(node["kind"], "agent", "{agent}");
        let source = node["source"].as_str().unwrap();
        assert!(source.contains(&record.id.to_string()));
        assert!(source.contains(&record.role.name));
        let paths: Vec<_> = value["tasks"]["items"].as_array().unwrap().iter().map(|row| &row["path"]).collect();
        let links: Vec<_> = agent["edges"].as_array().unwrap().iter().map(|edge| &edge["to"]).collect();
        assert_eq!(links, paths);
        assert_eq!(value["actor"]["seat_id"], json!(record.id));
        assert_eq!(value["actor"]["swarm_id"], json!(record.swarm));
        assert_eq!(value["actor"]["process_generation"], record.generation);
        assert_eq!(value["actor"]["role"], json!(record.role));
        assert_eq!(value["seat"]["record"]["name"], record.name);
        assert_eq!(
            value["scope"],
            json!({"seat":record.id,"role":record.role.name,"class":record.role.class})
        );
        let expected = catalogue["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| json!({"name":tool["name"]}))
            .collect::<Vec<_>>();
        // orient names the allowed tools; tools/list holds each description once.
        assert_eq!(value["tools"], json!(expected));
        let tools = value["tools"].as_array().unwrap();
        assert_eq!(
            tools.iter().any(|tool| tool["name"] == "ch_grant"),
            record.role.class == Class::Oracle
        );
        for tool in catalogue["result"]["tools"].as_array().unwrap() {
            let line = tool["description"].as_str().unwrap();
            assert!(!line.is_empty() && !line.contains('\n'));
        }
        assert_eq!(value["tasks"]["scope"], value["scope"]);
        if record.id == f.own.id {
            assert_eq!(value["tasks"]["items"][0]["id"], json!(f.task));
            assert!(value["tasks"].get("empty_reason").is_none());
        } else {
            assert_eq!(value["tasks"]["items"], json!([]));
            assert_eq!(value["tasks"]["empty_reason"], "nothing_assigned");
            assert!(!value["tasks"]["empty_message"].as_str().unwrap().is_empty());
        }
        assert_eq!(value["execution"]["scope"], value["scope"]);
        assert_eq!(value["channels"]["scope"], value["scope"]);
        assert_eq!(value["unread"], json!({"count":0,"basis":"no_cursor_yet"}));
        assert_eq!(value["pending_ack"]["count"], 0);
        assert_eq!(value["pending_ack"]["ids"], json!([]));
        assert_eq!(
            value["pending_ack"]["action"],
            "call message_ack for each id listed"
        );
        assert_eq!(
            value["operator"],
            "to reach the operator, reply with reply_to, or send to operator/inbox"
        );
        assert_eq!(
            value["feedback"],
            "email feedback about this system to singularity@bboxy450.lol"
        );
        assert_eq!(
            value["op_id_guidance"],
            "ids are minted for you unless you retry"
        );
        assert!(value.get("unread_count").is_none());
        assert!(value.get("pending_application_ack").is_none());
    }
}

// Work-item fixtures deliberately use local zsh PTYs and fixture MCP clients.
// They prove the protocol/terminal path, not a real model's first-turn behavior.
impl Fixture {
    fn task_file(&self, metadata: Value) -> bbt_mux::index::Document {
        let path = self
            .config
            .repository
            .join(format!(".bboxy/tasks/{}.md", self.task));
        std::fs::write(
            &path,
            format!(
                "---\n{}---\nOriginal brief: keep this body.\n",
                serde_yaml::to_string(&metadata).unwrap()
            ),
        )
        .unwrap();
        self.task_document()
    }
    fn task_document(&self) -> bbt_mux::index::Document {
        let path = format!("tasks/{}.md", self.task);
        bbt_mux::index::Document::parse(
            &path,
            &std::fs::read_to_string(self.config.repository.join(".bboxy").join(&path)).unwrap(),
        )
    }
    fn task_metadata(&self) -> Value {
        json!({"id":self.task,"type":"task","number":1,"title":"Fixture: quotes ' and colon: retained","status":"running",
            "assignee":format!("seat:{}",self.own.id),"delegated_by":format!("seat:{}",self.oracle.id),
            "verify":"true","allowed_paths":["fixture/**"],"custom":{"nested":["untouched",42]}})
    }
    fn task_path(&self) -> String {
        format!(".bboxy/tasks/{}.md", self.task)
    }
    fn report(&self, result: Value) -> Value {
        self.mutate(self.own.id,Ulid::new(),"task_report",json!({"task_path":self.task_path(),"summary":"Fixture report: verified","verify_result":result}))
    }
}
fn verification(command: &str, exit: i32, evidence: Value) -> Value {
    json!({"command":command,"exit_code":exit,"evidence":evidence})
}

// keeps: issue 43 — archive scoped historical records without inventing live owners.
#[test]
fn task_migration_operator_reconciles_unowned_and_retired_records_without_wakes() {
    use bbt_proto::{
        GuiReply,
        messaging::{TaskRequest, TaskResponse},
    };
    let f = Fixture::new();
    f.prepare_operator();
    for retired in [false, true] {
        let mut metadata = f.task_metadata();
        for field in ["assignee", "delegated_by"] {
            metadata.as_object_mut().unwrap().remove(field);
        }
        if retired {
            metadata["assignee"] = json!(format!("seat:{}", Ulid::new()));
            metadata["delegated_by"] = json!(format!("seat:{}", Ulid::new()));
        }
        metadata["status"] = json!("reported");
        let original = f.task_file(metadata);
        let inbox = data(f.call(f.own.id, Ulid::new(), "message_list", json!({})));
        let args = json!({"task_path":f.task_path(),"disposition":"implemented","reason":"Operator audited the landed implementation", "evidence":["77b190be: historical implementation"]});
        for seat in [f.own.id, f.oracle.id] {
            assert_eq!(
                f.mutate(seat, Ulid::new(), "task_reconcile", args.clone())["isError"],
                true
            );
        }
        let request = TaskRequest::Reconcile {
            task_path: f.task_path(),
            disposition: "implemented".into(),
            reason: "Operator audited the landed implementation".into(),
            evidence: vec!["77b190be: historical implementation".into()],
        };
        let result = f.gui_task(request.clone());
        assert!(
            matches!(
                result,
                GuiReply::Task {
                    response: TaskResponse::Applied,
                    ..
                }
            ),
            "{result:?}"
        );
        let changed = f.task_document();
        assert_eq!(changed.metadata["status"], "done");
        assert_eq!(changed.metadata["assignee"], original.metadata["assignee"]);
        assert_eq!(
            changed.metadata["delegated_by"],
            original.metadata["delegated_by"]
        );
        assert_eq!(changed.body, original.body);
        assert_eq!(
            changed.metadata["reconciliation"][0]["previous_status"],
            "reported"
        );
        assert_eq!(
            changed.metadata["reconciliation"][0]["fresh_accepted"],
            false
        );
        let record = data(knowledge_fetch(&f, f.oracle.id, &changed.path));
        verify_knowledge_record(&record);
        assert_eq!(
            inbox["page"],
            data(f.call(f.own.id, Ulid::new(), "message_list", json!({})))["page"]
        );
        let mut accepted = changed.metadata;
        accepted["status"] = json!("accepted");
        f.task_file(accepted);
        assert!(
            matches!(f.gui_task(request), GuiReply::Error {reason, ..} if reason.contains("fresh accepted verification"))
        );
        assert_eq!(f.task_document().metadata["status"], "accepted");
    }
}

#[test]
fn task_migration_reconciliation_preserves_acceptance_and_refuses_workers() {
    let f = Fixture::new();
    let mut metadata = f.task_metadata();
    metadata["acceptance"] = json!(["actual evidence"]);
    f.task_file(metadata);
    let args = json!({"task_path":f.task_path(),"disposition":"implemented","reason":"Historical audited implementation",
        "evidence":["source.rs:12 — retained mechanism"]});
    let unauthorized = f.call(f.own.id, Ulid::new(), "task_reconcile", args.clone());
    assert_eq!(unauthorized["isError"], true);
    assert_eq!(f.task_document().metadata["status"], "running");
    let inbox = data(f.call(f.own.id, Ulid::new(), "message_list", json!({})));
    data(f.mutate(f.oracle.id, Ulid::new(), "task_reconcile", args.clone()));
    let doc = f.task_document();
    assert_eq!(doc.metadata["status"], "done");
    assert_eq!(doc.metadata["reconciliation"][0]["fresh_accepted"], false);
    assert!(doc.metadata.get("verify_result").is_none());
    assert_eq!(
        inbox["page"],
        data(f.call(f.own.id, Ulid::new(), "message_list", json!({})))["page"]
    );
    assert_eq!(
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "task_accept",
            json!({"task_path":f.task_path()})
        )["isError"],
        true
    );

    let mut metadata = f.task_metadata();
    metadata["acceptance"] = json!(["actual evidence"]);
    f.task_file(metadata);
    refused(
        f.report(verification("wrong", 0, json!([]))),
        "does not match task verify",
    );
    for result in [
        verification("true", 1, json!([])),
        verification("true", 0, json!([])),
    ] {
        data(f.report(result));
        assert_eq!(
            f.mutate(
                f.oracle.id,
                Ulid::new(),
                "task_accept",
                json!({"task_path":f.task_path()})
            )["isError"],
            true
        );
    }
    data(f.report(verification(
        "true",
        0,
        json!([{"criterion":"actual evidence","reference":"test output: exit 0"}]),
    )));
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "task_accept",
        json!({"task_path":f.task_path()}),
    ));
    assert_eq!(f.task_document().metadata["status"], "accepted");
    assert_eq!(
        f.mutate(f.oracle.id, Ulid::new(), "task_reconcile", args)["isError"],
        true
    );
}

fn assert_item_signature(doc: &bbt_mux::index::Document, seat: Ulid) {
    use base64::Engine;
    use bbt_mux::messaging::keys::{LocalSeatKeys, SeatKeys};
    use ed25519_dalek::{Signature, Verifier};
    let mut front = doc.metadata.clone();
    let provenance = front.as_object_mut().unwrap().remove("provenance").unwrap();
    // The signer hashes sorted metadata (index.rs), independent of preserve_order.
    front.sort_all_objects();
    let front_hash = bbt_mux::store::digest(serde_yaml::to_string(&front).unwrap().as_bytes());
    let body_hash = bbt_mux::store::digest(doc.body.as_bytes());
    assert_eq!(
        provenance["frontmatter_digest"],
        format!("sha256:{front_hash}")
    );
    assert_eq!(provenance["digest"], format!("sha256:{body_hash}"));
    assert_eq!(provenance["signer"], format!("seat:{seat}"));
    let mut signed = b"DSSEv1 13 bboxy/item/v1 128 ".to_vec();
    signed.extend(format!("{front_hash}{body_hash}").as_bytes());
    let signature = Signature::try_from(
        base64::engine::general_purpose::STANDARD
            .decode(provenance["sig"].as_str().unwrap())
            .unwrap()
            .as_slice(),
    )
    .unwrap();
    LocalSeatKeys::new(key())
        .leaf(seat, 1)
        .unwrap()
        .verifying_key()
        .verify(&signed, &signature)
        .unwrap();
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_fixture_first_turn_orients_reports_and_retains_signed_task_receipts() {
    for harness in ["fixture-Claude", "fixture-Codex"] {
        let mut f = Fixture::new();
        let mut metadata = f.task_metadata();
        metadata["assignee"] = json!("none");
        metadata["status"] = json!("open");
        let original = f.task_file(metadata);
        let delegate = data(f.mutate(
            f.oracle.id,
            Ulid::new(),
            "task_delegate",
            json!({"task_path":f.task_path(),"seat_id":f.own.id,"role":"executor"}),
        ));
        assert_eq!(delegate["task_status"], "claimed");
        let mut bridge = f.bridge(f.own.id);
        assert!(rpc(&mut bridge,1,"initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":harness,"version":"1"},"capabilities":{}})).get("error").is_none());
        let orient = rpc(
            &mut bridge,
            2,
            "tools/call",
            json!({"name":"orient","arguments":{}}),
        );
        assert!(
            orient["result"]["structuredContent"]["tasks"]
                .to_string()
                .contains(&f.task.to_string())
        );
        let op = Ulid::new();
        let args = json!({"op_id":op,"task_path":f.task_path(),"summary":format!("{harness}: fixture report"),"commit":"0123456789012345678901234567890123456789","verify_result":verification("true",0,json!([]))});
        let first = rpc(
            &mut bridge,
            3,
            "tools/call",
            json!({"name":"task_report","arguments":args}),
        );
        assert_eq!(data(first["result"].clone())["task_status"], "reported");
        let source = f.task_document();
        assert!(source.body.starts_with(&original.body));
        assert_eq!(source.metadata["custom"], original.metadata["custom"]);
        assert_eq!(source.metadata["updated_by"], format!("seat:{}", f.own.id));
        assert_eq!(source.metadata["verify_result"]["exit_code"], 0);
        assert_item_signature(&source, f.own.id);
        assert_eq!(
            rpc(
                &mut bridge,
                4,
                "tools/call",
                json!({"name":"task_report","arguments":args})
            )["result"],
            first["result"]
        );
        let message: Ulid = first["result"]["structuredContent"]["message_ids"][0]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let inbox = data(f.call(f.oracle.id, Ulid::new(), "message_list", json!({})));
        let notice = inbox["page"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["envelope"]["id"] == message.to_string())
            .unwrap();
        assert_eq!(notice["envelope"]["kind"], "task");
        assert_eq!(notice["envelope"]["body"]["event"], "report");
        assert_eq!(notice["envelope"]["body"]["task_id"], f.task.to_string());
        assert_eq!(notice["envelope"]["priority_class"], "worker");
        let receipts = data(f.call(
            f.own.id,
            Ulid::new(),
            "message_receipts",
            json!({"message":message}),
        ));
        assert!(!receipts["page"]["items"].as_array().unwrap().is_empty());
        data(f.mutate(
            f.oracle.id,
            Ulid::new(),
            "message_ack",
            json!({"message":message}),
        ));
        let receipts = data(f.call(
            f.own.id,
            Ulid::new(),
            "message_receipts",
            json!({"message":message}),
        ));
        assert_eq!(
            receipts["page"]["items"][0]["evidence"],
            json!(bbt_mux::adapters::Evidence::ApplicationAcknowledged)
        );
        let audits = f.audits(f.own.id, 2);
        assert_eq!(audits[0].event.payload["tool"], "orient");
        assert_eq!(audits[1].event.payload["tool"], "task_report");
        f.restart();
        assert_eq!(
            f.mutate(f.own.id, op, "task_report", {
                let mut a = args.clone();
                a.as_object_mut().unwrap().remove("op_id");
                a
            }),
            first["result"]
        );
        assert_eq!(f.task_document().digest, source.digest);
        let changed = f.mutate(
            f.own.id,
            op,
            "task_report",
            json!({"task_path":f.task_path(),"summary":"different"}),
        );
        assert_eq!(
            changed["structuredContent"]["error"]["code"],
            "op_id_reused"
        );
    }
}

// keeps: decision #28
#[test]
fn mcp_task_accept_requires_matching_zero_verification_and_declared_criteria_only() {
    let f = Fixture::new();
    // These external fixture edits bypass the native writer. Observe their exact
    // digest before the next mutation instead of racing the asynchronous index.
    let write = |metadata| {
        let expected = f.task_file(metadata);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let observed = f.call(
                f.oracle.id,
                Ulid::new(),
                "knowledge_fetch",
                json!({"locator":f.task_path()}),
            );
            if observed["isError"] == false
                && observed["structuredContent"]["digest"] == expected.digest
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "fixture edit not indexed: {observed}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let mut metadata = f.task_metadata();
    metadata["acceptance"] = json!(["criterion 1",{"criterion":"specs/fixture.md:7","spec":"specs/fixture.md","line":7}]);
    write(metadata);
    let accept = || {
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "task_accept",
            json!({"task_path":f.task_path()}),
        )
    };
    assert_eq!(accept()["isError"], true);
    data(f.report(verification("true", 9, json!([]))));
    assert!(accept().to_string().contains("exit_code"));
    // A different command is refused at report time, with the right one named; the
    // earlier report stays as it was.
    let before = f.task_document().metadata["report"].clone();
    refused(
        f.report(verification("different command", 0, json!([]))),
        "does not match task verify; run `true`",
    );
    assert_eq!(f.task_document().metadata["report"], before);
    // Every result names what produced it: the reporter's role, class and harness.
    assert_eq!(before["produced_by"]["role"], f.own.role.name.as_str(), "{before}");
    assert_eq!(before["produced_by"]["class"], json!(f.own.role.class), "{before}");
    assert_eq!(before["produced_by"]["harness"], f.own.harness_kind.as_str(), "{before}");
    data(f.report(verification(
        "true",
        0,
        json!([{"criterion":"criterion 1","reference":"fixture.log:1 — exit 0"}]),
    )));
    assert!(accept().to_string().contains("specs/fixture.md:7"));
    assert_eq!(f.task_document().metadata["status"], "reported");
    data(f.report(verification(
        "true",
        0,
        json!([
            {"criterion":"criterion 1","reference":"fixture.rs:1"},
            {"criterion":"specs/fixture.md:7","reference":"fixture.log:2"}
        ]),
    )));
    assert_eq!(
        f.mutate(
            f.own.id,
            Ulid::new(),
            "task_accept",
            json!({"task_path":f.task_path()})
        )["isError"],
        true
    );
    let accepted = data(accept());
    assert_eq!(accepted["task_status"], "accepted");
    assert_eq!(accepted["hints"][0]["params"]["name"], "task_close");
    assert_eq!(f.task_document().metadata["status"], "accepted");
    // Accepted and done are frozen: Reject is live-only, like Report and Delegate.
    let reject = || {
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "task_reject",
            json!({"task_path":f.task_path(),"reason":"late rejection"}),
        )
    };
    assert!(reject().to_string().contains("closed task cannot be rejected"));
    assert_eq!(f.task_document().metadata["status"], "accepted");
    // task_close: accepted -> done, then hints guide seat close and worktree cleanup.
    let close = || {
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "task_close",
            json!({"task_path":f.task_path()}),
        )
    };
    let closed = data(close());
    assert_eq!(closed["task_status"], "done");
    assert_eq!(f.task_document().metadata["status"], "done");
    let names: Vec<_> = closed["hints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["params"]["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["seat_close", "workspace_audit"]);
    assert_eq!(
        closed["hints"][0]["params"]["arguments"]["seat_id"],
        f.own.id.to_string()
    );
    assert!(close().to_string().contains("only an accepted task can be closed"));
    assert_eq!(
        f.mutate(f.own.id, Ulid::new(), "task_close", json!({"task_path":f.task_path()}))["isError"],
        true,
        "workers cannot close tasks"
    );
    let mut done = f.task_metadata();
    done["status"] = json!("done");
    write(done);
    assert!(reject().to_string().contains("closed task cannot be rejected"));
    assert_eq!(f.task_document().metadata["status"], "done");
    // Legacy tasks without a criteria list still need the exact command and zero.
    write(f.task_metadata());
    data(f.report(verification("true", 0, json!([]))));
    assert_eq!(data(accept())["task_status"], "accepted");
    write(f.task_metadata());
    data(f.report(verification("true", 0, json!([]))));
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "task_reject",
        json!({"task_path":f.task_path(),"reason":"fixture evidence incomplete"}),
    ));
    assert_eq!(
        f.task_document().metadata["rejection"]["reason"],
        "fixture evidence incomplete"
    );
    let mut args = json!({"task_path":f.task_path(),"summary":"missing result"});
    let op = Ulid::new();
    args["op_id"] = json!(op);
    let mut bridge = f.bridge(f.own.id);
    initialize(&mut bridge);
    data(
        rpc(
            &mut bridge,
            2,
            "tools/call",
            json!({"name":"task_report","arguments":args}),
        )["result"]
            .clone(),
    );
    assert!(f.task_document().metadata.get("verify_result").is_none());
    assert!(accept().to_string().contains("recorded verify_result"));
}

// keeps: spec mcp-control-plane — task_list over the native provider is most
// recently changed first (frontmatter `updated`, then ID), `after` pages
// exactly, and a transition moves its task to the top.
#[test]
fn mcp_task_list_is_most_recently_changed_first_and_a_transition_moves_it_to_the_top() {
    let f = Fixture::new();
    let mut metadata = f.task_metadata();
    metadata["updated"] = json!("2026-10-01T00:00:00Z");
    f.task_file(metadata.clone());
    // Newer IDs changed earlier: ID order alone would list them backwards.
    let mut pair = [Ulid::new(), Ulid::new()];
    pair.sort();
    let [newer, newest] = pair;
    for (id, number, updated) in [
        (newer, 2, "2026-10-03T00:00:00Z"),
        (newest, 3, "2026-10-02T00:00:00.500Z"),
    ] {
        let mut other = metadata.clone();
        other["id"] = json!(id);
        other["number"] = json!(number);
        other["updated"] = json!(updated);
        std::fs::write(
            f.config.repository.join(format!(".bboxy/tasks/{id}.md")),
            format!(
                "---\n{}---\nBrief.\n",
                serde_yaml::to_string(&other).unwrap()
            ),
        )
        .unwrap();
    }
    rescan(&f);
    let list = |after: &Value| {
        data(f.call(
            f.oracle.id,
            Ulid::new(),
            "task_list",
            json!({"limit":2,"after":after}),
        ))
    };
    let ids = |page: &Value| -> Vec<String> {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let first = list(&Value::Null);
    assert_eq!(ids(&first), [newer.to_string(), newest.to_string()]);
    let rest = list(&first["next"]);
    assert_eq!(ids(&rest), [f.task.to_string()]);
    assert!(rest["next"].is_null());
    // The oldest change is reported now: it moves to the top.
    data(f.report(verification("true", 0, json!([]))));
    let moved = list(&Value::Null);
    assert_eq!(ids(&moved)[0], f.task.to_string());
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_task_reassignment_reauthorizes_history_and_refuses_foreign_or_ambiguous_scope() {
    // Use the task seeded before the index starts. A rewrite here can leave
    // task_list with an indexed digest that no longer matches the file.
    let f = Fixture::new();
    let old_read = Ulid::new();
    let old_list = Ulid::new();
    let old_orient = Ulid::new();
    let old_graph = Ulid::new();
    let list = data(f.call(f.own.id, old_list, "task_list", json!({})));
    assert_eq!(list["items"][0]["id"], json!(f.task));
    data(f.call(f.own.id, old_orient, "orient", json!({})));
    data(f.call(f.own.id, old_graph, "graph_read", json!({"graph":"task"})));
    data(f.call(f.own.id, old_read, "task_status", json!({"task_id":f.task})));
    let changed = data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "task_reassign",
        json!({"task_path":f.task_path(),"seat_id":f.peer.id}),
    ));
    assert_eq!(changed["message_ids"].as_array().unwrap().len(), 2);
    assert_eq!(
        f.task_document().metadata["assignee"],
        format!("seat:{}", f.peer.id)
    );
    assert_eq!(
        f.call(f.own.id, old_read, "task_status", json!({"task_id":f.task}))["isError"],
        true
    );
    for (op, tool, args) in [
        (old_list, "task_list", json!({})),
        (old_orient, "orient", json!({})),
        (old_graph, "graph_read", json!({"graph":"task"})),
    ] {
        assert_eq!(
            f.call(f.own.id, op, tool, args)["isError"],
            true,
            "retained {tool} must not disclose a released task"
        );
    }
    assert_eq!(
        f.report(verification("true", 0, json!([])))["isError"],
        true
    );
    let orient = data(f.call(f.own.id, Ulid::new(), "orient", json!({})));
    assert_eq!(orient["tasks"]["items"].as_array().unwrap().len(), 0);
    data(f.call(
        f.peer.id,
        Ulid::new(),
        "task_status",
        json!({"task_path":f.task_path()}),
    ));
    let tasks = data(f.call(f.peer.id, Ulid::new(), "task_list", json!({})));
    assert_eq!(tasks["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        f.call(
            f.peer.id,
            Ulid::new(),
            "task_list",
            json!({"assignee":f.own.id})
        )["isError"],
        true
    );
    for id in [f.own.id, f.peer.id] {
        let inbox = data(f.call(id, Ulid::new(), "message_list", json!({})));
        assert!(
            inbox["page"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["envelope"]["kind"] == "task")
        );
    }
    for (assignee, delegator) in [
        (
            json!(format!("seat:{}", f.outside.id)),
            json!(format!("seat:{}", f.oracle.id)),
        ),
        (json!("none"), Value::Null),
    ] {
        let mut meta = f.task_metadata();
        meta["assignee"] = assignee;
        meta["delegated_by"] = delegator;
        f.task_file(meta);
        assert_eq!(
            f.call(
                f.oracle.id,
                Ulid::new(),
                "task_status",
                json!({"task_path":f.task_path()})
            )["isError"],
            true
        );
    }
    let mut meta = f.task_metadata();
    meta["assignee"] = json!("none");
    f.task_file(meta);
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "task_delegate",
        json!({"task_path":f.task_path(),"seat_id":f.own.id}),
    ));
    let before = f.task_document().digest;
    for (tool, args) in [
        (
            "task_report",
            json!({"task_path":f.task_path(),"summary":"spoof","caller":f.oracle.id}),
        ),
        (
            "task_report",
            json!({"task_path":"../escape.md","summary":"escape"}),
        ),
        (
            "task_delegate",
            json!({"task_path":f.task_path(),"seat_id":f.outside.id}),
        ),
        (
            "task_delegate",
            json!({"task_path":f.task_path(),"seat_id":f.own.id,"role":"oracle"}),
        ),
    ] {
        assert_eq!(
            f.mutate(
                if tool == "task_report" {
                    f.own.id
                } else {
                    f.oracle.id
                },
                Ulid::new(),
                tool,
                args
            )["isError"],
            true
        );
    }
    assert_eq!(f.task_document().digest, before);
    assert!(
        f.runtime
            .block_on(f.client().control_call(
                f.own.id,
                2,
                Call {
                    op_id: Ulid::new(),
                    tool: "task_report".into(),
                    args: json!({"task_path":f.task_path(),"summary":"stale"})
                }
            ))
            .is_err()
    );
}

fn assert_claim_number_matches_actual_root(
    repository: &std::path::Path,
    claimed: &bbt_mux::index::Document,
) {
    fn records(path: &std::path::Path, out: &mut Vec<bbt_mux::index::Document>) {
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                records(&path, out);
            } else if path.extension().is_some_and(|extension| extension == "md") {
                out.push(bbt_mux::index::Document::parse(
                    path.to_str().unwrap(),
                    &std::fs::read_to_string(&path).unwrap(),
                ));
            }
        }
    }
    let mut docs = Vec::new();
    records(&repository.join(".bboxy"), &mut docs);
    let number = claimed.metadata["number"]
        .as_u64()
        .filter(|number| *number > 0)
        .expect("positive claim number");
    let mut numbers = std::collections::BTreeSet::new();
    for doc in &docs {
        assert!(
            numbers.insert(
                doc.metadata["number"]
                    .as_u64()
                    .filter(|number| *number > 0)
                    .expect("positive actual root record number")
            ),
            "duplicate record number in {}",
            doc.path
        );
    }
    if number > 3 {
        assert!(
            docs.iter().any(|doc| doc.id != claimed.id
                && doc.metadata["type"] == "artifact"
                && doc.metadata["observed"] == true
                && doc.metadata["last_observation_sequence"].as_str().is_some()
                && doc.metadata["number"]
                    .as_u64()
                    .is_some_and(|prior| prior < number)),
            "extra preceding record was not an actual provenance observation"
        );
    }
}

// Claims attach responsibility to an existing committed artifact. Ordinary
// drafts and arbitrary external URLs do not create that observation boundary.
fn prepare_knowledge_fixture_git(f: &Fixture) {
    if f.config.repository.join(".bboxy/.git").is_dir() {
        return;
    }
    // Use an ephemeral SSH signer, never the operator's GPG/Keychain identity.
    let key = f._temp.path().join("claim-signing");
    let ssh = if cfg!(target_os = "macos") {
        "/usr/bin/ssh-keygen"
    } else {
        "ssh-keygen"
    };
    let output = std::process::Command::new(ssh)
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(&key)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "private fixture key: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let allowed = f._temp.path().join("claim-signers");
    std::fs::write(
        &allowed,
        format!(
            "claim@example.invalid {}\n",
            std::fs::read_to_string(key.with_extension("pub"))
                .unwrap()
                .trim()
        ),
    )
    .unwrap();
    let kb = f.config.repository.join(".bboxy");
    let git = if cfg!(target_os = "macos") {
        "/usr/bin/git"
    } else {
        "git"
    };
    let run = |args: &[&str]| {
        let output = std::process::Command::new(git)
            .arg("-C")
            .arg(&kb)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "private knowledge Git: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    run(&["init", "--quiet", "--initial-branch=main", "--template="]);
    for (name, value) in [
        ("user.name", "Claim Fixture"),
        ("user.email", "claim@example.invalid"),
        ("gpg.format", "ssh"),
        ("gpg.ssh.program", ssh),
        ("user.signingkey", key.to_str().unwrap()),
        ("gpg.ssh.allowedSignersFile", allowed.to_str().unwrap()),
    ] {
        run(&["config", "--local", name, value]);
    }
}
fn committed_claim_fixture(f: &mut Fixture) -> (Ulid, String, String) {
    prepare_knowledge_fixture_git(f);
    let committed = data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "knowledge_commit",
        json!({"locators":[f.task_path()],"message":"Private claim fixture checkpoint"}),
    ));
    let anchor = &committed["artifact"];
    let id: Ulid = serde_json::from_value(anchor["id"].clone()).unwrap();
    let reference = format!("knowledge:commit/{}", anchor["commit"].as_str().unwrap());
    let digest = anchor["digest"].as_str().unwrap().to_owned();
    await_claim_projection(f, id);
    f.restart();
    (id, reference, digest)
}

fn await_claim_projection(f: &Fixture, id: Ulid) {
    let path = format!("artifacts/{id}.md");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let result = f.call(
            f.own.id,
            Ulid::new(),
            "knowledge_fetch",
            json!({"locator":path}),
        );
        if result["isError"] == false
            && result["structuredContent"]["frontmatter"]["observed"] == true
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "committed artifact was not projected: {result}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn claim_after_catalog_recovery(f: &Fixture, args: Value) -> (Ulid, Value) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let op = Ulid::new();
        let result = f.mutate(f.own.id, op, "artifact_claim", args.clone());
        if result["structuredContent"]["error"]["message"] != "artifact catalog recovery pending" {
            return (op, result);
        }
        assert!(Instant::now() < deadline, "{result}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn mcp_artifact_claim_resolves_a_committed_report_path_and_checkpoint_id() {
    let f = Fixture::new();
    f.task_file(f.task_metadata());
    let report = "reports/2026-10-31-claim-regression.md";
    data(f.mutate(
        f.own.id,
        Ulid::new(),
        "knowledge_write",
        json!({"path":report,"frontmatter":{
            "type":"report","task":"#1","commits":[],
            "verify":{"command":"true","exit_code":0},
            "author":format!("seat:{}", f.own.id),"created":"2026-10-31T00:00:00Z"
        },"body":"Checkpoint claim regression.\n"}),
    ));
    let claim = |f: &Fixture, reference: &str| {
        claim_after_catalog_recovery(
            f,
            json!({"kind":"file","ref":reference,"task":f.task_path()}),
        )
        .1
    };
    let draft = claim(&f, report);
    assert_eq!(draft["isError"], true);
    assert!(
        draft.to_string().contains("artifact_not_committed"),
        "{draft}"
    );
    assert!(f.task_document().metadata["artifacts"].is_null());

    prepare_knowledge_fixture_git(&f);
    // Allow this one report to be checkpointed in the private fixture Git.
    let ignore = f.config.repository.join(".bboxy/.gitignore");
    let rules = std::fs::read_to_string(&ignore).unwrap();
    std::fs::write(ignore, format!("{rules}!/reports/\n/reports/*\n!/{report}\n")).unwrap();
    let committed = data(f.mutate(
        f.own.id,
        Ulid::new(),
        "knowledge_commit",
        json!({"locators":[report],"message":"Checkpoint report for claim"}),
    ));
    let id: Ulid = serde_json::from_value(committed["artifact"]["id"].clone()).unwrap();
    let fetched = data(knowledge_fetch(&f, f.own.id, report));
    assert_eq!(fetched["publication_state"], "committed");
    assert_eq!(fetched["checkpoint"]["id"], id.to_string());
    await_claim_projection(&f, id);

    for reference in [report, &format!(".bboxy/{report}"), &id.to_string()] {
        let claimed = data(claim(&f, reference));
        assert_eq!(claimed["artifact_id"], id.to_string(), "{reference}");
    }
    assert_eq!(
        f.task_document().metadata["artifacts"],
        json!([format!("[[{id}]]")])
    );
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_artifact_claim_is_signed_linked_idempotent_and_never_reads_external_content() {
    let mut f = Fixture::new();
    let original = f.task_file(f.task_metadata());
    let (id, reference, digest) = committed_claim_fixture(&mut f);
    let (_, rejected) = claim_after_catalog_recovery(
        &f,
        json!({"kind":"pr","ref":"https://invalid.example/review/123?literal=':","task":f.task_path()}),
    );
    assert_eq!(rejected["isError"], true);
    assert!(
        rejected.to_string().contains("artifact_not_committed"),
        "{rejected}"
    );
    assert_eq!(f.task_document().digest, original.digest);
    let args = json!({"kind":"file","ref":reference,"digest":digest,"task":f.task_path()});
    let (op, first) = claim_after_catalog_recovery(&f, args.clone());
    let claimed = data(first.clone());
    assert_eq!(claimed["artifact_id"], id.to_string());
    let path = f
        .config
        .repository
        .join(format!(".bboxy/artifacts/{id}.md"));
    let source = std::fs::read_to_string(&path).unwrap();
    let artifact = bbt_mux::index::Document::parse(&format!("artifacts/{id}.md"), &source);
    assert_claim_number_matches_actual_root(&f.config.repository, &artifact);
    assert_eq!(
        artifact.metadata["produced_by"],
        format!("seat:{}", f.own.id)
    );
    assert_eq!(artifact.metadata["for"], json!([format!("[[{}]]", f.task)]));
    assert_item_signature(&artifact, f.own.id);
    let task = f.task_document();
    assert_eq!(task.body, original.body);
    assert_eq!(task.metadata["custom"], original.metadata["custom"]);
    assert_eq!(task.metadata["artifacts"], json!([format!("[[{id}]]")]));
    assert_item_signature(&task, f.own.id);
    assert_eq!(
        f.mutate(f.own.id, op, "artifact_claim", args.clone()),
        first
    );
    f.restart();
    assert_eq!(
        f.mutate(f.own.id, op, "artifact_claim", args.clone()),
        first
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    assert_eq!(f.task_document().digest, task.digest);
    assert_eq!(
        f.mutate(
            f.own.id,
            op,
            "artifact_claim",
            json!({"kind":"file","ref":"changed"})
        )["structuredContent"]["error"]["code"],
        "op_id_reused"
    );
    assert_eq!(
        f.mutate(
            f.own.id,
            Ulid::new(),
            "artifact_claim",
            json!({"kind":"file","ref":"fixture","produced_by":f.oracle.id})
        )["isError"],
        true
    );
    let index_log = EventLog::open(&f.config.run_dir.join("index")).unwrap();
    assert!(index_log.verify_chain().unwrap() >= 4);
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_task_partial_wake_stays_unknown_after_restart_and_never_rewrites_the_file() {
    let mut f = Fixture::new();
    f.task_file(f.task_metadata());
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "ch_grant",
        json!({"path":format!("seats/{}/inbox",f.oracle.id),"seat":f.own.id,"rights":[]}),
    ));
    let op = Ulid::new();
    let args = json!({"task_path":f.task_path(),"summary":"written but wake denied","verify_result":verification("true",0,json!([]))});
    let unknown = f.mutate(f.own.id, op, "task_report", args.clone());
    assert_eq!(unknown["structuredContent"]["status"], "unknown");
    assert!(unknown.to_string().contains("frontmatter written"));
    let written = f.task_document();
    assert_eq!(written.metadata["status"], "reported");
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "ch_grant",
        json!({"path":format!("seats/{}/inbox",f.oracle.id),"seat":f.own.id,"rights":["write"]}),
    ));
    f.restart();
    assert_eq!(f.mutate(f.own.id, op, "task_report", args), unknown);
    assert_eq!(f.task_document().digest, written.digest);
    assert!(
        data(f.call(f.oracle.id, Ulid::new(), "message_list", json!({})))["page"]["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

// keeps: spec mcp-control-plane
#[test]
#[ignore = "acceptance driver supplies the prebuilt bbt-doc corpus test binary"]
fn mcp_work_item_writer_outputs_pass_the_actual_bbt_doc_corpus_check() {
    let mut f = Fixture::new();
    f.task_file(f.task_metadata());
    let (_, reference, _) = committed_claim_fixture(&mut f);
    data(f.report(verification("true", 0, json!([]))));
    data(f.mutate(
        f.own.id,
        Ulid::new(),
        "artifact_claim",
        json!({"kind":"file","ref":reference,"task":f.task_path()}),
    ));
    let decision = knowledge_create(
        &f,
        f.oracle.id,
        "decision",
        "decisions/writer-corpus.md",
        "A decision created through the seat's knowledge tool.\n",
    );
    assert_eq!(
        decision["path"],
        format!(
            "decisions/d{}-writer-corpus.md",
            decision["number"].as_u64().unwrap()
        )
    );
    let binary =
        std::env::var_os("BBOXY_DOC_CORPUS_TEST_BINARY").expect("prebuild the bbt-doc corpus test");
    let output = std::process::Command::new(binary)
        .args(["--exact", "real_bboxy_frontmatter_parses", "--nocapture"])
        .env("BBOXY_DOC_CORPUS_ROOT", &f.config.repository)
        .output()
        .unwrap();
    println!(
        "writer corpus child exit {:?}\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("positive unique numbers, 0 errors"));
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_artifact_partial_write_remains_unknown_and_is_not_reexecuted() {
    let mut f = Fixture::new();
    let original = f.task_file(f.task_metadata());
    let (id, reference, _) = committed_claim_fixture(&mut f);
    let db = rusqlite::Connection::open(f.config.run_dir.join("index/events.sqlite")).unwrap();
    db.execute_batch(&format!("CREATE TRIGGER fixture_task_write_failure BEFORE INSERT ON events WHEN NEW.subject='doc/{}/write_prepared' BEGIN SELECT RAISE(ABORT,'fixture task write failure'); END;",f.task)).unwrap();
    let op = Ulid::new();
    let args = json!({"kind":"file","ref":reference,"task":f.task_path()});
    let unknown = f.mutate(f.own.id, op, "artifact_claim", args.clone());
    assert_eq!(unknown["structuredContent"]["status"], "unknown");
    let artifact_path = f
        .config
        .repository
        .join(format!(".bboxy/artifacts/{id}.md"));
    let written = std::fs::read_to_string(&artifact_path).unwrap();
    assert_claim_number_matches_actual_root(
        &f.config.repository,
        &bbt_mux::index::Document::parse("artifact.md", &written),
    );
    assert_eq!(f.task_document().digest, original.digest);
    db.execute_batch("DROP TRIGGER fixture_task_write_failure")
        .unwrap();
    drop(db);
    f.restart();
    assert_eq!(f.mutate(f.own.id, op, "artifact_claim", args), unknown);
    assert_eq!(std::fs::read_to_string(artifact_path).unwrap(), written);
    assert_eq!(f.task_document().digest, original.digest);
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_work_item_audit_admission_failure_executes_no_frontmatter_write() {
    let f = Fixture::new();
    let original = f.task_file(f.task_metadata());
    // Open the actual per-seat journal through a read before installing its
    // controlled fault. Its failed admission transaction must roll back.
    data(f.call(
        f.own.id,
        Ulid::new(),
        "task_status",
        json!({"task_path":f.task_path()}),
    ));
    let db = rusqlite::Connection::open(
        f.config
            .run_dir
            .join(format!("seat-{}/object.sqlite", f.own.id)),
    )
    .unwrap();
    db.execute_batch("CREATE TRIGGER fixture_work_audit_failure BEFORE INSERT ON kv WHEN substr(NEW.key,1,14)='control/audit/' BEGIN SELECT RAISE(ABORT,'fixture audit failure'); END;").unwrap();
    let call = Call {
        op_id: Ulid::new(),
        tool: "task_report".into(),
        args: json!({"task_path":f.task_path(),"summary":"must not write"}),
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    let result = loop {
        let result = f
            .runtime
            .block_on(f.client().control_call(f.own.id, 1, call.clone()));
        if !matches!(&result,Ok(value) if value["structuredContent"]["error"]["code"]=="workspace_pending")
        {
            break result;
        }
        assert!(
            Instant::now() < deadline,
            "workspace never settled before audit fault admission"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(result.is_err());
    assert_eq!(f.task_document().digest, original.digest);
    db.execute_batch("DROP TRIGGER fixture_work_audit_failure")
        .unwrap();
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_work_item_signing_hold_keeps_the_original_file_and_terminals() {
    struct Denied;
    impl bbt_mux::identity::DeviceKeyStore for Denied {
        fn custody(&self) -> bbt_mux::identity::Custody {
            bbt_mux::identity::Custody::Memory
        }
        fn load(&self, _: Ulid) -> bbt_mux::identity::Result<Option<SigningKey>> {
            Err(bbt_mux::identity::PendingReason::KeychainInteractionRequired)
        }
        fn create(&self, _: Ulid, _: &SigningKey) -> bbt_mux::identity::Result<()> {
            Err(bbt_mux::identity::PendingReason::KeychainInteractionRequired)
        }
    }
    let mut f = Fixture::new();
    let original = f.task_file(f.task_metadata());
    f.logic.take().unwrap().shutdown().unwrap();
    f.logic = Some(
        Logic::start_custodied_with_store(
            f.connection(),
            f.config.clone(),
            std::sync::Arc::new(Denied),
            f.runtime.handle(),
        )
        .unwrap(),
    );
    let held = f.report(verification("true", 0, json!([])));
    assert_eq!(held["structuredContent"]["error"]["code"], "held");
    assert!(held.to_string().contains("signing held"));
    assert_eq!(f.task_document().digest, original.digest);
    assert_eq!(f.runtime.block_on(f.client().gui_seats()).unwrap().len(), 4);
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_oracle_controls_remain_seat_bound_through_the_ctl_alias() {
    let f = Fixture::new();
    let layout = data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "ctl",
        json!({"command":"layout_read","arguments":{}}),
    ));
    assert_eq!(layout["ui_attached"], false);
    let ids: Vec<_> = layout["seats"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["seat_id"].clone())
        .collect();
    assert_eq!(ids.len(), 3);
    assert!(!ids.contains(&json!(f.outside.id)));
    for (caller, tool, args, reason) in [
        (
            f.own.id,
            "ctl",
            json!({"command":"seat_list","arguments":{}}),
            "oracle-class",
        ),
        (
            f.oracle.id,
            "ctl",
            json!({"command":"app_stop","arguments":{}}),
            "unsupported ctl",
        ),
        (
            f.oracle.id,
            "ctl",
            json!({"command":"seat_focus","arguments":f.target(f.outside.id)}),
            "outside caller swarm",
        ),
        (
            f.oracle.id,
            "seat_focus",
            json!({"seat_id":f.peer.id,"expected_process_generation":"2"}),
            "stale target",
        ),
        (
            f.own.id,
            "seat_close",
            f.target(f.peer.id),
            "oracle-class authority",
        ),
        (
            f.oracle.id,
            "ctl",
            json!({"command":"seat_close","arguments":f.target(f.outside.id)}),
            "outside caller swarm",
        ),
        (
            f.oracle.id,
            "seat_close",
            f.target(f.oracle.id),
            "cannot close itself",
        ),
    ] {
        refused(f.mutate(caller, Ulid::new(), tool, args), reason);
    }
    let no_window = f.mutate(f.oracle.id, Ulid::new(), "seat_focus", f.target(f.peer.id));
    assert_eq!(
        no_window["structuredContent"]["error"]["code"],
        "unavailable"
    );
    let no_window = f.mutate(f.oracle.id, Ulid::new(), "seat_close", f.target(f.peer.id));
    assert_eq!(
        no_window["structuredContent"]["error"]["code"],
        "unavailable"
    );
    // Architect is an Oracle-class preset; the authenticated class, not the
    // role string provided by a caller, determines control access.
    f.registry()
        .update(f.oracle.id, |r| {
            r.role.name = "architect".into();
            Ok(())
        })
        .unwrap();
    assert_eq!(
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "ctl",
            json!({"command":"layout_read","arguments":{}})
        )["isError"],
        false
    );
}

// keeps: spec mcp-control-plane
#[test]
#[ignore = "#327 B2: real terminal boundary; make test-oracle-control"]
fn mcp_oracle_split_runs_without_a_ui_and_replays_after_logic_restart() {
    isolated_seat_fixture("orchestrate");
}

fn seat_orchestration_fixture() {
    use bbt_proto::seat_state::{Placement, Side};
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    std::fs::write(home.join(".zshrc"), "printf 'ORCHESTRATED\\n'\n").unwrap();
    let mut f = Fixture::real();
    let baseline = f.registry().list().unwrap().len();
    let first = data(f.mutate(f.oracle.id,Ulid::new(),"ctl",json!({"command":"seat_spawn","arguments":{"swarm_id":f.own.swarm,"approved_profile":"zsh","cwd":f._temp.path(),"name":"Oracle helper"}})));
    let anchor: Ulid = serde_json::from_value(first["seat_id"].clone()).unwrap();
    f.wait_screen(anchor, "ORCHESTRATED");
    let tab = match f.registry().get(anchor).unwrap().launch_placement.unwrap() {
        Placement::NewTab { tab } => tab,
        _ => panic!("expected tab"),
    };
    refused(f.mutate(f.oracle.id,Ulid::new(),"seat_spawn",json!({"swarm_id":f.own.swarm,"approved_profile":"zsh","cwd":f._temp.path(),"tab_id":Ulid::from(tab.0.0)})),"already occupied");
    let page = data(f.mutate(f.oracle.id, Ulid::new(), "layout_read", json!({"limit":1})));
    assert_eq!(page["seats"].as_array().unwrap().len(), 1);
    let next = data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "layout_read",
        json!({"after":page["next"],"limit":1}),
    ));
    assert_ne!(page["seats"][0]["seat_id"], next["seats"][0]["seat_id"]);

    let mut receipts = vec![];
    for (side, label) in [(Side::Right, "right"), (Side::Bottom, "bottom")] {
        let op = Ulid::new();
        let args = json!({"swarm_id":f.own.swarm,"approved_profile":"zsh","cwd":f._temp.path(),"seat_id":anchor,"expected_process_generation":"1","side":label,"tab_id":Ulid::from(tab.0.0)});
        let result = f.mutate(
            f.oracle.id,
            op,
            "ctl",
            json!({"command":"seat_split","arguments":args}),
        );
        let value = data(result.clone());
        let seat: Ulid = serde_json::from_value(value["seat_id"].clone()).unwrap();
        assert_eq!(seat.timestamp_ms(), op.timestamp_ms());
        assert_eq!(
            f.registry().get(seat).unwrap().launch_placement,
            Some(Placement::Split {
                tab,
                target: bbt_proto::SeatId::from_u128(anchor.0),
                target_generation: 1,
                side
            })
        );
        f.wait_screen(seat, "ORCHESTRATED");
        assert_eq!(
            f.mutate(f.oracle.id, op, "seat_split", args.clone()),
            result
        );
        receipts.push((op, args, result));
    }
    let mut invalid = receipts[0].1.clone();
    invalid["seat_id"] = json!(f.outside.id);
    refused(
        f.mutate(f.oracle.id, Ulid::new(), "seat_split", invalid),
        "outside caller swarm",
    );
    let mut invalid = receipts[0].1.clone();
    invalid["expected_process_generation"] = json!("2");
    refused(
        f.mutate(f.oracle.id, Ulid::new(), "seat_split", invalid),
        "stale target",
    );
    let mut invalid = receipts[0].1.clone();
    invalid["tab_id"] = json!(Ulid::new());
    refused(
        f.mutate(f.oracle.id, Ulid::new(), "seat_split", invalid),
        "tab changed",
    );
    assert_eq!(f.registry().list().unwrap().len(), baseline + 3);
    f.restart();
    for (op, args, result) in receipts {
        assert_eq!(f.mutate(f.oracle.id, op, "seat_split", args), result);
    }
    assert_eq!(f.registry().list().unwrap().len(), baseline + 3);
}

fn isolated_seat_fixture(mode: &str) {
    // Darwin sockaddr_un is 104 bytes; this fixture owns a short private HOME.
    let temp = if mode.starts_with("harness") {
        tempfile::Builder::new()
            .prefix("bhx-")
            .tempdir_in("/tmp")
            .unwrap()
    } else {
        tempfile::tempdir().unwrap()
    };
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "mcp::mcp_seat_isolated_process",
            "--ignored",
            "--nocapture",
        ])
        .env_clear()
        .env("HOME", temp.path())
        .env("PATH", "/usr/bin:/bin")
        .env("CLAUDE_CONFIG_DIR", temp.path().join("claude"))
        .env("CODEX_HOME", temp.path().join("codex"))
        .env("BBOXY_TEST_CUSTODY", "memory")
        .env("BBOXY_MCP_SEAT_FIXTURE", mode);
    if mode.starts_with("harness") {
        let profiles = temp.path().join(".bboxy450-harness/profiles");
        std::fs::create_dir_all(&profiles).unwrap();
        let profile = if mode == "harness-status-phase" {
            "claude.md"
        } else {
            "codex.md"
        };
        std::fs::write(profiles.join(profile), "---\nname: Scripted fixture\n---\n").unwrap();
        if let Some(control) = std::env::var_os("BBOXY_RICH_TEST_CONTROL") {
            command.env("BBOXY_RICH_TEST_CONTROL", control);
        }
        command.env(
            "BBOXY_HARNESS_TEST_BIN",
            std::env::var_os("BBOXY_HARNESS_TEST_BIN")
                .expect("make test-harness-native builds the harness"),
        );
    }
    // Leave the child time to report its own 120-second guard and clean up.
    let (status, stdout, stderr) = bounded_client(command, Duration::from_secs(240), &temp);
    assert!(
        status.success(),
        "isolated {mode}: {status}\n{}\n{}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    );
    if mode.starts_with("harness") {
        for line in String::from_utf8_lossy(&stderr)
            .lines()
            .filter(|line| line.starts_with("harness-native:"))
        {
            eprintln!("{line}");
        }
    }
}

// keeps: spec mcp-control-plane
#[test]
#[ignore = "#327 B2/B4: real terminal/native boundary; scripts/night-test-boundaries.sh"]
fn mcp_seat_spawn_runs_once_with_isolated_home_and_existing_wiring() {
    isolated_seat_fixture("spawn");
}

// keeps: decision #262
#[test]
fn mcp_spawn_refuses_unknown_roles_before_admitting_a_seat() {
    let fixture = Fixture::new();
    let count = fixture.registry().list().unwrap().len();
    for (kind, role, reason) in [
        ("codex", "unknown", "unknown_role_preset"),
        ("pi", "missing", "unknown_role_preset"),
        ("zsh", "director", "unknown_role_preset"),
    ] {
        refused(
            fixture.mutate(
                fixture.oracle.id,
                Ulid::new(),
                "seat_spawn",
                json!({"swarm_id":fixture.own.swarm,"approved_profile":kind,"cwd":fixture._temp.path(),"role":role}),
            ),
            reason,
        );
        assert_eq!(fixture.registry().list().unwrap().len(), count);
    }
}

// keeps: spec mcp-control-plane
#[test]
#[ignore = "#327 B2/B4: real terminal/native boundary; scripts/night-test-boundaries.sh"]
fn mcp_seat_native_interrupt_is_bounded_audited_and_never_replayed() {
    isolated_seat_fixture("native");
}

// keeps: spec mcp-control-plane
#[test]
#[ignore = "subprocess fixture; parent supplies a disposable HOME and no credential environment"]
fn mcp_seat_isolated_process() {
    match std::env::var("BBOXY_MCP_SEAT_FIXTURE").unwrap().as_str() {
        "spawn" => seat_spawn_fixture(),
        mode @ ("spawn-default-seat" | "spawn-default-split" | "spawn-default-sudo") => {
            launch_tests::spawn_default_fixture(mode);
        }
        "orchestrate" => seat_orchestration_fixture(),
        "native" => seat_native_fixture(),
        "harness" => seat_harness_fixture(false, None, false),
        "harness-owner" => seat_harness_fixture(true, None, false),
        "harness-status" => seat_harness_fixture(false, Some(false), false),
        "harness-status-log" => seat_harness_fixture(false, Some(true), false),
        "harness-crash" => seat_harness_fixture(false, Some(false), true),
        "harness-agent-exit" => seat_harness_agent_exit_fixture(),
        "harness-status-phase" => harness_status::run(),
        _ => panic!("unknown fixture mode"),
    }
}

// keeps: harness interfaces/embed-seat.md §4/§6; HarnessEmbedLifecycle (imported).
#[test]
#[ignore = "real private PTY; make test-harness-native builds the pinned harness and runs this in full CI"]
fn mcp_harness_seat_completes_and_closes_without_orphans() {
    isolated_seat_fixture("harness");
}

// keeps: app-harness #348; HarnessReportedStatus. Both runs use a real, quiet
// tool beyond 20 seconds. Relocated logs prove OSC alone; JSON mode proves log alone.
#[test]
#[ignore = "real private PTY and scripted tool; make test-harness-native"]
fn mcp_harness_seat_status_survives_quiet_tool() {
    isolated_seat_fixture("harness-status");
    isolated_seat_fixture("harness-status-log");
}

// Only exact process groups created and recorded by this private fixture.
struct OwnedHarnessGroups(Vec<i32>);
impl Drop for OwnedHarnessGroups {
    fn drop(&mut self) {
        for pgid in &self.0 {
            // SAFETY: each group was recorded from this fixture's own live child.
            unsafe {
                libc::kill(-*pgid, libc::SIGKILL);
            }
        }
    }
}

// keeps: harness embed-seat §3/§6; HarnessCancelTreeGroup and HarnessEmbedLifecycle.
#[test]
#[ignore = "real private PTY; make test-harness-native runs both close routes"]
fn mcp_harness_seat_owner_close_retires_hup_ignoring_tool_and_recovers() {
    isolated_seat_fixture("harness-owner");
}

#[test]
#[ignore = "real private PTY and planned harness crash; make test-harness-native"]
fn mcp_harness_seat_crash_resumes_and_continues_once() {
    isolated_seat_fixture("harness-crash");
}

#[test]
#[ignore = "real private PTY and ACP agent; make test-harness-native"]
fn mcp_harness_seat_agent_exit_notifies_claim_delegator_once() {
    isolated_seat_fixture("harness-agent-exit");
}

fn seat_harness_agent_exit_fixture() {
    use std::os::unix::fs::PermissionsExt;
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let binary = PathBuf::from(std::env::var_os("BBOXY_HARNESS_TEST_BIN").unwrap());
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../bboxy450-harness/tests/fixtures/acp-agent/fake_agent.py")
        .canonicalize()
        .unwrap();
    let profiles = home.join(".bboxy450-harness/profiles");
    std::fs::create_dir_all(&profiles).unwrap();
    let command = json!(["/usr/bin/python3", "-I", fixture, "retry-terminal-close"]);
    std::fs::write(
        profiles.join("exit-fixture.md"),
        format!(
            "---\nname: ACP exit fixture\nprovider: acp-agent\nagent:\n  command: {command}\n---\n"
        ),
    )
    .unwrap();
    let bin = home.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let shim = bin.join("bboxy450-harness");
    let launcher = format!(
        "#!/usr/bin/python3\nBINARY = {}\n",
        serde_json::to_string(&binary).unwrap()
    ) + r#"import os, sys
args = sys.argv[1:]
at = args.index('--mcp-config')
del args[at:at+2]
os.execv(BINARY, [BINARY, *args])
"#;
    std::fs::write(&shim, launcher).unwrap();
    std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(
        home.join(".zprofile"),
        format!("export PATH='{}':$PATH\n", bin.display()),
    )
    .unwrap();
    let mut f = Fixture::real();
    let spawn = data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "seat_spawn",
        json!({
            "swarm_id": f.own.swarm, "approved_profile": "bboxy450-harness",
            "harness_profile": "exit-fixture", "cwd": f._temp.path()
        }),
    ));
    assert_eq!(spawn["status"], "applied", "{spawn}");
    let seat: Ulid = serde_json::from_value(spawn["seat_id"].clone()).unwrap();
    // Hold the delegator's outgoing wake so scripted PTY input owns the first turn.
    f.registry()
        .update(f.oracle.id, |record| {
            record.muted = true;
            Ok(())
        })
        .unwrap();
    // Use the indexed task mutation so the recipient lookup sees the claim.
    let claim = data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "task_reassign",
        json!({"task_path": f.task_path(), "seat_id": seat}),
    ));
    assert_eq!(claim["task_status"], "claimed", "{claim}");
    let indexed = data(f.call(
        seat,
        Ulid::new(),
        "task_list",
        json!({"status": "claimed", "assignee": format!("seat:{seat}")}),
    ));
    assert_eq!(indexed["items"][0]["id"], json!(f.task), "{indexed}");
    f.wait_screen(seat, "session ");
    f.runtime
        .block_on(f.client().gui_input(
            seat,
            1,
            Ulid::new(),
            b"start the foreground command\r".to_vec(),
        ))
        .unwrap();
    let until = Instant::now() + Duration::from_secs(8);
    let sessions = home.join(".bboxy450-harness/sessions");
    let journal_has = |predicate: fn(Value) -> bool| {
        std::fs::read_dir(&sessions)
            .unwrap()
            .flatten()
            .any(|entry| {
                entry.path().extension().is_some_and(|ext| ext == "jsonl")
                    && std::fs::read_to_string(entry.path()).is_ok_and(|log| {
                        log.lines()
                            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                            .any(predicate)
                    })
            })
    };
    while !journal_has(|record| {
        record["event"]["type"] == "item_started"
            && record["event"]["head"]["call_id"] == "recover-tool"
    }) {
        assert!(Instant::now() < until, "ACP foreground tool did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::write(f._temp.path().join("cancel-foreground"), "").unwrap();
    let notices = |f: &Fixture| {
        let page = data(f.call(
            f.oracle.id,
            Ulid::new(),
            "message_list",
            json!({"limit":128}),
        ));
        page["page"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| {
                let envelope = &row["envelope"];
                envelope["body"]["text"]
                    .as_str()
                    .filter(|text| text.starts_with("ACP agent exited while this seat held"))
                    .map(|text| (envelope["id"].clone(), text.to_owned()))
            })
            .collect::<Vec<_>>()
    };
    let until = Instant::now() + Duration::from_secs(12);
    let before = loop {
        let messages = notices(&f);
        if !messages.is_empty() {
            break messages;
        }
        assert!(
            Instant::now() < until,
            "delegator received no ACP exit notice (journal recorded exit: {})",
            journal_has(|record| record["ext"]["agent_exit"].is_object())
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(before.len(), 1);
    assert!(before[0].1.contains("exit status: 0"), "{before:?}");
    assert!(before[0].1.contains("recover-tool"), "{before:?}");
    f.restart();
    // Let the replacement logic owner replay the still-live harness journal.
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(notices(&f), before);
    f.runtime
        .block_on(f.client().close(
            seat,
            1,
            Ulid::new(),
            bbt_mux::registry::Position {
                swarm: f.own.swarm,
                tab: Ulid::new(),
                split_path: vec![],
                ratios: vec![],
                layout_revision: 0,
            },
            0,
        ))
        .unwrap();
}

fn seat_harness_fixture(owner_close: bool, quiet: Option<bool>, crash: bool) {
    use std::os::unix::fs::PermissionsExt;
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let binary = PathBuf::from(std::env::var_os("BBOXY_HARNESS_TEST_BIN").unwrap());
    assert!(binary.is_absolute() && binary.is_file());
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../bboxy450-harness/tests/fixtures/sse/text.sse")
        .canonicalize()
        .unwrap();
    let bin = home.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let quote = |p: &std::path::Path| format!("'{}'", p.to_str().unwrap().replace('\'', "'\\''"));
    // Only this disposable home sees the scripted-provider launcher. The adapter
    // still launches its production argv [bboxy450-harness, seat]. No key/network.
    let shim = bin.join("bboxy450-harness");
    let tool_pid_path = home.join("tool-pid");
    let command = if quiet.is_some() {
        format!(
            "bash -c {}",
            quote(std::path::Path::new(&format!(
                "printf '%s\\n' \"$$\" > {0}.tmp; mv {0}.tmp {0}; sleep 22",
                quote(&tool_pid_path)
            ))),
        )
    } else {
        format!(
            "trap '' HUP; trap '' TERM; printf '%s\\n' \"$$\" > {0}.tmp; mv {0}.tmp {0}; sleep 600",
            quote(&tool_pid_path)
        )
    };
    let tool_call = json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"owned-hup-tool","type":"function","function":{"name":"bash","arguments":serde_json::to_string(&json!({"command":command})).unwrap()}}]},"finish_reason":null}]});
    std::fs::write(home.join("tool.sse"), format!("data: {tool_call}\n\ndata: {{\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"tool_calls\"}}]}}\n\ndata: [DONE]\n\n")).unwrap();
    let fixture_mcp = binary.parent().unwrap().join("mcp-fixture");
    assert!(fixture_mcp.is_file());
    // The production MCP file names current_exe, which is libtest here. Substitute
    // the pinned harness's stdio fixture so this test never launches libtest as
    // an MCP server. Keep the original overlay untouched for inspection.
    let mut script = format!(
        "#!/usr/bin/python3\nBINARY={}\nFIXTURE={}\nMCP={}\nHOME={}\nOWNER={}\n",
        serde_json::to_string(&binary).unwrap(),
        serde_json::to_string(&fixture).unwrap(),
        serde_json::to_string(&fixture_mcp).unwrap(),
        serde_json::to_string(&home).unwrap(),
        if owner_close { "True" } else { "False" }
    );
    script.push_str(&format!(
        "QUIET={}\nJSON={}\nCRASH={}\n",
        if quiet.is_some() { "True" } else { "False" },
        if quiet == Some(true) { "True" } else { "False" },
        if crash { "True" } else { "False" }
    ));
    script.push_str(r#"import json, os, sys
from pathlib import Path
args = sys.argv[1:]
index = args.index('--mcp-config') + 1
original = Path(args[index])
config = json.loads(original.read_text())
assert config['mcpServers']['bboxy']['args'] == ['mcp']
# The code server is the app's own `code` mode; libtest cannot serve it, and a
# server that fails to start writes a notice on every retry.
assert config['mcpServers'].pop('bboxy_code')['args'] == ['code']
Path(HOME, 'launcher-argv.json').write_text(json.dumps(args))
config['mcpServers']['bboxy'] = {'command': MCP, 'args': ['normal'], 'env': {'MCP_SPAWNS': str(Path(HOME, 'mcp-pids'))}}
private = Path(HOME, 'fixture-mcp.json')
private.write_text(json.dumps(config))
private.chmod(0o600)
args[index] = str(private)
args.extend(['--scripted', FIXTURE])
if OWNER:
    # Fixture-only authority for its owned tool; the production argv above has
    # no permission selector and is asserted separately by the launch-kit test.
    args.extend(['--scripted', str(Path(HOME, 'tool.sse')), '--yolo'])
if QUIET:
    args.extend(['--scripted', str(Path(HOME, 'tool.sse')), '--scripted', FIXTURE, '--yolo'])
if QUIET and not JSON:
    # The production log observer cannot find this native CLI override.
    # The engine still records its log; status must come only from OSC.
    args.extend(['--sessions', str(Path(HOME, 'osc-only-sessions'))])
if JSON:
    args.append('--json')
if CRASH:
    os.environ['BBOXY450_INTERRUPT_MINUTE_MS'] = '300'
os.execv(BINARY, [BINARY, *args])
"#);
    std::fs::write(&shim, script).unwrap();
    std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(
        home.join(".zprofile"),
        format!("export PATH={}:$PATH\n", quote(&bin)),
    )
    .unwrap();
    let mut f = Fixture::real();
    let baseline = f.registry().list().unwrap().len();
    refused(f.mutate(f.oracle.id, Ulid::new(), "seat_spawn", json!({
        "swarm_id": f.own.swarm, "approved_profile": "unknown-harness", "cwd": f._temp.path()
    })), "unapproved spawn profile");
    assert_eq!(f.registry().list().unwrap().len(), baseline);
    let mut spawn_args = json!({
        "swarm_id": f.own.swarm, "approved_profile": "bboxy450-harness",
        "role": "executor", "cwd": f._temp.path()
    });
    let result = data(f.mutate(f.oracle.id, Ulid::new(), "seat_spawn", spawn_args.clone()));
    assert_eq!(result["status"], "applied", "{result}");
    let seat: Ulid = serde_json::from_value(result["seat_id"].clone()).unwrap();
    let pid = result["pid"].as_u64().unwrap() as i32;
    // SAFETY: observe only the exact process spawned by this private fixture.
    let pgid = unsafe { libc::getpgid(pid) };
    assert!(pgid > 0);
    let mut groups = OwnedHarnessGroups(vec![pgid]);
    let sessions = if quiet == Some(false) {
        home.join("osc-only-sessions")
    } else {
        home.join(".bboxy450-harness/sessions")
    };
    if quiet == Some(true) {
        // Quiet mode prints raw events; startup notices can scroll the first one
        // off the screen. The durable session log is the readiness witness.
        let until = Instant::now() + Duration::from_secs(120);
        let started = || {
            std::fs::read_dir(&sessions)
                .into_iter()
                .flatten()
                .flatten()
                .any(|e| {
                    std::fs::read_to_string(e.path())
                        .is_ok_and(|log| log.contains("\"session_started\""))
                })
        };
        while !started() {
            assert!(
                Instant::now() < until,
                "no session_started in {}",
                sessions.display()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    } else {
        f.wait_screen(seat, "session ");
    }
    let logs: Vec<_> = std::fs::read_dir(&sessions)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "jsonl"))
        .collect();
    assert_eq!(logs.len(), 1, "private session discovery");
    let session: Ulid = logs[0]
        .file_stem()
        .unwrap()
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    let role = f.registry().get(seat).unwrap().role;
    assert_eq!(role.name, "executor");
    assert_eq!(role.class, Class::Worker);
    let attempts = f.input_attempts.load(std::sync::atomic::Ordering::SeqCst);
    let zero_bytes = f.pty_bytes.load(std::sync::atomic::Ordering::SeqCst);
    let until = Instant::now() + Duration::from_secs(8);
    while f
        .registry()
        .get(seat)
        .unwrap()
        .harness_session_id
        .as_deref()
        != Some(&session.to_string())
    {
        assert!(Instant::now() < until, "Hello session was not persisted");
        std::thread::sleep(Duration::from_millis(20));
    }
    if std::env::var("BBOXY_RICH_TEST_CONTROL").as_deref() == Ok("pty-fallback") {
        f.runtime
            .block_on(f.client().gui_input(
                seat,
                1,
                Ulid::new(),
                b"deliberate invalid PTY fallback\r".to_vec(),
            ))
            .unwrap();
    }
    let message = Ulid::new();
    let admitted = f.mutate(
        f.oracle.id,
        message,
        "seat_input_text",
        f.input_args(seat, "complete one scripted turn", true),
    );
    assert_eq!(admitted["isError"], false, "{admitted}");
    assert_eq!(
        admitted["structuredContent"]["native_id"],
        message.to_string()
    );
    if quiet != Some(true) {
        f.wait_screen(seat, "Done.");
    }
    let duplicate = f.mutate(
        f.oracle.id,
        message,
        "seat_input_text",
        f.input_args(seat, "complete one scripted turn", true),
    );
    assert_eq!(duplicate["isError"], false, "{duplicate}");
    assert!(
        duplicate["structuredContent"]["note"]
            .as_str()
            .unwrap()
            .contains("duplicate=true")
    );
    if quiet != Some(true) {
        f.wait_screen(seat, "✓ Done");
    }
    assert_eq!(
        f.input_attempts.load(std::sync::atomic::Ordering::SeqCst),
        attempts,
        "socket turn and replay wrote zero PTY bytes"
    );
    let socket = f
        .runtime
        .block_on(f.client().gui_seat(seat))
        .unwrap()
        .rich_socket
        .unwrap();
    let mut wire = std::os::unix::net::UnixStream::connect(&socket).unwrap();
    wire.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    use std::io::{BufRead, Write};
    writeln!(
        wire,
        "{}",
        json!({"v":{"major":1,"minor":1},"subscribe":{"ephemeral":false,"after":null}})
    )
    .unwrap();
    let mut reader = std::io::BufReader::new(wire.try_clone().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let hello: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(hello["meta"]["session"], session.to_string());
    writeln!(wire,"{}",json!({"v":hello["v"],"op_id":message,"session":session,"op":{"type":"user_turn","blocks":[{"type":"text","text":"complete one scripted turn"}],"mode":"queue"}})).unwrap();
    loop {
        line.clear();
        reader.read_line(&mut line).unwrap();
        let value: Value = serde_json::from_str(&line).unwrap();
        if value["op_id"] == json!(message) {
            assert_eq!(value["ack"]["duplicate"], true, "{value}");
            break;
        }
    }
    let until = Instant::now() + Duration::from_secs(8);
    let events: Vec<Value> = loop {
        let events: Vec<Value> = std::fs::read_to_string(sessions.join(format!("{session}.jsonl")))
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let ended = events
            .iter()
            .find(|e| e["event"]["type"] == "turn_queued" && e["cause"] == json!(message))
            .is_some_and(|queued| {
                events.iter().any(|e| {
                    e["event"]["type"] == "turn_ended"
                        && e["event"]["turn"] == queued["event"]["turn"]
                })
            });
        if ended {
            break events;
        }
        assert!(Instant::now() < until, "native causal turn did not end");
        std::thread::sleep(Duration::from_millis(20));
    };
    let queued: Vec<_> = events
        .iter()
        .filter(|e| e["event"]["type"] == "turn_queued" && e["cause"] == json!(message))
        .collect();
    assert_eq!(
        queued.len(),
        1,
        "one causal admission for the retained message"
    );
    let turn = &queued[0]["event"]["turn"];
    for kind in ["turn_started", "turn_ended"] {
        assert_eq!(
            events
                .iter()
                .filter(|e| e["event"]["type"] == kind && &e["event"]["turn"] == turn)
                .count(),
            1,
            "{kind} linked to queued message by turn id"
        );
    }
    drop(reader);
    drop(wire);
    assert_eq!(
        f.pty_bytes.load(std::sync::atomic::Ordering::SeqCst),
        zero_bytes,
        "all PTY writer receipts: zero bytes for socket delivery and duplicates"
    );
    let launch: Vec<String> =
        serde_json::from_slice(&std::fs::read(home.join("launcher-argv.json")).unwrap()).unwrap();
    assert!(
        launch
            .windows(2)
            .any(|pair| pair[0] == "--append-system-prompt"
                && pair[1].contains("ROLE: EXECUTOR")
                && pair[1].contains("orient"))
    );
    let until = Instant::now() + Duration::from_secs(10);
    let mcp_pid: i32 = loop {
        if let Ok(text) = std::fs::read_to_string(home.join("mcp-pids"))
            && let Ok(pid) = text.trim().parse()
        {
            break pid;
        }
        assert!(Instant::now() < until, "private MCP fixture did not start");
        std::thread::sleep(Duration::from_millis(5));
    };
    // SAFETY: observe only the exact MCP fixture PID recorded in our private home.
    let mcp_pgid = unsafe { libc::getpgid(mcp_pid) };
    assert!(mcp_pgid > 0 && mcp_pgid != pgid);
    groups.0.push(mcp_pgid);
    let log_path = sessions.join(format!("{session}.jsonl"));
    let completed: Vec<Value> = std::fs::read_to_string(&log_path)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|event| event["event"]["type"] == "item_completed")
        .collect();
    assert!(!completed.is_empty());
    if quiet.is_some() {
        let consumer =
            bboxy450_harness_wake_up::rich::Connection::start(socket.clone(), f.runtime.handle());
        let turn = f.mutate(
            f.oracle.id,
            Ulid::new(),
            "seat_input_text",
            f.input_args(seat, "run a quiet tool", true),
        );
        assert_eq!(turn["isError"], false, "{turn}");
        let until = Instant::now() + Duration::from_secs(10);
        while !tool_pid_path.is_file() {
            assert!(
                Instant::now() < until,
                "quiet tool did not start: {}",
                f.screen(seat)
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let started = Instant::now();
        let read = |f: &Fixture| {
            data(f.call(
                f.oracle.id,
                Ulid::new(),
                "seat_get",
                json!({"seat_id":seat}),
            ))
        };
        // Allow the independent log reader one publication interval.
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            let status = read(&f);
            // The supervisor's word on the process sits beside the adapter's label.
            assert_eq!(status["process"]["state"], "running", "{status}");
            // The log reader shows a command head (it has whitespace) as its
            // item kind; OSC 7501 keeps the command text.
            let detail = status["adapter"]["detail"].as_str().unwrap_or_default();
            if detail.contains("bash")
                || (status["adapter"]["source"] == "sessions_file" && detail == "terminal")
            {
                break;
            }
            assert!(Instant::now() < until, "tool detail not reported: {status}");
            std::thread::sleep(Duration::from_millis(20));
        }
        if quiet == Some(false) {
            assert!(
                !home
                    .join(format!(".bboxy450-harness/sessions/{session}.jsonl"))
                    .exists(),
                "OSC-only fixture must leave the observer's log path absent"
            );
        }
        if crash {
            let tool_pid: i32 = std::fs::read_to_string(&tool_pid_path)
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            // The fixture recorded this owned tool; retire its separate group on exit.
            let tool_pgid = unsafe { libc::getpgid(tool_pid) };
            assert!(tool_pgid > 0 && tool_pgid != pgid && tool_pgid != mcp_pgid);
            groups.0.push(tool_pgid);
            assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
            let until = Instant::now() + Duration::from_secs(12);
            loop {
                let record = f.registry().get(seat).unwrap();
                let events: Vec<Value> = std::fs::read_to_string(&log_path)
                    .unwrap()
                    .lines()
                    .filter_map(|line| serde_json::from_str(line).ok())
                    .collect();
                let starts: Vec<_> = events
                    .iter()
                    .filter(|e| {
                        e["event"]["type"] == "turn_started"
                            && e["event"]["origin"]["kind"] == "automatic"
                    })
                    .collect();
                if record.generation == 2
                    && starts.first().is_some_and(|start| {
                        events.iter().any(|end| {
                            end["event"]["type"] == "turn_ended"
                                && end["event"]["reason"]["reason"] == "end_turn"
                                && end["event"]["turn"] == start["event"]["turn"]
                        })
                    })
                {
                    assert_eq!(
                        record.harness_session_id.as_deref(),
                        Some(session.to_string().as_str())
                    );
                    let interruptions: Vec<_> = events
                        .iter()
                        .filter(|e| e["event"]["reason"]["interrupt"]["cause"] == "harness.exited")
                        .collect();
                    assert_eq!(interruptions.len(), 1);
                    assert_eq!(starts.len(), 1);
                    assert!(
                        starts[0]["ts_ms"].as_u64().unwrap()
                            >= interruptions[0]["event"]["reason"]["interrupt"]["deadline_ms"]
                                .as_u64()
                                .unwrap()
                    );
                    break;
                }
                assert!(
                    Instant::now() < until,
                    "resume generation {}, session {:?}, expected {session}, automatic turns {}, last reason {:?}",
                    record.generation,
                    record.harness_session_id,
                    starts.len(),
                    events.last().map(|e| &e["event"]["reason"])
                );
                std::thread::sleep(Duration::from_millis(20));
            }
            return;
        }
        let native_head = std::fs::read_to_string(&log_path)
            .unwrap()
            .lines()
            .last()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .unwrap();
        let mut liveness_checked = false;
        let mut samples = 0;
        let mut restarted = false;
        while started.elapsed() < Duration::from_secs(22) {
            if !liveness_checked && started.elapsed() >= Duration::from_secs(21) {
                let hello = consumer
                    .client
                    .hello()
                    .expect("durable-only term consumer expired during the quiet tool");
                assert_eq!(hello.session, session);
                assert!(hello.last_frame.elapsed() < Duration::from_secs(12));
                let last: Value = serde_json::from_str(
                    std::fs::read_to_string(&log_path)
                        .unwrap()
                        .lines()
                        .last()
                        .unwrap(),
                )
                .unwrap();
                assert_eq!(
                    last["seq"], native_head["seq"],
                    "transport Status fabricated semantic progress"
                );
                assert_eq!(
                    last["ts_ms"], native_head["ts_ms"],
                    "transport Status freshened native event time"
                );
                eprintln!(
                    "harness-native: durable_only_live_ms={} frame_age_ms={} semantic_seq={}",
                    started.elapsed().as_millis(),
                    hello.last_frame.elapsed().as_millis(),
                    last["seq"]
                );
                liveness_checked = true;
            }
            if quiet == Some(false) && !restarted && started.elapsed() >= Duration::from_secs(8) {
                f.restart();
                restarted = true;
            }
            let status = read(&f);
            let adapter = &status["adapter"];
            // A tool may finish just before the poll which crosses 20 seconds.
            if adapter["state"] == "idle" {
                assert!(
                    started.elapsed() >= Duration::from_millis(19_800),
                    "early idle: {status}"
                );
                break;
            }
            assert_eq!(adapter["state"], "active", "{status}");
            assert_eq!(adapter["grade"], "reported", "{status}");
            if quiet == Some(true) {
                assert_eq!(adapter["source"], "sessions_file", "{status}");
            } else {
                assert!(adapter["source"] == "7501", "{status}");
            }
            // The log reader shows the command head as its item kind.
            assert!(
                adapter["detail"].as_str().is_some_and(|detail| {
                    detail.contains("bash") || (quiet == Some(true) && detail == "terminal")
                }),
                "{status}"
            );
            samples += 1;
            std::thread::sleep(Duration::from_millis(200));
        }
        assert!(
            liveness_checked,
            "the actual term consumer must cross its 20s freshness deadline"
        );
        assert!(
            samples >= 80,
            "insufficient quiet interval samples: {samples}"
        );
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            let status = read(&f);
            if status["adapter"]["state"] == "idle"
                && (quiet != Some(true) || status["adapter"]["source"] == "sessions_file")
            {
                assert_eq!(status["adapter"]["detail"], Value::Null);
                assert_eq!(status["adapter"]["grade"], "reported");
                break;
            }
            assert!(
                Instant::now() < until,
                "turn did not become reported idle: {status}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        eprintln!(
            "harness-native: quiet_tool_ms={} samples={samples} osc_suppressed={}",
            started.elapsed().as_millis(),
            quiet == Some(true)
        );
    }
    if owner_close {
        f.runtime
            .block_on(f.client().gui_input(
                seat,
                1,
                Ulid::new(),
                b"run the owned HUP-ignoring tool\r".to_vec(),
            ))
            .unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        let tool_pid: i32 = loop {
            if let Ok(text) = std::fs::read_to_string(&tool_pid_path)
                && let Ok(pid) = text.trim().parse()
            {
                break pid;
            }
            assert!(
                Instant::now() < until,
                "owned tool did not start: {}",
                f.screen(seat)
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        // SAFETY: this PID was recorded by our own scripted tool in our private HOME.
        let tool_pgid = unsafe { libc::getpgid(tool_pid) };
        assert!(tool_pgid > 0 && tool_pgid != pgid && tool_pgid != mcp_pgid);
        groups.0.push(tool_pgid);
    }
    if !owner_close {
        std::fs::remove_file(&socket).unwrap();
        std::thread::sleep(Duration::from_millis(250));
        let unavailable = f.mutate(
            f.oracle.id,
            Ulid::new(),
            "seat_input_text",
            f.input_args(seat, "no fallback", true),
        );
        assert_eq!(
            unavailable["structuredContent"]["cause"], "harness-socket-unavailable",
            "{unavailable}"
        );
        assert_eq!(
            f.pty_bytes.load(std::sync::atomic::Ordering::SeqCst),
            zero_bytes
        );
        let mut previous = session;
        for profile in ["other", "scripted"] {
            f.runtime
                .block_on(f.client().gui_input(
                    seat,
                    1,
                    Ulid::new(),
                    format!("/profile {profile}\r").into_bytes(),
                ))
                .unwrap();
            let until = Instant::now() + Duration::from_secs(8);
            let next = loop {
                if let Some(id) = f
                    .registry()
                    .get(seat)
                    .unwrap()
                    .harness_session_id
                    .and_then(|s| s.parse::<Ulid>().ok())
                    && id != previous
                {
                    break id;
                }
                assert!(
                    Instant::now() < until,
                    "profile rebound not announced: {}",
                    f.screen(seat)
                );
                std::thread::sleep(Duration::from_millis(10));
            };
            assert_ne!(next, session, "A/B/A has a third session incarnation");
            let baseline = f.pty_bytes.load(std::sync::atomic::Ordering::SeqCst);
            let stale = f.mutate(
                f.oracle.id,
                message,
                "seat_input_text",
                f.input_args(seat, "complete one scripted turn", true),
            );
            assert_eq!(
                stale["structuredContent"]["cause"], "harness-session-closed",
                "{stale}"
            );
            assert_eq!(
                f.pty_bytes.load(std::sync::atomic::Ordering::SeqCst),
                baseline,
                "stale resend wrote zero PTY bytes"
            );
            previous = next;
        }
    }
    let start = Instant::now();
    if owner_close {
        f.runtime
            .block_on(f.client().close(
                seat,
                1,
                Ulid::new(),
                bbt_mux::registry::Position {
                    swarm: f.own.swarm,
                    tab: Ulid::new(),
                    split_path: vec![],
                    ratios: vec![],
                    layout_revision: 0,
                },
                0,
            ))
            .unwrap();
    } else {
        // A cooked EOF at the empty prompt is the documented Op::Close route.
        f.runtime
            .block_on(f.client().gui_input(seat, 1, Ulid::new(), vec![4]))
            .unwrap();
    }
    loop {
        let retired = groups.0.iter().all(|pgid| {
            // SAFETY: observe only groups created and recorded by this fixture.
            (unsafe { libc::kill(-*pgid, 0) }) == -1
                && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        });
        if retired {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "owned groups {:?} survived close",
            groups.0
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let close_elapsed = start.elapsed();
    assert!(close_elapsed < Duration::from_secs(2));
    groups.0.clear(); // Every original group is gone; never signal a recycled ID.
    let observe_exit = || {
        let observer = f.supervisor.as_ref().unwrap().connect().unwrap();
        let bbt_supervisor::Reply::Seats { seats } = observer
            .request(bbt_supervisor::Action::ListOwnedSeats)
            .unwrap()
        else {
            panic!("seat metadata missing")
        };
        seats
            .iter()
            .find(|s| s.seat == seat)
            .unwrap()
            .exited
            .clone()
            .unwrap()
    };
    if owner_close {
        let private_home = tempfile::Builder::new()
            .prefix("hresume-")
            .tempdir_in("/tmp")
            .unwrap();
        spawn_args["resume"] = json!(session.to_string());
        let resumed = data(f.mutate(f.oracle.id, Ulid::new(), "seat_spawn", spawn_args));
        assert_eq!(resumed["status"], "applied", "{resumed}");
        let resumed_seat: Ulid = serde_json::from_value(resumed["seat_id"].clone()).unwrap();
        let resumed_pid = resumed["pid"].as_u64().unwrap() as i32;
        // SAFETY: this PID is the exact replacement admitted by this fixture.
        let resumed_group = unsafe { libc::getpgid(resumed_pid) };
        assert!(resumed_group > 0);
        groups.0.push(resumed_group);
        // The restored transcript can sit above the viewport once startup
        // notices print; the harness's restore line is the resume witness.
        f.wait_screen(resumed_seat, "recovered ");
        let until = Instant::now() + Duration::from_secs(8);
        while f
            .registry()
            .get(resumed_seat)
            .unwrap()
            .harness_session_id
            .as_deref()
            != Some(&session.to_string())
        {
            assert!(Instant::now() < until, "resumed Hello not persisted");
            std::thread::sleep(Duration::from_millis(20));
        }
        f.runtime
            .block_on(f.client().gui_input(resumed_seat, 1, Ulid::new(), vec![4]))
            .unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            // SAFETY: observe only the recorded replacement group.
            if unsafe { libc::kill(-resumed_group, 0) } == -1
                && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
            {
                break;
            }
            assert!(Instant::now() < until, "replacement group did not exit");
            std::thread::sleep(Duration::from_millis(5));
        }
        groups.0.clear();
        let mut check = std::process::Command::new(&binary);
        check
            .arg("check-transcript")
            .arg(&log_path)
            .env_clear()
            .env("HOME", private_home.path())
            .env("PATH", "/usr/bin:/bin")
            .stdin(std::process::Stdio::null());
        let (checked, _, errors) = bounded_client(check, Duration::from_secs(10), &private_home);
        assert!(
            checked.success(),
            "recovered transcript failed protocol laws: {}",
            String::from_utf8_lossy(&errors)
        );
        let recovered: Vec<Value> = std::fs::read_to_string(&log_path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert!(
            completed.iter().all(|item| recovered.contains(item)),
            "manual recovery lost completed items"
        );
    } else {
        let exited = observe_exit();
        assert_eq!(exited.code, 0, "{exited:?}");
        assert_eq!(exited.signal, None);
        let log = std::fs::read_to_string(&log_path).unwrap();
        let closed: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
        assert_eq!(
            closed["event"]["type"], "session_closed",
            "close must be durable"
        );
    }
    let exited = observe_exit();
    eprintln!(
        "harness-native: route={} exit={exited:?} close={close_elapsed:?}; every group ESRCH; completed turn; unknown profile refused; socket Hello persisted; correlated Ack; duplicate Ack; one cause-bound turn; zero PTY bytes{}",
        if owner_close { "owner" } else { "Ctrl-D" },
        if owner_close {
            "; HUP-ignoring tool retired; seat_spawn resume preserved completed items; check-transcript=0"
        } else {
            ""
        }
    );
}

fn seat_spawn_fixture() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    std::fs::write(home.join(".zshrc"), "printf 'ISOLATED-SPAWN\\n'\n").unwrap();
    let mut f = Fixture::real();
    let baseline = f.registry().list().unwrap().len();
    let args = json!({"swarm_id":f.own.swarm,"approved_profile":"zsh","cwd":f._temp.path(),"role":"oracle"});
    let op = Ulid::new();
    let first = f.mutate(f.oracle.id, op, "seat_spawn", args.clone());
    let result = data(first.clone());
    assert_eq!(result["status"], "applied");
    let seat: Ulid = serde_json::from_value(result["seat_id"].clone()).unwrap();
    assert!(result["pid"].as_u64().unwrap() > 0);
    f.wait_screen(seat, "ISOLATED-SPAWN");
    let record = f.registry().get(seat).unwrap();
    assert_eq!(record.role.name, "oracle");
    assert_eq!(record.role.class, Class::Oracle);
    assert_eq!(record.swarm, f.own.swarm);
    assert!(bbt_proto::seat_names::POOL.contains(&record.name.as_str()));
    assert_eq!(f.registry().list().unwrap().len(), baseline + 1);
    assert_eq!(f.mutate(f.oracle.id, op, "seat_spawn", args.clone()), first);
    let overlays = f.config.run_dir.join(format!("seat-{seat}/overlays"));
    let dirs: Vec<_> = std::fs::read_dir(&overlays)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(dirs.len(), 1);
    assert!(
        dirs[0].join(".zshrc").exists(),
        "missing wiring at {overlays:?}"
    );
    f.restart();
    assert_eq!(f.mutate(f.oracle.id, op, "seat_spawn", args.clone()), first);
    assert_eq!(f.registry().get(seat).unwrap().name, record.name);
    assert_eq!(f.registry().list().unwrap().len(), baseline + 1);
    assert!(f.screen(seat).contains("ISOLATED-SPAWN"));
    for (field, value) in [
        ("class", json!("oracle")),
        ("env", json!({"HOME":"/untrusted"})),
        ("program", json!("/bin/sh")),
    ] {
        let mut invalid = args.clone();
        invalid[field] = value;
        refused(
            f.mutate(f.oracle.id, Ulid::new(), "seat_spawn", invalid),
            "tool schema",
        );
    }
    let mut invalid = args.clone();
    invalid["approved_profile"] = json!("zsh");
    invalid["resume"] = json!("3dac58c8-f6a4-4fe6-9863-8c72a5216d5e");
    refused(
        f.mutate(f.oracle.id, Ulid::new(), "seat_spawn", invalid),
        "resume applies to claude and codex",
    );
    let mut invalid = args.clone();
    invalid["approved_profile"] = json!("claude");
    invalid["resume"] = json!("two words");
    refused(
        f.mutate(f.oracle.id, Ulid::new(), "seat_spawn", invalid),
        "resume: a session id",
    );
    let mut invalid = args;
    invalid["approved_profile"] = json!("arbitrary");
    refused(
        f.mutate(f.oracle.id, Ulid::new(), "seat_spawn", invalid),
        "unapproved spawn profile",
    );
    assert_eq!(f.registry().list().unwrap().len(), baseline + 1);
    assert!(!home.join(".claude").exists());
    assert!(!home.join(".codex").exists());
}

fn seat_native_fixture() {
    use bbt_mux::adapters::Endpoint;
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let mut f = Fixture::real();
    let path = std::env::temp_dir().join(format!("mcp-native-{}.sock", Ulid::new()));
    let claude = f.spawn_fixture(
        "claude",
        "printf 'NATIVE-READY\\n'; while IFS= read -r line; do :; done",
    );
    let (server, mut frames) = f.runtime.block_on(async {
        let listener = tokio::net::UnixListener::bind(&path).unwrap();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let mut reader = tokio::io::BufReader::new(stream);
                if let Ok(Ok(Some(bytes))) = tokio::time::timeout(
                    Duration::from_secs(120),
                    bbt_mux::seat_socket::read_line(&mut reader),
                )
                .await
                {
                    tx.send(serde_json::from_slice::<Value>(&bytes).unwrap())
                        .unwrap();
                }
            }
        });
        (task, rx)
    });
    f.runtime
        .block_on(f.client().bind_delivery_endpoint(
            claude.id,
            1,
            Endpoint::Claude { path: path.clone() },
        ))
        .unwrap();
    let mut args = f.target(claude.id);
    args["text"] = json!("literal native fixture");
    let op = Ulid::new();
    let first = f.mutate(f.oracle.id, op, "seat_interrupt", args.clone());
    let result = data(first.clone());
    assert_eq!(result["evidence"], "native-written");
    assert!(
        result["note"]
            .as_str()
            .unwrap()
            .contains("acceptance unverified")
    );
    let frame = f.runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(120), frames.recv())
            .await
            .unwrap()
            .unwrap()
    });
    assert_eq!(frame["priority"], "now");
    assert_eq!(frame["message"]["content"], args["text"]);
    assert_eq!(frame["uuid"], result["input_id"]);
    assert_eq!(
        f.mutate(f.oracle.id, op, "seat_interrupt", args.clone()),
        first
    );
    f.restart();
    assert_eq!(
        f.mutate(f.oracle.id, op, "seat_interrupt", args.clone()),
        first
    );
    args["text"] = json!("different");
    refused(
        f.mutate(f.oracle.id, op, "seat_interrupt", args),
        "op_id_reused",
    );
    assert!(frames.try_recv().is_err());
    server.abort();
    std::fs::remove_file(path).unwrap();

    let path = std::env::temp_dir().join(format!("mcp-codex-{}.sock", Ulid::new()));
    let codex = f.spawn_native_fixture(
        "codex",
        "printf 'CODEX-READY\\n'; while IFS= read -r line; do :; done",
        Some(bbt_supervisor::protocol::CompanionInfo {
            pid: std::process::id(),
            ready_socket: path.clone(),
        }),
    );
    let thread = codex.harness_session_id.clone().unwrap();
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = hold.clone();
    let (server, mut frames, reader_ready) = f.runtime.block_on(async {
        let listener = tokio::net::UnixListener::bind(&path).unwrap();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let ready = std::sync::Arc::new(std::sync::Mutex::new(Some(ready_tx)));
        let task = tokio::spawn(async move {
            let mut connections = tokio::task::JoinSet::new();
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let tx = tx.clone();
                let thread = thread.clone();
                let flag = flag.clone();
                let ready = ready.clone();
                connections.spawn(async move {
                    let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
                    while let Some(Ok(frame)) = ws.next().await {
                        let Ok(text) = frame.to_text() else {
                            continue;
                        };
                        let value: Value = serde_json::from_str(text).unwrap();
                        let result = match value["method"].as_str().unwrap() {
                            "initialize" => json!({}),
                            "initialized" => continue,
                            "thread/read" => {
                                if let Some(ready) = ready.lock().unwrap().take() {
                                    let _ = ready.send(());
                                }
                                json!({"thread":{"id":thread,"status":{"type":"idle"}}})
                            }
                            "thread/queue/add" => {
                                tx.send(value.clone()).unwrap();
                                json!({"queuedSubmission":{"id":"worker-queue","clientUserMessageId":value["params"]["clientUserMessageId"],"input":value["params"]["input"]}})
                            }
                            "turn/steer" => {
                                assert_eq!(value["params"]["expectedTurnId"], "turn-fixture");
                                tx.send(value.clone()).unwrap();
                                if flag.load(std::sync::atomic::Ordering::SeqCst) {
                                    // No acknowledgement: production's own 2 s native bound decides UNKNOWN.
                                    let _ = ws.next().await;
                                    break;
                                }
                                json!({"turnId":"turn-fixture"})
                            }
                            other => panic!("unexpected native method {other}"),
                        };
                        if ws
                            .send(Message::Text(
                                json!({"id":value["id"],"result":result}).to_string().into(),
                            ))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                });
                while connections.try_join_next().is_some() {}
            }
        });
        (task, rx, ready_rx)
    });
    // Its first read-only request proves the Worker installed this reader.
    // Bind the test turn after that causal boundary, without a scheduler delay.
    f.runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(120), reader_ready)
            .await
            .expect("native reader did not reach its owned server")
            .unwrap();
    });
    f.runtime
        .block_on(f.client().bind_delivery_endpoint(
            codex.id,
            1,
            Endpoint::Codex {
                path: path.clone(),
                thread: codex.harness_session_id.clone().unwrap(),
                turn: Some("turn-fixture".into()),
            },
        ))
        .unwrap();
    // Real messaging dispatch, while the turn ID remains open: Oracle DMs
    // steer; worker DMs queue. The server rejects any cancel/interrupt method.
    for (sender, method, evidence) in [
        (f.oracle.id, "turn/steer", "native-steered"),
        (f.peer.id, "thread/queue/add", "native-queued"),
    ] {
        let message = Ulid::new();
        data(f.call(sender,message,"message_send",json!({"destination":format!("seats/{}/inbox",codex.id),"text":"in-turn ruling fixture"})));
        let frame = f.runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(10), frames.recv())
                .await
                .unwrap()
                .unwrap()
        });
        assert_eq!(frame["method"], method);
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let receipts = data(f.call(
                sender,
                Ulid::new(),
                "message_receipts",
                json!({"message":message}),
            ));
            if receipts["page"]["items"][0]["evidence"] == evidence {
                break;
            }
            assert!(Instant::now() < until, "{receipts}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let mut args = f.target(codex.id);
    args["text"] = json!("steer fixture");
    let first = data(f.mutate(f.oracle.id, Ulid::new(), "seat_interrupt", args.clone()));
    assert_eq!(first["evidence"], "native-steered");
    assert_eq!(first["native_id"], "turn-fixture");
    f.runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(120), frames.recv())
            .await
            .unwrap()
            .unwrap();
    });
    hold.store(true, std::sync::atomic::Ordering::SeqCst);
    let actor = f.oracle.id;
    let mut ops = Vec::new();
    let mut jobs = tokio::task::JoinSet::new();
    f.runtime.block_on(async {
        for _ in 0..8 {
            let client = f.client().clone();
            let op_id = Ulid::new();
            ops.push(op_id);
            let args = args.clone();
            jobs.spawn(async move {
                client
                    .control_call(
                        actor,
                        1,
                        Call {
                            op_id,
                            tool: "seat_interrupt".into(),
                            args,
                        },
                    )
                    .await
                    .unwrap()
            });
        }
        for received in 0..8 {
            if !matches!(
                tokio::time::timeout(Duration::from_secs(120), frames.recv()).await,
                Ok(Some(_))
            ) {
                let mut completed = Vec::new();
                while let Some(value) = jobs.try_join_next() {
                    completed.push(value.unwrap());
                }
                panic!("only {received}/8 native attempts; completed={completed:?}");
            }
        }
    });
    assert!(
        jobs.try_join_next().is_none(),
        "a held native call completed before control service"
    );
    let busy = f.call(actor, Ulid::new(), "seat_interrupt", args.clone());
    refused(busy, "capacity is full");
    assert_eq!(
        data(f.call(actor, Ulid::new(), "self_status", json!({})))["actor"]["seat_id"],
        json!(actor)
    );
    assert!(
        jobs.try_join_next().is_none(),
        "controls waited for held native calls to finish"
    );
    f.runtime.block_on(async {
        while let Some(result) = jobs.join_next().await {
            refused(result.unwrap(), "unknown");
        }
    });
    for op in ops {
        refused(
            f.mutate(actor, op, "seat_interrupt", args.clone()),
            "unknown",
        );
    }
    assert!(
        frames.try_recv().is_err(),
        "an unknown operation was redispatched"
    );
    // Cancel the Worker after a native mutation but before its acknowledgement.
    // The durable admission survives and the next Worker cannot redispatch it.
    let crash_op = Ulid::new();
    let client = f.client().clone();
    let crash_args = args.clone();
    let pending = f.runtime.spawn(async move {
        client
            .control_call(
                actor,
                1,
                Call {
                    op_id: crash_op,
                    tool: "seat_interrupt".into(),
                    args: crash_args,
                },
            )
            .await
    });
    f.runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(120), frames.recv())
            .await
            .unwrap()
            .unwrap();
    });
    f.restart();
    assert!(f.runtime.block_on(pending).unwrap().is_err());
    refused(f.mutate(actor, crash_op, "seat_interrupt", args), "unknown");
    assert!(frames.try_recv().is_err());
    let audit = f.audits(actor, 30);
    assert!(
        audit
            .iter()
            .any(|event| event.event.payload["tool"] == "seat_interrupt")
    );
    for event in audit {
        event.verify().unwrap();
    }
    server.abort();
    std::fs::remove_file(path).unwrap();
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_record_numbers_resolve_before_the_existing_task_authority_fences() {
    let f = Fixture::new();
    f.task_file(f.task_metadata());
    for args in [json!({"task_path":"#1"}), json!({"task_id":"#1"})] {
        let task = data(f.call(f.own.id, Ulid::new(), "task_status", args));
        assert_eq!(task["id"], f.task.to_string());
        assert_eq!(task["metadata"]["number"], 1);
        assert_eq!(task["path"], f.task_path());
    }
    for caller in [f.own.id, f.oracle.id] {
        let denied = f.call(
            caller,
            Ulid::new(),
            "task_status",
            json!({"task_path":"#2"}),
        );
        assert_eq!(denied["isError"], true);
        assert!(!denied.to_string().contains("Foreign fixture task"));
    }
    assert_eq!(
        f.mutate(
            f.own.id,
            Ulid::new(),
            "task_accept",
            json!({"task_path":"#1"})
        )["isError"],
        true
    );
    data(f.mutate(f.own.id, Ulid::new(), "task_report", json!({"task_path":"#1","summary":"Numbered report","verify_result":verification("true",0,json!([]))})));
    assert_eq!(
        data(f.mutate(
            f.oracle.id,
            Ulid::new(),
            "task_accept",
            json!({"task_path":"#1"})
        ))["task_status"],
        "accepted"
    );
    assert_eq!(f.task_document().metadata["number"], 1);
    assert_eq!(
        f.call(f.own.id, Ulid::new(), "task_list", json!({"after":"#1"}))["isError"],
        true
    );
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_artifact_number_uses_unindexed_records_of_every_type_and_keeps_retry_bytes() {
    let mut f = Fixture::new();
    // The explicit checkpoint allocates the artifact, and a later claim reuses
    // that lineage. The allocator still scans every nested Markdown record and
    // type, including this unindexed BOM/CRLF spec in the artifact subtree.
    let nested = f.config.repository.join(".bboxy/artifacts/number-inputs");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(
        nested.join("spec.md"),
        format!(
            "\u{feff}---\r\nid: {}\r\ntype: spec\r\nnumber: 9001\r\n---\r\nnumber: 999999\r\n",
            Ulid::new()
        ),
    )
    .unwrap();
    let (id, reference, _) = committed_claim_fixture(&mut f);
    let op = Ulid::new();
    let args = json!({"kind":"file","ref":reference,"task":"#1"});
    let first = f.mutate(f.own.id, op, "artifact_claim", args.clone());
    data(first.clone());
    let path = f
        .config
        .repository
        .join(format!(".bboxy/artifacts/{id}.md"));
    let source = std::fs::read_to_string(&path).unwrap();
    let doc = bbt_mux::index::Document::parse("artifact.md", &source);
    assert_eq!(doc.metadata["number"], 9002);
    assert_item_signature(&doc, f.own.id);
    assert_eq!(f.task_document().metadata["number"], 1);
    f.restart();
    assert_eq!(f.mutate(f.own.id, op, "artifact_claim", args), first);
    assert_eq!(std::fs::read_to_string(path).unwrap(), source);
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_numeric_selectors_refuse_invalid_missing_and_ambiguous_handles() {
    let mut f = Fixture::new();
    for locator in [
        "#0",
        "#01",
        "#-1",
        "#1.5",
        "#1x",
        "#18446744073709551616",
        "#999",
    ] {
        for field in ["task_path", "task_id"] {
            assert_eq!(
                f.call(f.own.id, Ulid::new(), "task_status", json!({field:locator}))["isError"],
                true,
                "{field} {locator}"
            );
        }
    }
    let (id, reference, digest) = committed_claim_fixture(&mut f);
    let path = f.config.repository.join(".bboxy/duplicate.md");
    std::fs::write(
        path,
        format!(
            "---\nid: {}\ntype: spec\nnumber: 1\n---\nPrivate duplicate content\n",
            Ulid::new()
        ),
    )
    .unwrap();
    let result = f.call(
        f.own.id,
        Ulid::new(),
        "task_status",
        json!({"task_path":"#1"}),
    );
    assert_eq!(result["isError"], true);
    assert!(result.to_string().contains("number_conflict"));
    assert!(!result.to_string().contains("Private duplicate content"));
    // Create the checkpoint before the deliberate global number conflict.
    // The conflict must not disable responsibility for that existing artifact.
    let op = Ulid::new();
    let claimed = data(f.mutate(
        f.own.id,
        op,
        "artifact_claim",
        json!({"kind":"file","ref":reference,"digest":digest}),
    ));
    assert_eq!(claimed["artifact_id"], id.to_string());
    assert!(
        f.config
            .repository
            .join(format!(".bboxy/artifacts/{id}.md"))
            .exists()
    );
}

/// Make the index see files a test wrote directly on disk. The watcher can lag
/// such edits by seconds on a loaded machine; a mux write rescans the root and
/// later reads wait for that scan.
fn rescan(f: &Fixture) {
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "knowledge_write",
        knowledge_args(&format!("notes/rescan-{}.md", Ulid::new()), "# Rescan\n"),
    ));
}
fn knowledge_args(path: &str, body: &str) -> Value {
    json!({"path":path,"frontmatter":{"type":"e2e","title":"T1 fixture","function":"T1","group":"terminal","status":"untested","expected":"fixture expectation","unknown":{"kept":true}},"body":body})
}
fn knowledge_fetch(f: &Fixture, seat: Ulid, locator: &str) -> Value {
    let mut bridge = f.bridge(seat);
    initialize(&mut bridge);
    let reply = rpc(
        &mut bridge,
        2,
        "tools/call",
        json!({"name":"knowledge_fetch","arguments":{"locator":locator}}),
    );
    assert!(reply.get("error").is_none(), "{reply}");
    reply["result"].clone()
}
fn verify_knowledge_record(record: &Value) -> [u8; 32] {
    use base64::Engine;
    let mut metadata = record["frontmatter"].clone();
    let proof = metadata
        .as_object_mut()
        .unwrap()
        .remove("provenance")
        .unwrap();
    let body = record["body"].as_str().unwrap();
    let front_hash = bbt_mux::store::digest(serde_yaml::to_string(&metadata).unwrap().as_bytes());
    let body_hash = bbt_mux::store::digest(body.as_bytes());
    assert_eq!(proof["frontmatter_digest"], format!("sha256:{front_hash}"));
    assert_eq!(proof["digest"], format!("sha256:{body_hash}"));
    let payload = format!("{front_hash}{body_hash}");
    let domain = b"bboxy/item/v1";
    let mut pae = format!("DSSEv1 {} ", domain.len()).into_bytes();
    pae.extend(domain);
    pae.extend(format!(" {} ", payload.len()).as_bytes());
    pae.extend(payload.as_bytes());
    let public: [u8; 32] = base64::engine::general_purpose::STANDARD
        .decode(metadata["authorship"]["public_key"].as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    let sig = base64::engine::general_purpose::STANDARD
        .decode(proof["sig"].as_str().unwrap())
        .unwrap();
    ed25519_dalek::VerifyingKey::from_bytes(&public)
        .unwrap()
        .verify_strict(&pae, &ed25519_dalek::Signature::from_slice(&sig).unwrap())
        .unwrap();
    public
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_knowledge_real_bridge_writes_with_the_seat_key_and_replays_without_reallocation() {
    let mut f = Fixture::new();
    let mut args = knowledge_args("e2e/t1.md", "# Untested T1\n");
    args["frontmatter"]["authorship"] =
        json!({"signer":"device:forged","kind":"device","public_key":"forged"});
    let mut bridge = f.bridge(f.own.id);
    initialize(&mut bridge);
    let first = rpc(
        &mut bridge,
        2,
        "tools/call",
        json!({"name":"knowledge_write","arguments":args}),
    )["result"]
        .clone();
    let op = first["structuredContent"]["op_id"]
        .as_str()
        .unwrap()
        .parse::<Ulid>()
        .unwrap();
    let value = data(first.clone());
    assert_eq!(value["record"]["id"], json!(op));
    assert_eq!(value["record"]["number"], 3);
    assert_eq!(
        value["record"]["frontmatter"]["unknown"],
        json!({"kept":true})
    );
    assert_eq!(
        value["record"]["frontmatter"]["authorship"]["signer"],
        format!("seat:{}", f.own.id)
    );
    assert_eq!(value["record"]["frontmatter"]["authorship"]["kind"], "seat");
    assert_eq!(
        value["record"]["frontmatter"]["authorship"]["process_generation"],
        "1"
    );
    let public = verify_knowledge_record(&value["record"]);
    let path = f.config.repository.join(".bboxy/e2e/t1.md");
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(
        f.mutate(f.own.id, op, "knowledge_write", args.clone()),
        first
    );
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let mut conflicting = args.clone();
    conflicting["body"] = json!("changed arguments");
    refused(
        f.mutate(f.own.id, op, "knowledge_write", conflicting),
        "op_id_reused",
    );
    let fetched = data(knowledge_fetch(&f, f.own.id, "#3"));
    assert_eq!(fetched["id"], json!(op));
    assert_eq!(fetched["body"], "# Untested T1\n");
    verify_knowledge_record(&fetched);
    let directory = bbt_mux::store::object_dir(&f.config.run_dir, "index").unwrap();
    let log = EventLog::open(&directory).unwrap();
    assert!(log.verify_chain().unwrap() > 0);
    let written: Vec<_> = log
        .after(0, 1024)
        .unwrap()
        .into_iter()
        .filter(|row| row.event.subject == format!("doc/{op}/written"))
        .collect();
    assert_eq!(written.len(), 1);
    written[0].verify().unwrap();
    assert_eq!(written[0].provenance.signer, public);
    assert_eq!(written[0].event.seat, Some(f.own.id));
    assert_eq!(written[0].event.generation, Some(1));
    f.restart();
    assert_eq!(f.mutate(f.own.id, op, "knowledge_write", args), first);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let reference: bbt_mux::knowledge::data_source::RecordRef =
        serde_json::from_value(value["record"].clone()).unwrap();
    let update = json!({"ref":reference,"frontmatter":value["record"]["frontmatter"],"body":"updated by the other admitted fixture seat\n","etag":value["record"]["etag"]});
    let peer = data(f.mutate(f.peer.id, Ulid::new(), "knowledge_write", update));
    assert_eq!(peer["record"]["number"], 3);
    assert_eq!(peer["record"]["id"], json!(op));
    assert_eq!(
        peer["record"]["frontmatter"]["authorship"]["signer"],
        format!("seat:{}", f.peer.id)
    );
    assert_ne!(verify_knowledge_record(&peer["record"]), public);
    let catalogue = f
        .runtime
        .block_on(f.client().control_catalogue(f.own.id, 1))
        .unwrap();
    let write = catalogue["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "knowledge_write")
        .unwrap();
    assert_eq!(
        write["inputSchema"]["properties"]["op_id"]["type"],
        "string"
    );
    assert!(
        !write["inputSchema"]["required"]
            .as_array()
            .unwrap()
            .contains(&json!("op_id"))
    );
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_knowledge_refuses_outside_paths_forged_authority_type_ids_and_stale_etags() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    let outside = f
        .config
        .repository
        .join(format!(".bboxy/tasks/{}.md", f.task));
    let original = std::fs::read(&outside).unwrap();
    for path in [
        "/tmp/forbidden.md",
        "../escape.md",
        "e2e/../../escape.md",
        "e2e/not-markdown.txt",
    ] {
        refused(
            f.mutate(
                f.own.id,
                Ulid::new(),
                "knowledge_write",
                knowledge_args(path, "denied"),
            ),
            "relative Markdown path",
        );
    }
    let mut args = knowledge_args("e2e/forged.md", "denied");
    args["seat_id"] = json!(f.oracle.id);
    refused(
        f.mutate(f.own.id, Ulid::new(), "knowledge_write", args),
        "tool schema",
    );
    let mut args = knowledge_args("e2e/wrong-type.md", "denied");
    args["frontmatter"]["type"] = json!("task");
    refused(
        f.mutate(f.own.id, Ulid::new(), "knowledge_write", args),
        "task creation requires Oracle-class",
    );
    let mut args = knowledge_args("e2e/wrong-id.md", "denied");
    args["frontmatter"]["id"] = json!(f.task);
    refused(
        f.mutate(f.own.id, Ulid::new(), "knowledge_write", args),
        "id must equal op_id",
    );
    refused(
        f.mutate(
            f.own.id,
            f.task,
            "knowledge_write",
            knowledge_args("e2e/alias-task.md", "denied"),
        ),
        "already exists",
    );
    assert_eq!(
        data(knowledge_fetch(&f, f.own.id, "#1"))["id"],
        json!(f.task)
    );
    assert_eq!(std::fs::read(&outside).unwrap(), original);
    std::fs::create_dir_all(f.config.repository.join(".bboxy/e2e")).unwrap();
    let link = f.config.repository.join(".bboxy/e2e/link.md");
    symlink(&outside, &link).unwrap();
    let guarded = f.mutate(
        f.own.id,
        Ulid::new(),
        "knowledge_write",
        knowledge_args("e2e/link.md", "denied"),
    );
    assert_eq!(guarded["isError"], true);
    assert_eq!(std::fs::read(&outside).unwrap(), original);
    let created = data(f.mutate(
        f.own.id,
        Ulid::new(),
        "knowledge_write",
        knowledge_args("e2e/valid.md", "original"),
    ));
    let reference: bbt_mux::knowledge::data_source::RecordRef =
        serde_json::from_value(created["record"].clone()).unwrap();
    let metadata = created["record"]["frontmatter"].clone();
    let path = f.config.repository.join(".bboxy/e2e/valid.md");
    let before = std::fs::read(&path).unwrap();
    refused(
        f.mutate(
            f.own.id,
            Ulid::new(),
            "knowledge_write",
            json!({"ref":reference,"frontmatter":metadata,"body":"stale","etag":"wrong"}),
        ),
        "etag_mismatch",
    );
    let mut forged = reference.clone();
    forged.path = format!("tasks/{}.md", f.task);
    refused(
        f.mutate(
            f.own.id,
            Ulid::new(),
            "knowledge_write",
            json!({"ref":forged,"frontmatter":metadata,"body":"denied"}),
        ),
        "stale_reference",
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(std::fs::read(&outside).unwrap(), original);
    assert!(!f.config.repository.join("escape.md").exists());
    assert!(
        !f.config
            .repository
            .join(".bboxy/e2e/alias-task.md")
            .exists()
    );
    let mut bridge = f.bridge(f.own.id);
    initialize(&mut bridge);
    let mut invalid_id = knowledge_args("e2e/no-op.md", "denied");
    invalid_id["op_id"] = json!("not-a-ulid");
    assert_eq!(
        rpc(
            &mut bridge,
            2,
            "tools/call",
            json!({"name":"knowledge_write","arguments":invalid_id})
        )["error"]["code"],
        -32602
    );
    assert!(!f.config.repository.join(".bboxy/e2e/no-op.md").exists());
}

// keeps: spec mcp-control-plane
#[test]
fn mcp_knowledge_post_commit_failure_is_unknown_and_never_recreates_a_deleted_file() {
    let mut f = Fixture::new();
    let directory = bbt_mux::store::object_dir(&f.config.run_dir, "index").unwrap();
    let db = rusqlite::Connection::open(directory.join("events.sqlite")).unwrap();
    db.execute_batch("CREATE TRIGGER fixture_lost_write_outcome BEFORE INSERT ON events WHEN NEW.subject LIKE 'doc/%/written' BEGIN SELECT RAISE(ABORT,'fixture loss after file commit'); END;").unwrap();
    let id = Ulid::new();
    let args = knowledge_args("e2e/uncertain.md", "actually committed\n");
    let first = f.mutate(f.own.id, id, "knowledge_write", args.clone());
    refused(first.clone(), "unknown");
    let path = f.config.repository.join(".bboxy/e2e/uncertain.md");
    assert!(path.exists(), "fault is after the atomic file effect");
    db.execute_batch("DROP TRIGGER fixture_lost_write_outcome")
        .unwrap();
    drop(db);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        f.mutate(f.own.id, id, "knowledge_write", args.clone()),
        first
    );
    assert!(!path.exists());
    f.restart();
    assert_eq!(f.mutate(f.own.id, id, "knowledge_write", args), first);
    assert!(!path.exists());
    let log = EventLog::open(&directory).unwrap();
    assert!(log.verify_chain().unwrap() > 0);
    assert_eq!(
        log.after(0, 1024)
            .unwrap()
            .iter()
            .filter(|row| row.event.subject == format!("doc/{id}/write_prepared"))
            .count(),
        1
    );
}

/// Decision #264 over the real MCP bridge: the operator's DM to a seat.
fn operator_dm(f: &Fixture, seat: Ulid, text: &str) -> Ulid {
    use bbt_proto::messaging::Request;
    let id = Ulid::new();
    let mut message = bbt_mux::messaging::SendRequest::text(format!("seats/{seat}/inbox"), text);
    message.id = id;
    let reply = f.gui(
        id,
        bbt_proto::GuiAction::Messaging {
            id,
            swarm_id: bbt_proto::SwarmId::from_u128(f.own.swarm.0),
            request: Request::Send { message },
        },
    );
    assert!(
        matches!(reply, bbt_proto::GuiReply::Messaging { .. }),
        "{reply:?}"
    );
    id
}
/// Every message the operator's inbox holds, by text.
fn operator_inbox(f: &Fixture) -> Vec<String> {
    use bbt_proto::messaging::{Request, Response};
    let id = Ulid::new();
    let reply = f.gui(
        id,
        bbt_proto::GuiAction::Messaging {
            id,
            swarm_id: bbt_proto::SwarmId::from_u128(f.own.swarm.0),
            request: Request::List {
                thread: None,
                channel: None,
                after: 0,
                limit: 128,
            },
        },
    );
    let bbt_proto::GuiReply::Messaging {
        response: Response::Messages { page },
        ..
    } = reply
    else {
        panic!("{reply:?}")
    };
    page.items
        .iter()
        .map(|item| serde_json::to_value(&item.envelope().expect("signed fixture envelope").body).unwrap()["text"].to_string())
        .collect()
}
fn texts(page: &Value) -> String {
    page["page"]["items"].to_string()
}

// keeps: decision #264
#[test]
fn d264_a_reply_without_destination_goes_to_the_sender() {
    let f = Fixture::new();
    f.prepare_operator();
    let (own, peer) = (f.own.id, f.peer.id);
    // To the operator: the reply to an operator DM lands in operator/inbox.
    let dm = operator_dm(&f, own, "operator asks");
    let sent = data(f.mutate(
        own,
        Ulid::new(),
        "message_send",
        json!({"text":"answer to the operator","reply_to":dm}),
    ));
    assert_eq!(
        sent["message"]["envelope"]["context"], "operator/inbox",
        "{sent}"
    );
    assert!(
        operator_inbox(&f)
            .iter()
            .any(|text| text.contains("answer to the operator"))
    );
    // To a seat: the reply to a peer's message lands in the peer's inbox.
    let asked = data(f.mutate(
        peer,
        Ulid::new(),
        "message_send",
        json!({"destination":format!("seats/{own}/inbox"),"text":"peer asks"}),
    ));
    let asked = asked["message"]["envelope"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    data(f.mutate(
        own,
        Ulid::new(),
        "message_send",
        json!({"text":"answer to the peer","reply_to":asked}),
    ));
    let inbox = data(f.call(peer, Ulid::new(), "message_list", json!({})));
    assert!(texts(&inbox).contains("answer to the peer"), "{inbox}");
    // Neither destination nor reply_to: refused, naming both ways.
    refused(
        f.mutate(
            own,
            Ulid::new(),
            "message_send",
            json!({"text":"to nobody"}),
        ),
        "reply_to",
    );
}

// keeps: decision #264
#[test]
fn d264_orient_and_the_skill_say_how_to_reach_the_operator() {
    let f = Fixture::new();
    let line = "to reach the operator, reply with reply_to, or send to operator/inbox";
    let orient = data(f.call(f.own.id, Ulid::new(), "orient", json!({})));
    assert_eq!(orient["operator"], line, "{orient}");
    let skill = include_str!("../src/adapters/skills/bboxy450/SKILL.md");
    assert!(
        skill
            .contains("To reach the operator, reply with `reply_to` or send to `operator/inbox`."),
        "the skill names the operator's inbox"
    );
}

// keeps: decision #264
#[test]
fn d264_an_unknown_destination_is_refused_with_the_valid_one() {
    let f = Fixture::new();
    f.prepare_operator();
    let own = f.own.id;
    // The seat that guessed the operator's inbox from the envelope's nil seat id.
    let dm = operator_dm(&f, own, "operator asks again");
    let nil = format!("seats/{}/inbox", Ulid::nil());
    refused(
        f.mutate(
            own,
            Ulid::new(),
            "message_send",
            json!({"destination":nil,"text":"guessed","reply_to":dm}),
        ),
        "came from operator/inbox",
    );
    // Without a message to infer from, the refusal lists what the seat may address.
    let listed = refused(
        f.mutate(
            own,
            Ulid::new(),
            "message_send",
            json!({"destination":"seats/nowhere/inbox","text":"lost"}),
        ),
        "you may address: ",
    );
    let listed = listed.to_string();
    assert!(listed.contains("operator/inbox"), "{listed}");
    assert!(
        listed.contains(&format!("seats/{}/inbox", f.peer.id)),
        "{listed}"
    );
}

// keeps: decision #264
#[test]
fn d264_a_refused_send_is_stored_nowhere() {
    let f = Fixture::new();
    f.prepare_operator();
    let own = f.own.id;
    let dm = operator_dm(&f, own, "operator asks a third time");
    let nil = format!("seats/{}/inbox", Ulid::nil());
    for args in [
        json!({"destination":nil,"text":"refused payload one","reply_to":dm}),
        json!({"destination":"seats/nowhere/inbox","text":"refused payload two"}),
        json!({"text":"refused payload three"}),
    ] {
        // A tool error, and the refusal does not echo the payload back.
        let error = refused(f.mutate(own, Ulid::new(), "message_send", args), "rejected");
        assert!(!error.to_string().contains("refused payload"), "{error}");
    }
    for seat in [own, f.peer.id, f.oracle.id] {
        let page = data(f.call(seat, Ulid::new(), "message_list", json!({"limit":128})));
        assert!(!texts(&page).contains("refused payload"), "{seat}: {page}");
    }
    assert!(
        !operator_inbox(&f)
            .iter()
            .any(|text| text.contains("refused payload"))
    );
}
fn knowledge_record_args(path: &str, kind: &str, body: &str) -> Value {
    json!({"path":path,"frontmatter":{"type":kind,"title":format!("{kind} knowledge fixture"),"custom":{"preserved":true}},"body":body})
}
fn knowledge_update_args(record: &Value) -> Value {
    let reference: bbt_mux::knowledge::data_source::RecordRef =
        serde_json::from_value(record.clone()).unwrap();
    json!({"ref":reference,"frontmatter":record["frontmatter"],"body":record["body"],"etag":record["etag"]})
}
fn knowledge_create(f: &Fixture, actor: Ulid, kind: &str, path: &str, body: &str) -> Value {
    data(f.mutate(
        actor,
        Ulid::new(),
        "knowledge_write",
        knowledge_record_args(path, kind, body),
    ))["record"]
        .clone()
}

// #74: the response can be lost without repeating a write, including after restart.
#[test]
fn mcp_original_operation_recovers_one_write_after_lost_response_and_restart() {
    let mut f = Fixture::new();
    let op = Ulid::new();
    let write = knowledge_record_args("notes/lost-response.md", "note", "one durable artifact");
    let original = f.mutate(f.own.id, op, "knowledge_write", write.clone());
    assert_eq!(original["isError"], false, "{original}");
    let lookup = Ulid::new();
    let args = json!({"original_op_id":op});
    let recovered = data(f.call(f.own.id, lookup, "operation_status", args.clone()));
    assert_eq!(recovered["status"], "applied");
    // The journal retains the complete effect payload. Hints are derived
    // presentation added after journaling, and replay must decorate them again.
    let mut payload = original["structuredContent"].clone();
    let hints = payload.as_object_mut().unwrap().remove("hints").unwrap();
    assert_eq!(hints, original["_meta"]["bboxy450/hints"]);
    assert_eq!(recovered["result"], payload);
    assert_eq!(recovered["retry_allowed"], false);
    f.restart();
    assert_eq!(f.mutate(f.own.id, op, "knowledge_write", write), original);
    // Lookup is fresh even when its own operation ID is reused.
    assert_eq!(
        data(f.call(f.own.id, lookup, "operation_status", args.clone())),
        recovered
    );
    let foreign = data(f.call(f.peer.id, Ulid::new(), "operation_status", args));
    assert_eq!(foreign["status"], "unknown");
    assert!(foreign.get("result").is_none());
    let records = data(knowledge_search(
        &f,
        f.own.id,
        json!({"query":"one durable artifact"}),
    ));
    assert_eq!(records["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        data(knowledge_fetch(&f, f.own.id, "notes/lost-response.md"))["id"],
        json!(op)
    );
    refused(
        f.call(
            f.own.id,
            Ulid::new(),
            "operation_status",
            json!({"original_op_id":op,"seat_id":f.peer.id}),
        ),
        "invalid_arguments",
    );
}

#[test]
fn mcp_number_collision_reports_its_class_and_keeps_unrelated_fetches_available() {
    let f = Fixture::new();
    let path = f.config.repository.join(".bboxy/notes/collision.md");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        format!(
            "---\nid: {}\nnumber: 2\ntype: note\n---\ncollision",
            Ulid::new()
        ),
    )
    .unwrap();
    let healthy = data(knowledge_fetch(&f, f.own.id, "#1"));
    assert_eq!(healthy["id"], json!(f.task));
    knowledge_denied(knowledge_fetch(&f, f.own.id, "#2"), "number_conflict");
}

// #75: an authenticated seat sees its redacted errors without acknowledging the operator.
#[test]
fn mcp_seat_diagnostics_is_paginated_redacted_own_only_and_preserves_operator_mark() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let mark = f.config.run_dir.join(".diagnostics-read");
    std::fs::write(&mark, "operator-mark-sentinel").unwrap();
    let mut rows = String::new();
    let original = Ulid::new();
    for (n, seat) in [(1, f.own.id), (2, f.peer.id), (3, f.own.id)] {
        let row = json!({"version":1,"id":format!("100-{n}-0"),"at_ms":100,"pid":n,
            "source":"mcp","operation":format!("knowledge_fetch/{original}"),
            "message":"token=seat-secret-sentinel","stderr":"capability: diagnostic-secret-sentinel",
            "seat":seat,"harness":"codex","exit_code":null,"duration_ms":null});
        rows.push_str(&format!("{row}\n"));
    }
    let file = f.config.run_dir.join("diagnostics.jsonl");
    std::fs::write(&file, rows).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    let first = data(f.call(
        f.own.id,
        Ulid::new(),
        "diagnostic_errors",
        json!({"limit":1}),
    ));
    assert_eq!(first["rows"].as_array().unwrap().len(), 1);
    assert_eq!(first["rows"][0]["seat"], json!(f.own.id));
    assert_eq!(first["rows"][0]["original_op_id"], json!(original));
    assert!(!first.to_string().contains("seat-secret-sentinel"));
    assert!(!first.to_string().contains("diagnostic-secret-sentinel"));
    let next = data(f.call(
        f.own.id,
        Ulid::new(),
        "diagnostic_errors",
        json!({"limit":1,"cursor":first["next"]}),
    ));
    assert_ne!(first["rows"][0]["id"], next["rows"][0]["id"]);
    assert!(next["next"].is_null());
    assert_eq!(
        std::fs::read_to_string(&mark).unwrap(),
        "operator-mark-sentinel"
    );
    for actor in [f.own.id, f.oracle.id] {
        refused(
            f.call(
                actor,
                Ulid::new(),
                "diagnostic_errors",
                json!({"seat_id":f.peer.id}),
            ),
            "forbidden",
        );
        refused(
            f.call(
                actor,
                Ulid::new(),
                "diagnostic_errors",
                json!({"scope":"swarm"}),
            ),
            "forbidden",
        );
    }
    refused(
        f.call(
            f.peer.id,
            Ulid::new(),
            "diagnostic_errors",
            json!({"cursor":first["next"]}),
        ),
        "invalid_cursor",
    );
    std::fs::remove_file(file).unwrap();
    refused(
        f.call(f.own.id, Ulid::new(), "diagnostic_errors", json!({})),
        "diagnostics_unavailable",
    );
}
#[test]
fn mail_tools_limit_discovery_and_reads_to_oracles() {
    let f = Fixture::new();
    for (caller, visible) in [(f.own.id, false), (f.oracle.id, true)] {
        let catalogue = f
            .runtime
            .block_on(f.client().control_catalogue(caller, 1))
            .unwrap();
        for name in [
            "mail_list",
            "mail_info",
            "mail_inbox",
            "mail_read",
            "mail_attachment",
            "mail_raw",
            "mail_thread",
            "mail_changes",
            "mail_wait",
            "mail_show_draft",
            "mail_pane",
            "mail_setup",
            "mail_grant",
            "mail_revoke",
            "mail_triage",
            "mail_receipt",
            "mail_draft",
            "mail_send",
            "mail_pause",
            "mail_resume",
            "mail_bridge",
            "mail_bridge_status",
            "mail_bridge_stop",
            "mail_install_swarm",
        ] {
            assert_eq!(
                catalogue["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t["name"] == name),
                visible
            );
        }
    }
    refused(
        f.call(f.own.id, Ulid::new(), "mail_list", json!({})),
        "forbidden",
    );
    refused(
        f.call(f.own.id, Ulid::new(), "mail_send", json!({"id":"fixture","revision":1})),
        "forbidden",
    );
    refused(
        f.call(
            f.oracle.id,
            Ulid::new(),
            "mail_read",
            json!({"mailbox":"../other","uid":3}),
        ),
        "mail_read_failed",
    );
}

#[test]
fn wallet_tools_delegate_to_the_swarm_and_spend_without_asking() {
    let f = Fixture::new();
    refused(
        f.call(f.own.id, Ulid::new(), "wallet_create", json!({"wallet":"ops"})),
        "forbidden",
    );
    let made = data(f.call(f.oracle.id, Ulid::new(), "wallet_create", json!({"wallet":"ops"})));
    assert!(made["address"].as_str().unwrap().starts_with("0x"));
    refused(
        f.call(f.oracle.id, Ulid::new(), "wallet_create", json!({"wallet":"visa","kind":"card"})),
        "no_adapter",
    );
    // The grant defaults to the Oracle's own swarm; native decimals need no chain read.
    let allowance = data(f.call(
        f.oracle.id,
        Ulid::new(),
        "wallet_allow",
        json!({"wallet":"ops","chain":"base","asset":"native","budget":"0.01","per_tx":"0.005"}),
    ));
    assert_eq!(allowance["remaining"], "0.01");
    let spend = json!({"wallet":"ops","chain":"base","asset":"native",
        "to":"0x000000000000000000000000000000000000dEaD","amount":"0.001","dry_run":true,
        "nonce":0,"gas":21000,"max_fee":"1000000000","tip":"1000000"});
    let signed = data(f.call(f.own.id, Ulid::new(), "wallet_send", spend.clone()));
    assert_eq!(signed["dry_run"], true);
    assert!(signed["raw"].as_str().unwrap().starts_with("0x02"));
    refused(
        f.call(f.outside.id, Ulid::new(), "wallet_send", spend),
        "no_allowance",
    );
    let listed = data(f.call(f.own.id, Ulid::new(), "wallet_list", json!({})));
    assert_eq!(listed["wallets"][0]["allowances"][0]["yours"], true);
    let ledger = data(f.call(f.own.id, Ulid::new(), "wallet_ledger", json!({"wallet":"ops"})));
    assert_eq!(ledger["total"], 1, "a dry run writes nothing");
    assert!(
        f.config.run_dir.join("wallets/keys").is_dir(),
        "the key is in file custody under the run directory"
    );
}
fn knowledge_denied(value: Value, code: &str) {
    assert_eq!(value["isError"], true, "{value}");
    assert_eq!(value["structuredContent"]["error"]["code"], code, "{value}");
}
fn knowledge_search(f: &Fixture, actor: Ulid, args: Value) -> Value {
    let mut bridge = f.bridge(actor);
    initialize(&mut bridge);
    let response = rpc(
        &mut bridge,
        2,
        "tools/call",
        json!({"name":"knowledge_search","arguments":args}),
    );
    assert!(response.get("error").is_none(), "{response}");
    response["result"].clone()
}

// keeps: decision #266
#[test]
fn mcp_knowledge266_class_rows_use_actual_signers_and_cannot_relabel_protected_types() {
    let f = Fixture::new();
    for (kind, directory) in [
        ("e2e", "e2e"),
        ("comment", "comments"),
        ("research", "research"),
        ("note", "notes"),
        ("artifact", "artifacts"),
    ] {
        let path = format!("{directory}/worker-{kind}.md");
        let record = knowledge_create(&f, f.own.id, kind, &path, "original body");
        let mut update = knowledge_update_args(&record);
        update["body"] = json!("updated body");
        let stored =
            data(f.mutate(f.own.id, Ulid::new(), "knowledge_write", update))["record"].clone();
        assert_eq!(stored["id"], record["id"]);
        assert_eq!(stored["number"], record["number"]);
        assert_eq!(stored["frontmatter"]["custom"]["preserved"], true);
        assert_eq!(
            stored["frontmatter"]["authorship"]["signer"],
            format!("seat:{}", f.own.id)
        );
        verify_knowledge_record(&stored);
        let doc = bbt_mux::index::Document::parse(
            &path,
            &std::fs::read_to_string(f.config.repository.join(".bboxy").join(&path)).unwrap(),
        );
        assert_item_signature(&doc, f.own.id);
    }
    let note = data(knowledge_fetch(&f, f.own.id, "notes/worker-note.md"));
    for actor in [f.own.id, f.oracle.id] {
        for kind in ["research", "spec", "unlisted-kind"] {
            let mut relabel = knowledge_update_args(&note);
            relabel["frontmatter"]["type"] = json!(kind);
            knowledge_denied(
                f.mutate(actor, Ulid::new(), "knowledge_write", relabel),
                "type_immutable",
            );
        }
    }
    for kind in ["spec", "decision", "invariant", "proposal"] {
        // proposals/ is valid only for type=proposal. Keep this fixture in
        // a built-in namespace so a relabel reaches the immutable-type guard.
        // A directory does not authorize the frontmatter type.
        let path = if kind == "proposal" {
            "notes/oracle-proposal.md".to_owned()
        } else {
            format!("{kind}s/oracle-{kind}.md")
        };
        knowledge_denied(
            f.mutate(
                f.own.id,
                Ulid::new(),
                "knowledge_write",
                knowledge_record_args(&path, kind, "denied"),
            ),
            "knowledge_write_denied",
        );
        assert!(!f.config.repository.join(".bboxy").join(&path).exists());
        let record = knowledge_create(&f, f.oracle.id, kind, &path, "Oracle original");
        if kind == "decision" {
            assert_eq!(
                record["path"],
                format!(
                    "decisions/d{}-oracle-decision.md",
                    record["number"].as_u64().unwrap()
                )
            );
        }
        let file = f
            .config
            .repository
            .join(".bboxy")
            .join(record["path"].as_str().unwrap());
        let before = std::fs::read(&file).unwrap();
        let mut update = knowledge_update_args(&record);
        update["body"] = json!("worker must not edit");
        knowledge_denied(
            f.mutate(f.own.id, Ulid::new(), "knowledge_write", update.clone()),
            "knowledge_write_denied",
        );
        update["frontmatter"]["type"] = json!("note");
        knowledge_denied(
            f.mutate(f.own.id, Ulid::new(), "knowledge_write", update),
            "type_immutable",
        );
        assert_eq!(std::fs::read(&file).unwrap(), before);
        let mut update = knowledge_update_args(&record);
        update["body"] = json!("Oracle edit");
        let stored =
            data(f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", update))["record"].clone();
        assert_eq!(
            stored["frontmatter"]["authorship"]["signer"],
            format!("seat:{}", f.oracle.id)
        );
        verify_knowledge_record(&stored);
    }
    let guessed = f.mutate(
        f.oracle.id,
        Ulid::new(),
        "knowledge_write",
        knowledge_record_args("decisions/d999999-wrong.md", "decision", "no effect"),
    );
    knowledge_denied(guessed.clone(), "decision_filename_required");
    assert!(
        guessed["structuredContent"]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("-wrong.md")
    );
    assert!(
        !f.config
            .repository
            .join(".bboxy/decisions/d999999-wrong.md")
            .exists()
    );
    knowledge_denied(
        f.mutate(
            f.own.id,
            Ulid::new(),
            "knowledge_write",
            knowledge_record_args("unlisted-kind/unknown-worker.md", "unlisted-kind", "denied"),
        ),
        "knowledge_write_denied",
    );
    // Harmony addendum: Oracle may create typed native GitKB documents; workers
    // keep the existing allow-list and every update retains its original type.
    let custom = knowledge_create(
        &f,
        f.oracle.id,
        "unlisted-kind",
        "unlisted-kind/unknown.md",
        "Oracle native custom type",
    );
    assert_eq!(custom["frontmatter"]["type"], "unlisted-kind");
    verify_knowledge_record(&custom);
    let catalogue = f
        .runtime
        .block_on(f.client().control_catalogue(f.own.id, 1))
        .unwrap();
    let claim = catalogue["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "artifact_claim")
        .unwrap();
    assert!(
        claim["description"]
            .as_str()
            .unwrap()
            .contains("existing committed artifact")
    );
    assert!(claim["description"].as_str().unwrap().contains("not a document reader or editor"));
    assert!(
        claim["description"]
            .as_str()
            .unwrap()
            .contains("knowledge_write")
    );
}

// keeps: decision #266
#[test]
fn mcp_knowledge266_worker_task_results_use_report_notice_and_acceptance_guards() {
    let mut f = Fixture::new();
    f.task_file(f.task_metadata());
    let initial = data(knowledge_fetch(&f, f.own.id, "#1"));
    let original_body = initial["body"].as_str().unwrap().to_owned();
    // A report whose command is not the task's verify is refused at the write.
    let mismatch = json!({"ref":initial["path"],"etag":initial["etag"],"body":initial["body"],
        "frontmatter":{"type":"task","report":{"summary":"wrong command","commit":"abc123"},
            "verify_result":verification("false", 0, json!([]))}});
    refused(
        f.mutate(f.own.id, Ulid::new(), "knowledge_write", mismatch),
        "does not match task verify; run `true`",
    );
    assert_eq!(f.task_document().metadata["status"], "running");
    let args = json!({"ref":initial["path"],"etag":initial["etag"],"body":initial["body"],
        "frontmatter":{"type":"task","report":{"summary":"knowledge Report via canonical transition","commit":"abc123"},
            "verify_result":verification("true", 9, json!([]))}});
    let op = Ulid::new();
    let first = f.mutate(f.own.id, op, "knowledge_write", args.clone());
    let record = data(first.clone())["record"].clone();
    assert_eq!(record["frontmatter"]["status"], "reported");
    assert_eq!(
        record["frontmatter"]["report"]["reported_by"],
        format!("seat:{}", f.own.id)
    );
    assert_eq!(record["frontmatter"]["report"]["op_id"], json!(op));
    assert!(record["body"].as_str().unwrap().starts_with(&original_body));
    assert_item_signature(&f.task_document(), f.own.id);
    assert_eq!(
        f.mutate(f.own.id, op, "knowledge_write", args.clone()),
        first
    );
    f.restart();
    assert_eq!(f.mutate(f.own.id, op, "knowledge_write", args), first);
    let inbox = data(f.call(f.oracle.id, Ulid::new(), "message_list", json!({})));
    let notices: Vec<_> = inbox["page"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| {
            row["envelope"]["kind"] == "task"
                && row["envelope"]["body"]["task_id"] == json!(f.task)
                && row["envelope"]["body"]["event"] == "report"
        })
        .collect();
    assert_eq!(notices.len(), 1, "{inbox}");
    refused(
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "task_accept",
            json!({"task_path":f.task_path()}),
        ),
        "exit_code is 9",
    );
    for (field, value) in [
        ("status", json!("accepted")),
        ("assignee", json!(format!("seat:{}", f.peer.id))),
        ("verify", json!("forged")),
        ("allowed_paths", json!(["**"])),
        ("custom", json!({"changed":true})),
    ] {
        let mut forged = knowledge_update_args(&record);
        forged["frontmatter"][field] = value;
        knowledge_denied(
            f.mutate(f.own.id, Ulid::new(), "knowledge_write", forged),
            "task_field_protected",
        );
    }
    let file = f
        .config
        .repository
        .join(format!(".bboxy/tasks/{}.md", f.task));
    let before = std::fs::read(&file).unwrap();
    let mut forged = knowledge_update_args(&record);
    forged["body"] = json!("changed brief");
    knowledge_denied(
        f.mutate(f.own.id, Ulid::new(), "knowledge_write", forged),
        "task_field_protected",
    );
    let mut forged = knowledge_update_args(&record);
    forged["frontmatter"]["report"]["reported_by"] = json!(format!("seat:{}", f.oracle.id));
    knowledge_denied(
        f.mutate(f.own.id, Ulid::new(), "knowledge_write", forged),
        "task_field_protected",
    );
    for actor in [f.peer.id, f.outside.id] {
        let mut other = knowledge_update_args(&record);
        other["frontmatter"]["report"]["summary"] = json!("not my task");
        knowledge_denied(
            f.mutate(actor, Ulid::new(), "knowledge_write", other),
            "task_field_protected",
        );
    }
    assert_eq!(std::fs::read(&file).unwrap(), before);
    let mut next = knowledge_update_args(&record);
    next["frontmatter"]["verify_result"] = verification("true", 1, json!([]));
    let next = data(f.mutate(f.own.id, Ulid::new(), "knowledge_write", next))["record"].clone();
    refused(
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "task_accept",
            json!({"task_path":f.task_path()}),
        ),
        "exit_code is 1",
    );
    let mut valid = knowledge_update_args(&next);
    valid["frontmatter"]["verify_result"] = verification("true", 0, json!([]));
    data(f.mutate(f.own.id, Ulid::new(), "knowledge_write", valid));
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "task_accept",
        json!({"task_path":f.task_path()}),
    ));
    let closed = data(knowledge_fetch(&f, f.own.id, "#1"));
    let mut blocked = knowledge_update_args(&closed);
    blocked["frontmatter"]["report"]["summary"] = json!("cannot rewrite closed results");
    refused(
        f.mutate(f.own.id, Ulid::new(), "knowledge_write", blocked),
        "closed task",
    );
    let foreign = data(knowledge_fetch(&f, f.own.id, "#2"));
    let mut blocked = knowledge_update_args(&foreign);
    blocked["frontmatter"]["report"] = json!({"summary":"foreign task"});
    knowledge_denied(
        f.mutate(f.own.id, Ulid::new(), "knowledge_write", blocked),
        "task_field_protected",
    );
}

// keeps: decision #266
#[test]
fn mcp_knowledge266_oracle_task_creation_and_open_brief_edits_do_not_delegate_or_accept() {
    let f = Fixture::new();
    knowledge_denied(
        f.mutate(
            f.own.id,
            Ulid::new(),
            "knowledge_write",
            knowledge_record_args("tasks/new.md", "task", "brief"),
        ),
        "task_field_protected",
    );
    let mut create = knowledge_record_args("tasks/new.md", "task", "new brief");
    create["frontmatter"]["verify"] = json!("true");
    create["frontmatter"]["allowed_paths"] = json!(["fixture/**"]);
    let mut forged = create.clone();
    forged["frontmatter"]["status"] = json!("accepted");
    knowledge_denied(
        f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", forged),
        "task_field_protected",
    );
    let mut assigned = create.clone();
    assigned["frontmatter"]["assignee"] = json!(format!("seat:{}", f.own.id));
    knowledge_denied(
        f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", assigned),
        "task_field_protected",
    );
    let first =
        data(f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", create))["record"].clone();
    assert_eq!(first["frontmatter"]["status"], "open");
    assert_eq!(
        first["frontmatter"]["delegated_by"],
        format!("seat:{}", f.oracle.id)
    );
    let mut update = knowledge_update_args(&first);
    update["body"] = json!("open revised brief");
    update["frontmatter"]["verify"] = json!("true && true");
    update["frontmatter"]["allowed_paths"] = json!(["fixture/narrow/**"]);
    let edited =
        data(f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", update))["record"].clone();
    let file = f.config.repository.join(".bboxy/tasks/new.md");
    let before = std::fs::read(&file).unwrap();
    for (field, value) in [
        ("status", json!("reported")),
        ("assignee", json!(format!("seat:{}", f.own.id))),
        ("delegated_by", json!(format!("seat:{}", f.peer.id))),
    ] {
        let mut bad = knowledge_update_args(&edited);
        bad["frontmatter"][field] = value;
        knowledge_denied(
            f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", bad),
            "task_field_protected",
        );
    }
    assert_eq!(std::fs::read(&file).unwrap(), before);
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "task_delegate",
        json!({"task_path":".bboxy/tasks/new.md","seat_id":f.own.id}),
    ));
    let claimed = data(knowledge_fetch(&f, f.oracle.id, "tasks/new.md"));
    let mut bad = knowledge_update_args(&claimed);
    bad["body"] = json!("brief amendment cannot change lifecycle");
    bad["frontmatter"]["status"] = json!("accepted");
    knowledge_denied(
        f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", bad),
        "task_field_protected",
    );
    assert_eq!(
        data(knowledge_fetch(&f, f.oracle.id, "tasks/new.md"))["frontmatter"]["status"],
        "claimed"
    );
}

// Recovery regressions: host-owned custody and authoritative orphan detection.
#[test]
fn mcp_orphan_close_checks_supervisor_absence_generation_and_swarm_without_a_window() {
    use bbt_mux::logic::SupervisorConnection;
    let f = Fixture::new();
    let orphan = SeatRecord::new(Ulid::new(), f.oracle.swarm, "Unattached", "zsh");
    f.registry().insert(&orphan).unwrap();
    let args = json!({"seat_id":orphan.id,"expected_process_generation":"1"});
    knowledge_denied(
        f.mutate(f.own.id, Ulid::new(), "seat_close", args.clone()),
        "rejected",
    );
    knowledge_denied(
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "seat_close",
            json!({"seat_id":orphan.id,"expected_process_generation":"2"}),
        ),
        "rejected",
    );
    assert_eq!(
        f.registry().get(orphan.id).unwrap().lifecycle,
        bbt_mux::registry::Lifecycle::Open
    );
    let id = Ulid::new();
    let closed = f.mutate(f.oracle.id, id, "seat_close", args.clone());
    assert_eq!(data(closed.clone())["closure"], "orphan_retained");
    assert_eq!(
        f.registry().get(orphan.id).unwrap().lifecycle,
        bbt_mux::registry::Lifecycle::ClosedRetained
    );
    assert_eq!(f.mutate(f.oracle.id, id, "seat_close", args), closed);
    // A seat whose process exited before its window close stays ClosedGrace
    // with no exit receipt to come; the orphan close finalizes it.
    let mut dead = SeatRecord::new(Ulid::new(), f.oracle.swarm, "Exited before close", "zsh");
    dead.lifecycle = bbt_mux::registry::Lifecycle::ClosedGrace;
    f.registry().insert(&dead).unwrap();
    let finalized = f.mutate(
        f.oracle.id,
        Ulid::new(),
        "seat_close",
        json!({"seat_id":dead.id,"expected_process_generation":"1"}),
    );
    assert_eq!(data(finalized)["closure"], "orphan_retained");
    assert_eq!(
        f.registry().get(dead.id).unwrap().lifecycle,
        bbt_mux::registry::Lifecycle::ClosedRetained
    );
    let owned = SeatRecord::new(Ulid::new(), f.oracle.swarm, "Owned without a view", "zsh");
    f.registry().insert(&owned).unwrap();
    let mut link = f.record_link.as_ref().unwrap().clone();
    let mut spec = link.launch_spec(f.peer.id);
    spec.seat = owned.id;
    link.request(bbt_mux::Action::Spawn { spec }).unwrap();
    let refused = f.mutate(
        f.oracle.id,
        Ulid::new(),
        "seat_close",
        json!({"seat_id":owned.id,"expected_process_generation":"1"}),
    );
    assert_eq!(refused["isError"], true);
    assert!(
        refused.to_string().contains("supervisor-owned"),
        "{refused}"
    );
    assert_eq!(
        f.registry().get(owned.id).unwrap().lifecycle,
        bbt_mux::registry::Lifecycle::Open
    );
    let foreign = SeatRecord::new(Ulid::new(), f.outside.swarm, "Foreign orphan", "zsh");
    f.registry().insert(&foreign).unwrap();
    let refused = f.mutate(
        f.oracle.id,
        Ulid::new(),
        "seat_close",
        json!({"seat_id":foreign.id,"expected_process_generation":"1"}),
    );
    assert_eq!(refused["isError"], true);
    assert!(refused.to_string().contains("outside caller swarm"));
    assert_eq!(
        f.registry().get(foreign.id).unwrap().lifecycle,
        bbt_mux::registry::Lifecycle::Open
    );
}

#[test]
fn mcp_task_reservation_initializes_once_then_delegates_with_the_populated_brief() {
    for reserved_body in ["", "# Reserved task\n"] {
        let f = Fixture::new();
        let reserved =
            json!({"id":f.task,"number":1,"type":"task","status":"open","title":"Reserved task"});
        let path = f.config.repository.join(f.task_path());
        std::fs::write(
            &path,
            format!(
                "---\n{}---\n{reserved_body}",
                serde_yaml::to_string(&reserved).unwrap()
            ),
        )
        .unwrap();
        let original = data(knowledge_fetch(&f, f.oracle.id, "#1"));
        let mut args = knowledge_update_args(&original);
        args["body"] =
            json!("ROLE: EXECUTOR\nWorktree: private fixture. Verify the assigned change.");
        args["frontmatter"]["verify"] = json!("true");
        args["frontmatter"]["allowed_paths"] = json!(["src/"]);
        knowledge_denied(
            f.mutate(f.own.id, Ulid::new(), "knowledge_write", args.clone()),
            "task_field_protected",
        );
        for (field, value) in [
            ("status", json!("claimed")),
            ("assignee", json!(format!("seat:{}", f.own.id))),
            ("delegated_by", json!(format!("seat:{}", f.peer.id))),
            ("swarm", json!(f.outside.swarm)),
        ] {
            let mut forged = args.clone();
            forged["frontmatter"][field] = value;
            knowledge_denied(
                f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", forged),
                "task_field_protected",
            );
        }
        let initialized = data(f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", args.clone()))
            ["record"]
            .clone();
        assert_eq!(
            initialized["frontmatter"]["delegated_by"],
            format!("seat:{}", f.oracle.id)
        );
        assert_eq!(initialized["frontmatter"]["swarm"], json!(f.oracle.swarm));
        assert_eq!(initialized["frontmatter"]["status"], "open");
        assert!(initialized["frontmatter"]["assignee"].is_null());
        knowledge_denied(
            f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", args),
            "stale_reference",
        );
        let mut stale_etag = knowledge_update_args(&initialized);
        stale_etag["etag"] = original["etag"].clone();
        knowledge_denied(
            f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", stale_etag),
            "etag_mismatch",
        );
        f.registry()
            .update(f.peer.id, |seat| {
                seat.role.class = Class::Oracle;
                Ok(())
            })
            .unwrap();
        let mut takeover = knowledge_update_args(&initialized);
        takeover["body"] = json!("A different Oracle cannot take the task");
        knowledge_denied(
            f.mutate(f.peer.id, Ulid::new(), "knowledge_write", takeover),
            "task_field_protected",
        );
        data(f.mutate(
            f.oracle.id,
            Ulid::new(),
            "task_delegate",
            json!({"task_path":"#1","seat_id":f.own.id}),
        ));
        let current = data(f.call(
            f.own.id,
            Ulid::new(),
            "task_status",
            json!({"task_path":"#1"}),
        ));
        assert_eq!(current["body"], initialized["body"]);
        assert_eq!(current["metadata"]["verify"], "true");
        assert_eq!(
            current["metadata"]["assignee"],
            format!("seat:{}", f.own.id)
        );
    }
}

#[test]
fn mcp_task_reservation_cannot_adopt_an_existing_unowned_brief_or_evidence() {
    for (field, value) in [
        ("verify", json!("true")),
        ("brief", json!("Existing intent in frontmatter")),
        ("created_by", json!("seat:legacy-owner")),
        ("report", json!({"summary":"existing evidence"})),
        ("allowed_paths", json!(["src/"])),
        ("body", json!("Existing intent")),
        ("body", json!("# Reserved task\n\nExisting intent")),
        ("body", json!("# A different title")),
    ] {
        let f = Fixture::new();
        let mut metadata =
            json!({"id":f.task,"number":1,"type":"task","status":"open","title":"Reserved task"});
        let body = if field == "body" {
            value.as_str().unwrap()
        } else {
            metadata[field] = value.clone();
            ""
        };
        std::fs::write(
            f.config.repository.join(f.task_path()),
            format!(
                "---\n{}---\n{body}",
                serde_yaml::to_string(&metadata).unwrap()
            ),
        )
        .unwrap();
        let old = data(knowledge_fetch(&f, f.oracle.id, "#1"));
        let mut args = knowledge_update_args(&old);
        args["body"] = json!("Cannot take an existing unowned task");
        args["frontmatter"]["verify"] = json!("true");
        knowledge_denied(
            f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", args),
            "task_field_protected",
        );
        assert_eq!(
            data(knowledge_fetch(&f, f.oracle.id, "#1"))["etag"],
            old["etag"]
        );
    }
}

#[test]
fn mcp_knowledge_write_accepts_short_refs_and_preserves_omitted_task_fields() {
    let f = Fixture::new();
    let mut metadata = f.task_metadata();
    metadata["swarm"] = json!(f.own.swarm);
    metadata["role"] = json!("executor");
    f.task_file(metadata);
    let original = data(knowledge_fetch(&f, f.oracle.id, "#1"));

    let amend = |args| f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", args);
    let args = json!({"ref":original["id"],"etag":original["etag"],"body":original["body"],
        "frontmatter":{"type":"task","verify":"true && true"}});
    for (field, bad_value, expected) in [
        ("ref", json!(17), "string"),
        ("ref", json!({"id":original["id"]}), "number"),
        ("body", json!({}), "string"),
        ("etag", Value::Null, "fetched record's etag"),
    ] {
        let mut malformed = args.clone();
        malformed[field] = bad_value;
        let result = refused(amend(malformed), field);
        assert!(result.to_string().contains(expected), "{result}");
    }
    let mut forged = args.clone();
    forged["frontmatter"]["assignee"] = Value::Null;
    knowledge_denied(amend(forged), "task_field_protected");
    assert_eq!(
        data(knowledge_fetch(&f, f.oracle.id, "#1"))["etag"],
        original["etag"]
    );

    let amended = data(amend(args.clone()))["record"].clone();
    assert_eq!(amended["frontmatter"]["verify"], "true && true");
    assert_eq!(amended["frontmatter"]["verify_revision"], 1);
    for field in [
        "id",
        "number",
        "title",
        "status",
        "assignee",
        "delegated_by",
        "role",
        "swarm",
        "allowed_paths",
        "custom",
    ] {
        assert_eq!(
            amended["frontmatter"][field], original["frontmatter"][field],
            "{field}"
        );
    }
    knowledge_denied(amend(args), "etag_mismatch");

    let path_update = data(amend(json!({"ref":amended["path"],"etag":amended["etag"],
        "frontmatter":{"type":"task"},"body":"Amended by path."})));
    assert_eq!(path_update["record"]["body"], "Amended by path.");
    assert_eq!(path_update["record"]["frontmatter"]["verify_revision"], 1);
}

#[test]
fn mcp_knowledge_write_retains_omitted_host_and_artifact_fields() {
    let f = Fixture::new();
    let record = knowledge_create(&f, f.own.id, "artifact", "artifacts/update.md", "Original.");
    let update = |frontmatter| {
        f.mutate(f.own.id, Ulid::new(), "knowledge_write", json!({
        "ref":record["path"],"etag":record["etag"],"body":"Updated.","frontmatter":frontmatter
    }))
    };
    knowledge_denied(
        update(json!({"type":"artifact","claimed":true})),
        "artifact_field_protected",
    );
    knowledge_denied(
        update(json!({"type":"artifact","created_by":null})),
        "frontmatter_field_protected",
    );
    let changed = data(update(
        json!({"type":"artifact","title":"Updated artifact"}),
    ));
    assert_eq!(changed["record"]["body"], "Updated.");
    for field in [
        "created",
        "created_by",
        "number",
        "produced_by",
        "claimed",
        "observed",
    ] {
        assert_eq!(
            changed["record"]["frontmatter"][field], record["frontmatter"][field],
            "{field}"
        );
    }
}

// Live amendments use the same authenticated write, task and delivery boundaries.
#[test]
fn mcp_task_amend_nonterminal_states_preserve_fields_and_wake_in_the_signed_task_thread() {
    for state in ["claimed", "running", "reported", "rejected", "blocked"] {
        let mut f = Fixture::new();
        let mut metadata = f.task_metadata();
        metadata["status"] = json!("open");
        metadata["assignee"] = json!("none");
        f.task_file(metadata);
        let delegated = data(f.mutate(
            f.oracle.id,
            Ulid::new(),
            "task_delegate",
            json!({"task_path":f.task_path(),"seat_id":f.own.id}),
        ));
        let inbox = data(f.call(f.own.id, Ulid::new(), "message_list", json!({})));
        let thread = inbox["page"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["envelope"]["id"] == delegated["message_ids"][0])
            .unwrap()["envelope"]["thread_id"]
            .clone();
        let mut metadata = f.task_document().metadata;
        metadata["status"] = json!(state);
        metadata["report"] = json!({"summary":"preserved report"});
        metadata["verify_result"] = verification("true", 0, json!([]));
        f.task_file(metadata);
        data(f.mutate(f.own.id, Ulid::new(), "attention_set", json!({
            "destination":format!("seats/{}/inbox",f.own.id),"class":"conversation","mode":"inbox"
        })));
        let original = data(knowledge_fetch(&f, f.oracle.id, "#1"));
        let mut args = knowledge_update_args(&original);
        args["body"] = json!("Amended brief: new test path approved.");
        args["frontmatter"]["verify"] = json!("true && true");
        args["frontmatter"]["allowed_paths"] = json!(["fixture/**", "extra/tests/**"]);
        let op = Ulid::new();
        let result = f.mutate(f.oracle.id, op, "knowledge_write", args.clone());
        let amended = data(result.clone())["record"].clone();
        assert_eq!(amended["body"], args["body"], "{state}");
        assert_eq!(amended["frontmatter"]["verify_revision"], 1);
        for field in [
            "status",
            "assignee",
            "delegated_by",
            "report",
            "verify_result",
            "custom",
        ] {
            assert_eq!(
                amended["frontmatter"][field], original["frontmatter"][field],
                "{state}: {field}"
            );
        }
        assert_item_signature(&f.task_document(), f.oracle.id);
        assert_eq!(
            f.mutate(f.oracle.id, op, "knowledge_write", args.clone()),
            result
        );
        f.restart();
        assert_eq!(f.mutate(f.oracle.id, op, "knowledge_write", args), result);
        let current = data(f.call(
            f.own.id,
            Ulid::new(),
            "task_status",
            json!({"task_path":f.task_path()}),
        ));
        assert_eq!(current["body"], amended["body"]);
        assert_eq!(
            current["metadata"]["allowed_paths"],
            amended["frontmatter"]["allowed_paths"]
        );
        let inbox = data(f.call(f.own.id, Ulid::new(), "message_list", json!({})));
        let notices: Vec<_> = inbox["page"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["envelope"]["body"]["event"] == "amend")
            .collect();
        assert_eq!(notices.len(), 1, "{state}: {inbox}");
        let notice = &notices[0]["envelope"];
        assert_eq!(notice["thread_id"], thread);
        assert_eq!(notice["seat"], json!(f.oracle.id));
        assert_eq!(notice["body"]["task_id"], json!(f.task));
        let summary = notice["body"]["summary"].as_str().unwrap();
        for changed in [
            "brief changed",
            "brief body",
            "verify:",
            "allowed_paths:",
            "extra/tests/**",
            "fresh report",
        ] {
            assert!(summary.contains(changed), "{summary}");
        }
        let envelope: bbt_mux::messaging::wire::Envelope =
            serde_json::from_value(notice.clone()).unwrap();
        envelope.verify_signature().unwrap();
        let receipts = data(f.call(
            f.oracle.id,
            Ulid::new(),
            "message_receipts",
            json!({"message":notice["id"]}),
        ));
        assert!(
            receipts["page"]["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["wake"] == "now"),
            "{receipts}"
        );
    }
}

#[test]
fn mcp_task_amend_rejects_workers_nondelegators_terminal_and_stale_etag() {
    let f = Fixture::new();
    f.task_file(f.task_metadata());
    let record = data(knowledge_fetch(&f, f.oracle.id, "#1"));
    let mut args = knowledge_update_args(&record);
    args["body"] = json!("amended");
    for actor in [f.own.id, f.peer.id, f.outside.id] {
        knowledge_denied(
            f.mutate(actor, Ulid::new(), "knowledge_write", args.clone()),
            "task_field_protected",
        );
    }
    for seat in [f.peer.id, f.outside.id] {
        f.registry()
            .update(seat, |r| {
                r.role.class = Class::Oracle;
                r.role.name = "architect".into();
                Ok(())
            })
            .unwrap();
        knowledge_denied(
            f.mutate(seat, Ulid::new(), "knowledge_write", args.clone()),
            "task_field_protected",
        );
    }
    for (field, value) in [
        ("status", json!("accepted")),
        ("assignee", json!(format!("seat:{}", f.peer.id))),
        ("delegated_by", json!(format!("seat:{}", f.peer.id))),
        ("report", json!({"summary":"forged"})),
        ("verify_result", verification("true", 0, json!([]))),
        ("verify_revision", json!(0)),
        ("custom", json!("forged")),
    ] {
        let mut forged = args.clone();
        forged["frontmatter"][field] = value;
        knowledge_denied(
            f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", forged),
            "task_field_protected",
        );
    }
    assert_eq!(
        data(knowledge_fetch(&f, f.oracle.id, "#1"))["etag"],
        record["etag"]
    );
    let amended =
        data(f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", args))["record"].clone();
    let mut stale = knowledge_update_args(&amended);
    stale["etag"] = record["etag"].clone();
    stale["body"] = json!("stale amendment");
    knowledge_denied(
        f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", stale),
        "etag_mismatch",
    );
    assert_eq!(
        data(knowledge_fetch(&f, f.oracle.id, "#1"))["etag"],
        amended["etag"]
    );
    for status in ["accepted", "done", "closed"] {
        let mut metadata = f.task_metadata();
        metadata["status"] = json!(status);
        f.task_file(metadata);
        let closed = data(knowledge_fetch(&f, f.oracle.id, "#1"));
        let mut args = knowledge_update_args(&closed);
        args["body"] = json!("cannot reopen closed task");
        knowledge_denied(
            f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", args),
            "task_field_protected",
        );
        assert_eq!(
            data(knowledge_fetch(&f, f.oracle.id, "#1"))["etag"],
            closed["etag"]
        );
    }
    // Even the exact delegator cannot cross the assignee's swarm boundary.
    let mut metadata = f.task_metadata();
    metadata["delegated_by"] = json!(format!("seat:{}", f.outside.id));
    f.task_file(metadata);
    let foreign = data(knowledge_fetch(&f, f.oracle.id, "#1"));
    let mut args = knowledge_update_args(&foreign);
    args["body"] = json!("cross swarm");
    knowledge_denied(
        f.mutate(f.outside.id, Ulid::new(), "knowledge_write", args),
        "task_field_protected",
    );
}

#[test]
fn mcp_task_close_scopes_purged_seats_to_the_recorded_swarm() {
    let f = Fixture::new();
    let close = || {
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "task_close",
            json!({"task_path":f.task_path()}),
        )
    };
    let missing = format!("seat:{}", Ulid::new());
    let foreign = format!("seat:{}", f.outside.id);
    for (assignee, delegator, swarm, closes) in [
        (None, Some(&missing), json!(f.own.swarm), true),
        (Some(&missing), None, json!(f.own.swarm), true),
        (Some(&missing), Some(&missing), json!(f.own.swarm), true),
        (Some(&foreign), Some(&missing), json!(f.own.swarm), false),
        (Some(&missing), Some(&foreign), json!(f.own.swarm), false),
        (None, Some(&missing), json!(f.outside.swarm), false),
        (Some(&missing), Some(&missing), Value::Null, false),
    ] {
        let mut metadata = f.task_metadata();
        metadata["status"] = json!("accepted");
        metadata["swarm"] = swarm;
        if let Some(assignee) = assignee {
            metadata["assignee"] = json!(assignee);
        }
        if let Some(delegator) = delegator {
            metadata["delegated_by"] = json!(delegator);
        }
        f.task_file(metadata.clone());
        let result = close();
        assert_eq!(result["isError"], !closes, "{metadata}: {result}");
        let after = f.task_document();
        assert_eq!(
            after.metadata["status"],
            if closes { "done" } else { "accepted" }
        );
        assert_eq!(after.metadata["delegated_by"], metadata["delegated_by"]);
    }
}

#[test]
fn mcp_task_orphan_disposition_requires_operator_authority_and_absent_seats() {
    let f = Fixture::new();
    f.registry()
        .update(f.peer.id, |seat| {
            seat.role.class = Class::Oracle;
            seat.role.name = bbt_proto::gui::SUDO_ROLE.into();
            Ok(())
        })
        .unwrap();
    let path = f.task_path();
    let close = |caller| f.mutate(caller, Ulid::new(), "task_close", json!({"task_path":path}));
    let mut orphan = f.task_metadata();
    orphan["status"] = json!("accepted");
    orphan["assignee"] = json!(format!("seat:{}", Ulid::new()));
    orphan["delegated_by"] = json!(format!("seat:{}", Ulid::new()));
    f.task_file(orphan.clone());

    refused(close(f.oracle.id), "task swarm is ambiguous");
    assert_eq!(f.task_document().metadata["status"], "accepted");

    for field in ["assignee", "delegated_by"] {
        let mut foreign = orphan.clone();
        foreign[field] = json!(format!("seat:{}", f.outside.id));
        f.task_file(foreign);
        refused(close(f.peer.id), "task swarm is ambiguous");
        assert_eq!(f.task_document().metadata["status"], "accepted");
    }

    f.task_file(orphan.clone());
    refused(
        f.call(
            f.peer.id,
            Ulid::new(),
            "task_status",
            json!({"task_path":path}),
        ),
        "task swarm is ambiguous",
    );
    data(close(f.peer.id));
    let closed = f.task_document();
    assert_eq!(closed.metadata["status"], "done");
    assert_eq!(
        closed.metadata["closed"]["by"],
        format!("seat:{}", f.peer.id)
    );
    assert_eq!(closed.metadata["delegated_by"], orphan["delegated_by"]);

    orphan["status"] = json!("reported");
    f.task_file(orphan.clone());
    data(f.mutate(
        f.peer.id,
        Ulid::new(),
        "task_reconcile",
        json!({
            "task_path":path,"disposition":"cancelled","reason":"Historical fixture",
            "evidence":["fixture: orphaned report"]
        }),
    ));
    let reconciled = f.task_document();
    assert_eq!(reconciled.metadata["status"], "done");
    assert_eq!(reconciled.metadata["delegated_by"], orphan["delegated_by"]);
}

#[test]
fn mcp_task_amend_adopts_closed_or_purged_delegator_and_keeps_live_owner_exclusive() {
    let f = Fixture::new();
    for seat in [f.peer.id, f.outside.id] {
        f.registry()
            .update(seat, |r| {
                r.role.class = Class::Oracle;
                r.role.name = "architect".into();
                Ok(())
            })
            .unwrap();
    }
    let mut metadata = f.task_metadata();
    metadata["swarm"] = json!(f.own.swarm);
    f.task_file(metadata.clone());
    let amend = |actor, reader| {
        let current = data(knowledge_fetch(&f, reader, "#1"));
        let mut args = knowledge_update_args(&current);
        args["body"] = json!("Successor brief");
        args["frontmatter"]["verify"] = json!("true && true");
        args["frontmatter"]["allowed_paths"] = json!(["fixture/src/**"]);
        f.mutate(actor, Ulid::new(), "knowledge_write", args)
    };
    knowledge_denied(amend(f.peer.id, f.peer.id), "task_field_protected");
    f.registry()
        .update(f.oracle.id, |r| {
            r.lifecycle = bbt_mux::registry::Lifecycle::ClosedRetained;
            Ok(())
        })
        .unwrap();
    let missing = json!(format!("seat:{}", Ulid::new()));
    for delegator in [metadata["delegated_by"].clone(), missing.clone()] {
        metadata["delegated_by"] = delegator;
        f.task_file(metadata.clone());
        knowledge_denied(amend(f.outside.id, f.peer.id), "task_field_protected");
        let record = data(amend(f.peer.id, f.peer.id))["record"].clone();
        assert_eq!(record["body"].as_str().unwrap().trim(), "Successor brief");
        assert_eq!(
            record["frontmatter"]["delegated_by"],
            format!("seat:{}", f.peer.id)
        );
        assert_eq!(record["frontmatter"]["assignee"], metadata["assignee"]);
        assert_eq!(record["frontmatter"]["status"], "running");
        assert_eq!(record["frontmatter"]["verify"], "true && true");
        assert_eq!(record["frontmatter"]["verify_revision"], 1);
        assert_eq!(
            record["frontmatter"]["allowed_paths"],
            json!(["fixture/src/**"])
        );
    }

    // The lifecycle write also adopts a purged delegator and has no inbox
    // dependency when the old assignee has been purged.
    metadata["delegated_by"] = missing;
    metadata["assignee"] = json!(format!("seat:{}", Ulid::new()));
    f.task_file(metadata);
    data(f.mutate(
        f.peer.id,
        Ulid::new(),
        "task_reject",
        json!({"task_path": f.task_path(), "reason": "Superseded by the new brief"}),
    ));
    let task = f.task_document();
    assert_eq!(task.metadata["status"], "rejected");
    assert_eq!(task.metadata["delegated_by"], format!("seat:{}", f.peer.id));
}

#[test]
fn mcp_task_amend_verify_requires_a_fresh_report_even_after_a_b_a() {
    let f = Fixture::new();
    f.task_file(f.task_metadata());
    data(f.report(verification("true", 0, json!([]))));
    for command in ["true && true", "true"] {
        let old = data(knowledge_fetch(&f, f.oracle.id, "#1"));
        let mut args = knowledge_update_args(&old);
        args["frontmatter"]["verify"] = json!(command);
        let amended =
            data(f.mutate(f.oracle.id, Ulid::new(), "knowledge_write", args))["record"].clone();
        assert_eq!(
            amended["frontmatter"]["report"],
            old["frontmatter"]["report"]
        );
        assert_eq!(
            amended["frontmatter"]["verify_result"],
            old["frontmatter"]["verify_result"]
        );
        refused(
            f.mutate(
                f.oracle.id,
                Ulid::new(),
                "task_accept",
                json!({"task_path":f.task_path()}),
            ),
            "fresh report",
        );
    }
    assert_eq!(f.task_document().metadata["verify_revision"], 2);
    data(f.report(verification("true", 0, json!([]))));
    assert_eq!(f.task_document().metadata["report"]["verify_revision"], 2);
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "task_accept",
        json!({"task_path":f.task_path()}),
    ));
    assert_eq!(f.task_document().metadata["status"], "accepted");
}

// keeps: decision #266
#[test]
fn mcp_knowledge266_search_pages_use_shared_root_resolution_and_refuse_stale_cursors() {
    let f = Fixture::new();
    let mut records = vec![];
    for n in 0..3 {
        records.push(knowledge_create(
            &f,
            f.own.id,
            "note",
            &format!("notes/needle-{n}.md"),
            "unique-knowledge-needle\n",
        ));
    }
    let spec = knowledge_create(
        &f,
        f.oracle.id,
        "spec",
        "specs/readable.md",
        "Oracle knowledge body\n",
    );
    assert_eq!(
        data(knowledge_fetch(
            &f,
            f.own.id,
            &format!("#{}", spec["number"].as_u64().unwrap())
        ))["body"],
        "Oracle knowledge body\n"
    );
    for record in &records {
        assert_eq!(
            data(knowledge_fetch(
                &f,
                f.own.id,
                record["id"].as_str().unwrap()
            ))["id"],
            record["id"]
        );
    }
    let query = "type:note unique-knowledge-needle";
    // The live fixture's detector may materialize artifact records between
    // calls. A snapshot-bound cursor must reject that, so restart the whole
    // walk on that one named response; never combine different snapshots.
    let deadline = Instant::now() + Duration::from_secs(120);
    let (seen, old_cursor) = 'walk: loop {
        assert!(
            Instant::now() < deadline,
            "knowledge root never yielded a stable bounded page walk"
        );
        let first = data(knowledge_search(
            &f,
            f.own.id,
            json!({"query":query,"limit":1}),
        ));
        assert_eq!(
            first["scope"],
            json!({"seat":f.own.id,"role":f.own.role.name,"class":f.own.role.class})
        );
        assert!(first.get("empty_reason").is_none());
        assert_eq!(first["items"].as_array().unwrap().len(), 1);
        let old_cursor = first["next"].as_str().unwrap().to_owned();
        let mut seen = std::collections::BTreeSet::new();
        seen.insert(first["items"][0]["ref"]["id"].as_str().unwrap().to_owned());
        let mut next = Some(old_cursor.clone());
        while let Some(cursor) = next {
            let response = knowledge_search(
                &f,
                f.own.id,
                json!({"query":query,"limit":1,"cursor":cursor}),
            );
            if response["isError"] == true
                && response["structuredContent"]["error"]["code"] == "stale_cursor"
            {
                eprintln!("knowledge page walk restarted on an explicit snapshot change");
                continue 'walk;
            }
            let page = data(response);
            assert!(
                serde_json::to_vec(&page).unwrap().len()
                    <= bbt_mux::knowledge::data_source::MAX_PAGE_BYTES + 1024
            );
            for item in page["items"].as_array().unwrap() {
                assert!(seen.insert(item["ref"]["id"].as_str().unwrap().to_owned()));
            }
            next = page["next"].as_str().map(str::to_owned);
        }
        break (seen, old_cursor);
    };
    assert_eq!(seen.len(), 3);
    knowledge_denied(
        knowledge_search(
            &f,
            f.own.id,
            json!({"query":"changed query","cursor":old_cursor}),
        ),
        "invalid_cursor",
    );
    let mut update = knowledge_update_args(&records[0]);
    update["body"] = json!("unique-knowledge-needle revised\n");
    data(f.mutate(f.own.id, Ulid::new(), "knowledge_write", update));
    knowledge_denied(
        knowledge_search(&f, f.own.id, json!({"query":query,"cursor":old_cursor})),
        "stale_cursor",
    );
    let empty = data(knowledge_search(
        &f,
        f.own.id,
        json!({"query":"no-such-knowledge-fixture"}),
    ));
    assert_eq!(empty["items"], json!([]));
    assert!(empty["next"].is_null());
    assert_eq!(
        empty["scope"],
        json!({"seat":f.own.id,"role":f.own.role.name,"class":f.own.role.class})
    );
    assert_eq!(empty["empty_reason"], "nothing_yet");
    assert!(empty["empty_message"].as_str().unwrap().len() > 10);
}

/// Decision #269: an operator envelope sent through ctl carries its door and issuer in the
/// signed body, the native frame names both, and the window's sends carry door gui.
// keeps: decision #269
#[test]
fn d269_ctl_envelopes_carry_door_and_issuer_signed_and_framed() {
    use bbt_proto::messaging::{Door, Request, Response};
    let f = Fixture::new();
    f.prepare_operator();
    let own = f.own.id;
    let send = |text: &str, origin: bbt_mux::mcp::Origin| {
        let id = Ulid::new();
        let mut message = bbt_mux::messaging::SendRequest::text(format!("seats/{own}/inbox"), text);
        message.id = id;
        let response = f
            .runtime
            .block_on(
                f.client()
                    .gui_messaging(id, f.own.swarm, Request::Send { message }, origin),
            )
            .unwrap();
        let Response::Stored { message } = response else {
            panic!("{response:?}")
        };
        *message
    };
    let ctl = send(
        "a question through ctl",
        bbt_mux::mcp::Origin {
            door: Door::Ctl,
            issued_by: Some("Vesper (Oracle)".into()),
        },
    );
    // In the envelope bytes, and signed: changing or stripping either breaks the signature.
    let wire = serde_json::to_value(ctl.envelope().expect("signed fixture envelope")).unwrap();
    assert_eq!(wire["door"], "ctl", "{wire}");
    assert_eq!(wire["issued_by"], "Vesper (Oracle)", "{wire}");
    ctl.envelope()
        .expect("signed fixture envelope")
        .verify_signature()
        .unwrap();
    let mut forged = ctl.envelope().expect("signed fixture envelope").clone();
    forged.issued_by = Some("Mallory (Oracle)".into());
    assert!(forged.verify_signature().is_err(), "the issuer is signed");
    let mut stripped = ctl.envelope().expect("signed fixture envelope").clone();
    stripped.door = None;
    stripped.issued_by = None;
    assert!(stripped.verify_signature().is_err(), "the door is signed");
    // The frame a native Claude or Codex seat reads names the principal, door and issuer.
    let frame = bbt_mux::messaging::ledger::Work {
        id: Ulid::new(),
        recipient: own,
        agent: None,
        messages: vec![ctl.clone()],
        class: Class::Oracle,
        digest: false,
        wake_members: vec![],
    }
    .text();
    assert!(
        frame.contains("from: the operator principal, via ctl, issued by Vesper (Oracle)\n"),
        "{frame}"
    );
    assert!(!frame.contains(&Ulid::nil().to_string()), "{frame}");
    // The window's own send records door gui and no issuer.
    let id = Ulid::new();
    let mut message =
        bbt_mux::messaging::SendRequest::text(format!("seats/{own}/inbox"), "from the window");
    message.id = id;
    let reply = f.gui(
        id,
        bbt_proto::GuiAction::Messaging {
            id,
            swarm_id: bbt_proto::SwarmId::from_u128(f.own.swarm.0),
            request: Request::Send { message },
        },
    );
    let bbt_proto::GuiReply::Messaging {
        response: Response::Stored { message },
        ..
    } = reply
    else {
        panic!("{reply:?}")
    };
    assert_eq!(
        message.envelope().expect("signed fixture envelope").door,
        Some(Door::Gui)
    );
    assert_eq!(
        message
            .envelope()
            .expect("signed fixture envelope")
            .issued_by,
        None
    );
    message
        .envelope()
        .expect("signed fixture envelope")
        .verify_signature()
        .unwrap();
    // A seat's own envelope never carries either.
    let seat = data(f.mutate(
        own,
        Ulid::new(),
        "message_send",
        json!({"destination":format!("seats/{}/inbox", f.peer.id),"text":"seat says"}),
    ));
    assert!(seat["message"]["envelope"].get("door").is_none(), "{seat}");
    assert!(
        seat["message"]["envelope"].get("issued_by").is_none(),
        "{seat}"
    );
}

// keeps: spec messaging-attention MA-2 (own-seat tools, no borrowed Oracle authority)
#[test]
fn mcp_attention_is_owned_by_the_admitted_receiver_and_never_grants_other_seats() {
    let f = Fixture::new();
    let own = f.own.id;
    let before = data(f.call(own, Ulid::new(), "attention_get", json!({})));
    assert_eq!(before["seat_id"], json!(own));
    assert_eq!(before["policy"], json!({"rules":[]}));
    assert_eq!(before["defaults"]["conversation"], "digest");
    assert_eq!(before["defaults"]["direct_conversation"], "wake");
    assert_eq!(before["defaults"]["event"], "inbox");
    let epoch = f.epoch(own);
    let set = data(f.mutate(
        own,
        Ulid::new(),
        "attention_set",
        json!({
            "destination":"#status", "class":"event", "mode":"wake"
        }),
    ));
    assert_eq!(
        set["policy"]["rules"],
        json!([
            {"destination":"channels/status","class":"event","mode":"wake"}
        ])
    );
    assert_eq!(f.epoch(own), epoch);
    assert!(!f.registry().get(own).unwrap().muted);
    for caller in [own, f.oracle.id] {
        let catalogue = f
            .runtime
            .block_on(f.client().control_catalogue(caller, 1))
            .unwrap();
        for name in ["attention_get", "attention_set"] {
            let tool = catalogue["tools"]
                .as_array()
                .unwrap()
                .iter()
                .find(|tool| tool["name"] == name)
                .unwrap();
            assert_eq!(tool["annotations"]["readOnlyHint"], name == "attention_get");
            assert!(tool["inputSchema"]["properties"].get("seat_id").is_none());
            let result = f.call(caller, Ulid::new(), name, if name == "attention_get" {
                json!({"seat_id":f.peer.id})
            } else {
                json!({"seat_id":f.peer.id,"destination":"channels/status","class":"event","mode":"wake"})
            });
            assert_eq!(result["isError"], true, "{result}");
        }
    }
    for args in [
        json!({"destination":"channels/status","class":"event","mode":"mute"}),
        json!({"destination":"channels/status","class":"unknown","mode":"wake"}),
        json!({"destination":"channels/*","class":"event","mode":"wake"}),
    ] {
        assert_eq!(
            f.mutate(own, Ulid::new(), "attention_set", args)["isError"],
            true
        );
    }
    assert_eq!(
        data(f.call(own, Ulid::new(), "attention_get", json!({})))["policy"],
        set["policy"]
    );
    let reset = json!({"destination":"#status", "class":"event", "mode":"default"});
    let op = Ulid::new();
    let cleared = f.mutate(own, op, "attention_set", reset.clone());
    assert_eq!(data(cleared.clone())["policy"], before["policy"]);
    assert!(f.registry().get(own).unwrap().attention.is_none());
    assert_eq!(f.mutate(own, op, "attention_set", reset), cleared);
    assert_eq!(f.registry().get(f.peer.id).unwrap().attention, None);
    assert_eq!(f.registry().get(f.oracle.id).unwrap().attention, None);
}

// keeps: spec messaging-attention MA-2 (durability and existing operation replay)
#[test]
fn mcp_attention_replay_survives_restart_without_rolling_back_a_later_policy() {
    let mut f = Fixture::new();
    let own = f.own.id;
    let op = Ulid::new();
    let args = json!({"destination":"channels/work","class":"conversation","mode":"inbox"});
    let first = f.mutate(own, op, "attention_set", args.clone());
    assert_eq!(first["isError"], false);
    data(f.mutate(
        own,
        Ulid::new(),
        "attention_set",
        json!({
            "destination":"channels/work","class":"conversation","mode":"digest"
        }),
    ));
    assert_eq!(f.mutate(own, op, "attention_set", args.clone()), first);
    let reused = f.mutate(
        own,
        op,
        "attention_set",
        json!({
            "destination":"channels/work","class":"conversation","mode":"wake"
        }),
    );
    assert_eq!(reused["structuredContent"]["error"]["code"], "op_id_reused");
    f.registry()
        .update(own, |record| {
            record.name = "renamed receiver".into();
            Ok(())
        })
        .unwrap();
    f.restart();
    assert_eq!(f.mutate(own, op, "attention_set", args), first);
    let current = data(f.call(own, Ulid::new(), "attention_get", json!({})));
    assert_eq!(
        current["policy"]["rules"],
        json!([
            {"destination":"channels/work","class":"conversation","mode":"digest"}
        ])
    );
    assert_eq!(f.registry().get(own).unwrap().name, "renamed receiver");
}

// keeps: spec messaging-attention §7 MA-6 — cold Orient includes effective policy inputs
#[test]
fn mcp_orient_reports_role_defaults_overrides_and_always_wake_exceptions() {
    let f = Fixture::new();
    for record in [&f.own, &f.oracle] {
        let orient = data(f.call(record.id, Ulid::new(), "orient", json!({})));
        let attention = &orient["attention"];
        assert_eq!(attention["seat_id"], json!(record.id));
        assert_eq!(attention["role"], json!(record.role));
        assert_eq!(attention["policy"], json!({"rules":[]}));
        assert_eq!(attention["defaults"]["event"], "inbox");
        assert_eq!(attention["defaults"]["direct_conversation"], "wake");
        assert_eq!(attention["defaults"]["named_conversation"], "wake");
        assert_eq!(
            attention["defaults"]["conversation"],
            if record.role.class == Class::Oracle {
                "wake"
            } else {
                "digest"
            }
        );
        assert_eq!(
            attention["always_wake"],
            json!([
                "operator_conversation",
                "delegated_task",
                "own_thread_reply"
            ])
        );
        assert_eq!(attention["muted"], false);
    }
    for name in ["architect", "creativity"] {
        f.registry()
            .update(f.oracle.id, |record| {
                record.role.name = name.into();
                Ok(())
            })
            .unwrap();
        let orient = data(f.call(f.oracle.id, Ulid::new(), "orient", json!({})));
        assert_eq!(orient["attention"]["defaults"]["conversation"], "inbox");
        assert_eq!(
            orient["attention"]["defaults"]["direct_conversation"],
            "wake"
        );
        assert_eq!(orient["attention"]["defaults"]["event"], "inbox");
    }
    data(f.mutate(
        f.own.id,
        Ulid::new(),
        "attention_set",
        json!({"destination":"#status","class":"event","mode":"digest"}),
    ));
    let orient = data(f.call(f.own.id, Ulid::new(), "orient", json!({})));
    assert_eq!(
        orient["attention"]["policy"]["rules"],
        json!([
            {"destination":"channels/status","class":"event","mode":"digest"}
        ])
    );
    assert!(
        orient["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["name"] == "message_list")
    );
}

// keeps: MA-5 named thread refusals preserve structured fields and operation replay.
#[test]
fn unknown_thread_mcp_refusal_keeps_the_visible_hint_and_replays_without_a_send() {
    let f = Fixture::new();
    let visible = Ulid::new();
    data(f.mutate(
        f.peer.id,
        visible,
        "message_send",
        json!({
            "destination":format!("seats/{}/inbox",f.own.id),"text":"visible thread tip"
        }),
    ));
    let op = Ulid::new();
    let args = json!({"reply_to":Ulid::new(),"text":"cannot answer an unknown id"});
    let refused = f.mutate(f.own.id, op, "message_send", args.clone());
    assert_eq!(refused["isError"], true, "{refused}");
    let result = &refused["structuredContent"];
    assert_eq!(result["op_id"], json!(op));
    assert_eq!(result["error"]["code"], "unknown_thread");
    assert_eq!(result["error"]["kind"], "unknown_thread");
    assert!(
        result["error"]["hint"]
            .as_str()
            .unwrap()
            .contains(&visible.to_string())
    );
    let text: Value =
        serde_json::from_str(refused["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text, *result);
    let replay = f.mutate(f.own.id, op, "message_send", args);
    // Advisory inbox hints are fresh on each response; the canonical refusal
    // and all static recovery guidance must remain identical on operation replay.
    let canonical = |mut value: Value| {
        for path in ["structuredContent", "_meta"] {
            let key = if path == "_meta" {
                "bboxy450/hints"
            } else {
                "hints"
            };
            if let Some(hints) = value[path][key].as_array_mut() {
                hints.retain(|hint| hint["kind"] != "unread_messages");
            }
        }
        value["content"][0]["text"] = value["structuredContent"].to_string().into();
        value
    };
    assert_eq!(canonical(replay), canonical(refused));
}

// keeps: MA-10 real MCP tool signs resolved IDs; only named channel members wake; replay never resolves again.
#[test]
fn mcp_channel_mentions_sign_ids_and_pin_each_receivers_wake() {
    let mut f = Fixture::new();
    let channel = "channels/mention-proof";
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "ch_link",
        json!({"node":{"path":channel,"kind":"folder"}}),
    ));
    for seat in [f.own.id, f.peer.id] {
        data(f.mutate(f.oracle.id, Ulid::new(), "ch_link", json!({"node":{
            "path":format!("{channel}/{seat}"),"kind":"link","target":format!("seats/{seat}/inbox")
        }})));
    }
    let op = Ulid::new();
    let args = json!({"destination":format!("{channel}/*"),"text":"@pEeR please review this; mail user@outside.example"});
    let result = f.mutate(f.oracle.id, op, "message_send", args.clone());
    let sent = data(result.clone());
    assert_eq!(sent["message"]["envelope"]["mentions"], json!([f.peer.id]));
    let envelope: bbt_proto::messaging::Envelope =
        serde_json::from_value(sent["message"]["envelope"].clone()).unwrap();
    envelope.verify_signature().unwrap();
    let receipts = data(f.call(
        f.oracle.id,
        Ulid::new(),
        "message_receipts",
        json!({"message":op}),
    ));
    let rows = receipts["page"]["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let peer = rows
        .iter()
        .find(|row| row["recipient"] == json!(f.peer.id))
        .unwrap();
    let own = rows
        .iter()
        .find(|row| row["recipient"] == json!(f.own.id))
        .unwrap();
    assert_eq!(peer["wake"], "now");
    assert_eq!(own["wake"], "deferred");
    f.registry()
        .update(f.peer.id, |seat| {
            seat.name = "Renamed Peer".into();
            Ok(())
        })
        .unwrap();
    f.restart();
    assert_eq!(
        f.mutate(f.oracle.id, op, "message_send", args.clone()),
        result
    );
    let refused = f.mutate(f.oracle.id, Ulid::new(), "message_send", args);
    assert_eq!(
        refused["structuredContent"]["error"]["kind"],
        "unknown_mention"
    );
    assert!(
        refused["structuredContent"]["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("Renamed Peer")
    );
}

// keeps: caller IDs grant no mention authority; GUI journal replay pins both signed and refused results.
#[test]
fn composer_mentions_replace_proposed_ids_and_replay_original_identity_after_rename() {
    use bbt_proto::{
        GuiAction, GuiReply,
        messaging::{Request, Response, SendRequest},
    };
    let mut f = Fixture::new();
    f.prepare_operator();
    let send = |f: &Fixture, message: SendRequest| {
        let id = message.id;
        match f.gui_once(
            id,
            GuiAction::Messaging {
                id,
                swarm_id: bbt_proto::SwarmId::from_u128(f.own.swarm.0),
                request: Request::Send { message },
            },
        ) {
            GuiReply::Messaging { response, .. } => response,
            reply => panic!("{reply:?}"),
        }
    };
    let destination = format!("seats/{}/inbox", f.own.id);
    let mut ordinary = SendRequest::text(&destination, "ordinary prose");
    ordinary.mentions = vec![f.outside.id];
    let Response::Stored { message } = send(&f, ordinary) else {
        panic!("ordinary stored")
    };
    assert!(
        message.view().mentions.is_empty(),
        "unsigned caller IDs must be cleared"
    );

    let mut request = SendRequest::text(&destination, "@pEeR review user@example.org");
    request.mentions = vec![f.outside.id];
    request.attachments = vec!["[[images/custody-fixture]]".into()];
    let first = send(&f, request.clone());
    let Response::Stored { message } = &first else {
        panic!("{first:?}")
    };
    assert_eq!(message.view().mentions, [f.peer.id]);
    assert_eq!(message.view().attachments, request.attachments);
    message.envelope().unwrap().verify_signature().unwrap();
    f.registry()
        .update(f.peer.id, |seat| {
            seat.name = "Renamed peer".into();
            Ok(())
        })
        .unwrap();
    f.restart();
    assert_eq!(
        serde_json::to_value(send(&f, request.clone())).unwrap(),
        serde_json::to_value(first).unwrap()
    );

    request.id = Ulid::new();
    let refused = send(&f, request.clone());
    assert!(matches!(&refused, Response::Refused { error } if error.kind == "unknown_mention"));
    f.registry()
        .update(f.peer.id, |seat| {
            seat.name = "Peer".into();
            Ok(())
        })
        .unwrap();
    f.restart();
    assert_eq!(
        serde_json::to_value(send(&f, request)).unwrap(),
        serde_json::to_value(refused).unwrap()
    );

    let supplied = f.mutate(
        f.own.id,
        Ulid::new(),
        "message_send",
        json!({
            "destination": destination, "text":"ordinary prose", "mentions":[f.peer.id]
        }),
    );
    assert_eq!(
        supplied["isError"], true,
        "MCP accepts names, never caller-resolved IDs"
    );
}

// keeps: scoped mention reads isolate foreign corruption; ordinary prose has no roster dependency.
#[test]
fn mentions_ignore_foreign_corruption_and_email_only_messages_do_not_read_the_roster() {
    use bbt_proto::messaging::{Request, Response, SendRequest};
    let f = Fixture::new();
    f.prepare_operator();
    let destination = format!("seats/{}/inbox", f.own.id);
    let send_mcp = |text: &str| {
        f.mutate(
            f.own.id,
            Ulid::new(),
            "message_send",
            json!({"destination":destination,"text":text}),
        )
    };
    let send_gui = |text: &str| {
        let message = SendRequest::text(&destination, text);
        let id = message.id;
        match f.gui_once(
            id,
            bbt_proto::GuiAction::Messaging {
                id,
                swarm_id: bbt_proto::SwarmId::from_u128(f.own.swarm.0),
                request: Request::Send { message },
            },
        ) {
            bbt_proto::GuiReply::Messaging { response, .. } => Ok(response),
            reply => Err(format!("{reply:?}")),
        }
    };
    data(send_mcp("prime private recipient route"));
    assert!(matches!(
        send_gui("prime private operator route"),
        Ok(Response::Stored { .. })
    ));
    let account = SqliteStore::open(&f.config.run_dir.join("account")).unwrap();
    let mut seeded = Vec::new();
    {
        let mut db = account.connection().unwrap();
        let tx = db.transaction().unwrap();
        for id in 100u128..1124 {
            let seat = SeatRecord::new(Ulid::from(id), f.outside.swarm, "Foreign", "zsh");
            let key = format!("seat/{}", seat.id);
            tx.execute(
                "INSERT INTO kv VALUES(?1,?2)",
                rusqlite::params![key, serde_json::to_vec(&seat).unwrap()],
            )
            .unwrap();
            seeded.push(key);
        }
        for (key, bytes) in [
            ("seat/foreign-invalid-json", b"{invalid-json".to_vec()),
            (
                "seat/foreign-invalid-record",
                serde_json::to_vec(
                    &json!({"swarm":f.outside.swarm,"lifecycle":"open","role":false}),
                )
                .unwrap(),
            ),
        ] {
            tx.execute(
                "INSERT INTO kv VALUES(?1,?2)",
                rusqlite::params![key, bytes],
            )
            .unwrap();
            seeded.push(key.into());
        }
        tx.commit().unwrap();
    }
    let sent = send_mcp("@Peer local mention with many corrupt foreign records");
    let composed = send_gui("@Peer local GUI mention with corrupt foreign records");
    let foreign_card = f.runtime.block_on(f.client().identity_status());
    {
        let mut db = account.connection().unwrap();
        let tx = db.transaction().unwrap();
        for key in seeded {
            tx.execute("DELETE FROM kv WHERE key=?1", [key]).unwrap();
        }
        tx.commit().unwrap();
    }
    assert_eq!(
        sent["isError"], false,
        "local mention must ignore foreign records: {sent}"
    );
    let envelope: bbt_proto::messaging::Envelope =
        serde_json::from_value(data(sent)["message"]["envelope"].clone()).unwrap();
    assert_eq!(envelope.mentions, [f.peer.id]);
    envelope.verify_signature().unwrap();
    // An unreadable open local non-recipient makes genuine resolution unavailable.
    // Emails and lone @ must still send their original text with no signed IDs.
    let key = "seat/local-invalid-record";
    account
        .put(
            key,
            &serde_json::to_vec(&json!({"swarm":f.own.swarm,"lifecycle":"open","role":false}))
                .unwrap(),
        )
        .unwrap();
    let text = "mail user@example.org; path/a@host; lone @";
    let email = send_mcp(text);
    let gui_email = send_gui(text);
    let genuine = send_mcp("@Peer genuine mention needs its roster");
    let local_card = f.runtime.block_on(f.client().identity_status());
    account
        .connection()
        .unwrap()
        .execute("DELETE FROM kv WHERE key=?1", [key])
        .unwrap();
    assert_eq!(
        email["isError"], false,
        "email-only message must not read the roster: {email}"
    );
    let envelope: bbt_proto::messaging::Envelope =
        serde_json::from_value(data(email)["message"]["envelope"].clone()).unwrap();
    assert!(envelope.mentions.is_empty());
    assert_eq!(envelope.body.text(), Some(text));
    envelope.verify_signature().unwrap();
    let Ok(Response::Stored { message }) = composed else {
        panic!("local GUI mention must ignore foreign records: {composed:?}")
    };
    assert_eq!(message.view().mentions, [f.peer.id]);
    message.envelope().unwrap().verify_signature().unwrap();

    let Ok(Response::Stored { message }) = gui_email else {
        panic!("email-only GUI message must not read the roster: {gui_email:?}")
    };
    assert!(message.view().mentions.is_empty());
    assert_eq!(message.envelope().unwrap().body.text(), Some(text));
    assert_eq!(genuine["structuredContent"]["error"]["code"], "unavailable");
    assert!(
        foreign_card.is_err() && local_card.is_err(),
        "full count-bearing status must preserve count errors"
    );
}

// keeps: MA-10 unknown/ambiguous names refuse before effects and reveal only open same-swarm names.
#[test]
fn mcp_and_composer_mentions_share_typed_refusals_before_message_or_signing_effects() {
    use bbt_proto::messaging::{Request, Response, SendRequest};
    let f = Fixture::new();
    f.prepare_operator();
    let counters = || {
        let store = SqliteStore::open(&f.config.run_dir.join("account")).unwrap();
        let db = store.connection().unwrap();
        let sequences: i64 = db
            .query_row(
                "SELECT coalesce(sum(sequence),0) FROM msg_counters",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let held: i64 = db
            .query_row("SELECT count(*) FROM msg_held", [], |row| row.get(0))
            .unwrap();
        (sequences, held)
    };
    let before = counters();
    let args = json!({"destination":format!("seats/{}/inbox", f.own.id),"text":"@Outside cannot address another swarm"});
    let unknown = Ulid::new();
    let rejected = f.mutate(f.own.id, unknown, "message_send", args.clone());
    let error = &rejected["structuredContent"]["error"];
    assert_eq!(error["kind"], "unknown_mention");
    let hint = error["hint"].as_str().unwrap();
    assert!(hint.contains("Peer"));
    assert!(!hint.contains("Outside"));
    f.registry()
        .update(f.own.id, |seat| {
            seat.name = "Outside".into();
            Ok(())
        })
        .unwrap();
    assert_eq!(f.mutate(f.own.id, unknown, "message_send", args), rejected);
    f.registry()
        .update(f.own.id, |seat| {
            seat.name = "Own".into();
            Ok(())
        })
        .unwrap();
    let mut message = SendRequest::text(
        format!("seats/{}/inbox", f.own.id),
        "@Outside same composer rule",
    );
    let id = message.id;
    let response = f
        .runtime
        .block_on(f.client().gui_messaging(
            id,
            f.own.swarm,
            Request::Send {
                message: message.clone(),
            },
            Default::default(),
        ))
        .unwrap();
    let Response::Refused { error } = response else {
        panic!("{response:?}");
    };
    assert_eq!(error.kind, "unknown_mention");
    assert!(error.hint.contains("Peer"));
    f.registry()
        .update(f.own.id, |seat| {
            seat.name = "Peer Second".into();
            Ok(())
        })
        .unwrap();
    message.id = Ulid::new();
    message.text = "@Peer ambiguous first word".into();
    let response = f
        .runtime
        .block_on(f.client().gui_messaging(
            message.id,
            f.own.swarm,
            Request::Send { message },
            Default::default(),
        ))
        .unwrap();
    assert!(matches!(response, Response::Refused { error } if error.kind == "ambiguous_mention"));
    f.registry()
        .update(f.peer.id, |seat| {
            seat.lifecycle = bbt_mux::registry::Lifecycle::ClosedRetained;
            Ok(())
        })
        .unwrap();
    let message = SendRequest::text(
        format!("seats/{}/inbox", f.own.id),
        "@{Peer} is no longer open",
    );
    let response = f
        .runtime
        .block_on(f.client().gui_messaging(
            message.id,
            f.own.swarm,
            Request::Send { message },
            Default::default(),
        ))
        .unwrap();
    assert!(matches!(response, Response::Refused { error } if error.kind == "unknown_mention"));
    assert_eq!(counters(), before);
}

// keeps: #334 a real admitted sender can withdraw through message_send, never another seat.
#[test]
fn mcp_withdrawal_uses_the_signed_sender_and_preserves_its_cancelled_receipt() {
    let f = Fixture::new();
    let old = Ulid::new();
    data(f.mutate(
        f.peer.id,
        old,
        "message_send",
        json!({
            "destination":format!("seats/{}/inbox",f.own.id),"text":"replace this"
        }),
    ));
    let id = Ulid::new();
    let args = json!({"kind":"withdrawn","supersedes":old,"text":""});
    let response = f.mutate(f.peer.id, id, "message_send", args.clone());
    let message = data(response.clone());
    assert_eq!(message["message"]["envelope"]["kind"], "withdrawn");
    assert_eq!(
        message["message"]["envelope"]["body"],
        json!({"type":"withdrawn"})
    );
    assert_eq!(message["message"]["envelope"]["supersedes"], json!(old));
    assert_eq!(f.mutate(f.peer.id, id, "message_send", args), response);
    let receipts = data(f.call(
        f.peer.id,
        Ulid::new(),
        "message_receipts",
        json!({"message":old}),
    ));
    assert_eq!(receipts["page"]["items"][0]["wake"], "none");
    assert_eq!(receipts["page"]["items"][0]["reason"], "superseded");
    let denied = f.mutate(
        f.own.id,
        Ulid::new(),
        "message_send",
        json!({"kind":"withdrawn","supersedes":old,"text":""}),
    );
    assert_eq!(denied["isError"], true);
    assert_eq!(
        denied["structuredContent"]["error"]["kind"],
        "invalid_supersedes"
    );
}

// keeps: #334 actual task frontmatter transitions cancel a pending delegation across restart.
#[test]
fn indexed_task_acceptance_cancels_the_pending_delegation_with_a_done_reason() {
    let mut f = Fixture::new();
    f.registry()
        .update(f.own.id, |own| {
            own.muted = true;
            Ok(())
        })
        .unwrap();
    let mut metadata = f.task_metadata();
    metadata["assignee"] = json!("none");
    metadata["status"] = json!("open");
    f.task_file(metadata);
    let delegated = data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "task_delegate",
        json!({
            "task_path":f.task_path(),"seat_id":f.own.id,"role":"executor"
        }),
    ));
    let id = delegated["message_ids"][0].as_str().unwrap().to_owned();
    data(f.report(verification("true", 0, json!([]))));
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "task_accept",
        json!({"task_path":f.task_path()}),
    ));
    assert_eq!(f.task_document().metadata["status"], "accepted");
    for restart in [false, true] {
        if restart {
            f.restart();
        }
        let receipts = data(f.call(
            f.oracle.id,
            Ulid::new(),
            "message_receipts",
            json!({"message":id}),
        ));
        let receipt = &receipts["page"]["items"][0];
        assert_eq!(receipt["evidence"], "recipient-stored");
        assert_eq!(receipt["wake"], "none");
        assert_eq!(receipt["reason"], "done");
    }
}

// Reports use the normal authenticated Index, provider and task lifecycle.
#[test]
fn report_document_create_fetch_search_ownership_and_append_only() {
    let f = Fixture::new();
    f.task_file(f.task_metadata());
    let create = json!({"path":"reports/2026-10-31-work.md", "frontmatter":{
        "type":"report", "task":"#1", "commits":[], "verify":{"command":"true","exit_code":0},
        "author":format!("seat:{}", f.own.id), "created":"2026-10-31T00:00:00Z"
    }, "body":"Files and mechanisms. Commands and actual exits. Criterion evidence. Gaps."});
    let mut other = create.clone();
    other["frontmatter"]["author"] = json!(format!("seat:{}", f.peer.id));
    knowledge_denied(
        f.mutate(f.peer.id, Ulid::new(), "knowledge_write", other),
        "report_task_denied",
    );
    let mut spoof = create.clone();
    spoof["frontmatter"]["author"] = json!(format!("seat:{}", f.peer.id));
    knowledge_denied(
        f.mutate(f.own.id, Ulid::new(), "knowledge_write", spoof),
        "report_author_mismatch",
    );
    let op = Ulid::new();
    let result = f.mutate(f.own.id, op, "knowledge_write", create.clone());
    let record = data(result.clone())["record"].clone();
    let number = record["frontmatter"]["number"].as_u64().unwrap();
    assert!(number > 1);
    assert_eq!(
        f.mutate(f.own.id, op, "knowledge_write", create.clone()),
        result
    );
    let fetched = data(knowledge_fetch(&f, f.own.id, "[[reports/2026-10-31-work]]"));
    assert_eq!(fetched["body"], create["body"]);
    let search = data(knowledge_search(
        &f,
        f.own.id,
        json!({"query":"type:report"}),
    ));
    assert_eq!(search["items"].as_array().unwrap().len(), 1, "{search}");
    for actor in [f.own.id, f.oracle.id] {
        let mut update = knowledge_update_args(&fetched);
        update["body"] = json!("Attempted correction in place");
        knowledge_denied(
            f.mutate(actor, Ulid::new(), "knowledge_write", update),
            "report_append_only",
        );
    }
    assert_eq!(
        data(knowledge_fetch(&f, f.own.id, &format!("#{number}")))["body"],
        create["body"]
    );
    let mut correction = create;
    correction["path"] = json!("reports/2026-10-31-work-correction.md");
    correction["frontmatter"]["supersedes"] = json!(format!("#{number}"));
    assert!(data(f.mutate(f.own.id, Ulid::new(), "knowledge_write", correction))["record"]["frontmatter"]["number"].as_u64().unwrap() > number);
}

#[test]
fn task_accept_requires_linked_report_to_exist_and_name_this_task() {
    let f = Fixture::new();
    f.task_file(f.task_metadata());
    let report = |link: &str| {
        f.mutate(
            f.own.id,
            Ulid::new(),
            "task_report",
            json!({
                "task_path":"#1", "summary":"See full committed report", "report":link,
                "verify_result":verification("true", 0, json!([]))
            }),
        )
    };
    data(report("[[reports/2026-10-31-missing]]"));
    let missing = f.mutate(
        f.oracle.id,
        Ulid::new(),
        "task_accept",
        json!({"task_path":"#1"}),
    );
    assert_eq!(missing["isError"], true, "{missing}");
    assert!(
        missing.to_string().contains("linked report unavailable"),
        "{missing}"
    );
    let record = data(f.mutate(f.own.id, Ulid::new(), "knowledge_write", json!({
        "path":"reports/2026-10-31-work.md", "frontmatter":{
            "type":"report", "task":"#1", "commits":[], "verify":{"command":"true","exit_code":0},
            "author":format!("seat:{}", f.own.id), "created":"2026-10-31T00:00:00Z"
        }, "body":"Full evidence"
    })))["record"].clone();
    let mut other = f.task_metadata();
    other["id"] = json!(Ulid::new());
    other["number"] = json!(1000);
    let other_path = f.config.repository.join(".bboxy/tasks/other.md");
    std::fs::write(
        &other_path,
        format!(
            "---\n{}---\nOther brief",
            serde_yaml::to_string(&other).unwrap()
        ),
    )
    .unwrap();
    // A filesystem editor can corrupt an immutable record: acceptance must read
    // the real report again, rather than trust the earlier task_report call.
    let path = f
        .config
        .repository
        .join(".bboxy/reports/2026-10-31-work.md");
    let mut metadata = record["frontmatter"].clone();
    metadata["task"] = json!("#1000");
    std::fs::write(
        &path,
        format!(
            "---\n{}---\nFull evidence",
            serde_yaml::to_string(&metadata).unwrap()
        ),
    )
    .unwrap();
    data(report("[[reports/2026-10-31-work]]"));
    assert_eq!(
        f.task_document().metadata["report"]["report"],
        "[[reports/2026-10-31-work]]"
    );
    let mismatch = f.mutate(
        f.oracle.id,
        Ulid::new(),
        "task_accept",
        json!({"task_path":"#1"}),
    );
    assert_eq!(mismatch["isError"], true, "{mismatch}");
    assert!(
        mismatch.to_string().contains("different task"),
        "{mismatch}"
    );
    metadata["task"] = json!("#1");
    std::fs::write(
        &path,
        format!(
            "---\n{}---\nFull evidence",
            serde_yaml::to_string(&metadata).unwrap()
        ),
    )
    .unwrap();
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "task_accept",
        json!({"task_path":"#1"}),
    ));
    assert_eq!(f.task_document().metadata["status"], "accepted");
}

// keeps: #769; complete signed message pages and SQLite receipt cursors.
#[test]
fn mcp_read_byte_pages_messages_and_receipts() {
    let f = Fixture::new();
    let mut expected = std::collections::BTreeMap::new();
    for _ in 0..140 {
        let id = Ulid::new();
        let sent = data(f.mutate(
            f.oracle.id,
            id,
            "message_send",
            json!({"destination":format!("seats/{}/inbox",f.own.id),"text":"x".repeat(16384)}),
        ));
        expected.insert(id.to_string(), sent["message"]["envelope"].clone());
    }
    let mut after = json!(0);
    let mut seen = std::collections::BTreeSet::new();
    let mut originals = Vec::new();
    loop {
        let reply = f.call(
            f.oracle.id,
            Ulid::new(),
            "message_list",
            json!({"after":after,"limit":128}),
        );
        assert!(serde_json::to_vec(&reply).unwrap().len() < bbt_mux::mcp::MAX_RESULT);
        let page = data(reply)["page"].clone();
        for row in page["items"].as_array().unwrap() {
            let id = row["envelope"]["id"].as_str().unwrap();
            if let Some(envelope) = expected.get(id) {
                assert!(seen.insert(id.to_owned()));
                assert_eq!(&row["envelope"], envelope);
                originals.push(row.clone());
            }
        }
        if page["next"].is_null() {
            break;
        }
        assert_ne!(after, page["next"]);
        after = page["next"].clone();
    }
    assert_eq!(seen.len(), 140);
    let control = json!({"page":{"items":&originals[..25],"next":25}});
    assert!(serde_json::to_vec(&control).unwrap().len() < 512 * 1024);
    assert!(
        serde_json::to_vec(
            &json!({"content":[{"text":control.to_string()}],"structuredContent":control})
        )
        .unwrap()
        .len()
            > 512 * 1024
    );

    let message = expected.keys().next().unwrap().parse::<Ulid>().unwrap();
    let account =
        SqliteStore::open(&f.config.run_dir.join(format!("swarm-{}", f.own.swarm))).unwrap();
    let mut db = account.connection().unwrap();
    let (rowid,raw):(i64,Vec<u8>)=db.query_row("SELECT d.rowid,d.data FROM msg_deliveries d JOIN msg_messages m ON m.seq=d.message WHERE m.id=?1 LIMIT 1",[message.to_string()],|r| Ok((r.get(0)?,r.get(1)?))).unwrap();
    let template: Value = serde_json::from_slice(&raw).unwrap();
    let tx = db.transaction().unwrap();
    for n in 0..129 {
        let mut receipt = template.clone();
        receipt["agent"] = json!(format!("byte-fixture-{n}"));
        receipt["evidence"] = json!("sender-stored");
        receipt["wake"] = json!("none");
        receipt["reason"] = json!("policy");
        receipt.as_object_mut().unwrap().remove("until");
        receipt["note"] = json!("x".repeat(if n == 128 { 2 * 1024 * 1024 } else { 16384 }));
        tx.execute("INSERT INTO msg_deliveries SELECT message,recipient,?1,'sender-stored',class,held,eligible_ms,batch_key,attempt,?2 FROM msg_deliveries WHERE rowid=?3",rusqlite::params![format!("byte-fixture-{n}"),serde_json::to_vec(&receipt).unwrap(),rowid]).unwrap();
    }
    tx.commit().unwrap();
    let total: i64 =db.query_row("SELECT COUNT(*) FROM msg_deliveries d JOIN msg_messages m ON m.seq=d.message WHERE m.id=?1",[message.to_string()],|r| r.get(0)).unwrap();
    drop(db);
    let mut after = json!(0);
    let mut keys = std::collections::BTreeSet::new();
    let mut truncated = 0;
    loop {
        let reply = f.call(
            f.oracle.id,
            Ulid::new(),
            "message_receipts",
            json!({"message":message,"after":after,"limit":128}),
        );
        assert!(serde_json::to_vec(&reply).unwrap().len() < bbt_mux::mcp::MAX_RESULT);
        let page = data(reply)["page"].clone();
        for row in page["items"].as_array().unwrap() {
            assert!(keys.insert(json!([row["recipient"], row["agent"]]).to_string()));
            truncated += usize::from(row["receipt_truncated"] == true);
        }
        if page["next"].is_null() {
            break;
        }
        assert_ne!(after, page["next"]);
        after = page["next"].clone();
    }
    assert_eq!(keys.len(), usize::try_from(total).unwrap());
    assert_eq!(truncated, 1);
}

// keeps: #769; unchanged 128 KiB encoded capture budget stays below MAX_RESULT.
#[test]
#[ignore = "night: real boundary; explicit test-task-pages-history runs unattended"]
fn mcp_history_byte_pages_reconstruct_two_mib() {
    use base64::Engine;
    let f = Fixture::real();
    let target=f.spawn_fixture("zsh", "dd if=/dev/zero bs=32768 count=64 2>/dev/null | tr '\\000' x; printf '\\nHISTORY-BYTE-DONE\\n'; IFS= read -r line");
    f.wait_screen(target.id, "HISTORY-BYTE-DONE");
    let mut args = f.target(target.id);
    args["limit_records"] = json!(128);
    let mut output = Vec::new();
    let mut all = Vec::new();
    for n in 0..256 {
        let reply = f.call(f.oracle.id, Ulid::new(), "history_read", args.clone());
        assert!(serde_json::to_vec(&reply).unwrap().len() < bbt_mux::mcp::MAX_RESULT);
        let page = data(reply);
        assert!(page["gaps"].as_array().unwrap().is_empty());
        for row in page["records"].as_array().unwrap() {
            all.push(row.clone());
            if row["kind"] == "output" {
                output.extend(
                    base64::engine::general_purpose::STANDARD
                        .decode(row["bytes"].as_str().unwrap())
                        .unwrap(),
                );
            }
        }
        if page["next"].is_null() {
            break;
        }
        assert!(n < 255, "capture failed to finish");
        args["cursor"] = page["next"].clone();
    }
    assert_eq!(
        output.iter().filter(|b| **b == b'x').count(),
        2 * 1024 * 1024
    );
    assert!(
        output
            .windows(b"HISTORY-BYTE-DONE".len())
            .any(|s| s == b"HISTORY-BYTE-DONE")
    );
    let control = json!({"records":all,"next":null});
    assert!(
        serde_json::to_vec(
            &json!({"content":[{"text":control.to_string()}],"structuredContent":control})
        )
        .unwrap()
        .len()
            > bbt_mux::mcp::MAX_RESULT
    );
}

// keeps: #769; real admitted fetch reconstructs an immutable UTF-8 body.
#[test]
fn mcp_read_byte_pages_knowledge_fetch() {
    let f = Fixture::new();
    let id = Ulid::new();
    let body = format!(
        "{}{}FETCH-BYTE-END",
        "é".repeat(600_000),
        "\\\"\n".repeat(1000)
    );
    let metadata =
        json!({"id":id,"type":"note","title":"byte fetch","history":"x".repeat(600_000)});
    let text = format!("---\n{metadata}\n---\n{body}");
    assert!(text.len() < 2 * 1024 * 1024);
    let directory = f.config.repository.join(".bboxy/notes");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("byte-fetch.md"), text).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut page = loop {
        let reply = f.call(
            f.own.id,
            Ulid::new(),
            "knowledge_fetch",
            json!({"locator":"notes/byte-fetch.md"}),
        );
        if reply["isError"] == false {
            break data(reply);
        }
        assert!(Instant::now() < deadline, "{reply}");
        std::thread::sleep(Duration::from_millis(10));
    };
    let etag = page["etag"].clone();
    let mut output = String::new();
    let mut offset = 0;
    loop {
        assert_eq!(page["body_offset"], offset);
        assert_eq!(page["frontmatter_truncated"], true);
        output.push_str(page["body"].as_str().unwrap());
        if page["next"].is_null() {
            break;
        }
        offset = page["next"].as_u64().unwrap() as usize;
        assert_eq!(offset, output.len());
        let reply = f.call(
            f.own.id,
            Ulid::new(),
            "knowledge_fetch",
            json!({"locator":"notes/byte-fetch.md","body_offset":offset,"etag":etag}),
        );
        assert!(serde_json::to_vec(&reply).unwrap().len() < bbt_mux::mcp::MAX_RESULT);
        page = data(reply);
    }
    assert_eq!(output, body);
    let stale = f.call(
        f.own.id,
        Ulid::new(),
        "knowledge_fetch",
        json!({"locator":"notes/byte-fetch.md","body_offset":offset,"etag":"changed"}),
    );
    assert_eq!(stale["structuredContent"]["error"]["code"], "stale_body");
    let boundary = f.call(
        f.own.id,
        Ulid::new(),
        "knowledge_fetch",
        json!({"locator":"notes/byte-fetch.md","body_offset":1,"etag":etag}),
    );
    assert_eq!(
        boundary["structuredContent"]["error"]["code"],
        "invalid_body_offset"
    );
}

// keeps: #769; detail history cannot exceed the read envelope.
#[test]
fn mcp_read_byte_pages_task_detail_keeps_active_report() {
    let f = Fixture::new();
    let metadata = json!({"id":f.task,"type":"task","number":1,"title":"byte detail","status":"running","assignee":f.own.id,"verify":"true","verify_result":{"command":"true","exit_code":0},"report":{"summary":"active result"},"history":"x".repeat(300_000)});
    std::fs::write(
        f.config
            .repository
            .join(format!(".bboxy/tasks/{}.md", f.task)),
        format!("---\n{metadata}\n---\nTask brief.\n"),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let reply = loop {
        let reply = f.call(
            f.own.id,
            Ulid::new(),
            "task_status",
            json!({"task_id":f.task}),
        );
        if reply["isError"] == false {
            break reply;
        }
        assert!(Instant::now() < deadline, "{reply}");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(serde_json::to_vec(&reply).unwrap().len() < bbt_mux::mcp::MAX_RESULT);
    let detail = data(reply);
    assert_eq!(detail["metadata_truncated"], true);
    assert_eq!(detail["metadata"]["report"]["summary"], "active result");
    assert_eq!(detail["metadata"]["verify_result"]["exit_code"], 0);
}

// keeps: #769; every public document/execution graph follows byte-short pages.
#[test]
fn mcp_read_byte_pages_all_graphs_retain_the_full_corpus() {
    let mut expected = std::collections::BTreeSet::new();
    // Seed before the watcher starts: this checks read paging, not how quickly
    // eighty separate filesystem mutations publish under a busy workspace run.
    let f = Fixture::open_seeded(false, false, |repository, own| {
        for n in 0..80 {
            let id = Ulid::new();
            expected.insert(id.to_string());
            let metadata = json!({"id":id,"type":"task","number":1000+n,"title":"\0".repeat(512),"status":"open","assignee":own.id});
            std::fs::write(
                repository.join(format!(".bboxy/tasks/bytes-{n:03}.md")),
                format!("---\n{metadata}\n---\n{}", "graph-byte ".repeat(3000)),
            )
            .unwrap();
        }
    });
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let mut cursor = Value::Null;
        let mut ready = std::collections::BTreeSet::new();
        loop {
            let reply = f.call(
                f.oracle.id,
                Ulid::new(),
                "knowledge_search",
                json!({"query":"graph-byte","cursor":cursor,"limit":128}),
            );
            assert_ne!(
                reply["structuredContent"]["error"]["code"],
                "response_bound"
            );
            if reply["isError"] != false {
                break;
            }
            let page = data(reply);
            for hit in page["items"].as_array().unwrap() {
                ready.insert(hit["ref"]["id"].as_str().unwrap().to_owned());
            }
            cursor = page["next"].clone();
            if cursor.is_null() {
                break;
            }
        }
        if ready == expected {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "corpus publication did not settle: {} of {}",
            ready.len(),
            expected.len()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    for graph in ["execution", "task", "markdown"] {
        let mut after = Value::Null;
        let mut seen = std::collections::BTreeSet::new();
        let mut pages = 0;
        loop {
            let reply = f.call(
                f.oracle.id,
                Ulid::new(),
                "graph_read",
                json!({"graph":graph,"after":after,"limit":128}),
            );
            assert!(serde_json::to_vec(&reply).unwrap().len() < bbt_mux::mcp::MAX_RESULT);
            let page = data(reply);
            for node in page["nodes"].as_array().unwrap() {
                assert!(seen.insert(node["id"].as_str().unwrap().to_owned()));
            }
            pages += 1;
            assert!(pages < 128);
            if page["next"].is_null() {
                break;
            }
            after = page["next"].clone();
        }
        assert!(pages > 1, "{graph} did not exercise a byte cut");
        assert!(expected.is_subset(&seen), "{graph} omitted fixture tasks");
    }
}

#[test]
fn knowledge_orientation_compiles_its_own_task_and_machine() {
    let f = Fixture::new();
    let seat = f.oracle.id;
    let guide = data(f.call(seat, Ulid::new(), "knowledge_orient", json!({})));
    let den = &guide["den"];
    for (path, kind, body) in [
        ("specs/Slots.den", "spec", den["machine"].as_str().unwrap()),
        ("tasks/Review.den", "task", den["task"].as_str().unwrap()),
        ("notes/run.md", "note", "# First selection"),
    ] {
        let reply = f.mutate(seat, Ulid::new(), "knowledge_write",
            json!({"path":path,"frontmatter":{"type":kind},"body":body}));
        assert_ne!(reply["isError"], true, "{path} {reply}");
    }
    let mut args = json!({"locator":"tasks/Review.den","compile":true});
    let missing = f.call(seat, Ulid::new(), "knowledge_fetch", args.clone());
    assert_eq!(missing["isError"], true, "{missing}");
    assert!(missing.to_string().contains("Which run?"), "{missing}");
    args["choices"] = json!({"Which run?":"notes/run.md"});
    let reply = f.call(seat, Ulid::new(), "knowledge_fetch", args);
    assert_ne!(reply["isError"], true, "{reply}");
    let graph = &data(reply)["graph"];
    for (edge, target) in graph["edges"].as_array().unwrap().iter().zip([
        "tasks/Previous.den",
        "decisions/Selection.den",
    ]) {
        assert_eq!(edge["mode"], "link", "{graph}");
        assert_eq!(edge["to"], target);
        assert_eq!(edge["from"], "tasks/Review.den");
    }
    assert_eq!(graph["edges"].as_array().unwrap().len(), 4);
    assert!(den["history"]["incoming"].as_str().unwrap().contains("den_inputs"));
    assert_eq!(graph["nodes"][0]["next"]["choices"][1]["outcome"], "accepted");
    assert_eq!(graph["nodes"][1]["text"].as_str().unwrap().trim(), "# First selection");
    assert_eq!(graph["nodes"].as_array().unwrap().len(), 3);
}

#[test]
fn knowledge_orientation_loads_builtin_workflow_types_and_human_document_guidance() {
    let fixture = Fixture::new();
    let reply = fixture.call(fixture.own.id, Ulid::new(), "knowledge_orient", json!({}));
    assert_ne!(reply["isError"], true, "{reply}");
    let value = data(reply);
    assert_eq!(value["provider"]["guidance_loaded"], true);
    assert!(value["provider_error"].is_null());
    let den = &value["den"];
    for key in ["task", "machine"] {
        let report = bboxy450_den::check(den[key].as_str().unwrap());
        assert!(report.is_sound(), "{}", report.to_text());
    }
    let skills = value["skills"].as_array().unwrap();
    assert_eq!(skills.len(), 2);
    assert!(
        skills
            .iter()
            .all(|s| s["content"].is_string() && s["requires_skill_read"] == false)
    );
    let body = skills
        .iter()
        .map(|s| s["content"].as_str().unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    for required in [
        "Acceptance",
        "Mermaid",
        "tables",
        "task_report",
        "knowledge_write",
    ] {
        assert!(body.contains(required), "orientation missing {required}");
    }
    let types = value["document_types"]["types"].as_array().unwrap();
    for (kind, guidance) in [
        ("spec", &["product problem", "high-level design", "observation that would disprove"][..]),
        ("task", &["catches the original failure"]),
        ("report", &["observed evidence"]),
    ] {
        let entry = types
            .iter()
            .find(|t| t["type"] == kind || t["kind"] == kind)
            .unwrap();
        let path = entry["path"].as_str().unwrap();
        assert!(body.contains(path), "workflow missing {path}");
        let writing = entry["writing"].as_str().unwrap();
        for phrase in guidance {
            assert!(writing.contains(*phrase), "{kind} missing {phrase}");
        }
    }
    let refused = fixture.call(
        fixture.own.id,
        Ulid::new(),
        "knowledge_orient",
        json!({"root":"/foreign"}),
    );
    assert_eq!(refused["isError"], true);
}

// No Bridge instance: proves already-running older bridges get the guidance
// from the refreshed server, independently of their own text-only attachment.
#[test]
fn mcp_feedback_socket_reaches_structured_only_clients_without_a_new_bridge() {
    let fixture = Fixture::new();
    let endpoint = fixture.runtime.block_on(fixture.client().endpoint(fixture.own.id)).unwrap();
    let mut stream = UnixStream::connect(&endpoint.path).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let request = bbt_mux::seat_socket::Request {
        version: 1, capability: endpoint.capability, seat: fixture.own.id, generation: endpoint.generation,
        action: bbt_mux::seat_socket::Action::Call {
            call: Call {
                op_id: Ulid::new(),
                tool: "orient".into(),
                args: json!({}),
            },
            attribution: Default::default(),
        },
    };
    let mut bytes = serde_json::to_vec(&request).unwrap(); bytes.push(b'\n');
    stream.write_all(&bytes).unwrap();
    let mut line = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(stream), &mut line).unwrap();
    let result: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["structuredContent"]["hints"][0]["params"]["name"], "knowledge_orient");
    let text: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text, result["structuredContent"]);
}

#[test]
fn builtin_conflict_of_thought_loads_on_request_in_a_fresh_workspace() {
    let f = Fixture::new();
    let found = data(f.call(f.oracle.id, Ulid::new(), "skill_search", json!({"query":"conflict-of-thought"})));
    let skill = &found["skills"][0];
    assert_eq!(skill["origin"], "bboxy450-term/conflict-of-thought");
    let read = data(f.call(f.oracle.id, Ulid::new(), "skill_read", json!({"uri":skill["uri"]})));
    assert_eq!(read["skill"]["content"], include_str!("../src/adapters/skills/conflict-of-thought/SKILL.md"));
    for seat in [f.oracle.id, f.own.id] {
        let orient = data(f.call(seat, Ulid::new(), "knowledge_orient", json!({})));
        assert!(orient["skills"].as_array().unwrap().iter().all(|s| s["uri"] != skill["uri"]));
    }
    // `roles: [oracle]`: a worker seat neither finds nor reads it.
    let worker = data(f.call(f.own.id, Ulid::new(), "skill_search", json!({"query":"conflict-of-thought"})));
    assert!(worker["skills"].as_array().unwrap().iter().all(|s| s["name"] != "conflict-of-thought"), "{worker}");
    let refused = f.call(f.own.id, Ulid::new(), "skill_read", json!({"uri":skill["uri"]}));
    assert_eq!(refused["structuredContent"]["error"]["code"], "skill_not_found", "{refused}");
}

// keeps: an empty `.bboxy/.bboxy` beside the skills folder hides no KB skill.
// The live view's root is the `.bboxy` folder itself, so a stray nested one
// once sent the lookup to `.bboxy/.bboxy/skills` and every KB skill vanished.
#[test]
fn kb_skills_survive_a_stray_nested_dot_bboxy() {
    let f = Fixture::new();
    let dot = f.config.repository.join(".bboxy");
    std::fs::create_dir_all(dot.join("skills/land-cut")).unwrap();
    std::fs::write(dot.join("skills/land-cut/SKILL.md"),
        "---\nname: land-cut\ndescription: Land a signed cut through the lean gate.\n---\n# Land a cut\n").unwrap();
    std::fs::create_dir_all(dot.join(".bboxy")).unwrap();
    let list = data(f.call(f.own.id, Ulid::new(), "skill_list", json!({})));
    assert!(list["skills"].as_array().unwrap().iter().any(|s| s["name"] == "land-cut"), "{list}");
}

// keeps: a KB skill's `roles:` list picks its seats by role name or class; a
// skill without the list reaches every seat; an unparsable list reaches none.
#[test]
fn kb_skills_are_selected_by_role() {
    let f = Fixture::new();
    let skills = f.config.repository.join(".bboxy/skills");
    for (name, roles) in [("for-all", ""), ("for-oracle", "roles: [oracle]\n"),
        ("for-worker", "roles: [worker]\n"), ("for-nobody", "roles: oracle\n")] {
        std::fs::create_dir_all(skills.join(name)).unwrap();
        std::fs::write(skills.join(name).join("SKILL.md"),
            format!("---\nname: {name}\ndescription: Role selection witness {name}.\n{roles}---\n# {name}\n")).unwrap();
    }
    let names = |seat| {
        let list = data(f.call(seat, Ulid::new(), "skill_list", json!({})));
        let mut names: Vec<String> = list["skills"].as_array().unwrap().iter()
            .filter(|s| s["origin"] == "bboxy450-term/kb")
            .map(|s| s["name"].as_str().unwrap().to_owned()).collect();
        names.sort();
        names
    };
    assert_eq!(names(f.oracle.id), ["for-all", "for-oracle"]);
    assert_eq!(names(f.own.id), ["for-all", "for-worker"]);
}

// keeps: KB skills — skills/<name>/SKILL.md documents are listed, searched and read
// with origin kb; an invalid skill is reported beside the others, never fatal.
#[test]
fn kb_skills_are_listed_searched_and_read_with_kb_origin() {
    let f = Fixture::new();
    let skills = f.config.repository.join(".bboxy/skills");
    let body = "---\nname: land-cut\ndescription: Land a signed cut through the lean gate.\n---\n# Land a cut\n\nRebase, run make land, push.\n";
    std::fs::create_dir_all(skills.join("land-cut")).unwrap();
    std::fs::write(skills.join("land-cut/SKILL.md"), body).unwrap();
    std::fs::create_dir_all(skills.join("wrong-dir")).unwrap();
    std::fs::write(
        skills.join("wrong-dir/SKILL.md"),
        "---\nname: other-name\ndescription: mismatched\n---\nbody\n",
    )
    .unwrap();
    let list = data(f.call(f.own.id, Ulid::new(), "skill_list", json!({})));
    let kb: Vec<_> = list["skills"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["origin"] == "bboxy450-term/kb")
        .collect();
    assert_eq!(kb.len(), 1, "{list}");
    assert_eq!(kb[0]["name"], "land-cut");
    assert!(list["provider_error"].to_string().contains("skill_name_mismatch"), "{list}");
    let found = data(f.call(f.own.id, Ulid::new(), "skill_search", json!({"query":"make land"})));
    assert_eq!(found["skills"][0]["name"], "land-cut", "{found}");
    assert!(found["skills"][0].get("content").is_none(), "search returns metadata only");
    let none = data(f.call(f.own.id, Ulid::new(), "skill_search", json!({"query":"zzqqxx"})));
    assert_eq!(none["skills"].as_array().unwrap().len(), 0);
    let uri = kb[0]["uri"].as_str().unwrap();
    let read = data(f.call(f.own.id, Ulid::new(), "skill_read", json!({"uri":uri})));
    assert_eq!(read["skill"]["content"], body);
    assert_eq!(uri, "skill://bboxy450-term/kb/land-cut/SKILL.md");
    assert_eq!(kb[0]["resources"].as_array().unwrap().len(), 1);
}

// keeps: MCP Skills extension (SEP-2640) — a KB skill is served with a complete
// manifest of its supporting files, each readable and matching its digest; a
// link or dot file is not part of a skill, and an oversized skill is refused.
#[test]
fn kb_skill_supporting_files_are_served_through_the_skills_extension() {
    let f = Fixture::new();
    let skill = f.config.repository.join(".bboxy/skills/land-cut");
    let body = "---\nname: land-cut\ndescription: Land a signed cut through the lean gate.\nmetadata:\n  version: \"2\"\n---\n# Land a cut\n\nSee references/gate notes.md.\n";
    let binary = [0xff_u8, 0x00, 0xfe];
    std::fs::create_dir_all(skill.join("references/deep")).unwrap();
    std::fs::create_dir_all(skill.join("assets")).unwrap();
    std::fs::write(skill.join("SKILL.md"), body).unwrap();
    std::fs::write(skill.join("references/gate notes.md"), "# Gate\n").unwrap();
    std::fs::write(skill.join("references/deep/run.py"), "print(1)\n").unwrap();
    std::fs::write(skill.join("assets/logo.bin"), binary).unwrap();
    std::fs::write(skill.join(".DS_Store"), "noise").unwrap();
    let secret = f.config.repository.join("secret.txt");
    std::fs::write(&secret, "outside the skill").unwrap();
    std::os::unix::fs::symlink(&secret, skill.join("leak.txt")).unwrap();

    let mut bridge = f.bridge(f.own.id);
    initialize(&mut bridge);
    let base = "skill://bboxy450-term/kb/land-cut";
    let got = rpc(&mut bridge, 2, "skills/get", json!({"uri":format!("{base}/SKILL.md")}));
    let entry = &got["result"]["skill"];
    assert_eq!(
        entry["frontmatter"],
        json!({"name":"land-cut","description":"Land a signed cut through the lean gate.","metadata":{"version":"2"}})
    );
    let digest = |bytes: &[u8]| format!("sha256:{}", bbt_mux::store::digest(bytes));
    let files: [(&str, &[u8]); 4] = [
        ("SKILL.md", body.as_bytes()),
        ("assets/logo.bin", &binary),
        ("references/deep/run.py", b"print(1)\n"),
        ("references/gate%20notes.md", b"# Gate\n"),
    ];
    let manifest: Vec<_> = files
        .iter()
        .map(|(rel, bytes)| json!({"uri":format!("{base}/{rel}"),"digest":digest(bytes),"size":bytes.len()}))
        .collect();
    assert_eq!(entry["resources"], json!(manifest), "{got}");
    let listed = rpc(&mut bridge, 3, "skills/list", json!({}));
    assert!(listed["result"]["skills"].as_array().unwrap().contains(entry));

    // Every listed file reads back as the bytes its digest names.
    use base64::Engine as _;
    for (rel, bytes) in files {
        let uri = format!("{base}/{rel}");
        let read = rpc(&mut bridge, 4, "resources/read", json!({"uri":uri}));
        let content = &read["result"]["contents"][0];
        assert_eq!(content["uri"], uri);
        let served = match content["text"].as_str() {
            Some(text) => text.as_bytes().to_vec(),
            None => base64::engine::general_purpose::STANDARD
                .decode(content["blob"].as_str().unwrap())
                .unwrap(),
        };
        assert_eq!(served, bytes, "{read}");
    }
    let file = data(f.call(
        f.own.id,
        Ulid::new(),
        "skill_read",
        json!({"uri":format!("{base}/references/deep/run.py")}),
    ));
    assert_eq!(file["file"]["content"], "print(1)\n");
    assert_eq!(file["file"]["mimeType"], "text/x-python");
    assert_eq!(file["file"]["digest"], digest(b"print(1)\n"));
    assert_eq!(file["file"]["skill"], format!("{base}/SKILL.md"));

    let dir = |bridge: &mut Bridge, uri: &str| rpc(bridge, 5, "resources/directory/read", json!({"uri":uri}));
    assert_eq!(
        dir(&mut bridge, base)["result"],
        json!({"resultType":"complete","resources":[
            {"uri":format!("{base}/SKILL.md"),"name":"SKILL.md","mimeType":"text/markdown"},
            {"uri":format!("{base}/assets"),"name":"assets","mimeType":"inode/directory"},
            {"uri":format!("{base}/references"),"name":"references","mimeType":"inode/directory"}]})
    );
    assert_eq!(
        dir(&mut bridge, &format!("{base}/references"))["result"]["resources"],
        json!([
            {"uri":format!("{base}/references/deep"),"name":"deep","mimeType":"inode/directory"},
            {"uri":format!("{base}/references/gate%20notes.md"),"name":"gate%20notes.md","mimeType":"text/markdown"}])
    );
    // Neither the link, the dot file nor a path outside the manifest is served.
    for rel in ["leak.txt", ".DS_Store", "../../../secret.txt", "references/missing.md"] {
        let uri = format!("{base}/{rel}");
        assert_eq!(
            rpc(&mut bridge, 6, "resources/read", json!({"uri":uri}))["error"]["code"],
            -32002,
            "{rel}"
        );
    }
    assert_eq!(dir(&mut bridge, &format!("{base}/leak.txt"))["error"]["code"], -32602);

    // Past the extension's per-skill file limit the skill is refused, not truncated.
    for n in 0..512 {
        std::fs::write(skill.join(format!("assets/{n}.txt")), "x").unwrap();
    }
    let list = data(f.call(f.own.id, Ulid::new(), "skill_list", json!({})));
    assert!(list["provider_error"].to_string().contains("skill_too_large"), "{list}");
    assert_eq!(
        rpc(&mut bridge, 7, "skills/get", json!({"uri":format!("{base}/SKILL.md")}))["error"]["code"],
        -32602
    );
}

// keeps: close-out rigor — acceptance refuses report commits that are not on
// origin/main, and workspace_audit lists Git worktrees that have no record.
#[test]
fn acceptance_requires_origin_main_commit_and_audit_finds_unmanaged_worktrees() {
    let f = Fixture::new();
    let repo = f.config.repository.clone();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(["-c", "user.name=fixture", "-c", "user.email=fixture@invalid", "-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "base"]);
    git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let on_main = git(&["rev-parse", "HEAD"]);
    git(&["switch", "-q", "-c", "side"]);
    git(&["commit", "-q", "--allow-empty", "-m", "unlanded"]);
    let unlanded = git(&["rev-parse", "HEAD"]);
    git(&["switch", "-q", "main"]);
    let write = |metadata: Value| {
        f.task_file(metadata);
    };
    let report = |commit: &str| {
        data(f.mutate(f.own.id, Ulid::new(), "task_report", json!({"task_path":f.task_path(),
            "summary":"Fixture report: verified","commit":commit,"verify_result":verification("true",0,json!([]))})));
    };
    let accept = || {
        f.mutate(
            f.oracle.id,
            Ulid::new(),
            "task_accept",
            json!({"task_path":f.task_path()}),
        )
    };
    write(f.task_metadata());
    report(&unlanded);
    assert!(
        accept().to_string().contains("is not on origin/main"),
        "unlanded commit refused"
    );
    assert_eq!(f.task_document().metadata["status"], "reported");
    report(&on_main);
    assert_eq!(data(accept())["task_status"], "accepted");
    let side = repo.with_file_name(format!("{}-side", repo.file_name().unwrap().to_string_lossy()));
    git(&["worktree", "add", "-q", side.to_str().unwrap(), "side"]);
    let audit = data(f.call(f.oracle.id, Ulid::new(), "workspace_audit", json!({})));
    let side = side.canonicalize().unwrap();
    assert!(
        audit["unmanaged_worktrees"].as_array().unwrap().iter().any(|p| p == side.to_str().unwrap()),
        "{audit}"
    );
    assert_eq!(f.call(f.own.id, Ulid::new(), "workspace_audit", json!({}))["isError"], true);
    git(&["worktree", "remove", side.to_str().unwrap()]);
}

// Every wake carries its receiver's focus and attention. A Claude seat sets its
// focus through MCP, a peer messages it, and the frame its native socket receives
// opens with the seat's attention brief and then the message (operator, 2026-12-17/18).
#[test]
fn every_message_wake_carries_the_receivers_focus_and_attention() {
    use bbt_mux::adapters::Endpoint;
    let f = Fixture::new();
    let path = std::env::temp_dir().join(format!("wake-reminder-{}.sock", Ulid::new()));
    let claude = f.spawn_fixture("claude", "while IFS= read -r line; do :; done");
    let (server, mut frames) = f.runtime.block_on(async {
        let listener = tokio::net::UnixListener::bind(&path).unwrap();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let mut reader = tokio::io::BufReader::new(stream);
                if let Ok(Ok(Some(bytes))) = tokio::time::timeout(
                    Duration::from_secs(60),
                    bbt_mux::seat_socket::read_line(&mut reader),
                )
                .await
                {
                    let _ = tx.send(serde_json::from_slice::<Value>(&bytes).unwrap());
                }
            }
        });
        (task, rx)
    });
    f.runtime
        .block_on(f.client().bind_delivery_endpoint(
            claude.id,
            1,
            Endpoint::Claude { path: path.clone() },
        ))
        .unwrap();
    let set = data(f.mutate(
        claude.id,
        Ulid::new(),
        "attention_set",
        json!({"focus":"ship the wake fix"}),
    ));
    assert_eq!(set["focus"], "ship the wake fix");
    let seen = data(f.call(claude.id, Ulid::new(), "attention_get", json!({})));
    assert_eq!(seen["focus"], "ship the wake fix");
    assert_eq!(seen["reminder"]["focus"], "ship the wake fix");
    // Read tasks, or say they could not be read (index settling): never a bare `[]`
    // standing in for an unread index.
    let attention = &seen["reminder"]["attention"];
    assert!(
        attention["tasks"].is_array() != attention.get("tasks_error").is_some(),
        "{seen}"
    );
    data(f.mutate(
        f.own.id,
        Ulid::new(),
        "message_send",
        json!({"destination":format!("seats/{}/inbox", claude.id),"text":"WAKE-FIXTURE body"}),
    ));
    let frame = f.runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(60), frames.recv())
            .await
            .expect("a wake frame")
            .unwrap()
    });
    let text = frame["message"]["content"].as_str().unwrap_or_default().to_owned();
    assert!(text.contains("WAKE-FIXTURE body"), "{frame}");
    let (brief, message) = text.split_once("</seat-attention>\n\n").unwrap();
    assert!(
        message.contains("WAKE-FIXTURE body"),
        "the brief comes before the message: {text}"
    );
    assert!(
        brief.starts_with("<seat-attention>Focus: \"ship the wake fix\"."),
        "{text}"
    );
    // The wake that delivers a task lists that task: the delegation writes the
    // task and wakes at once, and the wake waits for the index to settle rather
    // than reading it before the write (0.3.7 sent `tasks: []` here).
    let mut meta = f.task_metadata();
    meta["assignee"] = json!("none");
    meta["delegated_by"] = Value::Null;
    meta["status"] = json!("open");
    f.task_file(meta);
    data(f.mutate(
        f.oracle.id,
        Ulid::new(),
        "task_delegate",
        json!({"task_path":f.task_path(),"seat_id":claude.id}),
    ));
    let frame = f.runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(60), frames.recv())
            .await
            .expect("a delegation wake frame")
            .unwrap()
    });
    let text = frame["message"]["content"].as_str().unwrap_or_default().to_owned();
    // The delegated task is not the seat's focus, so the brief says it is due and
    // what to do; it never reads as unread tasks.
    let (brief, _) = text.split_once("</seat-attention>").unwrap();
    assert!(
        brief.contains("Due before anything else:\n- \"Fixture: quotes ' and colon: retained\""),
        "{text}"
    );
    assert!(!brief.contains("could not be read"), "{text}");
    // Clearing the focus clears it everywhere it is read.
    data(f.mutate(
        claude.id,
        Ulid::new(),
        "attention_set",
        json!({"focus":null}),
    ));
    let seen = data(f.call(claude.id, Ulid::new(), "attention_get", json!({})));
    assert!(seen["focus"].is_null() && seen["reminder"]["focus"].is_null(), "{seen}");
    server.abort();
    let _ = std::fs::remove_file(&path);
}
