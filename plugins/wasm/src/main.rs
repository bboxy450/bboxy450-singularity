// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The runner: one Singularity `event_sink` plugin that gives every delivered event to the
//! cartridges in `cartridges/` and carries their host calls. See README.md.
#![allow(clippy::disallowed_methods)] // A plugin process: no UI thread.

use bboxy450_term_plugin_wasm::Carts;
use bbt_plugin::event_sink as es;
use bbt_plugin_sdk::contracts::{AsEventSink, Base, EventSink};
use bbt_plugin_sdk::{Ctx, Init, Manifest, Refusal, run};
use serde_json::json;
use std::collections::BTreeSet;

/// The host methods a cartridge may ask for; the operator's grant to the runner decides.
const HOST_API: [&str; 4] = [
    "events.publish",
    "messages.send",
    "records.search",
    "records.fetch",
];

struct Runner {
    carts: Carts,
    seen: BTreeSet<String>,
}

impl Base for Runner {
    fn manifest() -> Manifest {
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
        })
    }
}

impl EventSink for Runner {
    fn deliver(
        &mut self,
        req: es::DeliverRequest,
        ctx: &Ctx,
    ) -> Result<es::DeliverResult, Refusal> {
        let id = req.envelope.id.clone();
        if !self.seen.insert(id.clone()) {
            return Ok(es::DeliverResult {
                id,
                accepted: true,
                reason: Some("duplicate".into()),
            });
        }
        let event = json!({"event": "bus", "subject": req.subject, "envelope": req.envelope});
        for said in self.carts.offer_with(&event, |name| ctx.span(name)) {
            if let Some(method) = said.action["call"].as_str() {
                // A refused call is the host's answer to that cartridge, not a failed delivery.
                if let Err(refusal) = ctx.host().request(method, said.action["params"].clone()) {
                    eprintln!("{}: {method}: {}", said.plugin, refusal.value());
                }
            } else if let Some(fault) = said.action["fault"].as_str() {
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
    // `run FILE.wasm [ARGS]`: be the runtime of one contract plugin built as WASM. With no
    // arguments the plugin is told what the host wants, as a native plugin sees for itself:
    // its shape when nothing will arrive on stdin, serving otherwise.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [word, file, rest @ ..] = args.as_slice()
        && word == "run"
    {
        let asked = match rest {
            [] if bbt_plugin_sdk::os::stdin_is_terminal_or_closed() => vec!["--shape".into()],
            [] => vec!["--serve".into()],
            rest => rest.to_vec(),
        };
        let ran = std::fs::read(file)
            .map_err(|e| e.to_string())
            .and_then(|wasm| bboxy450_term_plugin_wasm::wasi::run(&wasm, &asked));
        std::process::exit(ran.unwrap_or_else(|fault| {
            eprintln!("{file}: {fault}");
            70
        }));
    }
    run::<AsEventSink<Runner>>();
}
