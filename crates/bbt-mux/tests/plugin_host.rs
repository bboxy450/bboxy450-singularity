// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Live plugin connections (`PluginHost`). A separate test binary: each
//! fixture execs several freshly copied plugins, and that burst would share
//! the conformance checker's fixed 2 s budgets with the library unit tests.
#![allow(
    clippy::disallowed_methods,
    reason = "owned private account and plugin fixtures on IO, never operator identity"
)]
use bbt_mux::{
    Ulid,
    bus::{Ack, Broker, BusHandle, Consumer, Delivery, Start},
    knowledge::data_source as d,
    mcp::{Actor, Door},
    plugins::{
        DiscoveryRoots, HOOK_QUEUE, HookEvent, PluginHost, ProviderConfig, Registry,
        RegistryConfig, Verdict,
    },
    store::{events::Draft, sqlite::SqliteStore},
};
use bbt_plugin::{
    contracts::Contract,
    policy::{FailurePolicy, Tier},
    registry::Approval,
    trust::Grants,
};
use bbt_plugin_fixture::Knobs;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn operator() -> Actor {
    Actor::Operator {
        device_id: Ulid::from(91_u128),
        door: Door::Ctl,
        issued_by: None,
    }
}

/// One fixture at a time keeps the exec burst, and its timing, small.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn read_hooks(path: &Path) -> Vec<Value> {
    fs::read(path)
        .unwrap_or_default()
        .split_inclusive(|byte| *byte == b'\n')
        .filter(|line| line.ends_with(b"\n"))
        .map(|line| serde_json::from_slice(line).expect("complete hook log record is invalid JSON"))
        .collect()
}

#[test]
fn a_hook_fragment_is_ignored_until_its_newline() {
    use std::{io::Write, sync::mpsc, thread};

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("hooks.jsonl");
    let first = json!({"event": "first"});
    fs::write(&path, format!("{first}\n")).unwrap();
    let second = json!({"event": "second", "text": "fox 🦊"});
    let record = format!("{second}\n").into_bytes();
    let at = record.iter().position(|byte| *byte == 0xf0).unwrap();
    let partial_utf8 = record[..at + 1].to_vec();
    let (partial, observed) = mpsc::sync_channel(0);
    let (resume, ready) = mpsc::sync_channel(0);
    let writer_path = path.clone();
    let writer = thread::spawn(move || {
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(writer_path)
            .unwrap();
        file.write_all(&record[..at]).unwrap();
        partial.send(()).unwrap();
        ready.recv_timeout(Duration::from_secs(30)).unwrap();
        file.write_all(&record[at..]).unwrap();
    });
    observed.recv_timeout(Duration::from_secs(30)).unwrap();
    let during = read_hooks(&path);
    resume.send(()).unwrap();
    writer.join().unwrap();
    assert_eq!(
        during,
        vec![first.clone()],
        "partial hook record must wait for newline"
    );
    assert_eq!(read_hooks(&path), vec![first.clone(), second]);
    // A poll may also split a Unicode scalar; never decode the unfinished tail.
    let mut bytes = format!("{first}\n").into_bytes();
    bytes.extend(partial_utf8);
    fs::write(&path, bytes).unwrap();
    assert_eq!(read_hooks(&path), vec![first]);
}

#[test]
#[should_panic(expected = "complete hook log record is invalid JSON")]
fn a_complete_invalid_hook_record_fails_loudly() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("hooks.jsonl");
    fs::write(&path, b"{invalid}\n").unwrap();
    read_hooks(&path);
}

struct Fixture {
    _serial: tokio::sync::MutexGuard<'static, ()>,
    temp: tempfile::TempDir,
    registry: Registry,
    host: PluginHost,
    candidate: String,
    delay: PathBuf,
    hook_log: PathBuf,
}

/// Fixture knobs of the repo_graph reference plugin (the delay file and hook
/// log are set per fixture), and the operator's approval at trust (the
/// contract minimum when absent).
#[derive(Default)]
struct Variant {
    concurrent: bool,
    knobs: Knobs,
    approval: Option<Approval>,
}

impl Variant {
    /// A plugin declaring `hooks` that answers every hook with `decision`.
    fn hooks(hooks: Value, decision: &str, approval: Approval) -> Self {
        Self {
            knobs: Knobs {
                hooks: hooks.as_array().cloned().unwrap_or_default(),
                decision: Some(decision.into()),
                ..Knobs::default()
            },
            approval: Some(approval),
            ..Self::default()
        }
    }
}

/// Export tier with the given payload and block grants.
fn approval(payload: &[&str], block: Option<FailurePolicy>) -> Approval {
    Approval {
        tier: Tier::Export,
        grants: Grants {
            payload_events: payload.iter().map(|event| (*event).to_owned()).collect(),
            block,
            ..Default::default()
        },
    }
}

impl Fixture {
    /// A checked, enabled repo_graph reference plugin on a private account.
    async fn new(concurrent: bool) -> Self {
        Self::with(Variant {
            concurrent,
            ..Variant::default()
        })
        .await
    }

    async fn with(variant: Variant) -> Self {
        let serial = SERIAL.lock().await;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("repo/.bboxy");
        fs::create_dir_all(root.join("plugins")).unwrap();
        let delay = temp.path().join("delay");
        let hook_log = temp.path().join("hooks.jsonl");
        Knobs {
            system: Some("repo_graph".into()),
            concurrent: variant.concurrent,
            delay_file: Some(delay.to_string_lossy().into_owned()),
            hook_log: Some(hook_log.to_string_lossy().into_owned()),
            ..variant.knobs
        }
        .install(&root.join("plugins/bboxy450-term-repo_graph-reference"));
        let account = SqliteStore::open(&temp.path().join("account")).unwrap();
        let registry = Registry::with_config(
            account,
            DiscoveryRoots::new(&temp.path().join("app"), &temp.path().join("repo")),
            RegistryConfig {
                descriptor_timeout: Duration::from_secs(30),
                conformance_timeout: Duration::from_secs(30),
            },
        )
        .unwrap();
        let entry = registry.refresh().unwrap().remove(0);
        let candidate = entry.candidate.id.clone();
        registry
            .trust(
                &operator(),
                &candidate,
                entry.candidate.sha256.as_deref().unwrap(),
                variant.approval,
            )
            .unwrap();
        let inspected = registry
            .inspection(&candidate)
            .unwrap()
            .unwrap()
            .run()
            .await;
        registry.finish_inspection(inspected).unwrap();
        let checked = registry
            .conformance(&operator(), &candidate)
            .unwrap()
            .unwrap()
            .run()
            .await;
        let checked = registry.finish_conformance(checked).unwrap();
        assert!(checked.conformance.as_ref().unwrap().ok, "{checked:?}");
        registry.set_enabled(&operator(), &candidate, true).unwrap();
        let host = PluginHost::new(
            registry.clone(),
            &root,
            tokio::runtime::Handle::current(),
            ProviderConfig {
                timeout: Duration::from_secs(30),
            },
        )
        .unwrap();
        Self {
            _serial: serial,
            temp,
            registry,
            host,
            candidate,
            delay,
            hook_log,
        }
    }

    /// Every `hook` call the plugin received, in order.
    fn hooks_received(&self) -> Vec<Value> {
        read_hooks(&self.hook_log)
    }

    async fn wait_for_hooks(&self, count: usize) -> Vec<Value> {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let received = self.hooks_received();
            if received.len() >= count || Instant::now() > until {
                return received;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn wait_for_outcome(&self, outcome: &str) -> bbt_mux::plugins::HookOutcome {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(found) = self
                .host
                .hook_outcomes()
                .into_iter()
                .find(|o| o.outcome == outcome)
            {
                return found;
            }
            assert!(
                Instant::now() < until,
                "no {outcome}: {:?}",
                self.host.hook_outcomes()
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// A private bus, attached to the host for bus hooks and outcomes.
    fn bus(&self) -> BusHandle {
        let directory = self.temp.path().join("bus");
        fs::create_dir_all(&directory).unwrap();
        let key = ed25519_dalek::SigningKey::from_bytes(&[5; 32]);
        let broker = Broker::open(&directory, key).unwrap();
        let bus = BusHandle::start(&tokio::runtime::Handle::current(), broker, 64).unwrap();
        self.host.attach_bus(bus.clone());
        bus
    }

    async fn decide(&self, event: HookEvent) -> (Verdict, Duration) {
        let host = self.host.clone();
        tokio::task::spawn_blocking(move || {
            let started = Instant::now();
            let verdict = host.decide(&event, Instant::now() + Duration::from_secs(10));
            (verdict, started.elapsed())
        })
        .await
        .unwrap()
    }

    async fn call_at(&self, deadline: Instant) -> d::Result<Value> {
        let host = self.host.clone();
        let candidate = self.candidate.clone();
        tokio::task::spawn_blocking(move || {
            host.call(
                &candidate,
                Contract::RepoGraph,
                "changes_since",
                json!({"cursor": "0"}),
                deadline,
            )
        })
        .await
        .unwrap()
    }

    async fn changes(&self) -> d::Result<Value> {
        self.call_at(Instant::now() + Duration::from_secs(10)).await
    }

    fn enable(&self, enabled: bool) {
        self.registry
            .set_enabled(&operator(), &self.candidate, enabled)
            .unwrap();
    }

    fn generation(&self) -> Option<u64> {
        self.host
            .connected()
            .into_iter()
            .find(|(candidate, _)| *candidate == self.candidate)
            .map(|(_, generation)| generation)
    }

    async fn reconcile(&self) {
        let host = self.host.clone();
        tokio::task::spawn_blocking(move || host.reconcile())
            .await
            .unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let host = self.host.clone();
        let _ = std::thread::spawn(move || host.close()).join();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reload_keeps_the_host_and_refuses_stale_or_disabled_generations() {
    let f = Fixture::new(false).await;
    f.changes().await.unwrap();
    let first = f.generation().unwrap();
    let reload = |generation| f.registry.reload(&operator(), &f.candidate, generation);
    f.reconcile().await;
    assert_eq!(f.generation(), Some(first));
    let mut timings = Vec::with_capacity(100);
    for _ in 0..100 {
        let start = Instant::now();
        assert_eq!(f.changes().await.unwrap()["next"], "1");
        timings.push(start.elapsed());
    }
    timings.sort_unstable();
    assert_eq!(f.generation(), Some(first));
    eprintln!("native plugin 100 warm calls p50={:?} p99={:?}", timings[49], timings[98]);
    let measured = f.measured();
    let last = measured.last().unwrap();
    for span in &last.spans {
        eprintln!("last warm call {} {:.3}ms", span.name, span.ms);
    }
    let started = Instant::now();
    let second = reload(first).unwrap().activation.unwrap().generation;
    assert!(second > first);
    assert_eq!(reload(first).unwrap_err().code, "stale_plugin_operation");
    f.reconcile().await;
    assert!(f.host.connected().is_empty());
    assert_eq!(f.changes().await.unwrap()["next"], "1");
    assert_eq!(f.generation(), Some(second));
    eprintln!("reload through first response (including stale refusal) {:?}", started.elapsed());
    f.enable(false);
    assert_eq!(reload(second).unwrap_err().code, "plugin_not_ready");
    assert_eq!(f.changes().await.unwrap_err().code, "plugin_disabled");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn warm_connection_rehashes_replaced_copy_and_source() {
    use std::os::unix::fs::PermissionsExt;
    for pinned in [true, false] {
        let f = Fixture::new(false).await;
        f.changes().await.unwrap();
        let entry = f.registry.refresh().unwrap().remove(0);
        let path = if pinned { entry.trust.unwrap().copy } else { entry.candidate.source };
        let mut bytes = fs::read(&path).unwrap();
        bytes[0] ^= 1;
        let mut replacement = tempfile::NamedTempFile::new_in(Path::new(&path).parent().unwrap()).unwrap();
        std::io::Write::write_all(&mut replacement, &bytes).unwrap();
        replacement.as_file().set_permissions(fs::Permissions::from_mode(0o500)).unwrap();
        replacement.persist(&path).unwrap();
        let refused = f.changes().await.unwrap_err();
        if pinned {
            assert_eq!(refused.code, "plugin_digest_changed");
        } else {
            assert_eq!(refused.code, "plugin_reapproval_required");
        }
    }
}

// keeps: PluginConnection — one live connection per (candidate, sha, generation);
// disable closes it and the next call is refused; re-enable opens a new generation.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enabled_plugins_serve_calls_and_disable_closes_their_connection() {
    let f = Fixture::new(false).await;
    assert!(f.host.connected().is_empty(), "connections open lazily");
    let changes = f.changes().await.unwrap();
    assert_eq!(changes["next"], "1");
    let opened = f.generation().expect("the first call opened a connection");
    f.changes().await.unwrap();
    assert_eq!(f.generation(), Some(opened), "the connection is reused");

    f.enable(false);
    f.reconcile().await;
    assert!(
        f.host.connected().is_empty(),
        "disable closes the connection"
    );
    assert_eq!(f.changes().await.unwrap_err().code, "plugin_disabled");

    // A -> B -> A: enabled again, at a newer generation, without a reconcile.
    f.enable(true);
    f.changes().await.unwrap();
    let reopened = f.generation().unwrap();
    assert!(reopened > opened, "{reopened} <= {opened}");
    f.enable(false);
    f.enable(true);
    f.changes().await.unwrap();
    assert!(
        f.generation().unwrap() > reopened,
        "a call never reuses a superseded generation's connection"
    );
    assert_eq!(
        f.call_at(Instant::now()).await.unwrap_err().code,
        "deadline_exceeded",
        "an exhausted deadline never dispatches"
    );
}

// keeps: PluginConnection — a result that completes after the activation
// generation changed is refused, and the stale connection is closed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_result_from_a_superseded_generation_is_refused() {
    let f = Fixture::new(false).await;
    f.changes().await.unwrap();
    fs::write(&f.delay, b"").unwrap();
    let slow = {
        let host = f.host.clone();
        let candidate = f.candidate.clone();
        tokio::task::spawn_blocking(move || {
            host.call(
                &candidate,
                Contract::RepoGraph,
                "changes_since",
                json!({"cursor": "0"}),
                Instant::now() + Duration::from_secs(10),
            )
        })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    // concurrent:false keeps one request in flight and refuses, never queues.
    let busy = f.changes().await.unwrap_err();
    assert_eq!(busy.code, "provider_busy");
    assert_eq!(busy.retry_after_ms, Some(100));
    f.enable(false);
    f.enable(true);
    assert_eq!(slow.await.unwrap().unwrap_err().code, "provider_changed");
    assert!(f.host.connected().is_empty(), "the stale connection closed");
    fs::remove_file(&f.delay).unwrap();
    f.changes().await.unwrap();
}

// keeps: G3 concurrent — a descriptor declaring concurrent admits parallel calls.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_descriptors_admit_parallel_requests() {
    let f = Fixture::new(true).await;
    f.changes().await.unwrap();
    fs::write(&f.delay, b"").unwrap();
    let started = Instant::now();
    let (first, second) = tokio::join!(f.changes(), f.changes());
    first.unwrap();
    second.unwrap();
    // Each held call takes one second; serial service would need two.
    assert!(
        started.elapsed() < Duration::from_millis(1900),
        "{:?}",
        started.elapsed()
    );
    // A workspace drop closes the host; later calls are refused.
    let host = f.host.clone();
    tokio::task::spawn_blocking(move || host.close())
        .await
        .unwrap();
    assert_eq!(f.changes().await.unwrap_err().code, "provider_closed");
}

// keeps: G2 seat tools — which contract methods a seat may call, and at which role.
#[test]
fn seat_tools_exclude_host_only_and_host_owned_methods() {
    use bbt_plugin::policy::RoleClass::{Oracle, Worker};
    for (contract, method, role) in [
        (Contract::DataSource, "fetch", Some(Worker)),
        (Contract::DataSource, "changes_since", Some(Worker)),
        (Contract::DataSource, "write", None),
        (Contract::DataSource, "commit", None),
        (Contract::TaskSystem, "list", Some(Worker)),
        (Contract::TaskSystem, "delegate", None),
        (Contract::TaskSystem, "report", None),
        (Contract::RepoGraph, "changes_since", Some(Worker)),
        (Contract::RepoGraph, "describe", None),
        (Contract::DecisionModel, "choose", Some(Oracle)),
        (Contract::Session, "describe", Some(Worker)),
        (Contract::EventSink, "deliver", None),
    ] {
        assert_eq!(
            bbt_mux::plugins::seat_role(contract, method),
            role,
            "{} {method}",
            contract.name()
        );
    }
}

fn pull(filter: &str) -> Consumer {
    Consumer {
        name: None,
        filter: vec![filter.into()],
        start: Start::New,
        ack: Ack::None,
        deliver: "pull".into(),
        queue_max: 64,
        ack_wait_ms: 30_000,
        max_deliver: 1,
    }
}

// keeps: G3 hooks / PluginHook — a plugin receives harness and bus events by
// subscription; the payload only with its grant; outcomes become bus activity;
// a disabled or superseded activation receives nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hooks_receive_harness_and_bus_events_with_payload_only_when_granted() {
    let hooks = json!([
        {"event":"PreToolUse","phase":"before","budget_ms":1000},
        {"event":"bus","phase":"after","budget_ms":1000,"subject":"task/*/status"}
    ]);
    // PreToolUse carries its payload by grant; the bus payload is not granted.
    let f = Fixture::with(Variant::hooks(
        hooks,
        "deny",
        approval(&["PreToolUse"], None),
    ))
    .await;
    let bus = f.bus();
    let outcomes = bus.subscribe(pull("plugin/>")).await.unwrap();
    // The host's bus consumer subscribes asynchronously after attach.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let seat = Ulid::from(7_u128);
    f.host.notify(&HookEvent::harness(
        "pre_tool_use",
        Some(seat),
        json!({"tool_name":"ls"}),
    ));
    for subject in ["seat/1/state", "task/7/status"] {
        bus.publish(
            "account",
            Draft::new(subject, "test", json!({"status":"done"})),
        )
        .await
        .unwrap();
    }
    let received = f.wait_for_hooks(2).await;
    assert_eq!(received.len(), 2, "{received:?}");
    let harness = received
        .iter()
        .find(|h| h["event"] == "pre_tool_use")
        .unwrap();
    assert_eq!(harness["phase"], "before");
    assert_eq!(harness["seat"], seat.to_string());
    assert_eq!(harness["budget_ms"], 1000);
    assert_eq!(harness["payload"], json!({"tool_name":"ls"}));
    let event = received.iter().find(|h| h["event"] == "bus").unwrap();
    assert_eq!(event["subject"], "task/7/status");
    assert_eq!(event["phase"], "after");
    assert!(event.get("payload").is_none(), "bus payload is not granted");
    // A queued deny is recorded, never enforced.
    f.wait_for_outcome("ignored").await;
    let mut published = Vec::new();
    let until = Instant::now() + Duration::from_secs(10);
    while published.len() < 2 && Instant::now() < until {
        for delivery in bus.poll(&outcomes, 16).await.unwrap() {
            if let Delivery::Event { envelope, .. } = delivery {
                published.push(envelope.event.subject.clone());
            }
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        published,
        vec![format!("plugin/{}/hook/ignored", f.candidate); 2],
        "outcomes are bus activity under the plugin's prefix"
    );

    // Disabled without a reconcile: the stale snapshot still queues the
    // event, and the current authority refuses it.
    f.enable(false);
    f.host
        .notify(&HookEvent::harness("PreToolUse", Some(seat), json!({})));
    f.wait_for_outcome("failed").await;
    // Enabled again (A -> B -> A): the snapshot's generation is superseded.
    f.enable(true);
    f.host
        .notify(&HookEvent::harness("PreToolUse", Some(seat), json!({})));
    assert_eq!(
        f.wait_for_outcome("stale").await.code.as_deref(),
        Some("stale_generation")
    );
    f.enable(false);
    f.reconcile().await;
    assert!(f.host.hook_connections().is_empty());
    f.host
        .notify(&HookEvent::harness("PreToolUse", Some(seat), json!({})));
    bus.publish("account", Draft::new("task/8/status", "test", json!({})))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(
        f.hooks_received().len(),
        2,
        "a disabled plugin receives nothing"
    );
}

// keeps: G3 hooks / PluginHook — a before hook vetoes only with the block
// grant, within its ceiling; timeout follows the grant's FailurePolicy;
// notify never stalls and drops and counts beyond the queue.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blocking_hooks_veto_only_with_a_grant_and_time_out_by_policy() {
    let hooks = json!([{"event":"PreToolUse","phase":"before","budget_ms":800}]);
    let event = HookEvent::harness("PreToolUse", None, json!({"tool_name":"rm"}));
    for (decision, block, expected, outcome) in [
        ("deny", Some(FailurePolicy::FailOpen), false, "denied"),
        ("deny", None, true, "ignored"),
        (
            "slow",
            Some(FailurePolicy::FailClosed),
            false,
            "failed_closed",
        ),
        ("slow", Some(FailurePolicy::FailOpen), true, "failed_open"),
    ] {
        let f = Fixture::with(Variant::hooks(
            hooks.clone(),
            decision,
            approval(&["PreToolUse"], block),
        ))
        .await;
        let (verdict, elapsed) = f.decide(event.clone()).await;
        assert!(
            elapsed < Duration::from_millis(1_600),
            "{decision} {block:?}: {elapsed:?}"
        );
        assert_eq!(
            verdict == Verdict::Allow,
            expected,
            "{decision} {block:?}: {verdict:?}"
        );
        if let Verdict::Deny { candidate, reason } = &verdict {
            assert_eq!(candidate, &f.candidate);
            assert_eq!(
                reason,
                if decision == "deny" {
                    "fixture veto"
                } else {
                    "hook failed closed: deadline_exceeded"
                }
            );
        }
        let recorded = f.wait_for_outcome(outcome).await;
        if decision == "slow" {
            assert_eq!(recorded.code.as_deref(), Some("deadline_exceeded"));
        }
        if block == Some(FailurePolicy::FailOpen) && decision == "slow" {
            // The slow plugin holds the hook lane: offers beyond the queue
            // are dropped and counted, and notify returns at once.
            let started = Instant::now();
            for _ in 0..HOOK_QUEUE + 8 {
                f.host.notify(&event);
            }
            assert!(started.elapsed() < Duration::from_millis(200));
            assert!(f.host.hook_dropped() >= 7, "{}", f.host.hook_dropped());
        }
    }
}

impl Fixture {
    /// Ask the host `host/<method>` from inside a seat call to the plugin's
    /// declared `host` tool; returns the host's whole JSON-RPC reply.
    async fn ask_host(&self, method: &str, params: Value) -> Value {
        let host = self.host.clone();
        let args = json!({"method": method, "params": params});
        tokio::task::spawn_blocking(move || {
            let tool = host
                .seat_tools()
                .iter()
                .find(|tool| tool.name.ends_with("_host"))
                .cloned()
                .expect("the fixture declares a host tool");
            host.call_seat_tool(&tool, args, Instant::now() + Duration::from_secs(10))
        })
        .await
        .unwrap()
        .unwrap()["answer"]
            .clone()
    }
}

fn host_api_variant(granted: &[&str]) -> Variant {
    let mut approval = approval(&[], None);
    approval.grants.host_api = granted.iter().map(|m| (*m).to_owned()).collect();
    Variant {
        knobs: Knobs {
            host_api: [
                "records.search",
                "records.fetch",
                "events.publish",
                "messages.send",
            ]
            .map(String::from)
            .to_vec(),
            ..Knobs::default()
        },
        approval: Some(approval),
        ..Variant::default()
    }
}

// keeps: G7 host API / PluginHostApi — a plugin calls the host while its own
// call is in flight; only methods requested and granted are served; events
// stay under the plugin's prefix and are attributed to it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn host_api_requests_are_granted_confined_and_served_during_a_call() {
    let f = Fixture::with(host_api_variant(&["records.search", "events.publish"])).await;
    let bus = f.bus();
    let published = bus.subscribe(pull("plugin/>")).await.unwrap();
    f.host.attach_records(std::sync::Arc::new(|method, params| {
        assert_eq!(method, "records.search");
        std::thread::sleep(Duration::from_millis(100));
        Ok(json!({"items": [], "next": params["query"]}))
    }));

    let search = f
        .ask_host("records.search", json!({"query": "plugins"}))
        .await;
    assert_eq!(search["result"], json!({"items": [], "next": "plugins"}));
    let invalid = f.ask_host("records.search", json!({"limit": 0})).await;
    assert_eq!(invalid["error"]["data"]["code"], "invalid_request");
    let fetch = f
        .ask_host("records.fetch", json!({"ref": {"id": "x"}}))
        .await;
    assert_eq!(fetch["error"]["data"]["code"], "host_api_not_granted");

    let event = f
        .ask_host(
            "events.publish",
            json!({"subject": "task/1/status", "payload": {"done": true}}),
        )
        .await;
    let subject = format!("plugin/{}/task/1/status", f.candidate);
    assert_eq!(event["result"]["subject"], subject);
    let mut seen = None;
    let until = Instant::now() + Duration::from_secs(10);
    while seen.is_none() && Instant::now() < until {
        for delivery in bus.poll(&published, 16).await.unwrap() {
            if let Delivery::Event { envelope, .. } = delivery {
                seen = Some(envelope.event.clone());
            }
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let seen = seen.expect("the event was published");
    assert_eq!(seen.subject, subject, "confined to the plugin's prefix");
    assert_eq!(seen.source, format!("plugin:{}", f.candidate));
    assert_eq!(seen.payload, json!({"done": true}));
    for bad in ["task/*", "a//b", ""] {
        let refused = f.ask_host("events.publish", json!({"subject": bad})).await;
        assert_eq!(refused["error"]["data"]["code"], "invalid_subject", "{bad}");
    }
    let unknown = f.ask_host("messages.delete", json!({})).await;
    assert_eq!(unknown["error"]["code"], -32601);
    assert_eq!(unknown["error"]["data"]["code"], "unknown_host_api");
}

// keeps: G7 host API messages.send — the request reaches the host's message
// sender with the plugin's identity and exact destination grant, never a
// seat or operator principal; without a sender the host refuses by name.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn host_api_messages_send_carries_the_plugin_sender_and_its_grant() {
    let mut variant = host_api_variant(&["messages.send"]);
    let granted = format!("seats/{}/inbox", Ulid::from(5_u128));
    variant.approval.as_mut().unwrap().grants.messages_to = [granted.clone()].into();
    let f = Fixture::with(variant).await;
    let params = json!({"destination": granted, "text": "build finished"});
    let unavailable = f.ask_host("messages.send", params.clone()).await;
    assert_eq!(unavailable["error"]["data"]["code"], "host_api_unavailable");
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    f.host
        .attach_messages(std::sync::Arc::new(move |sender, request, _deadline| {
            let reply = json!({"id": request.id, "destination": request.destination});
            log.lock().unwrap().push((sender, request));
            Ok(reply)
        }));
    let sent = f.ask_host("messages.send", params).await;
    assert_eq!(sent["result"]["destination"], granted);
    let bad = f
        .ask_host("messages.send", json!({"destination": granted}))
        .await;
    assert_eq!(bad["error"]["data"]["code"], "invalid_request");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let (sender, request) = &seen[0];
    assert_eq!(sender.candidate, f.candidate);
    assert_eq!(sender.granted, [granted.clone()].into());
    assert_eq!(Some(sender.generation), f.generation());
    assert_eq!(sender.sha256.len(), 64);
    assert_eq!(request.text, "build finished");
    assert_eq!(sent["result"]["id"], request.id.to_string());
}

// keeps: G7 host API — requested but not granted at trust: every method refused.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn host_api_requests_without_grants_are_refused() {
    let f = Fixture::with(host_api_variant(&[])).await;
    f.bus();
    f.host
        .attach_records(std::sync::Arc::new(|_, _| panic!("never read")));
    for (method, params) in [
        ("records.search", json!({"query": "x"})),
        ("records.fetch", json!({"ref": {"id": "x"}})),
        ("events.publish", json!({"subject": "x"})),
        (
            "messages.send",
            json!({"destination": "seats/x", "text": "x"}),
        ),
    ] {
        let refused = f.ask_host(method, params).await;
        assert_eq!(
            refused["error"]["data"]["code"], "host_api_not_granted",
            "{method}"
        );
    }
}

// keeps: G7 host API / PluginHostApi — a request on a connection whose
// activation was superseded mid-call (disable then enable: A -> B -> A) is
// refused with provider_changed, never served under the old authority.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_host_request_after_the_activation_changed_is_refused_provider_changed() {
    let f = Fixture::with(host_api_variant(&["events.publish"])).await;
    f.bus();
    let host = f.host.clone();
    let tool = host
        .seat_tools()
        .iter()
        .find(|tool| tool.name.ends_with("_host"))
        .cloned()
        .unwrap();
    fs::write(&f.delay, b"").unwrap();
    let asked = tokio::task::spawn_blocking(move || {
        host.call_seat_tool(
            &tool,
            json!({"method": "events.publish", "params": {"subject": "late"}}),
            Instant::now() + Duration::from_secs(10),
        )
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    f.enable(false);
    f.enable(true);
    let call = asked.await.unwrap();
    assert!(
        call.is_err(),
        "the superseded call's result is refused: {call:?}"
    );
    let answers: Vec<_> = f
        .wait_for_hooks(1)
        .await
        .into_iter()
        .filter_map(|line| line.get("host_answer").cloned())
        .collect();
    assert_eq!(answers.len(), 1, "{answers:?}");
    assert_eq!(answers[0]["error"]["data"]["code"], "provider_changed");
}

impl Fixture {
    /// This plugin's measurements as the inventory listing reports them.
    fn measured(&self) -> Vec<bbt_plugin::registry::Sample> {
        self.registry
            .with_measurements(self.registry.refresh().unwrap())
            .into_iter()
            .find(|entry| entry.candidate.id == self.candidate)
            .unwrap()
            .measurements
    }
}

// keeps: #61 call and hook measurements — every dispatched call is measured
// with its host phases and outcome; a call held by the fixture plugin is
// measured at its real duration; an exhausted budget is a named failure;
// a busy connection is a named skip; hook deliveries carry their event and a
// delivery to a superseded activation is a named skip. No call, no sample.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn calls_and_hooks_are_measured_with_phases_outcomes_and_named_skips() {
    use bbt_plugin::registry::Outcome;
    let f = Fixture::new(false).await;
    assert!(f.measured().is_empty(), "nothing measured before a call");
    f.changes().await.unwrap();
    let first = f.measured();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].method, "repo_graph_changes_since");
    assert_eq!(first[0].outcome, Outcome::Ok);
    let phases: Vec<&str> = first[0].spans.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        phases,
        [
            "repo_graph_changes_since",
            "validate",
            "admit",
            "connect",
            "plugin",
            "result",
            "recheck"
        ]
    );
    assert!(first[0].spans[1..].iter().all(|s| s.depth == 1));
    let phase_total: f64 = first[0].spans[1..].iter().map(|s| s.ms).sum();
    assert!(phase_total <= first[0].ms + 0.5, "{first:?}");

    // The fixture holds the call for one second while the delay file exists.
    fs::write(&f.delay, b"").unwrap();
    let held = f.changes().await.unwrap();
    assert_eq!(held["next"], "1");
    let measured = f.measured();
    let slow = measured.last().unwrap();
    assert!(slow.ms >= 1000., "held call measured {} ms", slow.ms);
    let plugin = slow.spans.iter().find(|s| s.name == "plugin").unwrap();
    assert!(plugin.ms >= 1000., "{slow:?}");

    // A 300 ms deadline cuts the held call: a named failure at its budget.
    let cut = f
        .call_at(Instant::now() + Duration::from_millis(300))
        .await
        .unwrap_err();
    assert_eq!(cut.code, "deadline_exceeded");
    let failed = f.measured().last().unwrap().clone();
    assert_eq!(failed.outcome, Outcome::Failed);
    assert_eq!(failed.code.as_deref(), Some("deadline_exceeded"));
    assert!((250. ..1000.).contains(&failed.ms), "{failed:?}");

    // One request at a time on this connection: a second is a named skip.
    let held = {
        let f = (f.host.clone(), f.candidate.clone());
        tokio::task::spawn_blocking(move || {
            f.0.call(
                &f.1,
                Contract::RepoGraph,
                "changes_since",
                json!({"cursor": "0"}),
                Instant::now() + Duration::from_secs(10),
            )
        })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(f.changes().await.unwrap_err().code, "provider_busy");
    held.await.unwrap().unwrap();
    fs::remove_file(&f.delay).unwrap();
    let skipped: Vec<_> = f
        .measured()
        .into_iter()
        .filter(|s| s.outcome == Outcome::Skipped)
        .collect();
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].code.as_deref(), Some("provider_busy"));
    let listed = f.measured();
    assert!(
        listed[..listed.len() - 1]
            .iter()
            .all(|s| s.spans.is_empty()),
        "spans only on the newest listed sample"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hook_deliveries_are_measured_and_superseded_ones_are_named_skips() {
    use bbt_plugin::registry::Outcome;
    let hooks = json!([{"event":"PreToolUse","phase":"before","budget_ms":1000}]);
    let f = Fixture::with(Variant::hooks(
        hooks,
        "allow",
        approval(&["PreToolUse"], None),
    ))
    .await;
    let seat = Ulid::from(9_u128);
    f.host
        .notify(&HookEvent::harness("PreToolUse", Some(seat), json!({})));
    f.wait_for_outcome("allowed").await;
    let delivered = f.measured();
    assert_eq!(delivered.len(), 1, "{delivered:?}");
    assert_eq!(delivered[0].method, "hook");
    assert_eq!(delivered[0].hook.as_deref(), Some("PreToolUse"));
    assert_eq!(delivered[0].outcome, Outcome::Ok);
    assert!(delivered[0].spans.iter().any(|s| s.name == "plugin"));
    // A -> B -> A without a reconcile: the queued item's generation is stale.
    f.enable(false);
    f.enable(true);
    f.host
        .notify(&HookEvent::harness("PreToolUse", Some(seat), json!({})));
    f.wait_for_outcome("stale").await;
    let last = f.measured().last().unwrap().clone();
    assert_eq!(last.outcome, Outcome::Skipped);
    assert_eq!(last.code.as_deref(), Some("stale_generation"));
    assert_eq!(last.hook.as_deref(), Some("PreToolUse"));
}

// keeps: #61 trace — a trusted shape declaring trace is asked for spans; its
// spans merge in order inside the plugin phase at depth 2; a shape without
// trace contributes none even if the plugin sends some; malformed spans are
// dropped and counted as a named skip, never changing the host's timing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn declared_trace_spans_merge_inside_the_plugin_phase_and_bad_ones_are_counted() {
    let spans = json!([
        {"name":"lookup","start_ms":0.0,"ms":0.0},
        {"name":"encode","start_ms":0.0,"ms":0.0}
    ]);
    let variant = |declare_trace: bool, spans: Value| Variant {
        knobs: Knobs {
            declare_trace,
            spans: Some(spans),
            ..Knobs::default()
        },
        ..Variant::default()
    };
    let traced = Fixture::with(variant(true, spans.clone())).await;
    traced.changes().await.unwrap();
    let sample = traced.measured().pop().unwrap();
    let names: Vec<(&str, u32)> = sample
        .spans
        .iter()
        .map(|s| (s.name.as_str(), s.depth))
        .collect();
    let plugin = names.iter().position(|(n, _)| *n == "plugin").unwrap();
    assert_eq!(names[plugin + 1], ("lookup", 2), "{names:?}");
    assert_eq!(names[plugin + 2], ("encode", 2), "{names:?}");
    let window = sample.spans.iter().find(|s| s.name == "plugin").unwrap();
    assert!(sample.spans.iter().filter(|s| s.depth == 2).all(|s| {
        s.start_ms >= window.start_ms && s.start_ms + s.ms <= window.start_ms + window.ms
    }));
    assert!(sample.span_skip.is_none());
    drop(traced);

    let untraced = Fixture::with(variant(false, spans)).await;
    untraced.changes().await.unwrap();
    let sample = untraced.measured().pop().unwrap();
    assert!(
        sample.spans.iter().all(|s| s.depth < 2),
        "no trace declared, none merged"
    );
    assert!(sample.span_skip.is_none());
    drop(untraced);

    let malformed = Fixture::with(variant(
        true,
        json!([{"name":"ok","start_ms":0.0,"ms":0.0},{"name":7},{"name":"far","start_ms":0.0,"ms":1.0e9}]),
    ))
    .await;
    malformed.changes().await.unwrap();
    let sample = malformed.measured().pop().unwrap();
    assert_eq!(sample.outcome, bbt_plugin::registry::Outcome::Ok);
    assert!(sample.spans.iter().any(|s| s.name == "ok" && s.depth == 2));
    let skip = sample.span_skip.unwrap();
    assert_eq!((skip.code.as_str(), skip.count), ("trace_span_invalid", 2));
}

// keeps: #31 — measured budgets warn once, latch after three overruns, and
// a skipped hook does not execute; the account/control alert is not repeated.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn slow_hooks_warn_then_skip_with_one_account_control_alert() {
    let f = Fixture::with(Variant::hooks(
        json!([{"event":"PreToolUse","phase":"before","budget_ms":300}]),
        "slow",
        approval(&["PreToolUse"], Some(FailurePolicy::FailOpen)),
    ))
    .await;
    let bus = f.bus();
    let alerts = bus.subscribe(pull("account/control")).await.unwrap();
    let event = HookEvent::harness("PreToolUse", None, json!({}));
    for count in 1..=3 {
        let (verdict, elapsed) = f.decide(event.clone()).await;
        assert_eq!(verdict, Verdict::Allow);
        assert!(
            elapsed < Duration::from_millis(800),
            "hook did not respect its 300 ms deadline"
        );
        let entries = f.registry.refresh().unwrap();
        let entry = entries
            .iter()
            .find(|e| e.candidate.id == f.candidate)
            .unwrap();
        let value = serde_json::to_value(entry).unwrap();
        let warnings = value["hook_warnings"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            !warnings.is_empty(),
            "slow hook did not raise a registry warning"
        );
        let warning = &warnings[0];
        assert_eq!(warning["consecutive_overruns"], count);
        assert!(warning["elapsed_ms"].as_f64().unwrap() > warning["budget_ms"].as_f64().unwrap());
        assert_eq!(warning["skipped"], count == 3);
    }
    assert_eq!(f.hooks_received().len(), 3);
    let (_, elapsed) = f.decide(event.clone()).await;
    assert!(elapsed < Duration::from_millis(300));
    assert_eq!(f.hooks_received().len(), 3, "a skipped hook ran");
    assert!(
        f.host
            .hook_outcomes()
            .iter()
            .any(|o| o.code.as_deref() == Some("hook_budget_skipped"))
    );
    let control = bus
        .poll(&alerts, 16)
        .await
        .unwrap()
        .into_iter()
        .filter(|d| matches!(d, Delivery::Event { .. }))
        .count();
    assert_eq!(
        control, 1,
        "three overruns produce exactly one account/control line"
    );
    f.enable(true);
    f.reconcile().await;
    assert_eq!(f.decide(event).await.0, Verdict::Allow);
    assert_eq!(
        f.hooks_received().len(),
        4,
        "explicit re-enable did not clear skip"
    );
    assert_eq!(
        serde_json::to_value(&f.registry.refresh().unwrap()[0]).unwrap()["hook_warnings"][0]["consecutive_overruns"],
        1
    );
}
