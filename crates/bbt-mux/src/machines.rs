// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The machines in the operator's Settings file (`[machines.<id>]` in
//! `~/.config/bboxy/config.toml`, written by the app's Settings → Machines).
//! Mux only reads them: `machine_list` shows them to an Oracle and
//! `seat_spawn machine` turns one into a launch transport.
use bbt_ui_model::transport::{Transport, remote_directory};

/// A machine as Settings keeps it under `[machines.<id>]`: where
/// bboxy450-harness seats can run besides this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    pub id: String,
    pub kind: String,
    pub route: String,
    pub port: Option<u16>,
    pub key: Option<String>,
    pub directory: String,
}
/// The ssh hosts and Fly.io apps in a Settings file, by id. Entries that
/// would not validate, and plugin transports, are left out.
pub fn machines(config: &str) -> Result<Vec<Machine>, String> {
    let doc: toml::Table = config.parse().map_err(|e| format!("Settings: {e}"))?;
    let Some(table) = doc.get("machines").and_then(toml::Value::as_table) else {
        return Ok(vec![]);
    };
    Ok(table
        .iter()
        .filter_map(|(id, entry)| {
            let text = |key: &str| entry.get(key).and_then(toml::Value::as_str);
            let kind = text("via").unwrap_or("ssh");
            let machine = Machine {
                id: id.clone(),
                kind: kind.into(),
                route: text("connect")?.into(),
                port: (kind == "ssh")
                    .then(|| text("port").unwrap_or("22").parse().ok())
                    .flatten(),
                key: text("key")
                    .filter(|k| kind == "ssh" && !k.is_empty())
                    .map(str::to_owned),
                directory: text("directory").unwrap_or("~").into(),
            };
            let valid = Transport {
                kind: &machine.kind,
                route: &machine.route,
                port: machine.port,
                key: machine.key.as_deref(),
            }
            .validate()
            .is_ok()
                && remote_directory(&machine.directory).is_ok();
            valid.then_some(machine)
        })
        .collect())
}

/// The configured machines; none when there is no Settings file.
pub fn configured() -> Result<Vec<Machine>, String> {
    let home = std::env::var_os("HOME").ok_or("missing user home")?;
    match std::fs::read_to_string(std::path::PathBuf::from(home).join(".config/bboxy/config.toml"))
    {
        Ok(text) => machines(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(format!("Settings: {e}")),
    }
}

/// The link to each configured machine, probed off the logic thread, so the
/// sidebar's Hosts and Cloud cards say what is true: an ssh host answers or
/// says why not, a Fly app has a started machine, a stopped one, or `fly` is
/// missing or signed out. Started once, by the app's logic process.
pub struct Watch {
    seen: std::sync::Mutex<Seen>,
}
#[derive(Default)]
struct Seen {
    hosts: Vec<bbt_proto::GuiHost>,
    changed: Vec<bbt_proto::GuiHost>,
}
static WATCH: std::sync::OnceLock<Watch> = std::sync::OnceLock::new();
const EVERY: std::time::Duration = std::time::Duration::from_secs(30);

/// A machine as the GUI's host row. A Settings id is `ssh:<route>`, which is
/// also the row key of an ssh host.
pub fn host(machine: &Machine, state: bbt_proto::HostState) -> bbt_proto::GuiHost {
    let fly = machine.kind == "fly";
    bbt_proto::GuiHost {
        location: if fly {
            bbt_proto::Where::Cloud {
                provider: "fly".into(),
                host: machine.route.clone(),
            }
        } else {
            bbt_proto::Where::Ssh {
                host: machine
                    .id
                    .strip_prefix("ssh:")
                    .unwrap_or(&machine.id)
                    .into(),
            }
        },
        provider: PROVIDER.into(),
        label: if fly {
            machine.route.clone()
        } else {
            machine
                .id
                .strip_prefix("ssh:")
                .unwrap_or(&machine.id)
                .into()
        },
        address: Some(machine.route.clone()),
        region: fly.then(|| "Fly.io".into()),
        state,
    }
}
/// The provider name of a host row that is a machine from Settings.
pub const PROVIDER: &str = "settings";

fn last_line(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let line = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("no answer");
    line.trim().chars().take(120).collect()
}

/// One probe, at most a few seconds: never a prompt, never a change there.
pub fn probe(machine: &Machine) -> bbt_proto::HostState {
    use bbt_proto::HostState;
    use std::process::{Command, Stdio};
    let started = std::time::Instant::now();
    let rtt =
        |started: std::time::Instant| started.elapsed().as_millis().min(u32::MAX as u128) as u32;
    if machine.kind == "fly" {
        let fly = std::env::var("BBOXY450_FLY").unwrap_or_else(|_| "fly".into());
        let run = |args: &[&str]| Command::new(&fly).args(args).stdin(Stdio::null()).output();
        return match run(&["machine", "list", "-a", &machine.route, "--json"]) {
            Err(_) => HostState::Disconnected {
                reason: "the fly CLI is not installed".into(),
            },
            Ok(out) if out.status.success() => {
                let started_there = serde_json::from_slice::<serde_json::Value>(&out.stdout)
                    .ok()
                    .and_then(|list| {
                        list.as_array()
                            .map(|l| l.iter().any(|m| m["state"] == "started"))
                    })
                    .unwrap_or(false);
                if started_there {
                    HostState::Connected {
                        rtt_ms: rtt(started),
                    }
                } else {
                    HostState::Offline // stopped or none: the first seat starts it
                }
            }
            Ok(out) => match run(&["auth", "whoami"]) {
                Ok(who) if who.status.success() => {
                    if String::from_utf8_lossy(&out.stderr)
                        .to_lowercase()
                        .contains("not found")
                    {
                        HostState::Offline // no such app yet: the first seat creates it
                    } else {
                        HostState::Disconnected {
                            reason: last_line(&out.stderr),
                        }
                    }
                }
                _ => HostState::Disconnected {
                    reason: "fly is signed out: run fly auth login".into(),
                },
            },
        };
    }
    let mut ssh = Command::new("ssh");
    ssh.args(["-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5"]);
    if let Some(port) = machine.port {
        ssh.args(["-p", &port.to_string()]);
    }
    if let Some(key) = &machine.key {
        ssh.args(["-i", key]);
    }
    match ssh
        .args(["--", &machine.route, "true"])
        .stdin(Stdio::null())
        .output()
    {
        Ok(out) if out.status.success() => HostState::Connected {
            rtt_ms: rtt(started),
        },
        Ok(out) => HostState::Disconnected {
            reason: last_line(&out.stderr),
        },
        Err(e) => HostState::Disconnected {
            reason: format!("ssh: {e}"),
        },
    }
}

impl Seen {
    /// Fold one reading in; a host that is new or changed is reported once.
    fn fold(&mut self, host: bbt_proto::GuiHost) {
        match self.hosts.iter_mut().find(|h| h.location == host.location) {
            Some(known) if *known == host => {}
            Some(known) => {
                *known = host.clone();
                self.changed.push(host);
            }
            None => {
                self.hosts.push(host.clone());
                self.changed.push(host);
            }
        }
    }
}

/// A Cloudflare Worker running on the operator's behalf: today the mailbox
/// this machine is paired with (`bboxy-mail setup` writes the pairing).
/// Only its URL is read here; the credential beside it never is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worker {
    pub name: String,
    pub host: String,
}
/// The worker named by a `bboxy-mail` pairing file, if it holds an https URL.
pub fn paired_worker(profile: &str) -> Option<Worker> {
    let url = serde_json::from_str::<serde_json::Value>(profile).ok()?["url"]
        .as_str()?
        .strip_prefix("https://")?
        .to_owned();
    let host = url.split('/').next()?.to_owned();
    let name = host.split('.').next().filter(|n| !n.is_empty())?.to_owned();
    host.bytes()
        .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c))
        .then_some(Worker { name, host })
}
fn workers() -> Vec<Worker> {
    std::env::var_os("HOME")
        .and_then(|home| {
            std::fs::read_to_string(
                std::path::PathBuf::from(home).join(".config/bboxy-mail/profile.json"),
            )
            .ok()
        })
        .and_then(|profile| paired_worker(&profile))
        .into_iter()
        .collect()
}
/// A worker as a Cloud row.
pub fn worker_host(worker: &Worker, state: bbt_proto::HostState) -> bbt_proto::GuiHost {
    bbt_proto::GuiHost {
        location: bbt_proto::Where::Cloud {
            provider: "cloudflare".into(),
            host: worker.host.clone(),
        },
        provider: PROVIDER.into(),
        label: worker.name.clone(),
        address: Some(worker.host.clone()),
        region: Some("Cloudflare Worker".into()),
        state,
    }
}
/// The native mail client: an explicit override, the copy the app bundles
/// beside its own executable (scripts/bundle-mail.sh), a standalone install,
/// then PATH.
pub(crate) fn mail_executable() -> std::ffi::OsString {
    if let Some(path) = std::env::var_os("BBOXY450_MAIL") {
        return path;
    }
    if let Some(bundled) = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("bboxy-mail")))
        .filter(|path| path.is_file())
    {
        return bundled.into_os_string();
    }
    if let Some(dir) = std::env::var_os("HOME") {
        let installed = std::path::PathBuf::from(dir).join(".local/bin/bboxy-mail");
        if installed.is_file() {
            return installed.into_os_string();
        }
    }
    "bboxy-mail".into()
}
/// Ask the worker who we are, through the paired client: an answer means the
/// worker runs and still accepts this machine.
pub fn probe_worker() -> bbt_proto::HostState {
    use bbt_proto::HostState;
    let started = std::time::Instant::now();
    match std::process::Command::new(mail_executable())
        .args(["info", "--json"])
        .stdin(std::process::Stdio::null())
        .output()
    {
        Ok(out) if out.status.success() => HostState::Connected {
            rtt_ms: started.elapsed().as_millis().min(u32::MAX as u128) as u32,
        },
        Ok(out) => HostState::Disconnected {
            reason: last_line(&out.stderr),
        },
        Err(_) => HostState::Disconnected {
            reason: "bboxy-mail is not installed".into(),
        },
    }
}

type Probe = Box<dyn Fn() -> bbt_proto::HostState>;
/// Everything watched: each row as it first shows, and how to read its state.
fn watched() -> Vec<(bbt_proto::GuiHost, Probe)> {
    let connecting = bbt_proto::HostState::Connecting;
    let mut rows: Vec<(bbt_proto::GuiHost, Probe)> = configured()
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            (
                host(&m, connecting.clone()),
                Box::new(move || probe(&m)) as Probe,
            )
        })
        .collect();
    rows.extend(workers().into_iter().map(|w| {
        (
            worker_host(&w, connecting.clone()),
            Box::new(probe_worker) as Probe,
        )
    }));
    rows
}

/// Start watching the machines in Settings and the paired workers; later
/// calls change nothing.
pub fn watch() {
    if WATCH
        .set(Watch {
            seen: Default::default(),
        })
        .is_err()
    {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("machines".into())
        .spawn(|| {
            let watch = WATCH.get().expect("set above");
            loop {
                let rows = watched();
                {
                    // A row whose machine left Settings leaves the list; a
                    // new one shows as connecting until its first answer.
                    let mut seen = watch.seen.lock().unwrap();
                    seen.hosts
                        .retain(|h| rows.iter().any(|(row, _)| row.location == h.location));
                    for (row, _) in &rows {
                        if !seen.hosts.iter().any(|h| h.location == row.location) {
                            seen.fold(row.clone());
                        }
                    }
                }
                for (row, probe) in rows {
                    let state = probe();
                    watch
                        .seen
                        .lock()
                        .unwrap()
                        .fold(bbt_proto::GuiHost { state, ..row });
                }
                std::thread::sleep(EVERY);
            }
        });
}
/// The machines as host rows, with their last probed state.
pub fn hosts() -> Vec<bbt_proto::GuiHost> {
    WATCH
        .get()
        .map(|w| w.seen.lock().unwrap().hosts.clone())
        .unwrap_or_default()
}
/// Rows that changed since the last call.
pub fn changes() -> Vec<bbt_proto::GuiHost> {
    WATCH
        .get()
        .map(|w| std::mem::take(&mut w.seen.lock().unwrap().changed))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn machine_list_reads_ssh_hosts_and_fly_apps_from_settings() {
        let config = r#"
[sidebar]
layout = "x"
[machines.box]
connect = "me@box"
port = "2222"
key = "~/.ssh/id"
directory = "~/work"
[machines.cloud]
via = "fly"
connect = "my-app"
port = "22"
[machines.old]
via = "mosh"
connect = "me@box"
[machines.plug]
via = "plugin:acme"
[machines.bad]
connect = "-oProxyCommand=x"
"#;
        let found = machines(config).unwrap();
        assert_eq!(
            found,
            [
                Machine {
                    id: "box".into(),
                    kind: "ssh".into(),
                    route: "me@box".into(),
                    port: Some(2222),
                    key: Some("~/.ssh/id".into()),
                    directory: "~/work".into()
                },
                Machine {
                    id: "cloud".into(),
                    kind: "fly".into(),
                    route: "my-app".into(),
                    port: None,
                    key: None,
                    directory: "~".into()
                },
            ]
        );
        assert!(machines("").unwrap().is_empty());
        assert!(machines("[machines").is_err());
    }

    fn machine(kind: &str, route: &str) -> Machine {
        Machine {
            id: format!("ssh:{route}"),
            kind: kind.into(),
            route: route.into(),
            port: None,
            key: None,
            directory: "~".into(),
        }
    }
    fn scripted_fly(body: &str) -> tempfile::TempDir {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let fly = dir.path().join("fly");
        std::fs::write(&fly, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&fly, std::fs::Permissions::from_mode(0o700)).unwrap();
        unsafe { std::env::set_var("BBOXY450_FLY", &fly) };
        dir
    }

    // The Cloud card says what `fly` says: a started machine is connected, a
    // stopped one or an app that does not exist yet is offline (the first
    // seat brings it up), and a signed-out or missing CLI is named.
    #[test]
    fn machine_probe_reads_a_fly_app_from_the_fly_cli() {
        use bbt_proto::HostState;
        let app = machine("fly", "my-app");
        let _started = scripted_fly(r#"echo '[{"id":"m","state":"started"}]'"#);
        assert!(matches!(probe(&app), HostState::Connected { .. }));
        let _stopped = scripted_fly(r#"echo '[{"id":"m","state":"stopped"}]'"#);
        assert_eq!(probe(&app), HostState::Offline);
        let _absent =
            scripted_fly(r#"[ "$1" = auth ] && exit 0; echo 'Error: app not found' >&2; exit 1"#);
        assert_eq!(probe(&app), HostState::Offline);
        let _signed_out = scripted_fly("echo 'Error: no access token' >&2; exit 1");
        assert_eq!(
            probe(&app),
            HostState::Disconnected {
                reason: "fly is signed out: run fly auth login".into()
            }
        );
        unsafe { std::env::set_var("BBOXY450_FLY", "/nonexistent/fly") };
        assert_eq!(
            probe(&app),
            HostState::Disconnected {
                reason: "the fly CLI is not installed".into()
            }
        );
    }

    // An ssh machine is a Hosts row keyed like its Settings id; a Fly app is a
    // Cloud row. A reading is reported once, and again only when it changes.
    #[test]
    fn machine_rows_keep_their_settings_key_and_report_each_change_once() {
        use bbt_proto::{HostState, Where};
        let ssh = host(&machine("ssh", "me@box"), HostState::Connecting);
        assert_eq!(
            ssh.location,
            Where::Ssh {
                host: "me@box".into()
            }
        );
        assert_eq!(
            (ssh.label.as_str(), ssh.provider.as_str()),
            ("me@box", PROVIDER)
        );
        let fly = host(&machine("fly", "my-app"), HostState::Offline);
        assert_eq!(
            fly.location,
            Where::Cloud {
                provider: "fly".into(),
                host: "my-app".into()
            }
        );
        let mut seen = Seen::default();
        seen.fold(ssh.clone());
        seen.fold(ssh.clone());
        assert_eq!(seen.changed.len(), 1);
        seen.fold(host(
            &machine("ssh", "me@box"),
            HostState::Connected { rtt_ms: 9 },
        ));
        assert_eq!((seen.hosts.len(), seen.changed.len()), (1, 2));
    }

    // A paired mailbox is a Cloud row named for its worker. The credential in
    // the same file is never read, and anything but an https URL is no row.
    #[test]
    fn machine_cloud_lists_the_paired_cloudflare_worker_by_url_only() {
        let worker = paired_worker(
            r#"{"url":"https://bboxy450-mail-worker.acct.workers.dev","token":"secret"}"#,
        )
        .unwrap();
        assert_eq!(worker.name, "bboxy450-mail-worker");
        let row = worker_host(&worker, bbt_proto::HostState::Connecting);
        assert_eq!(
            row.location,
            bbt_proto::Where::Cloud {
                provider: "cloudflare".into(),
                host: "bboxy450-mail-worker.acct.workers.dev".into()
            }
        );
        assert!(!format!("{row:?}").contains("secret"));
        for bad in [
            r#"{"url":"http://plain"}"#,
            r#"{"token":"x"}"#,
            "",
            r#"{"url":"https://a b"}"#,
        ] {
            assert!(paired_worker(bad).is_none(), "{bad}");
        }
        unsafe { std::env::set_var("BBOXY450_MAIL", "/nonexistent/bboxy-mail") };
        assert_eq!(
            probe_worker(),
            bbt_proto::HostState::Disconnected {
                reason: "bboxy-mail is not installed".into()
            }
        );
    }
}
