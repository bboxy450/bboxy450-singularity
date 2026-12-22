// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The runner: one Singularity `event_sink` plugin that gives every delivered event to the
//! cartridges in `cartridges/` and carries their host calls. See README.md.
#![allow(clippy::disallowed_methods)] // A plugin process: no UI thread.

use bboxy450_term_plugin_wasm::{Carts, grant, plain};
use bbt_plugin::event_sink as es;
use bbt_plugin_sdk::contracts::{AsEventSink, Base, EventSink};
use bbt_plugin_sdk::{Ctx, Init, Manifest, Refusal, RoleClass, run};
use serde_json::{Value, json};
use std::collections::{BTreeSet, VecDeque};

/// The host methods a cartridge may be granted; the operator's grant to the runner decides
/// which of them the host then admits.
const HOST_API: [&str; 4] = [
    "events.publish",
    "messages.send",
    "records.search",
    "records.fetch",
];

/// How many delivered envelope ids are remembered for deduplication.
const REMEMBERED: usize = 4096;

struct Runner {
    carts: Carts,
    seen: BTreeSet<String>,
    /// The same ids, oldest first: the one forgotten when a new one arrives.
    order: VecDeque<String>,
}

impl Runner {
    /// Whether `id` was delivered before; it is remembered from now on.
    fn seen(&mut self, id: &str) -> bool {
        if !self.seen.insert(id.to_owned()) {
            return true;
        }
        self.order.push_back(id.to_owned());
        if self.order.len() > REMEMBERED
            && let Some(oldest) = self.order.pop_front()
        {
            self.seen.remove(&oldest);
        }
        false
    }
}

fn refused(code: &str, message: impl std::fmt::Display) -> Refusal {
    Refusal::new(code, message.to_string())
}

impl Base for Runner {
    fn manifest() -> Manifest {
        let object = |properties: Value, required: &[&str]| {
            json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
        };
        let calls = json!({"type": "array", "items": {"type": "string", "enum": HOST_API}});
        let cartridge = json!({"type": "object", "properties": {
            "name": {"type": "string"}, "sha256": {"type": "string"},
            "calls": calls.clone(), "running": {"type": "boolean"}},
            "required": ["name", "sha256", "calls", "running"]});
        HOST_API
            .iter()
            .fold(
                Manifest::new(
                    "bboxy450-term-event_sink-wasm",
                    "WASM plugins",
                    "Runs the WASM cartridges in its cartridges directory on every delivered event",
                ),
                |manifest, method| manifest.host_api(method),
            )
            .tool(
                "cartridge_add",
                "Add or replace a WASM cartridge that runs on every delivered event. `path` is an absolute .wasm file; `calls` are the host methods it may call (none by default). It takes effect on the next event.",
                object(
                    json!({"path": {"type": "string"}, "name": {"type": "string"}, "calls": calls.clone()}),
                    &["path"],
                ),
                cartridge.clone(),
                RoleClass::Oracle,
            )
            .tool(
                "cartridge_list",
                "List the WASM cartridges that run on delivered events: name, SHA-256, granted host calls and whether each is running or set aside after a fault.",
                object(json!({}), &[]),
                json!({"type": "object", "properties": {"cartridges": {"type": "array", "items": cartridge}}, "required": ["cartridges"]}),
                RoleClass::Worker,
            )
            .tool(
                "cartridge_remove",
                "Remove a WASM cartridge and its grant. It stops receiving events from the next one.",
                object(json!({"name": {"type": "string"}}), &["name"]),
                json!({"type": "object", "properties": {"removed": {"type": "boolean"}}, "required": ["removed"]}),
                RoleClass::Oracle,
            )
            // Each cartridge is a span of the delivery it ran in (Settings, Plugins, timeline).
            .trace()
    }
    fn initialize(_init: Init, _ctx: &Ctx) -> Result<Self, Refusal> {
        let dir = std::env::current_dir()
            .map_err(|e| Refusal::new("sink_unavailable", e.to_string()))?
            .join("cartridges");
        std::fs::create_dir_all(&dir)
            .map_err(|e| Refusal::new("sink_unavailable", e.to_string()))?;
        Ok(Self {
            carts: Carts::new(&dir),
            seen: BTreeSet::new(),
            order: VecDeque::new(),
        })
    }
    fn call_tool(&mut self, name: &str, args: Value, _ctx: &Ctx) -> Result<Value, Refusal> {
        let dir = self.carts.dir().to_owned();
        let named = |name: &str| {
            plain(name)
                .then(|| name.to_owned())
                .ok_or_else(|| refused("invalid_arguments", "name: letters, digits, - and _"))
        };
        match name {
            "cartridge_add" => {
                let path = std::path::Path::new(args["path"].as_str().unwrap_or_default());
                if !path.is_absolute() {
                    return Err(refused("invalid_arguments", "path must be absolute"));
                }
                let name = named(args["name"].as_str().unwrap_or_else(|| {
                    path.file_stem().and_then(|s| s.to_str()).unwrap_or_default()
                }))?;
                let calls: Vec<String> = args["calls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|call| call.as_str().map(str::to_owned))
                    .collect();
                if let Some(unknown) = calls.iter().find(|c| !HOST_API.contains(&c.as_str())) {
                    return Err(refused("invalid_arguments", format!("unknown call {unknown}")));
                }
                let wasm = std::fs::read(path).map_err(|e| refused("cartridge_unreadable", e))?;
                if !wasm.starts_with(b"\0asm") {
                    return Err(refused("invalid_arguments", "path is not a WASM module"));
                }
                let stored = |e: std::io::Error| refused("sink_unavailable", e);
                // The grant names the new bytes, so it holds only once they are in place.
                let partial = dir.join(format!(".{name}.wasm.{}", std::process::id()));
                std::fs::write(&partial, &wasm).map_err(stored)?;
                std::fs::rename(&partial, dir.join(format!("{name}.wasm"))).map_err(stored)?;
                grant(&dir, &name, &calls).map_err(stored)?;
                let listed = self.carts.list().into_iter().find(|c| c.name == name);
                let listed = listed.ok_or_else(|| refused("sink_unavailable", "not stored"))?;
                Ok(json!({"name": listed.name, "sha256": listed.sha256, "calls": listed.calls, "running": listed.running}))
            }
            "cartridge_list" => Ok(json!({"cartridges": self.carts.list().into_iter().map(|c| {
                json!({"name": c.name, "sha256": c.sha256, "calls": c.calls, "running": c.running})
            }).collect::<Vec<_>>()})),
            "cartridge_remove" => {
                let name = named(args["name"].as_str().unwrap_or_default())?;
                let removed = std::fs::remove_file(dir.join(format!("{name}.wasm"))).is_ok();
                let _ = std::fs::remove_file(dir.join(format!("{name}.grant")));
                Ok(json!({"removed": removed}))
            }
            other => Err(refused(
                "unknown_tool",
                format!("this plugin does not serve tool {other}"),
            )),
        }
    }
}

impl EventSink for Runner {
    fn deliver(
        &mut self,
        req: es::DeliverRequest,
        ctx: &Ctx,
    ) -> Result<es::DeliverResult, Refusal> {
        let id = req.envelope.id.clone();
        if self.seen(&id) {
            return Ok(es::DeliverResult {
                id,
                accepted: true,
                reason: Some("duplicate".into()),
            });
        }
        let event = json!({"event": "bus", "subject": req.subject, "envelope": req.envelope});
        // A refused call is the host's answer to that cartridge, not a failed delivery.
        let mut host = |plugin: &str, method: &str, params: &Value| {
            ctx.host().request(method, params.clone()).map_err(|refusal| {
                eprintln!("{plugin}: {method}: {}", refusal.value());
                refusal.value()
            })
        };
        let said = self
            .carts
            .offer_with(&event, |name| ctx.span(name), Some(&mut host));
        for said in said {
            if let Some(fault) = said.action["fault"].as_str() {
                eprintln!("{}: set aside: {fault}", said.plugin);
            } else if let Some(line) = said.action["log"].as_str() {
                eprintln!("{}: {line}", said.plugin);
            }
        }
        Ok(es::DeliverResult {
            id,
            accepted: true,
            reason: None,
        })
    }
}

fn main() {
    run::<AsEventSink<Runner>>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduplication_remembers_a_bounded_number_of_ids() {
        let mut runner = Runner {
            carts: Carts::new(std::path::Path::new("/nonexistent")),
            seen: BTreeSet::new(),
            order: VecDeque::new(),
        };
        assert!(!runner.seen("first"));
        assert!(runner.seen("first"));
        for n in 0..REMEMBERED {
            assert!(!runner.seen(&n.to_string()));
        }
        assert_eq!(runner.seen.len(), REMEMBERED);
        assert_eq!(runner.order.len(), REMEMBERED);
        // The oldest id was forgotten; a recent one is still a duplicate.
        assert!(!runner.seen("first"));
        assert!(runner.seen(&(REMEMBERED - 1).to_string()));
    }

    #[test]
    fn seats_add_list_and_remove_a_cartridge_with_its_grant() {
        let dir = tempfile::tempdir().unwrap();
        let cartridges = dir.path().join("cartridges");
        std::fs::create_dir(&cartridges).unwrap();
        let source = dir.path().join("tap.wasm");
        let wasm = wat::parse_str(
            r#"(module (memory (export "memory") 1) (func (export "frame") (param f32)))"#,
        )
        .unwrap();
        std::fs::write(&source, &wasm).unwrap();
        let mut runner = Runner {
            carts: Carts::new(&cartridges),
            seen: BTreeSet::new(),
            order: VecDeque::new(),
        };
        let ctx = Ctx::detached(std::time::Duration::from_secs(1));
        let mut tool = |name: &str, args: Value| runner.call_tool(name, args, &ctx);

        let added = tool(
            "cartridge_add",
            json!({"path": source, "calls": ["records.search"]}),
        )
        .unwrap();
        let expected = json!({
            "name": "tap",
            "sha256": bboxy450_term_plugin_wasm::digest(&wasm),
            "calls": ["records.search"],
            "running": true,
        });
        assert_eq!(added, expected);
        assert_eq!(
            tool("cartridge_list", json!({})).unwrap(),
            json!({"cartridges": [expected]})
        );

        // Nothing outside the host API, no relative path, no path in a name, no other file.
        for refused in [
            json!({"path": source, "calls": ["wallet.send"]}),
            json!({"path": "tap.wasm"}),
            json!({"path": source, "name": "../tap"}),
            json!({"path": dir.path().join("cartridges/tap.grant")}),
        ] {
            assert!(tool("cartridge_add", refused.clone()).is_err(), "{refused}");
        }

        assert_eq!(
            tool("cartridge_remove", json!({"name": "tap"})).unwrap(),
            json!({"removed": true})
        );
        assert_eq!(
            tool("cartridge_list", json!({})).unwrap(),
            json!({"cartridges": []})
        );
        assert!(!cartridges.join("tap.grant").exists());
        assert_eq!(
            tool("cartridge_remove", json!({"name": "tap"})).unwrap(),
            json!({"removed": false})
        );
    }
}
