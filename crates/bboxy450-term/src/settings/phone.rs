// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Phone pairing as Settings shows it. The phone door (`bbt_mux::phone_door`) owns the
//! wire and follows `<run>/phone/token`; Settings only creates or deletes that token
//! and reads what the door publishes beside it: `pair-url`, `door.json` and `clients.json`.
use bbt_ui::modules::settings::{
    controller::PhoneIntent,
    phone::{Client, Phone},
};
use std::{io::Read, path::Path};

fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => "just now".into(),
        60..3600 => format!("{} min", seconds / 60),
        3600..86_400 => format!("{} h", seconds / 3600),
        _ => format!("{} d", seconds / 86_400),
    }
}

/// What the Phone page shows, from the door's files; `now_ms` is the wall clock.
pub fn view(run_dir: &Path, now_ms: u64) -> Phone {
    let dir = run_dir.join("phone");
    let on = dir.join("token").is_file();
    let link = if on {
        std::fs::read_to_string(dir.join("pair-url"))
            .map(|link| link.trim().to_owned())
            .unwrap_or_default()
    } else {
        String::new()
    };
    let clients = std::fs::read(dir.join("clients.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|value| value["clients"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|row| Client {
            device: row["device"].as_str().unwrap_or("phone").to_owned(),
            address: row["address"].as_str().unwrap_or_default().to_owned(),
            since: ago(now_ms.saturating_sub(row["since_ms"].as_u64().unwrap_or(now_ms)) / 1000),
        })
        .collect();
    // The door says why there is no code yet (`<run>/phone/door.json`).
    let door = std::fs::read(dir.join("door.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .unwrap_or_default();
    let note = (on && link.is_empty())
        .then(|| match door["state"].as_str() {
            Some("no_address") => Some("This Mac has no Tailscale address. The phone reaches it over Tailscale: start Tailscale here and the code appears.".to_owned()),
            Some("retrying") => Some(format!(
                "The phone door cannot listen on {}: {}. It tries again every two seconds; check that Tailscale is connected on this Mac.",
                door["address"].as_str().unwrap_or("its address"),
                door["error"].as_str().unwrap_or("unknown error"),
            )),
            _ => None,
        })
        .flatten();
    Phone {
        on,
        link,
        note,
        clients,
    }
}

/// Turn pairing on (a fresh token, so earlier codes stop working) or off.
pub fn apply(intent: PhoneIntent, run_dir: &Path) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let dir = run_dir.join("phone");
    let say = |what: &str, error: std::io::Error| format!("{what}: {error}");
    match intent {
        PhoneIntent::Pair => {
            match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
                Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
                    return Err(say("phone folder", error));
                }
                _ => {}
            }
            let mut random = [0u8; 32];
            std::fs::File::open("/dev/urandom")
                .and_then(|mut source| source.read_exact(&mut random))
                .map_err(|error| say("random token", error))?;
            let token: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
            let temp = dir.join("token.tmp");
            let _ = std::fs::remove_file(&temp);
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temp)
                .and_then(|mut file| std::io::Write::write_all(&mut file, token.as_bytes()))
                .and_then(|()| std::fs::rename(&temp, dir.join("token")))
                .map_err(|error| say("phone token", error))
        }
        PhoneIntent::Unpair => {
            let _ = std::fs::remove_file(dir.join("pair-url"));
            match std::fs::remove_file(dir.join("token")) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    Err(say("phone token", error))
                }
                _ => Ok(()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_writes_a_private_token_and_the_page_follows_the_door_files() {
        use std::os::unix::fs::PermissionsExt;
        let run = tempfile::tempdir().unwrap();
        assert_eq!(view(run.path(), 0), Phone::default());

        apply(PhoneIntent::Pair, run.path()).unwrap();
        let token_path = run.path().join("phone/token");
        let token = std::fs::read_to_string(&token_path).unwrap();
        assert!(token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()));
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&token_path), 0o600);
        assert_eq!(mode(&run.path().join("phone")), 0o700);
        let page = view(run.path(), 0);
        assert!(
            page.on && page.link.is_empty(),
            "on, waiting for the door's link"
        );

        // The door publishes the link and its clients; the page shows both.
        std::fs::write(run.path().join("phone/pair-url"), "bboxy://pair?host=h\n").unwrap();
        std::fs::write(
            run.path().join("phone/clients.json"),
            r#"{"clients":[{"device":"iPhone","address":"100.64.0.9","since_ms":1000,"connections":2}]}"#,
        )
        .unwrap();
        let page = view(run.path(), 1000 + 5 * 60_000);
        assert_eq!(page.link, "bboxy://pair?host=h");
        assert_eq!(
            page.clients,
            [Client {
                device: "iPhone".into(),
                address: "100.64.0.9".into(),
                since: "5 min".into()
            }]
        );

        // No link and a door that cannot listen: the page says where and why.
        std::fs::remove_file(run.path().join("phone/pair-url")).unwrap();
        std::fs::write(
            run.path().join("phone/door.json"),
            r#"{"state":"retrying","address":"100.64.0.6:47450","error":"Can't assign requested address (os error 49)"}"#,
        )
        .unwrap();
        let note = view(run.path(), 0).note.unwrap();
        assert!(note.contains("100.64.0.6:47450") && note.contains("os error 49"), "{note}");
        std::fs::write(run.path().join("phone/door.json"), r#"{"state":"no_address"}"#).unwrap();
        assert!(view(run.path(), 0).note.unwrap().contains("no Tailscale address"));
        std::fs::write(run.path().join("phone/door.json"), r#"{"state":"listening"}"#).unwrap();
        assert_eq!(view(run.path(), 0).note, None);

        // Pairing again replaces the token: codes shown before stop working.
        apply(PhoneIntent::Pair, run.path()).unwrap();
        assert_ne!(std::fs::read_to_string(&token_path).unwrap(), token);

        apply(PhoneIntent::Unpair, run.path()).unwrap();
        apply(PhoneIntent::Unpair, run.path()).unwrap();
        let page = view(run.path(), 0);
        assert!(!page.on && page.link.is_empty());
    }
}
