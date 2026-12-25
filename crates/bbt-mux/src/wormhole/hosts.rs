// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
// License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
//! Desktop and phone callers use separate private endpoints to the same node.
use super::{FRAME, Reply};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

fn machine_dir(run: &Path, name: &str) -> Result<PathBuf, String> {
    if name.is_empty()
        || name.len() > 64
        || name.starts_with('.')
        || !name
            .bytes()
            .all(|x| x.is_ascii_alphanumeric() || b"_-.".contains(&x))
    {
        return Err("invalid machine".into());
    }
    Ok(run.join("wormhole/machines").join(name))
}
fn pin(run: &Path, name: &str) -> Result<String, String> {
    let key =
        fs::read_to_string(machine_dir(run, name)?.join("pin")).map_err(|_| "unpaired host")?;
    let key = key.trim();
    if key.len() != 64
        || !key
            .bytes()
            .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase())
    {
        return Err("invalid host key".into());
    }
    Ok(key.to_owned())
}

/// One host per verified node. Choose the same alias on each refresh.
pub fn machines(run: &Path) -> Vec<String> {
    let mut hosts: Vec<_> = fs::read_dir(run.join("wormhole/machines"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|n| machine_dir(run, n).is_ok_and(|p| p.join("machine.json").is_file()))
        .collect();
    hosts.sort();
    let mut seen = std::collections::BTreeSet::new();
    hosts.retain(|name| pin(run, name).is_ok_and(|key| seen.insert(key)));
    hosts
}
pub(crate) fn mirrors(run: &Path) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for name in machines(run) {
        let Ok(path) = machine_dir(run, &name) else {
            continue;
        };
        let Some(config) = fs::read(path.join("machine.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        else {
            continue;
        };
        if let Some(swarms) = config["mirrors"].as_array() {
            for id in swarms.iter().filter_map(Value::as_str) {
                if id.parse::<ulid::Ulid>().is_ok() {
                    pairs.push((name.clone(), id.to_owned()))
                }
            }
        }
    }
    pairs
}

fn exchange(run: &Path, machine: &str, mut request: Value, phone: bool) -> Reply {
    let key = pin(run, machine)?;
    if let Some(node) = request.get("node")
        && node != &key
    {
        return Err("wrong_node".into());
    }
    let root = run.join("wormhole");
    let cap = fs::read_to_string(root.join("hosts").join(format!("{machine}.cap")))
        .map_err(|_| "disconnected")?;
    let obj = request.as_object_mut().ok_or("invalid request")?;
    obj.insert("local_cap".into(), json!(cap.trim()));
    obj.entry("id").or_insert_with(|| json!(ulid::Ulid::new()));
    let mut data = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
    if data.len() >= FRAME {
        return Err("request_too_large".into());
    }
    data.push(b'\n');
    let path = root
        .join(if phone { "phones" } else { "hosts" })
        .join(format!("{machine}.sock"));
    let mut stream = UnixStream::connect(path).map_err(|_| "disconnected")?;
    let deadline = Some(Duration::from_secs(7));
    stream
        .set_read_timeout(deadline)
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(deadline)
        .map_err(|e| e.to_string())?;
    stream.write_all(&data).map_err(|_| "outcome_unknown")?;
    data.clear();
    BufReader::new(stream)
        .take(FRAME as u64)
        .read_until(b'\n', &mut data)
        .map_err(|_| "outcome_unknown")?;
    if data.last() != Some(&b'\n') {
        return Err("outcome_unknown".into());
    }
    let reply: Value = serde_json::from_slice(&data).map_err(|_| "invalid reply")?;
    if let Some(reason) = reply["error"].as_str() {
        return Err(reason.into());
    }
    if request["method"] != "disconnect" && reply["node"] != key {
        return Err("wrong_node".into());
    }
    Ok(reply)
}
pub fn call(run: &Path, machine: &str, req: Value) -> Reply {
    exchange(run, machine, req, false)
}
pub(crate) fn phone_call(run: &Path, machine: &str, req: Value) -> Reply {
    exchange(run, machine, req, true)
}
pub fn disconnect(run: &Path, machine: &str) -> Result<(), String> {
    call(run, machine, json!({"method":"disconnect"})).map(drop)
}
pub fn connect(run: &Path, machine: &str) -> Result<(), String> {
    if !machines(run).iter().any(|n| n == machine) {
        return Err("unknown or duplicate host".into());
    }
    if call(run, machine, json!({"method":"ping"})).is_ok() {
        return Ok(());
    }
    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("bboxy450-term-remote");
    let mut child = Command::new(exe)
        .arg("instance-client")
        .arg("--run-dir")
        .arg(run)
        .arg("--machine")
        .arg(machine)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wormhole_name_never_escapes_runtime() {
        for name in ["", "/", "..", "a/../b", "./", "a\0", "../x", "a b"] {
            assert!(machine_dir(Path::new("/"), name).is_err())
        }
        assert!(machine_dir(Path::new("/"), "us-west.1").is_ok());
    }
}
