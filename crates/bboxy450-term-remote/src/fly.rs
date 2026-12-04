// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-Respectful-Slop-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! A Fly.io app as a machine: the carrier, and bringing one machine up when
//! nothing answers. Everything goes through the user's own `fly` CLI and its
//! sign-in; this crate holds no token and calls no API.
//!
//! `up` is the cloud half of "works out of the box": an app that does not
//! exist is created, an app with no machine gets one, a stopped machine is
//! started. A machine costs money while it runs, so each of those is said on
//! stderr before it happens.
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

fn machines(app: &str) -> io::Result<Vec<(String, String)>> {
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
            run(&["apps", "create", app])?;
            Vec::new()
        }
    };
    if found.iter().any(|(_, state)| state == "started") {
        return Ok("started");
    }
    let done = if let Some((id, _)) = found.first() {
        eprintln!("bboxy450-term-remote: starting Fly machine {id} of {app}");
        run(&["machine", "start", id, "-a", app])?;
        "woken"
    } else {
        eprintln!(
            "bboxy450-term-remote: creating a Fly machine in {app} ({IMAGE}); it costs money while it runs"
        );
        run(&[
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
        ])?;
        "created"
    };
    for _ in 0..60 {
        if machines(app)?.iter().any(|(_, state)| state == "started") {
            return Ok(done);
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        format!("no machine of Fly app {app} started within a minute"),
    ))
}
