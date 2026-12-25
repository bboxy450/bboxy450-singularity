// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
// License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
//! Wormhole v1. Provision into a new private directory per identity. Keep the
//! offline root directory (root.seed) separate. Each identity has seed (raw),
//! root (public hex), grant.json and revocations.jsonl (signed records).
//! Write the trusted node public key (lowercase hex from provision) to the
//! desktop's `pin` file before connecting. Provision each scoped client under
//! `<desktop>/groups/<canonical swarm ULID>`. Send only the returned JSON.
//! Hello carries key, grant, nonce. Welcome adds hello and signature to the
//! same fields for the node. Retain the original hello and welcome per link,
//! call admit on each request, then check_forward for mirror traffic. Check
//! actual object membership, live slot epoch and operation replay at dispatch.

#![allow(
    clippy::disallowed_methods,
    reason = "Offline provisioning and background link workers require synchronous identity file IO"
)]

use super::*;
use ed25519_dalek::SigningKey;
use serde_json::{Value, json};
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Principal {
    pub key: String,
    pub node: String,
    pub scopes: Vec<String>,
    pub swarm: Option<String>,
}

fn err(e: impl fmt::Display) -> String {
    e.to_string()
}

fn now() -> Result<u64, String> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(err)?
        .as_secs())
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(err)?;
    Ok(bytes)
}

fn public(s: &SigningKey) -> Key {
    Key(s.verifying_key().to_bytes())
}

fn create(path: &Path, bytes: &[u8]) -> Result<(), String> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut f| f.write_all(bytes))
        .map_err(err)
}

fn signer(path: &Path) -> Result<SigningKey, String> {
    let seed: [u8; 32] = fs::read(path)
        .map_err(err)?
        .try_into()
        .map_err(|_| "invalid seed length")?;
    Ok(SigningKey::from_bytes(&seed))
}

fn key(text: &str) -> Result<Key, String> {
    serde_json::from_value(json!(text)).map_err(err)
}

fn swarm_id(s: &str) -> Result<Ulid, String> {
    let id = Ulid::from_string(s).map_err(err)?;
    if id.to_string() != s {
        return Err("noncanonical swarm".into());
    }
    Ok(id)
}

/// Create a root on first use. The returned public key is safe to pin.
pub fn provision(
    root: &Path,
    role: &str,
    name: &str,
    scope: &str,
    swarm: Option<&str>,
    out: &Path,
) -> Result<String, String> {
    let kind = match role {
        "node" if swarm.is_none() => Kind::Node,
        "client" => Kind::Client,
        _ => return Err("expected node or client".into()),
    };
    let swarm = swarm.map(swarm_id).transpose()?;
    let scopes: Vec<_> = scope.split(',').map(|s| s.trim().to_owned()).collect();
    if name.trim().is_empty() || (swarm.is_some() && scopes.iter().any(|s| s == "control")) {
        return Err("invalid identity name or group scope".into());
    }
    if out.try_exists().map_err(err)? || out == root || root.starts_with(out) {
        return Err("identity must be new and separate from root".into());
    }
    if root.ancestors().any(|p| p.join("grant.json").exists()) {
        return Err("offline root inside identity".into());
    }
    let root_seed = root.join("root.seed");
    DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(root)
        .map_err(err)?;
    if !root_seed.try_exists().map_err(err)? {
        create(&root_seed, &random::<32>()?)?;
    }
    let issuer = signer(&root_seed)?;
    let seed = random::<32>()?;
    let subject = public(&SigningKey::from_bytes(&seed));
    let t = now()?;
    let grant = issue(
        Grant {
            v: 1,
            epoch: 1,
            id: Ulid::from_bytes(random()?),
            issuer: public(&issuer),
            subject,
            kind,
            name: name.into(),
            scopes,
            swarm,
            parent: None,
            role: None,
            not_before: t,
            expires_at: t + if swarm.is_some() { 90 } else { 365 } * DAY,
        },
        &issuer,
    )
    .map_err(err)?;
    let roots = RootSet::new(public(&issuer)).map_err(err)?;
    verify(
        std::slice::from_ref(&grant),
        &roots,
        &Revocations::default(),
        t,
    )
    .map_err(err)?;
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(parent)
            .map_err(err)?;
        if parent
            .canonicalize()
            .map_err(err)?
            .starts_with(root.canonicalize().map_err(err)?)
        {
            return Err("keep root separate from identities".into());
        }
    }
    DirBuilder::new().mode(0o700).create(out).map_err(err)?;
    create(&out.join("seed"), &seed)?;
    create(&out.join("root"), hex::encode(roots.active.0).as_bytes())?;
    create(
        &out.join("grant.json"),
        &serde_json::to_vec(&grant).map_err(err)?,
    )?;
    create(&out.join("revocations.jsonl"), b"")?;
    Ok(hex::encode(subject.0))
}

/// Append a root-signed revocation to one verifier's local log.
pub fn revoke(root: &Path, key: &str, dir: &Path) -> Result<(), String> {
    let issuer = signer(&root.join("root.seed"))?;
    let trust = Trust::load(dir)?;
    if trust.roots.active != public(&issuer) {
        return Err("wrong root".into());
    }
    let record = Revoke {
        v: 1,
        issuer: public(&issuer),
        subject: self::key(key)?,
        below_epoch: 2,
        issued_at: trust.time,
    };
    let mut line = serde_json::to_vec(&sign(record, &issuer).map_err(err)?).map_err(err)?;
    line.push(b'\n');
    OpenOptions::new()
        .append(true)
        .open(dir.join("revocations.jsonl"))
        .and_then(|mut f| f.write_all(&line))
        .map_err(err)
}

struct Trust {
    roots: RootSet,
    revoked: Revocations,
    time: u64,
}

fn read_key(path: &Path) -> Result<Key, String> {
    key(fs::read_to_string(path).map_err(err)?.trim())
}

impl Trust {
    fn load(dir: &Path) -> Result<Self, String> {
        let roots = RootSet::new(read_key(&dir.join("root"))?).map_err(err)?;
        let time = now()?;
        let mut revoked = Revocations::default();
        for line in fs::read_to_string(dir.join("revocations.jsonl"))
            .map_err(err)?
            .lines()
        {
            revoked
                .accept(&serde_json::from_str(line).map_err(err)?, &roots, time)
                .map_err(err)?;
        }
        Ok(Self {
            roots,
            revoked,
            time,
        })
    }

    fn authority(&self, msg: &Value, kind: Kind, group: bool) -> Result<Authority, String> {
        let grant = serde_json::from_value(msg["grant"].clone()).map_err(err)?;
        let a = verify(&[grant], &self.roots, &self.revoked, self.time).map_err(err)?;
        if a.kind != kind || a.swarm.is_some() != group || msg["key"] != json!(a.leaf) {
            return Err("wrong Wormhole identity".into());
        }
        Ok(a)
    }
}

fn identity(dir: &Path) -> Result<Value, String> {
    let grant: Signed<Grant> =
        serde_json::from_slice(&fs::read(dir.join("grant.json")).map_err(err)?).map_err(err)?;
    Ok(json!({"key":grant.record.subject,"grant":grant}))
}

fn challenge(dir: &Path) -> Result<Value, String> {
    let mut msg = identity(dir)?;
    msg["nonce"] = json!(hex::encode(random::<32>()?));
    Ok(msg)
}

fn transcript(label: &str, mut payload: Value) -> Result<Vec<u8>, String> {
    // Feature unification can enable serde_json's preserve_order on just one peer.
    payload.sort_all_objects();
    let mut bytes = format!("bboxy450/wormhole/v1/{label}\0").into_bytes();
    serde_json::to_writer(&mut bytes, &payload).map_err(err)?;
    Ok(bytes)
}

fn proof(dir: &Path, leaf: Key, bytes: &[u8]) -> Result<Value, String> {
    let secret = signer(&dir.join("seed"))?;
    if public(&secret) != leaf {
        return Err("key does not match grant".into());
    }
    Ok(json!(URL_SAFE_NO_PAD.encode(secret.sign(bytes).to_bytes())))
}

fn check(leaf: Key, bytes: &[u8], signature: &Value) -> Result<(), String> {
    verify_signature(leaf, bytes, signature.as_str().ok_or("missing proof")?).map_err(err)
}

fn desktop(trust: &Trust, hello: &Value) -> Result<Authority, String> {
    let _: RecordDigest = serde_json::from_value(hello["nonce"].clone()).map_err(err)?;
    trust.authority(hello, Kind::Client, false)
}

pub fn hello(dir: &Path) -> Result<Value, String> {
    let msg = challenge(dir)?;
    desktop(&Trust::load(dir)?, &msg)?;
    Ok(msg)
}

pub fn welcome(dir: &Path, hello: &Value) -> Result<Value, String> {
    let trust = Trust::load(dir)?;
    desktop(&trust, hello)?;
    let mut msg = challenge(dir)?;
    let node = trust.authority(&msg, Kind::Node, false)?;
    msg["hello"] = hello.clone();
    msg["signature"] = proof(dir, node.leaf, &transcript("node", msg.clone())?)?;
    Ok(msg)
}

// Both sides keep the original challenges. Never select a session from a request.
fn session(
    dir: &Path,
    trust: &Trust,
    hello: &Value,
    welcome: &Value,
    local: Kind,
) -> Result<(Authority, Key), String> {
    let client = desktop(trust, hello)?;
    let node = trust.authority(welcome, Kind::Node, false)?.leaf;
    let _: RecordDigest = serde_json::from_value(welcome["nonce"].clone()).map_err(err)?;
    if welcome["hello"] != *hello {
        return Err("wrong challenge".into());
    }
    let own = identity(dir)?;
    match local {
        Kind::Node if own["grant"] == welcome["grant"] => (),
        Kind::Client if own["grant"] == hello["grant"] && read_key(&dir.join("pin"))? == node => (),
        _ => return Err("wrong local identity or node pin".into()),
    }
    let mut unsigned = welcome.clone();
    unsigned
        .as_object_mut()
        .ok_or("invalid welcome")?
        .remove("signature");
    check(node, &transcript("node", unsigned)?, &welcome["signature"])?;
    Ok((client, node))
}

pub fn prove(dir: &Path, hello: &Value, welcome: &Value) -> Result<Value, String> {
    let (client, _) = session(dir, &Trust::load(dir)?, hello, welcome, Kind::Client)?;
    Ok(json!({"signature":proof(dir,client.leaf,&transcript("client",welcome.clone())?)?}))
}

fn principal(a: Authority, node: Key) -> Principal {
    Principal {
        key: hex::encode(a.leaf.0),
        node: hex::encode(node.0),
        scopes: a.scopes,
        swarm: a.swarm.map(|s| s.to_string()),
    }
}

pub fn admit(
    dir: &Path,
    hello: &Value,
    welcome: &Value,
    proof: &Value,
) -> Result<Principal, String> {
    let (client, node) = session(dir, &Trust::load(dir)?, hello, welcome, Kind::Node)?;
    check(
        client.leaf,
        &transcript("client", welcome.clone())?,
        &proof["signature"],
    )?;
    Ok(principal(client, node))
}

fn mirror(
    dir: &Path,
    local: Kind,
    welcome: &Value,
    request: &Value,
    group: &Value,
) -> Result<(Authority, Key, Vec<u8>), String> {
    let trust = Trust::load(dir)?;
    let (client, node) = session(dir, &trust, &welcome["hello"], welcome, local)?;
    let mut a = trust.authority(group, Kind::Client, true)?;
    let required = match request["method"].as_str() {
        Some("summary" | "questions" | "follow") => "view",
        Some("answer" | "answer_status") => "answer",
        _ => return Err("method unavailable to mirrors".into()),
    };
    let swarm = a.swarm.ok_or("missing group swarm")?.to_string();
    if request["swarm"] != swarm
        || a.scopes.iter().any(|s| s == "control")
        || ["slot", "slot_epoch"]
            .iter()
            .any(|&k| request[k].as_str().is_none_or(str::is_empty))
        || !(request["node"] == json!(node)
            || (request["method"] == "summary" && request.get("node").is_none()))
    {
        return Err("wrong mirror target or scope".into());
    }
    a.scopes.retain(|s| client.scopes.contains(s));
    if !a.scopes.iter().any(|s| s == required) {
        return Err("missing mirror scope".into());
    }
    let bytes = transcript("group", json!([welcome, &group["grant"], request]))?;
    Ok((a, node, bytes))
}

pub fn forward(dir: &Path, swarm: &str, welcome: &Value, request: &Value) -> Result<Value, String> {
    let path = dir.join("groups").join(swarm_id(swarm)?.to_string());
    let mut group = identity(&path)?;
    if request["swarm"] != swarm {
        return Err("wrong swarm".into());
    }
    let (a, _, bytes) = mirror(dir, Kind::Client, welcome, request, &group)?;
    group["signature"] = proof(&path, a.leaf, &bytes)?;
    Ok(group)
}

/// Use only after admit on the same live attachment.
pub fn check_forward(
    dir: &Path,
    welcome: &Value,
    request: &Value,
    proof: &Value,
) -> Result<Principal, String> {
    let (a, node, bytes) = mirror(dir, Kind::Node, welcome, request, proof)?;
    check(a.leaf, &bytes, &proof["signature"])?;
    Ok(principal(a, node))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SWARM: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV";

    struct Home(std::path::PathBuf);
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn home() -> Home {
        let p = std::env::temp_dir().join(hex::encode(random::<16>().unwrap()));
        DirBuilder::new().mode(0o700).create(&p).unwrap();
        Home(p)
    }

    #[test]
    fn fresh_pinned_mutual_proof_and_live_revocation() -> Result<(), String> {
        let home = home();
        let root = home.0.join("root");
        let node = home.0.join("node");
        let desk = home.0.join("desk");
        let n = provision(&root, "node", "host", "view", None, &node)?;
        let d = provision(&root, "client", "desktop", "view,control", None, &desk)?;
        assert!(provision(&root, "client", "other", "view", None, &desk).is_err());
        assert!(!desk.join("root.seed").exists());
        let h = hello(&desk)?;
        assert_ne!(h["nonce"], hello(&desk)?["nonce"]);
        let w = welcome(&node, &h)?;
        let other = welcome(&node, &h)?;
        assert_ne!(w["nonce"], other["nonce"]);
        assert!(prove(&desk, &h, &w).is_err());
        let pin = desk.join("pin");
        create(&pin, d.as_bytes())?;
        assert!(prove(&desk, &h, &w).is_err());
        fs::write(pin, &n).map_err(err)?;
        let mut changed = w.clone();
        changed["nonce"] = other["nonce"].clone();
        assert!(prove(&desk, &h, &changed).is_err());
        assert!(prove(&desk, &hello(&desk)?, &w).is_err());
        let p = prove(&desk, &h, &w)?;
        assert!(admit(&node, &h, &other, &p).is_err());
        assert!(admit(&node, &h, &w, &w).is_err());
        let who = admit(&node, &h, &w, &p)?;
        assert_eq!(who.key, d);
        assert_eq!(who.node, n);
        assert_eq!(who.scopes, ["view", "control"]);
        revoke(&root, &d, &node)?;
        assert!(admit(&node, &h, &w, &p).unwrap_err().contains("revoked"));
        assert!(welcome(&node, &h).is_err());
        revoke(&root, &n, &desk)?;
        assert!(prove(&desk, &h, &w).is_err());
        Ok(())
    }

    #[test]
    fn mirror_binds_session_slot_swarm_and_exact_payload() -> Result<(), String> {
        let home = home();
        let root = home.0.join("root");
        let node = home.0.join("node");
        let desk = home.0.join("desk");
        let n = provision(&root, "node", "host", "view", None, &node)?;
        provision(&root, "client", "desk", "view,answer,control", None, &desk)?;
        create(&desk.join("pin"), n.as_bytes())?;
        let group = desk.join("groups").join(SWARM);
        assert!(provision(&root, "client", "group", "control", Some(SWARM), &group).is_err());
        let g = provision(&root, "client", "group", "view,answer", Some(SWARM), &group)?;
        assert!(hello(&group).is_err());
        let h = hello(&desk)?;
        let w = welcome(&node, &h)?;
        let p = prove(&desk, &h, &w)?;
        admit(&node, &h, &w, &p)?;
        let req = json!({"method":"follow","node":n,"swarm":SWARM,"slot":"phone","slot_epoch":"a","seat":"one"});
        let f = forward(&desk, SWARM, &w, &req)?;
        let who = check_forward(&node, &w, &req, &f)?;
        assert_eq!(who.key, g);
        assert_eq!(who.scopes, ["view", "answer"]);
        assert_eq!(who.swarm.as_deref(), Some(SWARM));
        assert!(check_forward(&node, &welcome(&node, &h)?, &req, &f).is_err());
        for field in ["node", "swarm", "slot", "slot_epoch", "seat"] {
            let mut changed = req.clone();
            changed[field] = json!("two");
            assert!(check_forward(&node, &w, &changed, &f).is_err());
        }
        for method in ["answer", "answer_status"] {
            let mut changed = req.clone();
            changed["method"] = json!(method);
            let receipt = forward(&desk, SWARM, &w, &changed)?;
            check_forward(&node, &w, &changed, &receipt)?;
        }
        for method in ["status", "input", "take", "resize", "stop", "unknown"] {
            let mut changed = req.clone();
            changed["method"] = json!(method);
            assert!(forward(&desk, SWARM, &w, &changed).is_err());
        }
        revoke(&root, &g, &node)?;
        assert!(check_forward(&node, &w, &req, &f).is_err());
        admit(&node, &h, &w, &p)?;
        Ok(())
    }
}
