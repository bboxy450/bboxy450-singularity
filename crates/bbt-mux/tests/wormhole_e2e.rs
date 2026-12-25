// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#![allow(clippy::disallowed_methods, reason = "private fixture IO")]

use bboxy450_seat_keys::wormhole as auth;
use bbt_mux::{
    LaunchSpec, Supervisor, Ulid,
    logic::{Logic, LogicConfig},
    registry::SeatRecord,
    store::{Store, object_dir, sqlite::SqliteStore},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
    time::{sleep, timeout},
};

struct Desktop {
    wire: BufReader<UnixStream>,
    dir: PathBuf,
    welcome: Value,
    node: String,
}

impl Desktop {
    async fn connect(root: &Path, name: &str, node: &str) -> Self {
        let dir = root.join(name);
        auth::provision(
            &root.join("issuer"),
            "client",
            name,
            "view,answer,control",
            None,
            &dir,
        )
        .unwrap();
        fs::write(dir.join("pin"), node).unwrap();
        let socket = UnixStream::connect(root.join("run/wormhole/instance.sock"))
            .await
            .unwrap();
        let mut desk = Self {
            wire: BufReader::new(socket),
            dir,
            welcome: Value::Null,
            node: node.into(),
        };
        let hello = auth::hello(&desk.dir).unwrap();
        let reply = desk
            .exchange(json!({"type":"hello","version":1,"client":hello}))
            .await;
        assert_eq!(reply["type"], "welcome", "{reply}");
        desk.welcome = reply["server"].clone();
        let proof = auth::prove(&desk.dir, &hello, &desk.welcome).unwrap();
        let ready = desk.exchange(json!({"type":"proof","proof":proof})).await;
        assert_eq!(ready["type"], "ready", "{ready}");
        assert_eq!(ready["node"], node);
        desk
    }

    async fn exchange(&mut self, frame: Value) -> Value {
        self.wire
            .get_mut()
            .write_all(format!("{frame}\n").as_bytes())
            .await
            .unwrap();
        self.receive().await
    }

    async fn receive(&mut self) -> Value {
        let mut line = String::new();
        let len = self.wire.read_line(&mut line).await.unwrap();
        assert!((1..=65536).contains(&len) && line.ends_with('\n'));
        serde_json::from_str(&line).unwrap()
    }

    async fn call(&mut self, mut request: Value) -> Value {
        request["node"] = json!(self.node);
        request["id"] = json!(Ulid::new());
        let mut frame = json!({"request":request});
        if let Some(slot) = request["slot"].as_str() {
            assert!(!slot.is_empty());
            frame["forward"] = auth::forward(
                &self.dir,
                request["swarm"].as_str().unwrap(),
                &self.welcome,
                &request,
            )
            .unwrap();
        }
        let response = self.exchange(frame).await;
        if response.get("error").is_none() {
            assert_eq!(response["node"], self.node, "{response}");
        }
        response
    }

    async fn page(&mut self, request: Value, field: &str) -> Value {
        timeout(Duration::from_secs(15), async {
            loop {
                let page = self.call(request.clone()).await;
                assert!(page.to_string().len() < 48 * 1024);
                let rows = page[field].as_array().unwrap_or_else(|| panic!("{page}"));
                if !rows.is_empty()
                    && (field != "lines"
                        || rows
                            .iter()
                            .any(|row| row.as_str().is_some_and(|line| line.contains("READY"))))
                {
                    return page;
                }
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("no projected rows")
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wormhole_e2e_writer_and_answers() {
    timeout(Duration::from_secs(45), exercise())
        .await
        .expect("Wormhole fixture timed out");
}

fn start_node(root: &Path) -> (Supervisor, Logic, String) {
    let run = root.join("run");
    let repository = root.join("repo");
    fs::create_dir_all(repository.join(".bboxy")).unwrap();
    let issuer = root.join("issuer");
    let node = auth::provision(
        &issuer,
        "node",
        "host",
        "view",
        None,
        &run.join("wormhole/identity"),
    )
    .unwrap();
    let supervisor = Supervisor::start(crate::common::capture_config(root)).unwrap();
    let logic = Logic::start(
        supervisor.connect().unwrap(),
        LogicConfig {
            run_dir: run,
            repository,
            ring: Default::default(),
        },
        ed25519_dalek::SigningKey::from_bytes(&[93; 32]),
        &tokio::runtime::Handle::current(),
    )
    .unwrap();

    (supervisor, logic, node)
}

async fn echo(logic: &Logic, root: &Path, name: &str) -> (Ulid, u64) {
    let mut pty = LaunchSpec::new("/bin/sh", root);
    pty.args = vec![
        "-c".into(),
        "echo READY; while read -r line; do echo \"seen:$line\"; done".into(),
    ];
    let seat = pty.seat;
    let record = SeatRecord::new(seat, Ulid::new(), name, "sh");
    let generation = record.generation;
    pty.generation = generation;
    logic.client.spawn(record, pty).await.unwrap();

    (seat, generation)
}

async fn exercise() {
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let root = temp.path();
    let (supervisor, logic, node) = start_node(root);
    let run = root.join("run");
    let issuer = root.join("issuer");
    let (seat, generation) = echo(&logic, root, "Terminal").await;

    // Adapted from bboxy450-singularity tests/gui_endpoint.rs and its two-answer harness.
    // https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
    let swarm = Ulid::new();
    let inbox = SeatRecord::new(Ulid::new(), swarm, "Inbox", "bboxy450-harness");
    let item = Ulid::new();
    let socket = root.join("h.sock");
    let opened = root.join("open-question");
    let directory = object_dir(&run, &format!("seat-{}", inbox.id)).unwrap();
    SqliteStore::open(&directory)
        .unwrap()
        .put("harness_rich_socket", &serde_json::to_vec(&socket).unwrap())
        .unwrap();
    let mut rich = LaunchSpec::new("/usr/bin/env", root);
    rich.seat = inbox.id;
    rich.generation = inbox.generation;
    rich.args = vec![
        "python3".into(),
        "-I".into(),
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/inbox_harness.py"
        )
        .into(),
        socket.to_str().unwrap().into(),
        Ulid::new().to_string(),
        item.to_string(),
        opened.to_str().unwrap().into(),
    ];
    rich.env
        .insert("HOME".into(), root.to_str().unwrap().into());
    let question = json!({"seat":inbox.id,"generation":inbox.generation,"item":item,"swarm":swarm});
    logic.client.spawn(inbox, rich).await.unwrap();
    fs::write(opened, []).unwrap();

    {
        let mut a = Desktop::connect(root, "a", &node).await;
        let mut b = Desktop::connect(root, "b", &node).await;
        let group = swarm.to_string();
        auth::provision(
            &issuer,
            "client",
            "phone",
            "view,answer",
            Some(&group),
            &a.dir.join("groups").join(&group),
        )
        .unwrap();
        let summary = a.page(json!({"method":"summary"}), "seats").await;
        let seats = summary["seats"].as_array().unwrap();
        assert!(
            seats
                .iter()
                .any(|row| row["id"] == json!(seat) && row["generation"] == generation)
        );
        assert!(
            seats
                .iter()
                .any(|row| row["id"] == question["seat"] && row["rich"] == true)
        );
        let mirror =
            |method: &str| json!({"method":method,"slot":"mobile","slot_epoch":"1","swarm":swarm});
        let scoped = a.page(mirror("summary"), "seats").await;
        assert_eq!(scoped["seats"].as_array().unwrap().len(), 1);
        assert_eq!(scoped["seats"][0]["id"], question["seat"]);
        let questions = a.page(mirror("questions"), "questions").await;
        let q = &questions["questions"][0];
        for field in ["seat", "generation", "item", "swarm"] {
            assert_eq!(q[field], question[field]);
        }
        assert_eq!(q["message"], "Which database?");

        let follow = json!({"method":"follow","seat":seat,"generation":generation});
        let mut forbidden = mirror("follow");
        forbidden["seat"] = json!(seat);
        forbidden["generation"] = json!(generation);
        assert!(a.call(forbidden).await["error"].is_string());
        let mut stale = follow.clone();
        stale["generation"] = json!(generation + 1);
        assert!(a.call(stale).await["error"].is_string());
        let frame = a.page(follow.clone(), "lines").await;
        assert!(frame["lines"].to_string().contains("READY"));
        let take = |rev: &Value| json!({"method":"take","seat":seat,"generation":generation,"revision":rev});
        let first = a.call(take(&frame["revision"])).await;
        let second = b.call(take(&first["revision"])).await;
        let third = a.call(take(&second["revision"])).await;
        for rev in [&first, &second, &third] {
            assert!(rev["revision"].is_string(), "{rev}");
        }
        assert_ne!(first["revision"], second["revision"]);
        assert_ne!(second["revision"], third["revision"]);
        assert_ne!(first["revision"], third["revision"]);
        let input = |rev: &Value, text: &str| {
            json!({"method":"input","seat":seat,"generation":generation,
            "revision":rev,"op_id":Ulid::new(),"bytes":text.as_bytes()})
        };
        assert!(a.call(input(&first["revision"], "stale\n")).await["error"].is_string());
        assert!(b.call(input(&second["revision"], "foreign\n")).await["error"].is_string());
        let write = a.call(input(&third["revision"], "fresh\n")).await;
        assert!(write.get("error").is_none(), "{write}");
        loop {
            let current = b.call(follow.clone()).await;
            assert!(current["lines"].is_array(), "{current}");
            let output = current["lines"].to_string();
            assert!(!output.contains("seen:stale") && !output.contains("seen:foreign"));
            if output.contains("seen:fresh") {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }

        // The fixture closes the item only after receiving both competing answers.
        let mut phone = question.clone();
        phone["method"] = json!("answer");
        phone["slot"] = json!("mobile");
        phone["slot_epoch"] = json!("1");
        phone["op_id"] = json!(Ulid::new());
        phone["reply"] = json!({"action":"accept","content":"SQLite"});
        let mut desktop = question;
        desktop["method"] = json!("answer");
        desktop["op_id"] = json!(Ulid::new());
        desktop["reply"] = json!({"action":"accept","content":"Postgres"});
        let (left, right) = tokio::join!(a.call(phone.clone()), b.call(desktop));
        assert!(
            matches!(
                (
                    left["result"]["status"].as_str(),
                    right["result"]["status"].as_str()
                ),
                (Some("applied"), Some("already_answered"))
                    | (Some("already_answered"), Some("applied"))
            ),
            "phone {left}, desktop {right}"
        );
        assert_eq!(left["op_id"], phone["op_id"]);
        let mut status = mirror("answer_status");
        status["op_id"] = phone["op_id"].clone();
        let receipt = a.call(status.clone()).await;
        assert_eq!(receipt["op_id"], phone["op_id"]);
        assert_eq!(receipt["result"], left["result"]);
        assert_eq!(a.call(phone).await["result"], left["result"]);
        let mut other_slot = status.clone();
        other_slot["slot"] = json!("other");
        assert!(a.call(other_slot).await["error"].is_string());
        status["reply"] = json!("different");
        assert!(a.call(status).await["error"].is_string());
        assert_eq!(a.call(mirror("questions")).await["questions"], json!([]));
    }
    logic.shutdown().unwrap();
    drop(supervisor);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wormhole_e2e_scale() {
    timeout(Duration::from_secs(90), scale())
        .await
        .expect("scale fixture timed out");
}

async fn scale() {
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let root = temp.path();
    let (supervisor, logic, node) = start_node(root);
    let mut expected = BTreeMap::new();
    for i in 0..30 {
        // Force byte pagination even though there are fewer than 128 rows.
        let name = format!("echo-{i}-{}", "x".repeat(1700));
        let (seat, generation) = echo(&logic, root, &name).await;
        assert!(expected.insert(seat, generation).is_none());
        logic
            .client
            .gui_input(
                seat,
                generation,
                Ulid::new(),
                format!("{seat}\n").into_bytes(),
            )
            .await
            .unwrap();
    }

    let mut slow = Desktop::connect(root, "slow", &node).await;
    let mut live = Desktop::connect(root, "live", &node).await;
    // Withhold the frame terminator on one authenticated attachment until
    // the other has read every page. Finish it below to prove it stayed live.
    let partial = json!({"request":{"method":"summary","node":node,"id":Ulid::new()}});
    slow.wire
        .get_mut()
        .write_all(partial.to_string().as_bytes())
        .await
        .unwrap();

    let mut page = timeout(
        Duration::from_secs(2),
        live.call(json!({"method":"summary"})),
    )
    .await
    .expect("stalled peer blocked first page");
    assert!(page["next"].is_string(), "fixture did not force paging");
    let mut actual = BTreeMap::new();
    let mut cursors = std::collections::BTreeSet::new();
    loop {
        assert!(page.to_string().len() < 48 * 1024);
        let seats = page["seats"].as_array().unwrap();
        let count = seats.len() + page["swarms"].as_array().unwrap().len();
        assert!((1..=128).contains(&count));
        for row in seats {
            let seat: Ulid = serde_json::from_value(row["id"].clone()).unwrap();
            assert!(
                actual
                    .insert(seat, row["generation"].as_u64().unwrap())
                    .is_none(),
                "duplicate seat {seat}"
            );
        }
        if page["next"].is_null() {
            break;
        }
        let cursor = page["next"].as_str().unwrap().to_owned();
        assert!(cursors.insert(cursor.clone()), "repeated cursor");
        page = live.call(json!({"method":"summary","cursor":cursor})).await;
    }
    assert_eq!(actual, expected);
    slow.wire.get_mut().write_all(b"\n").await.unwrap();
    let resumed = slow.receive().await;
    assert_eq!(resumed["node"], node);
    assert!(!resumed["seats"].as_array().unwrap().is_empty());

    for (seat, generation) in actual {
        let request = json!({"method":"follow","seat":seat,"generation":generation});
        let marker = format!("seen:{seat}");
        loop {
            let frame = live.call(request.clone()).await;
            assert_eq!(frame["seat"], json!(seat));
            assert_eq!(frame["generation"], generation);
            if frame["lines"]
                .as_array()
                .unwrap()
                .iter()
                .any(|line| line.as_str() == Some(marker.as_str()))
            {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    }
    drop((live, slow));
    logic.shutdown().unwrap();
    drop(supervisor);
}
