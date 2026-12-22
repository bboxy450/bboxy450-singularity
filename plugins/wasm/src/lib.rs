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
//! The port ABI and the event/action exchange are the harness's turn-end plugins'
//! (bboxy450-harness `src/plugin.rs`); only the events differ.
#![allow(clippy::disallowed_methods)] // A plugin process: no UI thread.

pub mod wasi;

use bboxy450_wasm::{Cart, Input, Limits};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// The one port a plugin cartridge gets.
pub const PORT: &str = "event";

/// What one cartridge answered to one event.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    /// The cartridge's file stem.
    pub plugin: String,
    pub action: Value,
}

struct Live {
    stamp: (SystemTime, u64),
    /// `None` after a fault, until the file changes.
    cart: Option<Cart>,
}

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

    /// The cartridges that will receive the next event.
    pub fn names(&self) -> Vec<&str> {
        self.live
            .iter()
            .filter(|(_, live)| live.cart.is_some())
            .map(|(name, _)| name.as_str())
            .collect()
    }

    /// Match the directory: load new and changed files, forget removed ones. A file that
    /// does not load answers `{"fault": …}` once and waits for its next change.
    fn sync(&mut self, said: &mut Vec<Said>) {
        let mut found = BTreeMap::new();
        for entry in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let (Some(stem), Ok(meta)) =
                (path.file_stem().and_then(|s| s.to_str()), entry.metadata())
            else {
                continue;
            };
            if path.extension().is_some_and(|e| e == "wasm") && meta.is_file() {
                let stamp = (
                    meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    meta.len(),
                );
                found.insert(stem.to_owned(), (path, stamp));
            }
        }
        self.live.retain(|name, _| found.contains_key(name));
        for (name, (path, stamp)) in found {
            if self.live.get(&name).is_some_and(|live| live.stamp == stamp) {
                continue;
            }
            let cart = std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|wasm| {
                    Cart::new(&wasm, &[PORT], Limits::default()).map_err(|e| e.to_string())
                });
            if let Err(fault) = &cart {
                said.push(Said {
                    plugin: name.clone(),
                    action: json!({"fault": fault}),
                });
            }
            self.live.insert(
                name,
                Live {
                    stamp,
                    cart: cart.ok(),
                },
            );
        }
    }

    /// Give `event` to every cartridge and collect what each answers, in name order.
    pub fn offer(&mut self, event: &Value) -> Vec<Said> {
        self.offer_with(event, |_| ())
    }

    /// [`Carts::offer`], holding what `span` returns for a cartridge while that cartridge
    /// runs: the runner passes a trace span, so each cartridge has its own bar in the
    /// Plugins page timeline. What a cartridge logs comes back as `{"log": …}`.
    pub fn offer_with<G>(&mut self, event: &Value, mut span: impl FnMut(&str) -> G) -> Vec<Said> {
        let mut said = Vec::new();
        self.sync(&mut said);
        let bytes = event.to_string().into_bytes();
        for (name, live) in &mut self.live {
            let Some(cart) = &mut live.cart else { continue };
            if let Some(port) = cart.port(PORT) {
                port.inbox.push_back(bytes.clone());
            }
            let held = span(name);
            let fault = cart.frame(0., &Input::default()).err();
            drop(held);
            for line in cart.take_log() {
                said.push(Said {
                    plugin: name.clone(),
                    action: json!({"log": line}),
                });
            }
            let out: Vec<Vec<u8>> = cart
                .port(PORT)
                .map(|port| port.outbox.drain(..).collect())
                .unwrap_or_default();
            for message in out {
                if let Ok(action) = serde_json::from_slice(&message) {
                    said.push(Said {
                        plugin: name.clone(),
                        action,
                    });
                }
            }
            if let Some(fault) = fault {
                live.cart = None;
                said.push(Said {
                    plugin: name.clone(),
                    action: json!({"fault": fault.to_string()}),
                });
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
            .offer_with(&json!({"event": "bus"}), |name| seen.push(name.to_owned()));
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
}
