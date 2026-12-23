// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Plugin-provided seat tools.
//!
//! A plugin is an object, not a row in the MCP catalogue: none of these names
//! enter `tools/list`. `orient` carries them as `plugins` ([`objects`]) and
//! Python exposes each as `plugins.<provider>.<method>(...)`; a method named
//! `sql` is the query convention (`plugins.<provider>.sql(query)`), and what
//! the query means is the plugin's own business. The catalogue holds one
//! entry for all of them, `plugin_call {plugin, method, arguments}`; the names
//! below are how a method is addressed inside the host.
//!
//! Every enabled, checked plugin of the seat's knowledge root contributes:
//! - its contract methods as `plugin_<contract>_<provider>_<method>`, and
//! - its declared `tools` as `plugin_tool_<provider>_<name>` (the plugin
//!   serves them as MCP tools `tool_<name>`).
//!
//! Rules:
//! - Role comes from the contract (`Contract::role`) or the declared tool.
//!   Worker seats see worker tools; oracle seats see worker and oracle tools.
//!   Host-only methods (event_sink) are never exposed.
//! - A method whose request requires a host-owned field (`plugins::HOST_OWNED`)
//!   stays with the host, as do data_source write/commit: signing belongs to
//!   the host, so seats use the native knowledge and task tools for those.
//!   Seat arguments never carry a host-owned field.
//! - inputSchema/outputSchema come from the plugin's declared command (or
//!   tool) schemas; calls are validated against them and, for contract
//!   methods, against the contract schema too.
//! - Contract reads (resolve, fetch, search, list, links, graph, status,
//!   describe, changes_since) are journaled reads. Every other method and
//!   every declared tool is an effect, admitted once per op_id and never
//!   re-dispatched; an interrupted effect stays `unknown`.
//! - A result is returned as `{"result": <plugin result>}`.
//! - The object list is a per-root snapshot, refreshed when the workspace mounts
//!   and after every plugin control mutation. `orient` reads it each time
//!   against current authority. A call rereads current authority, so a stale
//!   entry is refused, never served.
use crate::{
    knowledge::{seat_reads::Completion, workspaces::RootBinding},
    mcp::{self, Call, SeatActor, journal::Journal},
    plugins::{PluginHost, SeatTool},
    registry::Class,
};
use serde_json::{Map, Value, json};
use std::time::{Duration, Instant};
use tokio::sync::{OwnedSemaphorePermit, oneshot};

/// One overall budget under the seat bridge's 10 s socket timeout.
const BUDGET: Duration = Duration::from_secs(8);

/// The one catalogue entry for every plugin: `{plugin, method, arguments}`.
pub(crate) const CALL: &str = "plugin_call";

pub(crate) fn handles(tool: &str) -> bool {
    tool.starts_with("plugin_") && tool != "plugin_control"
}

fn visible(tool: &SeatTool, actor: &SeatActor) -> bool {
    !tool.oracle || actor.role.class == Class::Oracle
}

/// Split a standalone schema into its definitions and a body that refers to
/// them from the document root.
fn hoist(schema: &Value) -> (Map<String, Value>, Value) {
    let mut body = schema.clone();
    let defs = body
        .as_object_mut()
        .and_then(|object| {
            object.remove("$schema");
            object.remove("$defs")
        })
        .and_then(|defs| defs.as_object().cloned())
        .unwrap_or_default();
    (defs, body)
}

fn input_schema(schema: &Value) -> Value {
    let (defs, body) = hoist(schema);
    let mut input = if body["type"] == "object" && body.get("$ref").is_none() {
        body
    } else {
        json!({"type":"object","allOf":[body]})
    };
    if !defs.is_empty() {
        input["$defs"] = Value::Object(defs);
    }
    if !input["properties"].is_object() {
        input["properties"] = json!({});
    }
    if !input["required"].is_array() {
        input["required"] = json!([]);
    }
    input
}

/// The actor's plugins as objects: `[{name, methods: [{name, tool,
/// description, inputSchema, read}]}]`. Python builds
/// `plugins.<name>.<method>(...)` from it and calls through [`CALL`].
pub(crate) fn objects(tools: &[SeatTool], actor: &SeatActor) -> Vec<Value> {
    let mut objects: Vec<(&str, Vec<Value>)> = Vec::new();
    for tool in tools.iter().filter(|tool| visible(tool, actor)) {
        let method = json!({
            "name": tool.method,
            "description": tool.description,
            "inputSchema": input_schema(&tool.input_schema),
            "read": tool.read,
        });
        match objects.iter_mut().find(|(name, _)| *name == tool.object) {
            Some((_, methods)) => methods.push(method),
            None => objects.push((&tool.object, vec![method])),
        }
    }
    objects
        .into_iter()
        .map(|(name, methods)| json!({"name": name, "methods": methods}))
        .collect()
}

pub(crate) struct Job {
    pub plugins: PluginHost,
    pub actor: SeatActor,
    pub binding: RootBinding,
    pub revision: u64,
    pub call: Call,
    pub journal: Journal,
    pub reply: oneshot::Sender<crate::store::Result<Value>>,
    pub permit: OwnedSemaphorePermit,
}

impl Job {
    /// Blocking plugin IO; the logic owner revalidates seat and root on completion.
    pub(crate) fn run(self) -> Completion {
        let Self {
            plugins,
            actor,
            binding,
            revision,
            call,
            journal,
            reply,
            permit,
        } = self;
        let _permit = permit;
        // `plugin_call` names the object and method; its `arguments` are the
        // method's own. A direct name carries the method's arguments as is.
        let through = call.tool == CALL;
        let (object, method) = (
            call.args["plugin"].as_str().unwrap_or_default(),
            call.args["method"].as_str().unwrap_or_default(),
        );
        let args = if through {
            match call.args.get("arguments") {
                Some(Value::Object(arguments)) => Value::Object(arguments.clone()),
                _ => json!({}),
            }
        } else {
            call.args.clone()
        };
        let current = || {
            plugins
                .seat_tools()
                .iter()
                .find(|tool| {
                    visible(tool, &actor)
                        && if through {
                            tool.object == object && tool.method == method
                        } else {
                            tool.name == call.tool
                        }
                })
                .cloned()
        };
        let result = match current() {
            None => journal.checked(
                &actor,
                &call,
                mcp::error(
                    call.op_id,
                    "unknown_tool",
                    "no enabled plugin offers this method to your role; orient lists them under plugins",
                ),
            ),
            Some(tool) => {
                let dispatch = || match plugins.call_seat_tool(
                    &tool,
                    args.clone(),
                    Instant::now() + BUDGET,
                ) {
                    Ok(value) => mcp::success(call.op_id, json!({"result": value})),
                    Err(reason) => mcp::error_retry(
                        call.op_id,
                        &reason.code,
                        &reason.message,
                        reason.retry_after_ms,
                    ),
                };
                if tool.read {
                    journal.checked_authorized(&actor, &call, dispatch(), |_| current().is_some())
                } else {
                    journal.effect(&actor, &call, dispatch)
                }
            }
        };
        Completion {
            actor,
            binding,
            revision,
            reply,
            result,
            native_authority: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // keeps: plugin seat tools — a busy refusal keeps its retry hint in both
    // the structured and the text form; other refusals carry none.
    #[test]
    fn busy_plugin_tool_refusals_carry_retry_after_ms() {
        let op = crate::Ulid::from(7_u128);
        let busy = mcp::error_retry(op, "provider_busy", "busy", Some(100));
        assert_eq!(busy["isError"], true);
        assert_eq!(busy["structuredContent"]["error"]["retry_after_ms"], 100);
        let text: Value =
            serde_json::from_str(busy["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text, busy["structuredContent"]);
        let plain = mcp::error_retry(op, "rejected", "no", None);
        assert_eq!(plain, mcp::error(op, "rejected", "no"));
    }
}
