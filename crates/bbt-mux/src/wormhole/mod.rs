// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
// License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
//! Instance ingress. The remote bridge never inherits GUI or operator admission.
mod hosts;
mod projection;
pub use hosts::{call, connect, disconnect, machines};
pub(crate) use hosts::{mirrors, phone_call};

use crate::logic::LogicClient;
use bboxy450_seat_keys::wormhole as auth;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    sync::watch,
    time::timeout,
};
use ulid::Ulid;
const FRAME: usize = 65536;
const HANDSHAKE: Duration = Duration::from_secs(5);
type Reply = Result<Value, String>;
type Owners = Mutex<HashMap<String, (String, watch::Sender<bool>)>>;

pub(crate) struct Instances(Option<tokio::task::JoinHandle<()>>);
impl Drop for Instances {
    fn drop(&mut self) {
        if let Some(task) = self.0.take() {
            task.abort();
        }
    }
}

struct Server {
    client: LogicClient,
    identity: PathBuf,
    epoch: String,
    owners: Owners,
}

pub(crate) fn start(
    rt: &tokio::runtime::Handle,
    client: LogicClient,
    run: &Path,
) -> io::Result<Instances> {
    let dir = run.join("wormhole");
    let identity = dir.join("identity");
    if !identity.is_dir() {
        return Ok(Instances(None));
    }
    let meta = dir.symlink_metadata()?;
    if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o022 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "unsafe instance directory",
        ));
    }
    let path = dir.join("instance.sock");
    if let Ok(meta) = path.symlink_metadata() {
        if !meta.file_type().is_socket()
            || meta.uid() != unsafe { libc::geteuid() }
            || std::os::unix::net::UnixStream::connect(&path).is_ok()
        {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                "instance endpoint occupied",
            ));
        }
        std::fs::remove_file(&path)?;
    }
    let _enter = rt.enter();
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    let server = Arc::new(Server {
        client,
        identity,
        epoch: Ulid::new().to_string(),
        owners: Mutex::default(),
    });
    Ok(Instances(Some(rt.spawn(async move{
        let mut tasks=tokio::task::JoinSet::new();
        loop {
            tokio::select!{
                accepted=listener.accept()=>{
                    let Ok((stream,_))=accepted else {tokio::time::sleep(Duration::from_millis(100)).await;continue};
                    if tasks.len()>=128{continue;}
                    let state=server.clone();
                    tasks.spawn(async move{state.serve(stream).await;});
                }
                _=tasks.join_next(), if !tasks.is_empty()=>{}
            }
        }
    }))))
}

type Wire = BufReader<UnixStream>;
async fn read(w: &mut Wire) -> Reply {
    let mut line = Vec::new();
    w.take(FRAME as u64)
        .read_until(b'\n', &mut line)
        .await
        .map_err(|e| e.to_string())?;
    if line.last() != Some(&b'\n') {
        return Err("incomplete or oversized request".into());
    }
    serde_json::from_slice(&line).map_err(|_| "invalid request".into())
}
async fn send(w: &mut Wire, value: Value) -> Result<(), String> {
    let mut data = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
    if data.len() >= FRAME {
        data = br#"{"error":"frame_too_large"}"#.to_vec();
    }
    data.push(b'\n');
    timeout(HANDSHAKE, w.get_mut().write_all(&data))
        .await
        .map_err(|_| "stalled reader")?
        .map_err(|e| e.to_string())
}

struct Session {
    hello: Value,
    welcome: Value,
    proof: Value,
    key: String,
    node: String,
    id: String,
}

impl Server {
    async fn handshake(&self, w: &mut Wire) -> Result<Session, String> {
        let intro = read(w).await?;
        if intro["type"] != "hello" || intro["version"] != 1 {
            return Err("update_needed".into());
        }
        let hello = intro["client"].clone();
        let welcome = auth::welcome(&self.identity, &hello)?;
        send(w,json!({"type":"welcome","version":1,"methods":["instance/1","gui/3"],"epoch":self.epoch,"server":welcome})).await?;
        let msg = read(w).await?;
        if msg["type"] != "proof" {
            return Err("proof_required".into());
        }
        let proof = msg["proof"].clone();
        let who = auth::admit(&self.identity, &hello, &welcome, &proof)?;
        if who.swarm.is_some() || !who.scopes.iter().any(|s| s == "view") {
            return Err("desktop_required".into());
        }
        Ok(Session {
            hello,
            welcome,
            proof,
            key: who.key,
            node: who.node,
            id: Ulid::new().to_string(),
        })
    }

    async fn serve(&self, stream: UnixStream) {
        let mut w = BufReader::new(stream);
        let session = match timeout(HANDSHAKE, self.handshake(&mut w)).await {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => {
                let _ = send(&mut w, json!({"error":e})).await;
                return;
            }
            Err(_) => return,
        };
        let s = &session;
        let (revoke, mut replaced) = watch::channel(false);
        if let Some((_, prev)) = self
            .owners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(s.key.clone(), (s.id.clone(), revoke))
        {
            let _ = prev.send(true);
        }
        let ready = json!({"type":"ready","node":s.node,"attachment":s.id});
        if send(&mut w, ready).await.is_ok() {
            loop {
                let msg = tokio::select! {
                    biased;
                    _=replaced.changed()=>break,
                    m=timeout(Duration::from_secs(32),read(&mut w))=>match m{Ok(Ok(msg))=>msg,_=>break}
                };
                let Ok(actor) = auth::admit(&self.identity, &s.hello, &s.welcome, &s.proof) else {
                    let _ = send(&mut w, json!({"error":"revoked"})).await;
                    break;
                };
                let result = self.dispatch(s, actor, msg).await;
                if *replaced.borrow() {
                    break;
                }
                let value = result.unwrap_or_else(|reason| json!({"error":reason}));
                if send(&mut w, value).await.is_err() {
                    break;
                }
            }
        }
        self.owners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, (id, _)| id != &s.id);
        let _ = self
            .client
            .wormhole_control(s.key.clone(), s.id.clone(), json!({"method":"disconnect"}))
            .await;
    }

    async fn dispatch(&self, s: &Session, actor: auth::Principal, msg: Value) -> Reply {
        let req = &msg["request"];
        let op = req["method"].as_str().ok_or("method_required")?;
        let phone = msg.get("forward").is_some();
        let required = permission(op, phone).ok_or("method_refused")?;
        if actor.key != s.key
            || actor.node != s.node
            || actor.swarm.is_some()
            || !has(&actor, "view")
            || !has(&actor, required)
        {
            return Err("scope_refused".into());
        }
        if op == "ping" {
            return Ok(json!({"node":s.node,"epoch":self.epoch}));
        }
        if req.get("node").is_some() || op != "summary" {
            if req["node"] != s.node {
                return Err("wrong_node".into());
            }
        }
        let principal = if phone {
            let group = auth::check_forward(&self.identity, &s.welcome, req, &msg["forward"])?;
            let target = req["swarm"].as_str().ok_or("swarm_required")?;
            if group.swarm.as_deref() != Some(target)
                || !has(&group, required)
                || !has(&group, "view")
                || has(&group, "control")
            {
                return Err("wrong_grant".into());
            }
            let slot = req["slot"]
                .as_str()
                .filter(|x| !x.is_empty() && x.len() <= 96)
                .ok_or("slot_required")?;
            req["slot_epoch"]
                .as_str()
                .filter(|x| !x.is_empty())
                .ok_or("slot_epoch_required")?;
            format!("phone:{}:{}:{}", s.key, group.key, slot)
        } else {
            s.key.clone()
        };
        if !self
            .owners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&s.key)
            .is_some_and(|x| x.0 == s.id)
        {
            return Err("stale_attachment".into());
        }
        let mut out = match op {
            "summary" | "questions" | "follow" | "answer" | "answer_status" => {
                projection::dispatch(&self.client, &principal, req, phone).await?
            }
            _ => {
                self.client
                    .wormhole_control(principal.clone(), s.id.clone(), req.clone())
                    .await?
            }
        };
        if op == "follow" && !phone && has(&actor, "control") {
            let mut state = req.clone();
            state["method"] = json!("control");
            if let Ok(metadata) = self
                .client
                .wormhole_control(principal, s.id.clone(), state)
                .await
            {
                out["revision"] = metadata["revision"].clone();
                out["control"] = metadata;
            }
        }
        if let Some(obj) = out.as_object_mut() {
            obj.insert("node".into(), json!(s.node));
            obj.insert("epoch".into(), json!(self.epoch));
        }
        Ok(out)
    }
}
fn has(actor: &auth::Principal, scope: &str) -> bool {
    actor.scopes.iter().any(|s| s == scope)
}
fn permission(op: &str, phone: bool) -> Option<&'static str> {
    match op {
        "summary" | "questions" | "follow" => Some("view"),
        "answer" | "answer_status" => Some("answer"),
        "ping" if !phone => Some("view"),
        "control" | "take" | "release" | "input" | "resize" | "status" if !phone => Some("control"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wormhole_phone_is_an_explicit_subset() {
        for method in [
            "input", "resize", "control", "take", "spawn", "harness", "steer", "stop", "close",
            "status", "ping",
        ] {
            assert_eq!(permission(method, true), None);
        }
        for method in ["summary", "questions", "follow", "answer", "answer_status"] {
            assert_eq!(permission(method, true), permission(method, false));
            assert!(permission(method, true).is_some());
        }
        for method in ["spawn", "app", "window", "claim", "harness", "debug"] {
            assert_eq!(permission(method, false), None);
        }
    }
}
