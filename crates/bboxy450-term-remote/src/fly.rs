// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! A Fly.io app as a machine: the carrier, and bringing one machine up when
//! nothing answers. Everything goes through the user's own `fly` CLI and its
//! sign-in; this crate holds no token and calls no API.
//!
//! `up` is the cloud half of "works out of the box": an app that does not
//! exist is created, an app with no machine gets one with a volume for its
//! home, a stopped machine is started. A machine costs money while it
//! exists, so each of those is said on stderr before it happens.
use std::io;
use std::process::{Command, Stdio};

/// The image a created machine runs: Debian with Node, so the ACP adapters
/// (npm packages) install on first use.
const IMAGE: &str = "node:22-bookworm";

fn fly() -> Command {
    Command::new(std::env::var("BBOXY450_FLY").unwrap_or_else(|_| "fly".into()))
}

/// `fly ssh console` splits and execs its command, hence the `sh -c` line.
pub fn carrier(app: &str, line: &str) -> Command {
    let mut c = fly();
    c.args(["ssh", "console", "-q", "-a", app, "-C", line]);
    c
}

fn run(args: &[&str]) -> io::Result<String> {
    let out = fly().args(args).stdin(Stdio::null()).output()?;
    if !out.status.success() {
        return Err(io::Error::other(format!(
            "fly {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// (id, state, region) of each machine of `app`.
fn machines(app: &str) -> io::Result<Vec<(String, String, String)>> {
    let list: serde_json::Value =
        serde_json::from_str(&run(&["machine", "list", "-a", app, "--json"])?)
            .map_err(io::Error::other)?;
    Ok(list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            Some((
                m["id"].as_str()?.to_owned(),
                m["state"].as_str()?.to_owned(),
                m["region"].as_str().unwrap_or("").to_owned(),
            ))
        })
        .collect())
}

/// Make sure `app` has one started machine; returns what was done.
pub fn up(app: &str) -> io::Result<&'static str> {
    let found = match machines(app) {
        Ok(found) => found,
        Err(_) => {
            eprintln!("bboxy450-term-remote: creating Fly app {app}");
            // fly needs an organization when nobody is at the terminal:
            // FLY_ORG when set, else the account's own.
            if std::env::var_os("FLY_ORG").is_some() {
                run(&["apps", "create", app])?;
            } else {
                run(&["apps", "create", app, "--org", "personal"])?;
            }
            Vec::new()
        }
    };
    if found.iter().any(|(_, state, _)| state == "started") {
        return Ok("started");
    }
    let done = if let Some((id, _, _)) = found.first() {
        eprintln!("bboxy450-term-remote: starting Fly machine {id} of {app}");
        run(&["machine", "start", id, "-a", app])?;
        "woken"
    } else {
        eprintln!(
            "bboxy450-term-remote: creating a Fly machine in {app} ({IMAGE}, 10 GB home volume); it costs money while it exists"
        );
        let machine = [
            "machine",
            "run",
            IMAGE,
            "sleep",
            "inf",
            "-a",
            app,
            "--detach",
            "--vm-size",
            "shared-cpu-2x",
            "--vm-memory",
            "2048",
        ];
        // A machine's disk is reset by every stop, so its home is a volume.
        // A volume needs a region and only a machine tells which one is
        // nearest: a first machine finds it, the kept one mounts /root.
        run(&machine)?;
        let scout = machines(app)?;
        let (id, _, region) = scout
            .first()
            .ok_or_else(|| io::Error::other("fly created no machine"))?;
        run(&[
            "volumes", "create", "home", "-a", app, "--region", region, "--size", "10", "--yes",
        ])?;
        run(&["machine", "destroy", id, "-a", app, "--force"])?;
        let mut kept = machine.to_vec();
        kept.extend(["--region", region, "--volume", "home:/root"]);
        run(&kept)?;
        "created"
    };
    for _ in 0..60 {
        if machines(app)?
            .iter()
            .any(|(_, state, _)| state == "started")
        {
            return Ok(done);
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        format!("no machine of Fly app {app} started within a minute"),
    ))
}
