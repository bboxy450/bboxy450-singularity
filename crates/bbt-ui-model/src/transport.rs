// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Pure configured transport argv. No network, process, credential or filesystem IO.

pub struct Transport<'a> {
    pub kind: &'a str,
    pub route: &'a str,
    /// SSH port; a Fly app has none.
    pub port: Option<u16>,
    pub key: Option<&'a str>,
}

pub fn quote(value: &str) -> String {
    if !value.is_empty()
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_@%+=:,./-".contains(&c))
    {
        value.into()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}
pub fn join(argv: &[String]) -> String {
    argv.iter().map(|s| quote(s)).collect::<Vec<_>>().join(" ")
}
pub fn remote_directory(value: &str) -> Result<String, String> {
    if value.contains('\0') || value.contains(['\r', '\n']) {
        return Err("Remote Directory contains a control character".into());
    }
    if value == "~" {
        Ok("\"$HOME\"".into())
    } else if let Some(rest) = value.strip_prefix("~/") {
        Ok(format!("\"$HOME\"/{}", quote(rest)))
    } else if value.starts_with('/') {
        Ok(quote(value))
    } else {
        Err("Remote Directory must be absolute or start with ~/".into())
    }
}
pub fn remote_command(
    cwd: &str,
    argv: &[String],
    env: &[(String, String)],
) -> Result<String, String> {
    if argv.first().is_none_or(String::is_empty) || argv.iter().any(|s| s.contains('\0')) {
        return Err("Command must name an executable without NUL".into());
    }
    let mut command = vec![];
    if !env.is_empty() {
        command.push("env".into());
        for (key, value) in env {
            if key.is_empty()
                || key.starts_with("BBOXY_")
                || key.starts_with(|c: char| c.is_ascii_digit())
                || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                || value.contains('\0')
            {
                return Err("Environment uses KEY=value".into());
            }
            command.push(format!("{key}={value}"));
        }
    }
    command.extend_from_slice(argv);
    Ok(format!(
        "cd {} && exec {}",
        remote_directory(cwd)?,
        join(&command)
    ))
}
/// The machine kinds: an SSH host, or a Fly.io app named by its route.
pub const KINDS: [&str; 2] = ["ssh", "fly"];
impl Transport<'_> {
    pub fn validate(&self) -> Result<(), String> {
        // A machine hosts bboxy450-harness seats over the remote link, so a
        // transport is whatever carries that link's bytes: an SSH host or a
        // Fly.io app. mosh and Eternal Terminal carry terminals only.
        if !KINDS.contains(&self.kind) {
            return Err("Via must be ssh or fly".into());
        }
        if self.route.is_empty()
            || self.route.starts_with('-')
            || self.route.len() > 512
            || !self
                .route
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.-@:[]%".contains(&c))
        {
            return Err("Connect must name a host or user@host route".into());
        }
        if self.port == Some(0) {
            return Err("Port must be between 1 and 65535".into());
        }
        if self
            .key
            .is_some_and(|s| s.len() > 4096 || s.chars().any(char::is_control))
        {
            return Err("Key must name an identity file".into());
        }
        Ok(())
    }
    pub fn wrap(&self, inner: &str) -> Result<Vec<String>, String> {
        self.validate()?;
        if inner.contains('\0') {
            return Err("Remote command contains NUL".into());
        }
        let mut ssh = vec!["ssh".into()];
        if let Some(port) = self.port {
            ssh.extend(["-p".into(), port.to_string()]);
        }
        if let Some(key) = self.key.filter(|s| !s.is_empty()) {
            ssh.extend(["-i".into(), key.into()]);
        }
        match self.kind {
            "ssh" => {
                ssh.insert(1, "-t".into());
                ssh.extend(["--".into(), self.route.into(), inner.into()]);
                Ok(ssh)
            }
            "fly" => Ok([
                "fly",
                "ssh",
                "console",
                "-a",
                self.route,
                "--pty",
                "-C",
                &format!("sh -c {}", quote(inner)),
            ]
            .map(str::to_owned)
            .to_vec()),
            _ => unreachable!("validated transport"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transport_table_preserves_configured_argv_without_network() {
        let inner = remote_command(
            "~/src space",
            &["codex".into(), "$(literal)".into(), "".into()],
            &[("A".into(), "two words".into())],
        )
        .unwrap();
        assert_eq!(
            inner,
            "cd \"$HOME\"/'src space' && exec env 'A=two words' codex '$(literal)' ''"
        );
        assert_eq!(
            Transport {
                kind: "ssh",
                route: "user@host",
                port: Some(2222),
                key: Some("/keys/a key")
            }
            .wrap(&inner)
            .unwrap(),
            [
                "ssh",
                "-t",
                "-p",
                "2222",
                "-i",
                "/keys/a key",
                "--",
                "user@host",
                &inner
            ]
        );
        let fly = Transport {
            kind: "fly",
            route: "my-app",
            port: None,
            key: None,
        };
        assert_eq!(
            fly.wrap("true").unwrap(),
            [
                "fly",
                "ssh",
                "console",
                "-a",
                "my-app",
                "--pty",
                "-C",
                "sh -c true"
            ]
        );
        for retired in ["mosh", "et", "telnet"] {
            assert_eq!(
                Transport {
                    kind: retired,
                    ..fly
                }
                .validate()
                .unwrap_err(),
                "Via must be ssh or fly"
            );
        }
        assert_eq!(remote_directory("~").unwrap(), "\"$HOME\"");

        assert!(remote_directory("relative").is_err());
        for route in ["", "-oProxyCommand=bad", "a b", "a\n"] {
            assert!(
                Transport {
                    kind: "ssh",
                    route,
                    port: None,
                    key: None
                }
                .wrap("true")
                .is_err()
            );
        }
    }
}
