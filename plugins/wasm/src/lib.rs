// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! WASM plugins on Singularity events: see README.md.
//!
//! A cartridge gets each event in its `event` port and answers with actions. [`Carts`] is
//! the set of cartridges in one directory, read again at every event, so a file added,
//! replaced or removed takes effect on the next event.
//!
//! A cartridge calls the host only through its grant: `NAME.grant` beside `NAME.wasm`,
//! naming that file's SHA-256 and the methods it may call. With no grant, or one that names
//! other bytes, the cartridge still runs and every call it makes is answered `not_granted`.
//! Each call's result or refusal goes back into the cartridge's port as
//! `{"event":"result","method":…,"id":…,"result"|"error":…}`, at most [`MAX_EXCHANGES`] times
//! for one event.
//!
//! The port ABI and the event/action exchange are the harness's turn-end plugins'
//! (bboxy450-harness `src/plugin.rs`); only the events differ.
#![allow(clippy::disallowed_methods)] // A plugin process: no UI thread.

use bboxy450_wasm::{Cart, Input, Limits};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// The one port a plugin cartridge gets.
pub const PORT: &str = "event";

/// The most rounds of answers one event gives a cartridge: a cartridge that answers every
/// result with another call stops here.
pub const MAX_EXCHANGES: usize = 4;

/// The lowercase hex SHA-256 of `bytes`.
pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Whether `name` can be a cartridge's file stem.
pub fn plain(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

/// Write the grant of the cartridge `name` in `dir`: these `calls`, for the bytes the file
/// holds now. Returns their digest.
pub fn grant(dir: &Path, name: &str, calls: &[String]) -> std::io::Result<String> {
    let sha256 = digest(&std::fs::read(dir.join(format!("{name}.wasm")))?);
    let partial = dir.join(format!(".{name}.grant.{}", std::process::id()));
    std::fs::write(&partial, json!({"sha256": sha256, "calls": calls}).to_string())?;
    std::fs::rename(partial, dir.join(format!("{name}.grant")))?;
    Ok(sha256)
}

/// The methods the grant beside a cartridge allows these bytes.
fn granted(dir: &Path, name: &str, sha256: &str) -> Vec<String> {
    std::fs::read(dir.join(format!("{name}.grant")))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .filter(|grant| grant["sha256"] == sha256)
        .and_then(|grant| {
            Some(
                grant["calls"]
                    .as_array()?
                    .iter()
                    .filter_map(|call| call.as_str().map(str::to_owned))
                    .collect(),
            )
        })
        .unwrap_or_default()
}

type Stamp = Option<(SystemTime, u64)>;

fn stamp(path: &Path) -> Stamp {
    let meta = path.metadata().ok()?;
    meta.is_file().then(|| {
        (
            meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            meta.len(),
        )
    })
}

/// What one cartridge answered to one event.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    /// The cartridge's file stem.
    pub plugin: String,
    pub action: Value,
}

/// One cartridge as the directory holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub name: String,
    pub sha256: String,
    /// The host methods its grant allows.
    pub calls: Vec<String>,
    /// False after a fault, until the file changes.
    pub running: bool,
}

struct Live {
    /// The cartridge file's stamp and its grant's.
    stamp: (Stamp, Stamp),
    sha256: String,
    calls: Vec<String>,
    /// `None` after a fault, until the file changes.
    cart: Option<Cart>,
}

/// How a cartridge's call reaches the host: its name, the method and the parameters.
pub type HostCall<'a> = &'a mut dyn FnMut(&str, &str, &Value) -> Result<Value, Value>;

/// The cartridges of one directory.
pub struct Carts {
    dir: PathBuf,
    live: BTreeMap<String, Live>,
}

impl Carts {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.into(),
            live: BTreeMap::new(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The cartridges that will receive the next event.
    pub fn names(&self) -> Vec<&str> {
        self.live
            .iter()
            .filter(|(_, live)| live.cart.is_some())
            .map(|(name, _)| name.as_str())
            .collect()
    }

    /// Every cartridge in the directory now, with its digest and grant.
    pub fn list(&mut self) -> Vec<Listed> {
        self.sync(&mut Vec::new());
        self.live
            .iter()
            .map(|(name, live)| Listed {
                name: name.clone(),
                sha256: live.sha256.clone(),
                calls: live.calls.clone(),
                running: live.cart.is_some(),
            })
            .collect()
    }

    /// Match the directory: load new and changed files, forget removed ones. A file that
    /// does not load answers `{"fault": …}` once and waits for its next change.
    fn sync(&mut self, said: &mut Vec<Said>) {
        let mut found = BTreeMap::new();
        for entry in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if path.extension().is_some_and(|e| e == "wasm")
                && let Some(file) = stamp(&path)
            {
                let grant = stamp(&self.dir.join(format!("{stem}.grant")));
                found.insert(stem.to_owned(), (path, (Some(file), grant)));
            }
        }
        self.live.retain(|name, _| found.contains_key(name));
        for (name, (path, stamp)) in found {
            if self.live.get(&name).is_some_and(|live| live.stamp == stamp) {
                continue;
            }
            let wasm = std::fs::read(&path).map_err(|e| e.to_string());
            let sha256 = wasm.as_deref().map(digest).unwrap_or_default();
            let cart = wasm.and_then(|wasm| {
                Cart::new(&wasm, &[PORT], Limits::default()).map_err(|e| e.to_string())
            });
            if let Err(fault) = &cart {
                said.push(Said {
                    plugin: name.clone(),
                    action: json!({"fault": fault}),
                });
            }
            self.live.insert(
                name.clone(),
                Live {
                    stamp,
                    calls: granted(&self.dir, &name, &sha256),
                    sha256,
                    cart: cart.ok(),
                },
            );
        }
    }

    /// Give `event` to every cartridge and collect what each answers, in name order. No
    /// call is carried: each comes back as the action it was.
    pub fn offer(&mut self, event: &Value) -> Vec<Said> {
        self.offer_with(event, |_| (), None)
    }

    /// [`Carts::offer`], holding what `span` returns for a cartridge while that cartridge
    /// runs: the runner passes a trace span, so each cartridge has its own bar in the
    /// Plugins page timeline. What a cartridge logs comes back as `{"log": …}`.
    ///
    /// With `host`, a `{"call": METHOD, "params": …, "id": …}` action inside the cartridge's
    /// grant is carried to it, and the answer goes back into the cartridge's port.
    pub fn offer_with<G>(
        &mut self,
        event: &Value,
        mut span: impl FnMut(&str) -> G,
        mut host: Option<HostCall<'_>>,
    ) -> Vec<Said> {
        let mut said = Vec::new();
        self.sync(&mut said);
        for (name, live) in &mut self.live {
            let Live { cart, calls, .. } = live;
            let Some(running) = cart.as_mut() else {
                continue;
            };
            let mut say = |action: Value| {
                said.push(Said {
                    plugin: name.clone(),
                    action,
                })
            };
            let mut inbox = vec![event.to_string().into_bytes()];
            let mut fault = None;
            let held = span(name);
            for round in 0..=MAX_EXCHANGES {
                if let Some(port) = running.port(PORT) {
                    port.inbox.extend(inbox.drain(..));
                }
                fault = running
                    .frame(0., &Input::default())
                    .err()
                    .map(|e| e.to_string());
                for line in running.take_log() {
                    say(json!({"log": line}));
                }
                let out: Vec<Vec<u8>> = running
                    .port(PORT)
                    .map(|port| port.outbox.drain(..).collect())
                    .unwrap_or_default();
                for message in out {
                    let Ok(action) = serde_json::from_slice::<Value>(&message) else {
                        continue;
                    };
                    if let (Some(method), Some(host)) = (action["call"].as_str(), host.as_mut()) {
                        if round == MAX_EXCHANGES {
                            say(json!({"log": format!("{method} dropped: exchange limit")}));
                            continue;
                        }
                        let answer = if calls.iter().any(|call| call == method) {
                            host(name, method, &action["params"])
                        } else {
                            Err(json!({
                                "code": "not_granted",
                                "message": format!("{method} is not in this cartridge's grant"),
                            }))
                        };
                        let mut reply =
                            json!({"event": "result", "method": method, "id": action["id"]});
                        match answer {
                            Ok(result) => reply["result"] = result,
                            Err(error) => reply["error"] = error,
                        }
                        inbox.push(reply.to_string().into_bytes());
                    } else {
                        say(action);
                    }
                }
                if fault.is_some() || inbox.is_empty() {
                    break;
                }
            }
            drop(held);
            if let Some(fault) = fault {
                *cart = None;
                say(json!({"fault": fault}));
            }
        }
        said
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cartridge that answers every event with one fixed action.
    fn answering(action: &str) -> Vec<u8> {
        let action = action.replace('"', "\\\"");
        wat::parse_str(format!(
            r#"(module
              (import "bboxy" "send" (func $send (param i32 i32 i32 i32) (result i32)))
              (import "bboxy" "recv" (func $recv (param i32 i32 i32 i32) (result i32)))
              (memory (export "memory") 1)
              (data (i32.const 0) "event")
              (data (i32.const 16) "{action}")
              (func (export "frame") (param f32)
                (if (i32.gt_s (call $recv (i32.const 0) (i32.const 5) (i32.const 4096) (i32.const 8192)) (i32.const 0))
                  (then (drop (call $send (i32.const 0) (i32.const 5) (i32.const 16) (i32.const {len})))))))"#,
            len = action.replace("\\\"", "\"").len(),
        ))
        .unwrap()
    }

    const TAP: &str =
        r#"{"call":"events.publish","params":{"subject":"plugin/tap","payload":{"saw":true}}}"#;

    #[test]
    fn a_cartridge_gets_the_event_and_its_answer_is_an_action() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("tap.wasm"), answering(TAP)).unwrap();
        let mut carts = Carts::new(dir.path());
        let said = carts.offer(&json!({"event": "bus", "subject": "task/closed"}));
        assert_eq!(
            said,
            [Said {
                plugin: "tap".into(),
                action: serde_json::from_str(TAP).unwrap()
            }]
        );
    }

    #[test]
    fn each_cartridge_runs_inside_its_own_span() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.wasm"), answering(r#"{"n":1}"#)).unwrap();
        std::fs::write(dir.path().join("b.wasm"), answering(r#"{"n":2}"#)).unwrap();
        let mut seen = Vec::new();
        Carts::new(dir.path())
            .offer_with(&json!({"event": "bus"}), |name| seen.push(name.to_owned()), None);
        assert_eq!(seen, ["a", "b"]);
    }

    #[test]
    fn cartridges_are_added_replaced_and_removed_between_events() {
        let dir = tempfile::tempdir().unwrap();
        let mut carts = Carts::new(dir.path());
        let event = json!({"event": "bus"});
        assert!(carts.offer(&event).is_empty());

        let file = dir.path().join("tap.wasm");
        std::fs::write(&file, answering(r#"{"n":1}"#)).unwrap();
        assert_eq!(carts.offer(&event)[0].action, json!({"n": 1}));

        // A longer file: the stamp differs even within one clock tick.
        std::fs::write(&file, answering(r#"{"n":22}"#)).unwrap();
        assert_eq!(carts.offer(&event)[0].action, json!({"n": 22}));

        std::fs::remove_file(&file).unwrap();
        assert!(carts.offer(&event).is_empty());
        assert!(carts.names().is_empty());
    }

    #[test]
    fn a_cartridge_that_spins_is_set_aside_and_the_others_still_answer() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("a-spin.wasm"),
            wat::parse_str(
                r#"(module (memory (export "memory") 1)
                     (func (export "frame") (param f32) (loop $l (br $l))))"#,
            )
            .unwrap(),
        )
        .unwrap();
        std::fs::write(dir.path().join("b-tap.wasm"), answering(r#"{"ok":true}"#)).unwrap();
        std::fs::write(dir.path().join("c-broken.wasm"), b"not wasm").unwrap();
        let mut carts = Carts::new(dir.path());
        let said = carts.offer(&json!({"event": "bus"}));
        let of = |name: &str| {
            said.iter()
                .find(|s| s.plugin == name)
                .unwrap()
                .action
                .clone()
        };
        assert!(of("a-spin")["fault"].is_string());
        assert!(of("c-broken")["fault"].is_string());
        assert_eq!(of("b-tap"), json!({"ok": true}));
        assert_eq!(carts.names(), ["b-tap"]);
        // Set aside: the next event costs the spinner nothing and reports nothing.
        assert_eq!(carts.offer(&json!({"event": "bus"})).len(), 1);
    }

    /// A cartridge that answers its first message with `call`, and every later one with
    /// that message itself.
    fn calling(call: &str) -> Vec<u8> {
        wat::parse_str(format!(
            r#"(module
              (import "bboxy" "send" (func $send (param i32 i32 i32 i32) (result i32)))
              (import "bboxy" "recv" (func $recv (param i32 i32 i32 i32) (result i32)))
              (memory (export "memory") 1)
              (global $asked (mut i32) (i32.const 0))
              (data (i32.const 0) "event")
              (data (i32.const 16) "{text}")
              (func (export "frame") (param f32) (local $len i32)
                (local.set $len (call $recv (i32.const 0) (i32.const 5) (i32.const 4096) (i32.const 8192)))
                (if (i32.gt_s (local.get $len) (i32.const 0))
                  (then
                    (if (global.get $asked)
                      (then (drop (call $send (i32.const 0) (i32.const 5) (i32.const 4096) (local.get $len))))
                      (else (drop (call $send (i32.const 0) (i32.const 5) (i32.const 16) (i32.const {len})))))
                    (global.set $asked (i32.const 1))))))"#,
            text = call.replace('"', "\\\""),
            len = call.len(),
        ))
        .unwrap()
    }

    const SEARCH: &str = r#"{"call":"records.search","params":{"query":"x"},"id":7}"#;

    #[test]
    fn a_granted_call_reaches_the_host_and_its_result_returns_to_the_cartridge() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("ask.wasm"), calling(SEARCH)).unwrap();
        grant(dir.path(), "ask", &["records.search".into()]).unwrap();
        let mut asked = Vec::new();
        let mut host = |plugin: &str, method: &str, params: &Value| {
            asked.push((plugin.to_owned(), method.to_owned(), params.clone()));
            Ok(json!({"hits": 2}))
        };
        let said =
            Carts::new(dir.path()).offer_with(&json!({"event": "bus"}), |_| (), Some(&mut host));
        assert_eq!(
            asked,
            [("ask".into(), "records.search".into(), json!({"query": "x"}))]
        );
        // The cartridge saw the answer: it sent it back as its next action.
        assert_eq!(
            said,
            [Said {
                plugin: "ask".into(),
                action: json!({"event": "result", "method": "records.search", "id": 7, "result": {"hits": 2}}),
            }]
        );
    }

    #[test]
    fn a_call_outside_the_grant_never_reaches_the_host_and_the_cartridge_is_told() {
        let dir = tempfile::tempdir().unwrap();
        let mut reached = 0;
        let mut host = |_: &str, _: &str, _: &Value| {
            reached += 1;
            Ok(Value::Null)
        };
        let event = json!({"event": "bus"});
        // No grant; a grant for another method; a grant for other bytes.
        for step in 0..3 {
            std::fs::write(dir.path().join("ask.wasm"), calling(SEARCH)).unwrap();
            match step {
                1 => drop(grant(dir.path(), "ask", &["events.publish".into()]).unwrap()),
                2 => {
                    grant(dir.path(), "ask", &["records.search".into()]).unwrap();
                    let other = calling(r#"{"call":"records.search","params":{},"id":1}"#);
                    std::fs::write(dir.path().join("ask.wasm"), other).unwrap();
                }
                _ => (),
            }
            let said = Carts::new(dir.path()).offer_with(&event, |_| (), Some(&mut host));
            assert_eq!(said.len(), 1, "{said:?}");
            assert_eq!(said[0].action["error"]["code"], "not_granted", "{step}");
        }
        assert_eq!(reached, 0);
    }

    #[test]
    fn a_cartridge_that_answers_every_result_with_a_call_stops_at_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("loop.wasm"), answering(SEARCH)).unwrap();
        grant(dir.path(), "loop", &["records.search".into()]).unwrap();
        let mut reached = 0;
        let mut host = |_: &str, _: &str, _: &Value| {
            reached += 1;
            Ok(Value::Null)
        };
        let mut carts = Carts::new(dir.path());
        let said = carts.offer_with(&json!({"event": "bus"}), |_| (), Some(&mut host));
        assert_eq!(reached, MAX_EXCHANGES);
        assert!(said[0].action["log"].as_str().unwrap().contains("exchange limit"));
        // Bounded, not faulted: it still gets the next event.
        assert_eq!(carts.names(), ["loop"]);
    }

    #[test]
    fn the_list_names_each_cartridge_with_its_digest_and_grant() {
        let dir = tempfile::tempdir().unwrap();
        let wasm = answering(r#"{"n":1}"#);
        std::fs::write(dir.path().join("tap.wasm"), &wasm).unwrap();
        std::fs::write(dir.path().join("bad.wasm"), b"not wasm").unwrap();
        grant(dir.path(), "tap", &["events.publish".into()]).unwrap();
        let listed = Carts::new(dir.path()).list();
        assert_eq!(listed.len(), 2);
        assert!(!listed[0].running && listed[0].calls.is_empty());
        assert_eq!(
            listed[1],
            Listed {
                name: "tap".into(),
                sha256: digest(&wasm),
                calls: vec!["events.publish".into()],
                running: true
            }
        );
    }
}
