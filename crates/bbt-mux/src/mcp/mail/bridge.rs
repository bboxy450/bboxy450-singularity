// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Track only native bridges started by this mux; retain the stdin pipe until stop or expiry.
use super::{Call, Invocation, SeatActor, error, success};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, hash_map::Entry},
    ffi::OsString,
    process::Stdio,
    sync::{LazyLock, Mutex},
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::sync::oneshot;
use ulid::Ulid;

struct Bridge {
    owner: SeatActor,
    args: Vec<String>,
    data: Value,
    stop: Option<oneshot::Sender<()>>,
}

static BRIDGES: LazyLock<Mutex<HashMap<Ulid, Bridge>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

struct Reservation(Ulid);

impl Drop for Reservation {
    fn drop(&mut self) {
        BRIDGES.lock().unwrap().remove(&self.0);
    }
}

pub(super) async fn execute(actor: &SeatActor, call: &Call, invocation: Invocation) -> Value {
    execute_with(actor, call, invocation, crate::machines::mail_executable()).await
}

async fn execute_with(
    actor: &SeatActor,
    call: &Call,
    invocation: Invocation,
    executable: OsString,
) -> Value {
    let op = call.op_id;
    if call.tool != "mail_bridge" {
        let Some(id) = call.args["bridge_id"]
            .as_str()
            .and_then(|id| id.parse().ok())
        else {
            return error(op, "mail_command_failed", "invalid bridge ID");
        };
        let mut bridges = BRIDGES.lock().unwrap();
        let Some(bridge) = bridges.get_mut(&id) else {
            return error(op, "bridge_inactive", "this bridge is no longer running");
        };
        if bridge.owner != *actor {
            return error(
                op,
                "forbidden",
                "only the owning seat generation can manage this bridge",
            );
        }
        if call.tool == "mail_bridge_stop"
            && let Some(stop) = bridge.stop.take()
        {
            let _ = stop.send(());
            bridge.data["state"] = json!("stopping");
        }
        return success(op, bridge.data.clone());
    }

    let seconds = match call.args.get("lease_seconds") {
        Some(value) => match value.as_u64() {
            Some(value @ 1..=86400) => value,
            _ => {
                return error(
                    op,
                    "mail_command_failed",
                    "bridge lease must be 1 to 86400 seconds",
                );
            }
        },
        None => 3600,
    };
    let data = json!({
        "bridge_id":op,"mailbox":invocation.mailbox,"lease_seconds":seconds,"state":"starting"
    });
    let (stop, cancel) = oneshot::channel();
    {
        let mut bridges = BRIDGES.lock().unwrap();
        match bridges.entry(op) {
            Entry::Occupied(existing) => {
                let bridge = existing.get();
                return if bridge.owner != *actor {
                    error(
                        op,
                        "forbidden",
                        "the bridge belongs to another seat generation",
                    )
                } else if bridge.args != invocation.args || bridge.data["lease_seconds"] != seconds
                {
                    error(op, "op_id_reused", "the bridge start arguments differ")
                } else {
                    success(op, bridge.data.clone())
                };
            }
            Entry::Vacant(entry) => entry.insert(Bridge {
                owner: actor.clone(),
                args: invocation.args.clone(),
                data,
                stop: Some(stop),
            }),
        };
    }
    let reservation = Reservation(op);
    let (ready, result) = oneshot::channel();
    tokio::spawn(run(
        reservation,
        invocation,
        executable,
        Duration::from_secs(seconds),
        ready,
        cancel,
    ));
    match result.await {
        Ok(Ok(data)) => success(op, data),
        Ok(Err(reason)) => error(op, "mail_command_failed", reason),
        Err(_) => error(op, "mail_unavailable", "mail bridge stopped during startup"),
    }
}

async fn run(
    reservation: Reservation,
    invocation: Invocation,
    executable: OsString,
    lease: Duration,
    ready: oneshot::Sender<Result<Value, &'static str>>,
    mut cancel: oneshot::Receiver<()>,
) {
    let id = reservation.0;
    let child = tokio::process::Command::new(executable)
        .args(invocation.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn();
    let Ok(mut child) = child else {
        let _ = ready.send(Err("could not start bboxy-mail"));
        return;
    };
    let stdout = child.stdout.take().expect("stdout is piped");
    let mut output = BufReader::new(stdout).take(8192);
    let mut line = Vec::new();
    let read = tokio::select! {
        _ = &mut cancel => return,
        result = tokio::time::timeout(invocation.timeout, output.read_until(b'\n', &mut line)) => result,
    };
    let Ok(Ok(1..)) = read else {
        let _ = ready.send(Err("bboxy-mail did not report ready listeners"));
        return;
    };
    let Ok(info @ Value::Object(_)) = serde_json::from_slice::<Value>(&line) else {
        let _ = ready.send(Err("bboxy-mail returned invalid bridge listeners"));
        return;
    };
    let data = {
        let mut bridges = BRIDGES.lock().unwrap();
        let bridge = bridges.get_mut(&id).expect("bridge reservation is held");
        if bridge.stop.is_none() {
            return;
        }
        bridge.data["state"] = json!("running");
        bridge.data["listeners"] = info;
        bridge.data.clone()
    };
    let _ = ready.send(Ok(data));
    let stdin = child.stdin.take();
    tokio::select! {
        _ = &mut cancel => {}
        _ = tokio::time::sleep(lease) => {}
        _ = child.wait() => return,
    }
    drop(stdin);
    if tokio::time::timeout(Duration::from_secs(2), child.wait())
        .await
        .is_err()
    {
        let _ = child.kill().await;
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::mcp::mail::find;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn real_bridge_child_ignores_retry_and_closes_its_pipe() {
        let directory = tempfile::tempdir().unwrap();
        let binary = directory.path().join("bboxy-mail");
        let starts = directory.path().join("starts");
        let ended = directory.path().join("ended");
        std::fs::write(
            &binary,
            r#"#!/bin/sh
dir=${0%/*}
printf 'start\n' >> "$dir/starts"
printf '%s\n' '{"imap":"127.0.0.1:11143","smtp":"127.0.0.1:11025"}'
while IFS= read -r unused; do :; done
: > "$dir/ended"
"#,
        )
        .unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
        let binary = binary.into_os_string();
        let op = Ulid::new();
        let seat = Ulid::new();
        let actor: SeatActor = serde_json::from_value(json!({
            "seat_id": seat, "swarm_id": Ulid::new(), "process_generation": 1,
            "role": {"name":"solo", "class":"oracle"}, "grant_epoch":1, "issuer_kind":"local-dev"
        }))
        .unwrap();
        let call = Call {
            op_id: op,
            tool: "mail_bridge".into(),
            args: json!({"lease_seconds":5}),
        };
        let invoke = |call: &Call| find(&call.tool).unwrap().invocation(&call.args).unwrap();
        let running = execute_with(&actor, &call, invoke(&call), binary.clone()).await;
        assert_eq!(
            running["structuredContent"]["state"], "running",
            "{running}"
        );
        let replay = execute_with(&actor, &call, invoke(&call), binary.clone()).await;
        assert_eq!(
            replay["structuredContent"]["bridge_id"],
            running["structuredContent"]["bridge_id"]
        );
        assert_eq!(std::fs::read_to_string(starts).unwrap(), "start\n");
        let stop = Call {
            op_id: Ulid::new(),
            tool: "mail_bridge_stop".into(),
            args: json!({"bridge_id":op}),
        };
        let replacement = SeatActor {
            process_generation: 2,
            ..actor.clone()
        };
        let denied = execute_with(&replacement, &stop, invoke(&stop), binary.clone()).await;
        assert_eq!(
            denied["structuredContent"]["error"]["code"], "forbidden",
            "{denied}"
        );
        let stopping = execute_with(&actor, &stop, invoke(&stop), binary).await;
        assert_eq!(stopping["structuredContent"]["state"], "stopping");
        tokio::time::timeout(Duration::from_secs(4), async {
            while BRIDGES.lock().unwrap().contains_key(&op) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert!(ended.exists());
    }
}
