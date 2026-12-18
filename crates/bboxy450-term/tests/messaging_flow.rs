// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#![allow(
    clippy::disallowed_methods,
    reason = "owned headless GUI/PTY fixture, never app UI IO"
)]

use bboxy450_term::{
    cockpit::UiMsg,
    grids::Grids,
    messaging::{self, Client, Records, Reply, Results},
};
use bbt_mux::{
    LaunchSpec, Supervisor, Ulid,
    identity::{Custody, DeviceKeyStore, PendingReason},
    logic::{Logic, LogicConfig},
    registry::SeatRecord,
};
use bbt_proto::{
    GuiAction, GuiReply, GuiRequest, SwarmId,
    messaging::{Body, MessageKind, Request, Response},
};
use bbt_ui::modules::{
    composer::{self, Address, Command, Controller, Outcome},
    stream_dock::Entry,
};
use ed25519_dalek::SigningKey;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncWriteExt, BufReader},
    net::{
        UnixStream,
        unix::{OwnedReadHalf, OwnedWriteHalf},
    },
};

#[derive(Default)]
struct Keys(Mutex<BTreeMap<Ulid, SigningKey>>);
impl DeviceKeyStore for Keys {
    fn custody(&self) -> Custody {
        Custody::Memory
    }
    fn load(&self, id: Ulid) -> bbt_mux::identity::Result<Option<SigningKey>> {
        Ok(self.0.lock().unwrap().get(&id).cloned())
    }
    fn create(&self, id: Ulid, key: &SigningKey) -> bbt_mux::identity::Result<()> {
        let mut keys = self.0.lock().unwrap();
        if let std::collections::btree_map::Entry::Vacant(entry) = keys.entry(id) {
            entry.insert(key.clone());
            Ok(())
        } else {
            Err(PendingReason::JournalConflict)
        }
    }
}
struct Fixture {
    logic: Option<Logic>,
    supervisor: Option<Supervisor>,
    root: tempfile::TempDir,
    own: SeatRecord,
    scope: SwarmId,
    reader: BufReader<OwnedReadHalf>,
    writer: OwnedWriteHalf,
    capability: [u8; 32],
    task: Ulid,
    task_path: String,
    board_size: usize,
}
impl Fixture {
    async fn new() -> Self {
        Self::start(false).await
    }
    async fn start(board: bool) -> Self {
        let root = tempfile::tempdir().unwrap();
        let repository = root.path().join("repository");
        std::fs::create_dir_all(repository.join(".bboxy/tasks")).unwrap();
        let own = SeatRecord::new(Ulid::new(), Ulid::new(), "Actual executor", "zsh");
        let task = Ulid::new();
        let task_path = format!(".bboxy/tasks/{task}.md");
        let assignment = if board {
            format!("assignee: seat:{}\nswarm: {}\n", own.id, own.swarm)
        } else {
            String::new()
        };
        std::fs::write(repository.join(&task_path), format!("---\nid: {task}\ntype: task\nnumber: 1\ntitle: Owned UI fixture\nstatus: open\n{assignment}verify: 'true'\n---\nDo the fixture work.\n")).unwrap();
        let mut board_size = 1;
        if board {
            let documents = if let Some(source) = std::env::var_os("BBOXY_TASK_BOARD_SOURCE") {
                let mut documents = Vec::new();
                for directory in ["tasks", "bugs", "epics"] {
                    let directory = std::path::Path::new(&source).join(directory);
                    if !directory.is_dir() {
                        continue;
                    }
                    for entry in std::fs::read_dir(directory).unwrap() {
                        let path = entry.unwrap().path();
                        if path.extension().is_some_and(|extension| extension == "md") {
                            let document = bbt_mux::index::Document::parse(
                                "tasks/snapshot.md",
                                &std::fs::read_to_string(path).unwrap(),
                            );
                            if document.error.is_none()
                                && matches!(
                                    document.metadata["type"].as_str(),
                                    Some("task" | "bug" | "epic")
                                )
                                && document.metadata["id"].as_str() == Some(document.id.as_str())
                            {
                                documents.push(document);
                            }
                        }
                    }
                }
                documents
            } else {
                (2..=90).map(|number| bbt_mux::index::Document::parse(
                    "tasks/large.md", &format!("---\nid: {}\ntype: task\nnumber: {number}\ntitle: Large board task {number}\nstatus: open\nhistory: {}\n---\n{}",
                        Ulid::new(), "history ".repeat(2048), "body".repeat(4096)),
                )).collect()
            };
            for mut document in documents {
                // Copy source body/history without touching the source account.
                // Normalize ownership/state/number to this throwaway GUI identity.
                board_size += 1;
                document.metadata["number"] = serde_json::json!(board_size);
                document.metadata["status"] = serde_json::json!("open");
                document.metadata["assignee"] = serde_json::json!(format!("seat:{}", own.id));
                document.metadata["delegated_by"] = serde_json::Value::Null;
                document.metadata["swarm"] = serde_json::json!(own.swarm);
                std::fs::write(
                    repository.join(format!(".bboxy/tasks/{}.md", document.id)),
                    format!("---\n{}\n---\n{}", document.metadata, document.body),
                )
                .unwrap();
            }
        }
        let supervisor = Supervisor::start(bbt_mux::Config {
            journal_directory: Some(root.path().join("supervisor-journal")),
            ..Default::default()
        })
        .unwrap();
        let logic = Logic::start_custodied_with_store(
            supervisor.connect().unwrap(),
            LogicConfig {
                run_dir: root.path().join("run"),
                repository: repository.clone(),
                ring: Default::default(),
            },
            Arc::new(Keys::default()),
            &tokio::runtime::Handle::current(),
        )
        .unwrap();
        let mut launch = LaunchSpec::new(
            "/bin/zsh",
            if board {
                repository.as_path()
            } else {
                root.path()
            },
        );
        launch.seat = own.id;
        launch.args = vec![
            "-f".into(),
            "-c".into(),
            "while IFS= read -r line; do :; done".into(),
        ];
        logic.client.spawn(own.clone(), launch).await.unwrap();
        let endpoint = logic.client.gui_endpoint().await.unwrap();
        let (read, write) = UnixStream::connect(&endpoint.path)
            .await
            .unwrap()
            .into_split();
        Self {
            scope: SwarmId::from_u128(own.swarm.0),
            own,
            logic: Some(logic),
            supervisor: Some(supervisor),
            root,
            reader: BufReader::new(read),
            writer: write,
            capability: endpoint.capability,
            task,
            task_path,
            board_size,
        }
    }
    fn logic(&self) -> &Logic {
        self.logic.as_ref().unwrap()
    }
    async fn action(&mut self, id: Ulid, action: GuiAction) -> GuiReply {
        let mut frame = serde_json::to_vec(&GuiRequest {
            version: bbt_proto::gui::VERSION,
            capability: self.capability,
            action,
        })
        .unwrap();
        frame.push(b'\n');
        self.writer.write_all(&frame).await.unwrap();
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let bytes = bbt_mux::seat_socket::read_line(&mut self.reader).await.unwrap().expect("admitted GUI");
                let reply: GuiReply = serde_json::from_slice(&bytes).unwrap();
                if matches!(&reply, GuiReply::Messaging { op, .. } | GuiReply::Task { op, .. } | GuiReply::Error { op, .. } if *op==id) { return reply; }
            }
        }).await.unwrap()
    }
    async fn command(&mut self, command: UiMsg, results: &mut Results) -> Ulid {
        let (id, action) = match command {
            UiMsg::Messaging {
                id,
                swarm_id,
                request,
            } => (
                id,
                GuiAction::Messaging {
                    id,
                    swarm_id,
                    request,
                },
            ),
            UiMsg::Task { id, request, scope } => (id, GuiAction::Task { scope, id, request }),
            _ => panic!("typed composer request"),
        };
        results.requested(id);
        let reply = match self.action(id, action).await {
            GuiReply::Messaging { response, .. } => Reply::Messaging(response),
            GuiReply::Task { response, .. } => Reply::Task(response),
            GuiReply::Error { reason, .. } => Reply::Refused(reason),
            _ => unreachable!(),
        };
        assert!(results.complete(id, reply));
        id
    }
    async fn task_refresh(&mut self, records: &mut Records, results: &mut Results) {
        records.refresh();
        self.task_refresh_more(records, results).await;
    }
    /// Settle the reads already queued, such as a scrolled-in older page.
    async fn task_refresh_more(&mut self, records: &mut Records, results: &mut Results) {
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                // Drive the same transient-read timer as the native/headless UI.
                // A mounting workspace can otherwise look like a settled empty board.
                if let Some((epoch, delay)) = records.take_retry() {
                    eprintln!("GUI fixture: transient task read retries after {delay:?}");
                    tokio::time::sleep(delay).await;
                    assert!(records.retry_ready(epoch));
                }
                let commands = records.commands();
                if commands.is_empty() {
                    return;
                }
                for command in commands {
                    self.command(command, results).await;
                }
                records.replies(results);
            }
        })
        .await
        .expect("bounded fixture reads settled");
    }
    async fn report(&self, verified: bool) {
        let mut args = serde_json::json!({"task_path":self.task_path,"summary":"Actual MCP report shown in the native review card","commit":"0123456789012345678901234567890123456789"});
        if verified {
            args["verify_result"] =
                serde_json::json!({"command":"true","exit_code":0,"evidence":[]});
        }
        let result = self
            .logic()
            .client
            .control_call(
                self.own.id,
                self.own.generation,
                bbt_mux::mcp::Call {
                    op_id: Ulid::new(),
                    tool: "task_report".into(),
                    args,
                },
            )
            .await
            .unwrap();
        assert_eq!(result["isError"], false, "{result}");
    }
}

// keeps: the real GUI task wire and sidebar retain a board larger than the live
// 66-task reproduction. An optional read-only snapshot preserves source bodies
// and history while confining identity and all writes to this private account.
#[ignore = "night: real boundary, test-policy #327 B2"]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn task_list_large_board_renders_through_the_real_gui_socket() {
    let mut f = Fixture::start(true).await;
    assert!(f.board_size >= 66);
    let mut records = Records::default();
    records.select(f.scope);
    let mut results = Results::default();
    f.task_refresh(&mut records, &mut results).await;
    assert_eq!(
        records.tasks().len(),
        messaging::TASK_PAGE.min(f.board_size)
    );
    // Scrolling pages older tasks in until the board is complete.
    while records.task_next.is_some() {
        records.more_tasks();
        f.task_refresh_more(&mut records, &mut results).await;
    }
    assert!(records.issue.is_none(), "{:?}", records.issue);
    assert_eq!(records.omitted, 0);
    assert_eq!(records.tasks().len(), f.board_size);
    assert_eq!(
        records
            .entries(&Default::default(), None)
            .iter()
            .filter(|entry| { matches!(entry, Entry::Task { .. }) })
            .count(),
        f.board_size
    );
    eprintln!(
        "task board: {} source tasks rendered through the private GUI socket",
        f.board_size
    );
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(logic) = self.logic.take() {
            logic.shutdown().unwrap();
        }
        if let Some(supervisor) = self.supervisor.take() {
            supervisor.shutdown().unwrap();
        }
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chat_timestamp_from_real_service_matches_envelope_across_gui_and_mcp() {
    use bbt_proto::messaging::SendRequest;

    bboxy450_term::local_time::initialize();
    let mut f = Fixture::new().await;
    let channel = format!("swarms/{}", f.own.swarm);
    let mut message = SendRequest::text(channel.clone(), "Timestamp fixture");
    message.kind = MessageKind::Decision;
    let id = message.id;
    let GuiReply::Messaging {
        response: Response::Stored { message: stored },
        ..
    } = f
        .action(
            id,
            GuiAction::Messaging {
                id,
                swarm_id: f.scope,
                request: Request::Send { message },
            },
        )
        .await
    else {
        panic!("real service stores the signed message")
    };
    let envelope = stored.envelope().expect("signed fixture envelope");
    let seconds = envelope.timestamp;
    let expected_ms = seconds * 1000;
    let expected_time = bboxy450_term::local_time::hm(expected_ms);
    assert_ne!(expected_time, "—");

    let row = f
        .logic()
        .client
        .gui_message_row(f.own.swarm, id)
        .await
        .unwrap();
    let view = messaging::message_view(&row, &Default::default());
    assert_eq!(view.ts, Some(expected_ms));
    assert_eq!(view.time, expected_time);
    // The existing row JSON remains seconds for old GUI/ctl consumers.
    assert_eq!(serde_json::to_value(&row).unwrap()["ts"], seconds);

    let op = Ulid::new();
    let GuiReply::Messaging {
        response: Response::Recent { page, rows, .. },
        ..
    } = f
        .action(
            op,
            GuiAction::Messaging {
                id: op,
                swarm_id: f.scope,
                request: Request::Recent {
                    channel: Some(channel.clone()),
                    before: None,
                    limit: 128,
                },
            },
        )
        .await
    else {
        panic!("GUI recent readback")
    };
    let row = rows
        .iter()
        .find(|row| row.id == id)
        .expect("canonical GUI row");
    assert_eq!(
        messaging::message_view(row, &Default::default()).time,
        expected_time
    );
    assert_eq!(
        page.items
            .iter()
            .find(|message| message.view().id == id)
            .unwrap()
            .envelope()
            .unwrap()
            .timestamp,
        seconds
    );
    let mut history = messaging::History::default();
    history.select(f.scope);
    // A fresh canonical read can precede bus publication. Drive the actual
    // history response path, which also admits rows without a bus position.
    let mut results = Results::default();
    for command in history.commands() {
        f.command(command, &mut results).await;
    }
    assert!(history.replies(&results));
    assert!(history.entries(&Default::default(), &Default::default(), &[]).iter()
        .any(|entry| matches!(entry, Entry::Message { data, .. }
            if data.message_ids.contains(&id.to_string()) && data.ts == Some(expected_ms) && data.time == expected_time)));

    // MCP message_list and ctl both expose Request::List's retained envelope,
    // whose seconds and signed bytes must remain unchanged.
    let listed = f
        .logic()
        .client
        .control_call(
            f.own.id,
            f.own.generation,
            bbt_mux::mcp::Call {
                op_id: Ulid::new(),
                tool: "message_list".into(),
                args: serde_json::json!({"channel": channel, "limit": 128}),
            },
        )
        .await
        .unwrap();
    assert_eq!(listed["isError"], false, "{listed}");
    let listed: Response = serde_json::from_value(listed["structuredContent"].clone()).unwrap();
    let Response::Messages { page } = listed else {
        panic!("MCP messages")
    };
    let listed = page
        .items
        .iter()
        .find(|message| message.view().id == id)
        .unwrap();
    assert_eq!(listed.envelope().unwrap(), envelope);
}

// keeps: spec l9-messaging-tasks §5
#[ignore = "night: real boundary, test-policy #327 B2"]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn composed_decision_and_task_delegation_cross_the_real_gui_boundary() {
    let mut f = Fixture::new().await;
    let mut editor = Controller::new(composer::Composer {
        focus: true,
        kind: "decision".into(),
        to: vec![Address {
            kind: "channel".into(),
            label: "Misleading UI title".into(),
            destination: format!("swarms/{}", f.own.swarm),
            ..Default::default()
        }],
        ..Default::default()
    });
    editor.handle(Command::Edit(bbt_ui::text_edit::Command::Insert(
        "Operator decision through the composer".into(),
    )));
    let Outcome::Submit(draft) = editor.handle(Command::Send) else {
        panic!("committed draft");
    };
    let mut client = Client::default();
    let batch = client.prepare(Some(f.scope), draft).unwrap();
    let mut results = Results::default();
    let command = client.admitted(batch).pop().unwrap();
    let message_id = f.command(command, &mut results).await;
    let sent = client
        .replies(&results)
        .0
        .expect("only a correlated durable reply clears");
    editor.stored(&sent);
    assert!(editor.view.text.is_empty());
    let row = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let row = f
                .logic()
                .client
                .gui_message_row(f.own.swarm, message_id)
                .await
                .unwrap();
            if row.bus.is_some() {
                break row;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(row.kind, MessageKind::Decision);
    let mut history = messaging::History::default();
    history.select(f.scope);
    history.row(&row, Some(&format!("swarms/{}", f.own.swarm)), 1);
    assert!(history.entries(&Default::default(),client.groups(),&[]).iter().any(|entry| matches!(entry,Entry::Message {data,..} if data.text=="Operator decision through the composer" && data.kind.as_deref()==Some("decision") && data.issuer_kind.as_deref()==Some("local-dev"))));
    let refused = f
        .logic()
        .client
        .messaging(
            f.own.id,
            f.own.generation,
            Request::Send {
                message: bbt_proto::messaging::SendRequest::text(
                    format!("swarms/{}", f.own.swarm),
                    "ordinary progress",
                ),
            },
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(refused.contains("send progress as a DM"), "{refused}");

    let mut records = Records::default();
    records.select(f.scope);
    // The swarm-scoped read retries while the workspace opens.
    f.task_refresh(&mut records, &mut results).await;
    let unassigned = records
        .tasks()
        .iter()
        .find(|card| card.id == f.task)
        .expect("the operator's one view includes open unassigned tasks")
        .clone();
    assert!(unassigned.assignee.is_none());
    let attachment = messaging::task_attachment(&unassigned);
    let refused = f
        .logic()
        .client
        .control_call(
            f.own.id,
            f.own.generation,
            bbt_mux::mcp::Call {
                op_id: Ulid::new(),
                tool: "task_list".into(),
                args: serde_json::json!({"unassigned":true}),
            },
        )
        .await
        .unwrap();
    assert_eq!(refused["isError"], true);
    assert!(refused.to_string().contains("account operator"));
    editor.handle(Command::Delegate(attachment));
    editor.view.to = vec![Address {
        kind: "seat".into(),
        id: f.own.id.to_string(),
        label: "Actual executor".into(),
        destination: format!("seats/{}/inbox", f.own.id),
        ..Default::default()
    }];
    let Outcome::Submit(draft) = editor.handle(Command::Send) else {
        panic!("delegate snapshot");
    };
    let batch = client.prepare(Some(f.scope), draft).unwrap();
    let command = client.admitted(batch).pop().unwrap();
    f.command(command, &mut results).await;
    assert!(client.replies(&results).0.is_some());
    let text =
        std::fs::read_to_string(f.root.path().join("repository").join(&f.task_path)).unwrap();
    let document = bbt_mux::index::Document::parse(&f.task_path, &text);
    assert!(document.error.is_none(), "{document:?}");
    assert_eq!(document.metadata["status"], "claimed");
    assert!(
        document.metadata["delegated_by"]
            .as_str()
            .unwrap()
            .starts_with("operator:")
    );
    let Response::Messages { page } = f
        .logic()
        .client
        .messaging(
            f.own.id,
            f.own.generation,
            Request::List {
                thread: None,
                channel: None,
                after: 0,
                limit: 128,
            },
        )
        .await
        .unwrap()
    else {
        panic!("native task inbox");
    };
    assert!(page.items.iter().any(|item| matches!(&item.envelope().expect("signed fixture envelope").body,Body::Task {task_id,event,..} if *task_id==f.task && event=="delegate")));
    let task_message = page.items.iter().find(|item| matches!(&item.envelope().expect("signed fixture envelope").body, Body::Task { task_id, event, .. } if *task_id == f.task && event == "delegate")).unwrap().envelope().expect("signed fixture envelope").id;
    let receipt = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let row = f
                .logic()
                .client
                .gui_message_row(f.own.swarm, task_message)
                .await
                .unwrap();
            if row.receipts.delivered > 0 {
                break row;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(
        messaging::message_view(&receipt, &Default::default())
            .receipts
            .is_some_and(|r| r.delivered > 0)
    );
    f.task_refresh(&mut records, &mut results).await;
    assert_eq!(
        records.tasks().front().map(|card| card.id),
        Some(f.task),
        "the delegated task is the most recent change, at the top"
    );
    let card = records
        .task(f.task)
        .expect("shared TaskCard read after delegation");
    assert!(card.assignee.is_some() && card.delegated_by.is_some());
    let (task_row, verify) = messaging::task_row(card);
    assert_eq!(task_row.state, "claimed");
    assert_eq!(verify, None);
    assert_eq!(
        card.assignee.as_deref(),
        Some(format!("seat:{}", f.own.id).as_str())
    );
    assert!(records.entries(&bboxy450_term::model::build(std::slice::from_ref(&f.own),&Grids::new(),&Default::default()),None).iter().any(|entry|matches!(entry,Entry::Task {data,..} if data.id==f.task.to_string() && data.assignee=="Actual executor")));
    assert!(matches!(
        records.review(f.task, None),
        Err("task_requires_reported_zero_exit")
    ));
    f.report(false).await;
    f.task_refresh(&mut records, &mut results).await;
    let card = records.task(f.task).unwrap();
    let report = messaging::task_report(card, records.doc(f.task).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(report.status, "reported");
    assert_eq!(
        report.summary,
        "Actual MCP report shown in the native review card"
    );
    assert!(matches!(
        records.review(f.task, None),
        Err("task_requires_reported_zero_exit")
    ));
    f.report(true).await;
    f.task_refresh(&mut records, &mut results).await;
    let card = records.task(f.task).unwrap();
    let report = messaging::task_report(card, records.doc(f.task).unwrap())
        .unwrap()
        .unwrap();
    assert!(
        report
            .verify_result
            .as_ref()
            .is_some_and(|verify| verify.exit_code == 0)
    );
    assert!(messaging::task_row(card).0.may_accept);
    let accept = records.review(f.task, None).unwrap();
    f.command(accept, &mut results).await;
    records.replies(&results);
    f.task_refresh(&mut records, &mut results).await;
    assert_eq!(records.task(f.task).unwrap().status, "accepted");
}

// keeps: MA-10 the real composer sender resolves aliases, signs IDs, and retains an unresolved draft with its hint.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn composer_mentions_resolve_on_the_gui_sender_and_unknown_names_keep_the_draft() {
    use bbt_mux::messaging::wire::EnvelopeExt;
    let mut f = Fixture::new().await;
    let make_editor = |text: &str| {
        Controller::new(composer::Composer {
            focus: true,
            kind: "text".into(),
            text: text.into(),
            to: vec![Address {
                kind: "channel".into(),
                destination: format!("swarms/{}", f.own.swarm),
                ..Default::default()
            }],
            ..Default::default()
        })
    };
    let mut editor = make_editor("@missing please review");
    let mut valid_editor = make_editor("@aCtUaL please review");
    let mut client = Client::default();
    let mut results = Results::default();
    let Outcome::Submit(draft) = editor.handle(Command::Send) else {
        panic!("composer draft");
    };
    let batch = client.prepare(Some(f.scope), draft).unwrap();
    let command = client.admitted(batch).pop().unwrap();
    f.command(command, &mut results).await;
    assert!(client.replies(&results).0.is_none());
    assert_eq!(editor.view.text, "@missing please review");
    assert!(matches!(&client.status, messaging::Status::Refused(reason)
        if reason.contains("unknown_mention") && reason.contains("Actual executor")));

    let mut client = Client::default();
    let Outcome::Submit(draft) = valid_editor.handle(Command::Send) else {
        panic!("composer draft");
    };
    let batch = client.prepare(Some(f.scope), draft).unwrap();
    let command = client.admitted(batch).pop().unwrap();
    let id = f.command(command, &mut results).await;
    let stored = client.replies(&results).0.expect("correlated stored group");
    valid_editor.stored(&stored);
    assert!(valid_editor.view.text.is_empty());
    let op = Ulid::new();
    let reply = f
        .action(
            op,
            GuiAction::Messaging {
                id: op,
                swarm_id: f.scope,
                request: Request::List {
                    thread: None,
                    channel: Some(format!("swarms/{}/*", f.own.swarm)),
                    after: 0,
                    limit: 128,
                },
            },
        )
        .await;
    let GuiReply::Messaging {
        response: Response::Messages { page },
        ..
    } = reply
    else {
        panic!("{reply:?}");
    };
    let message = page
        .items
        .iter()
        .find(|message| message.view().id == id)
        .unwrap();
    assert_eq!(message.view().mentions, [f.own.id]);
    message.envelope().unwrap().verify_signature().unwrap();
}
