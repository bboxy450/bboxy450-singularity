// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-Respectful-Slop-1.0-Draft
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
}
