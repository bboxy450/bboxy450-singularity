// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! MCP hint graph: actionable next reads, projected without executing or altering receipts.
//! Keep advice in structuredContent AND its text mirror. Codex may prefer the
//! structured result exclusively; _meta and an extra text block are insufficient.
//! https://developers.openai.com/plugins/build/mcp-server#return-useful-results-without-ui
//! https://github.com/openai/codex/blob/bbe8cde1c362b090cd1c683db2d9139047d8aede/codex-rs/protocol/src/models.rs#L2048
//! Advice is not authorization or an automatic tool invocation. Attach it only
//! at response boundaries, after durable journal/signature work has completed.
use serde_json::{Value, json};

use super::Call;
use crate::knowledge::types::DOCUMENT_TYPES;

fn tool(name: &str, arguments: Value, reason: &str) -> Value {
    json!({"reason":reason,"method":"tools/call","params":{"name":name,"arguments":arguments}})
}

fn catalogue() -> Value {
    json!({"reason":"Read your permitted tools and exact input schemas, then correct the arguments.","method":"tools/list","params":{}})
}

pub(crate) fn recovery(op: crate::Ulid) -> Vec<Value> {
    vec![tool(
        "operation_status",
        json!({"original_op_id":op}),
        "Read the original outcome before retrying; never repeat an unknown effect.",
    )]
}

/// Tool edges target reads available to both worker and Oracle roles, except
/// after the Oracle-only close-out tools (task_accept, task_close,
/// workspace_audit): those guide the Oracle through accept → close → seat_close
/// → workspace_release, one step per hint. Advice never performs the step.
fn next(call: &Call, result: &Value) -> Vec<Value> {
    let data = &result["structuredContent"];
    if matches!(
        call.tool.as_str(),
        "python_execute"
            | "python_execute_orient"
            | "python_execution_get"
            | "python_execution_cancel"
            | "cron"
    ) {
        // Runtime faults carry precise recovery data; preserve their guidance
        // instead of replacing it with the native journal's unrelated op ID.
        if let Some(hints) = data["hints"].as_array().filter(|hints| !hints.is_empty()) {
            return hints.clone();
        }
        if call.tool == "python_execute_orient" && data["ready"] == true {
            return vec![tool(
                "attention_get",
                json!({}),
                "Your attention set controls which messages wake this seat, arrive in a digest or wait in the inbox. Use attention.list() for overrides and attention.forget(path, kind=kind) to restore defaults. Focus remembers the current goal between Python calls without changing wakeups.",
            )];
        }
        if let Some(execution) = data["execution_id"].as_str()
            && !matches!(
                data["status"].as_str(),
                Some("starting" | "running" | "cancelling")
            )
            && data["next_cursor"].is_string()
        {
            let args = json!({"execution_id":execution, "cursor":data["next_cursor"]});
            return vec![tool(
                "python_execution_get",
                args,
                "Read the retained execution/output cursor; do not rerun the script or replay earlier effects.",
            )];
        }
        return vec![];
    }
    if call.tool == "dream_feedback"
        && (data["status"] == "unknown"
            || matches!(
                data["error"]["code"].as_str(),
                Some("unknown" | "op_id_reused")
            ))
    {
        return recovery(call.op_id);
    }
    if call.tool == "dream_feedback" && data["error"]["code"] == "not_found" {
        return vec![tool(
            "orient",
            json!({}),
            "No qualifying host offer; no report recorded. A tool result is not model use or Recall.",
        )];
    }
    if call.tool == "dream_search" && data["reason"] == "no_published_input" {
        return vec![tool(
            "orient",
            json!({}),
            "Lesson proof/transport unavailable; reads never prepare. Observations are historical.",
        )];
    }
    if data["status"] == "unknown"
        || matches!(
            data["error"]["code"].as_str(),
            Some("unknown" | "op_id_reused" | "commit_not_confirmed" | "write_not_confirmed")
        )
    {
        let original = call.args["original_op_id"]
            .as_str()
            .and_then(|id| id.parse().ok())
            .unwrap_or(call.op_id);
        return recovery(original);
    }
    if result["isError"] == true {
        let code = data["error"]["code"].as_str().unwrap_or_default();
        let message = data["error"]["message"].as_str().unwrap_or_default();
        if call.tool == "task_close" && code == "rejected" {
            if matches!(
                message,
                "task outside caller swarm" | "task swarm is ambiguous"
            ) {
                return vec![tool(
                    "task_list",
                    json!({"status":"accepted"}),
                    "Skip this task. List accepted work in your own swarm before closing more tasks.",
                )];
            }
            if message.starts_with("only an accepted task can be closed") {
                return vec![tool(
                    "task_status",
                    json!({"task_path":call.args["task_path"]}),
                    "Check the current state before acting. Skip tasks already done.",
                )];
            }
        }
        if code == "artifact_image_refused" && call.args["media_type"] == "application/wasm" {
            return vec![tool("servitor_orient", json!({}), "Check what a servitor may import and export; the refusal above names the import or trap.")];
        }
        if code == "artifact_conflict" {
            return vec![tool(
                "artifact_read",
                json!({"id":call.args["id"]}),
                "Read the current image revision and reconcile the conflict before a new update.",
            )];
        }
        if code == "not_stored" {
            return vec![tool(
                "provenance_get",
                json!({"locator":call.args["id"]}),
                "Inspect reference custody and recorded provenance.",
            )];
        }
        if matches!(code, "invalid_report" | "report_author_mismatch") {
            return vec![tool(
                "knowledge_types",
                json!({"type":"report"}),
                "Call knowledge_types for report and correct all listed fields in one new request: task, author (your authenticated seat:ULID), created, commits and verify. No report was published by this rejection.",
            )];
        }
        if code == "document_type_prefix_required"
            || message.contains("document_type_prefix_required")
        {
            return vec![tool(
                "knowledge_types",
                json!({}),
                "Choose a supported document type and use its directory before the slug.",
            )];
        }
        if matches!(
            code,
            "swarm_root_changed" | "root_changed" | "workspace_pending" | "forbidden"
        ) {
            return vec![tool(
                "orient",
                json!({}),
                "Refresh your current workspace, role and permitted tools.",
            )];
        }
        // tools/list is a client protocol method, not a tool the model can call.
        return vec![tool(
            "orient",
            json!({}),
            "Refresh your current seat and workflow tools, then correct the arguments using the tool's input schema.",
        )];
    }
    let hint = match call.tool.as_str() {
        "artifact_orient" => tool("servitor_orient", json!({}), "A WASM artifact is a servitor: learn to start one from a kit, build it and play it inline."),
        "artifact_store" | "artifact_update" => {
            // A stored cartridge is a servitor: say where it goes next.
            if data["media_type"] == "application/wasm"
                || data["artifact"]["media_type"] == "application/wasm"
                || data["revision"]["media_type"] == "application/wasm"
            {
                return vec![tool("servitor_orient", json!({}), "You stored a servitor. Put its Play link on its own line in your reply or document, and say its job, how to watch it and how to dismiss it.")];
            }
            return Vec::new();
        }
        "servitor_orient" | "artifact_wasm_orient" => tool("servitor_new", json!({"name":"my-servitor","kit":"game"}), "Start a servitor from a kit: game, screen, sim, cad or worker."),
        "servitor_new" => tool("artifact_store", json!({"media_type":"application/wasm","source_path":"my-servitor/target/wasm32-unknown-unknown/release/my_servitor.wasm"}), "After writing the files and running the build command, store the cartridge to get its Play link."),
        "workspace_get" if data["workspace"]["state"] == "unknown" => {
            let mut hints = vec![tool(
                "workspace_orient",
                json!({}),
                "Reconcile the original recorded resource; do not prepare a replacement or retry an unknown release.",
            )];
            if let Some(op) = data["workspace"]["operation_id"]
                .as_str()
                .and_then(|id| id.parse().ok())
            {
                hints.extend(recovery(op));
            }
            return hints;
        }
        "task_accept" => {
            if let Some(path) = call.args["task_path"].as_str() {
                return vec![tool(
                    "task_close",
                    json!({"task_path":path}),
                    "Accepted. Once the work is landed on origin/main, close the task as done; the next hints guide closing its seat and releasing its worktree.",
                )];
            }
            return Vec::new();
        }
        "task_close" => {
            let mut hints = Vec::new();
            if let Some(seat) = data["assignee"]
                .as_str()
                .and_then(|a| a.strip_prefix("seat:"))
                .filter(|seat| seat.parse::<crate::Ulid>().is_ok())
            {
                hints.push(tool(
                    "seat_close",
                    json!({"seat_id":seat}),
                    "Task is done. Now consider closing the assignee's seat if it holds no other live task; finished seats are clutter (60 s undo).",
                ));
            }
            if let Some(path) = call.args["task_path"].as_str() {
                hints.push(tool(
                    "workspace_audit",
                    json!({"task_path":path}),
                    "Then clean up the task's worktree: audit returns a workspace_release hint for each release-ready checkout.",
                ));
            }
            return hints;
        }
        "workspace_audit" => {
            return data["workspaces"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|w| {
                    w["worktree_exists"] == true
                        && w["findings"].as_array().is_some_and(|f| {
                            f.iter().any(|f| f == "release_due" || f == "release_failed")
                        })
                })
                .take(8)
                .map(|w| {
                    tool(
                        "workspace_release",
                        json!({"workspace_id":w["workspace_id"],"expected_revision":w["revision"]}),
                        "Release this worktree after its writer seat is closed and only generated outputs remain; commits are kept on the branch.",
                    )
                })
                .collect();
        }
        "workspace_prepare" | "workspace_release" => {
            return data["workspace"]["workspace_id"].as_str().map(|id|vec![tool("workspace_get",json!({"workspace_id":id}),"Inspect the durable workspace state. Preparing/releasing is not readiness; never replace an unknown operation.")]).unwrap_or_default();
        }
        "orient" => {
            let mut hints = vec![
                tool(
                    "knowledge_orient",
                    json!({}),
                    "Load the selected provider's skill, document-writing workflow and task guidance before knowledge work.",
                ),
                tool(
                    "knowledge_types",
                    json!({}),
                    "Choose a document type and learn how to write it.",
                ),
                tool(
                    "task_list",
                    json!({}),
                    "Read the tasks visible to your seat.",
                ),
            ];
            let has = |name: &str| {
                data["tools"].as_array().is_some_and(|tools| {
                    tools.iter().any(|entry| entry["name"] == name)
                })
            };
            if has("workbooks_orient") {
                hints.push(tool("workbooks_orient", json!({}), "Using or sharing a .den workbook? Discover repositories, Python steps and optional plugins."));
            }
            if has("workspace_prepare") {
                hints.push(tool("workspace_orient",json!({}),"Load the configured providers and managed worker provisioning/launch/delegation workflow before creating a worker workspace."));
            }
            if has("python_execute_orient") {
                if has("servitor_orient") {
                    hints.push(tool("servitor_orient",json!({}),"Building something interactive or remote: a game, a phone screen, a simulation, a CAD tool, a worker on another machine? It is a servitor. One call shows how to start, build and play one."));
                }
                hints.insert(0, tool("python_execute_orient", json!({}), "Start here: python_execute is your superpower. Never use Bash or a shell tool: run every command through sh() in python_execute. In managed sessions use watch(store, key) for a key change, cron for a schedule, or return from a long run for a completion wake."));
                if has("attention_get") && has("attention_set") && has("ch_subscribe") {
                    let mut guide = String::from("Start with attention.wakes() for rules, runs, cron and watches. Use ch_subscribe for a granted feed if needed. Events default to inbox. In Python use attention.watch('#builds', kind='event'), check attention.list(), restore with attention.forget('#builds', kind='event'). Text is conversation.");
                    if has("event_wait") {
                        guide.push_str(" Use bboxy.event_wait(topic='task/*/status') for a bus cursor. Pass after=cursor in a loop, advancing to each returned cursor until events arrive. Return for a completion wake.");
                    }
                    if has("mail_wait") {
                        guide.push_str(" For mail, loop on bounded bboxy.mail_wait(after=cursor) in one run until actionable, then return and retain the cursor.");
                    }
                    hints.insert(1, tool("attention_get", json!({}), &guide));
                }
            }
            return hints;
        }
        "knowledge_orient" => {
            if let Some(uri) = data["skills"]
                .as_array()
                .and_then(|skills| skills.iter().find(|s| s["requires_skill_read"] == true))
                .and_then(|s| s["uri"].as_str())
            {
                tool(
                    "skill_read",
                    json!({"uri":uri}),
                    "Load the remaining provider guidance before writing.",
                )
            } else if !data["provider_error"].is_null() {
                tool(
                    "knowledge_status",
                    json!({}),
                    "Inspect why the selected provider's guidance is unavailable.",
                )
            } else {
                tool(
                    "knowledge_search",
                    json!({"query":"type:spec"}),
                    "Read existing intent and linked tasks before writing or creating duplicates.",
                )
            }
        }
        "knowledge_types" | "graph_read" => {
            let query = call.args["type"]
                .as_str()
                .map(|kind| format!("type:{kind}"))
                .unwrap_or_default();
            tool(
                "knowledge_search",
                json!({"query":query}),
                "Find existing documents before creating or changing one.",
            )
        }
        "knowledge_search" => match data["items"][0]["ref"]["path"].as_str() {
            Some(path) => tool(
                "knowledge_fetch",
                json!({"locator":path}),
                "Read the first matching document and retain its reference and etag.",
            ),
            None => tool(
                "knowledge_types",
                json!({}),
                "Review document purposes, paths and writing instructions.",
            ),
        },
        "knowledge_write" => match data["record"]["path"].as_str() {
            Some(path) => tool(
                "knowledge_fetch",
                json!({"locator":path}),
                "Read back this draft. Use knowledge_commit deliberately for a substantial checkpoint, before cross-machine sharing, or after final acceptance; do not commit each edit.",
            ),
            None => tool(
                "knowledge_types",
                json!({}),
                "Review the supported document types and write conventions.",
            ),
        },
        "knowledge_fetch" => {
            let kind = data["frontmatter"]["type"].as_str();
            let args =
                match kind.filter(|kind| DOCUMENT_TYPES.iter().any(|entry| entry.kind == *kind)) {
                    Some(kind) => json!({"type":kind}),
                    None => json!({}),
                };
            tool(
                "knowledge_types",
                args,
                "Read the document type's purpose and update guidance before editing.",
            )
        }
        "knowledge_status" => tool(
            "skill_list",
            json!({}),
            "Read the selected provider's current guidance.",
        ),
        "skill_list" => match data["skills"][0]["uri"].as_str() {
            Some(uri) => tool(
                "skill_read",
                json!({"uri":uri}),
                "Read a discovered skill using its exact current URI.",
            ),
            None => tool(
                "knowledge_types",
                json!({}),
                "Read the host's built-in document guidance.",
            ),
        },
        "skill_read" => tool(
            "knowledge_types",
            json!({}),
            "Choose the appropriate document type for this workflow.",
        ),
        "self_status" => tool(
            "task_list",
            json!({}),
            "Read the work currently visible to your seat.",
        ),
        "task_status" => tool(
            "graph_read",
            json!({"graph":"task"}),
            "Inspect the task's surrounding work and dependencies.",
        ),
        name if name.starts_with("task_") => match call.args["task_path"].as_str() {
            Some(path) => tool(
                "task_status",
                json!({"task_path":path}),
                "Read the current task state and verification requirements.",
            ),
            None => tool(
                "orient",
                json!({}),
                "Read your current tasks and permitted next actions.",
            ),
        },
        name if name.starts_with("artifact_") => tool(
            "knowledge_search",
            json!({"query":"type:artifact"}),
            "Find artifact records and their provenance.",
        ),
        _ => tool(
            "orient",
            json!({}),
            "Read your current context and permitted next actions.",
        ),
    };
    vec![hint]
}

/// Optional host-envelope field; plugin result schemas remain nested/unchanged.
pub(crate) fn schema() -> Value {
    json!({"type":"array","description":"Advisory next reads; params.name identifies an exposed tool, not an automatic action or authorization grant.",
        "items":{"type":"object","properties":{"reason":{"type":"string"},"method":{"type":"string"},"params":{"type":"object"}},"required":["reason","method","params"],"additionalProperties":true}})
}

/// Project advice onto a wire copy, never into canonical journaled receipts.
/// Idempotent: the server socket and a newer bridge can both apply this. Socket
/// projection also reaches old, still-running bridges after a logic refresh.
pub(crate) fn attach(call: &Call, result: Value) -> Value {
    let mut hints = next(call, &result);
    for hint in result["structuredContent"]["hints"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if hint["kind"] == "unread_messages" && !hints.contains(hint) {
            hints.insert(0, hint.clone());
        }
    }
    project(result, hints)
}

pub(crate) fn with_message_hint(call: &Call, result: Value, hint: Value) -> Value {
    let mut hints = next(call, &result);
    hints.retain(|h| h["kind"] != "unread_messages");
    hints.insert(0, hint);
    project(result, hints)
}

/// Refresh a host JSON text mirror after adding receipt-only metadata.
pub(crate) fn remirror(mut result: Value) -> Value {
    let data = result["structuredContent"].clone();
    if !data["op_id"].is_null() {
        for block in result["content"].as_array_mut().into_iter().flatten() {
            if block["text"]
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .is_some_and(|old| old["op_id"] == data["op_id"])
            {
                block["text"] = data.to_string().into();
            }
        }
    }
    result
}

fn project(result: Value, hints: Vec<Value>) -> Value {
    let mut projected = result.clone();
    if let Some(data) = projected["structuredContent"].as_object_mut() {
        if let Some(tools) = data.get("tools").and_then(Value::as_array)
            && tools.iter().any(|t| t["name"] == "orient")
        {
            data.insert("orient_tree".into(), orient_tree(tools));
        }
        data.insert("hints".into(), json!(hints));
        let text = projected["structuredContent"].to_string();
        let mirror = result["content"].as_array().and_then(|content| {
            content.iter().position(|block| {
                block["text"]
                    .as_str()
                    .and_then(|text| serde_json::from_str::<Value>(text).ok())
                    .as_ref()
                    == Some(&result["structuredContent"])
            })
        });
        if let Some(index) = mirror {
            projected["content"][index]["text"] = text.into();
        } else if let Some(content) = projected["content"].as_array_mut() {
            content.push(json!({"type":"text","text":text}));
        }
    } else if let Some(content) = projected["content"].as_array_mut() {
        let block = json!({"type":"text","text":json!({"hints":hints}).to_string()});
        if !content.contains(&block) {
            content.push(block);
        }
    }
    projected["_meta"]["bboxy450/hints"] = json!(hints);
    // Account for all copies and leave room for the enclosing JSON-RPC frame.
    if serde_json::to_vec(&projected)
        .is_ok_and(|bytes| bytes.len().saturating_add(2048) < super::bridge::MAX_FRAME)
    {
        projected
    } else {
        result
    }
}

pub(crate) fn protocol(code: i64, message: &str) -> Vec<Value> {
    if code == -32002 && message == "Initialize first" {
        vec![
            json!({"reason":"Initialize the MCP connection before listing or calling tools.","method":"initialize","params":{
                "protocolVersion":super::bridge::VERSIONS[0],"clientInfo":{"name":"harness","version":"1"},"capabilities":{}
            }}),
        ]
    } else {
        vec![catalogue()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Ulid,
        mcp::SeatActor,
        registry::{Class, Role},
    };

    #[test]
    fn mcp_hint_graph_keeps_tool_data_and_unknown_operation_identity() {
        let op = Ulid::from(1_u128);
        let call = Call {
            op_id: op,
            tool: "knowledge_write".into(),
            args: json!({}),
        };
        let receipt = super::super::error(op, "unknown", "original outcome unknown");
        let hinted = attach(&call, receipt.clone());
        let mut core = hinted["structuredContent"].clone();
        core.as_object_mut().unwrap().remove("hints");
        assert_eq!(
            core, receipt["structuredContent"],
            "canonical receipt changed"
        );
        let hints = hinted["_meta"]["bboxy450/hints"].as_array().unwrap();
        assert_eq!(hints.len(), 1);
        assert_eq!(hints[0]["params"]["name"], "operation_status");
        assert_eq!(hints[0]["params"]["arguments"]["original_op_id"], json!(op));
        assert_eq!(
            serde_json::from_str::<Value>(hinted["content"][0]["text"].as_str().unwrap()).unwrap()
                ["hints"],
            json!(hints)
        );
        // Codex's structured-only path and a legacy text client both see advice.
        assert_eq!(hinted["structuredContent"]["hints"], json!(hints));
        assert_eq!(
            attach(&call, hinted.clone()),
            hinted,
            "double projection changed the reply"
        );
        assert_eq!(hinted["isError"], true);
    }

    #[test]
    fn report_feedback_is_actionable_in_structured_and_text_clients() {
        let call = Call {
            op_id: Ulid::from(9_u128),
            tool: "knowledge_write".into(),
            args: json!({"frontmatter":{"type":"report"}}),
        };
        let error =
            bbt_doc::reports::validate("reports/2026-11-05-work.md", &call.args["frontmatter"])
                .unwrap_err();
        let reply = attach(
            &call,
            super::super::error(call.op_id, "invalid_report", &error),
        );
        let structured = &reply["structuredContent"];
        for field in ["task:", "author:", "created:", "commits:", "verify:"] {
            assert!(
                structured["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains(field)
            );
        }
        assert_eq!(structured["hints"][0]["params"]["name"], "knowledge_types");
        assert_eq!(
            structured["hints"][0]["params"]["arguments"],
            json!({"type":"report"})
        );
        let text: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(&text, structured);
    }

    #[test]
    fn projection_preserves_non_json_content_and_is_idempotent() {
        let call = Call {
            op_id: Ulid::from(9_u128),
            tool: "knowledge_status".into(),
            args: json!({}),
        };
        let result = json!({"structuredContent":{"result":{"signature":"opaque signed bytes"}}, "content":[{"type":"text","text":"Provider narrative"}]});
        let projected = attach(&call, result.clone());
        assert_eq!(projected["content"][0], result["content"][0]);
        assert_eq!(
            projected["structuredContent"]["result"],
            result["structuredContent"]["result"]
        );
        assert_eq!(attach(&call, projected.clone()), projected);
        let text_only = attach(
            &call,
            json!({"content":[{"type":"text","text":"Narrative"}]}),
        );
        assert_eq!(attach(&call, text_only.clone()), text_only);
    }

    #[test]
    fn mcp_hint_graph_never_makes_a_large_result_exceed_the_frame() {
        let call = Call {
            op_id: crate::Ulid::from(1_u128),
            tool: "orient".into(),
            args: json!({}),
        };
        let result = json!({"content":[{"type":"text","text":"x".repeat(super::super::bridge::MAX_FRAME - 1024)}]});
        assert_eq!(attach(&call, result.clone()), result);
    }

    #[test]
    fn event_wakes_are_discoverable_from_orient_with_receiver_tools() {
        let call = Call {
            op_id: Ulid::from(7_u128),
            tool: "orient".into(),
            args: json!({}),
        };
        let guide = |names: &[&str]| {
            let tools: Vec<_> = names.iter().map(|name| json!({"name": name})).collect();
            next(&call, &super::super::success(call.op_id, json!({"tools": tools})))
                .into_iter()
                .find(|hint| hint["params"]["name"] == "attention_get")
        };
        assert!(guide(&["python_execute_orient"]).is_none());
        let hint = guide(&["python_execute_orient", "attention_get", "attention_set", "ch_subscribe"])
            .expect("orient must teach receiver-controlled event wakes");
        assert!(!hint["reason"].as_str().unwrap().contains("mail_wait"));
        let mail = guide(&["python_execute_orient", "attention_get", "attention_set", "ch_subscribe", "mail_wait"]).unwrap();
        assert!(mail["reason"].as_str().unwrap().contains("mail_wait"));
        for step in ["ch_subscribe", "attention.watch", "kind='event'", "attention.list", "attention.forget"] {
            assert!(hint["reason"].as_str().unwrap().contains(step), "{step}: {hint}");
        }
    }

    #[test]
    fn a_harness_reaches_a_servitor_from_orient_by_hints_alone() {
        let call = |tool: &str, args: Value| Call {
            op_id: Ulid::from(7_u128),
            tool: tool.into(),
            args,
        };
        let follow = |call: &Call, data: Value, to: &str| {
            let hints = next(call, &super::super::success(call.op_id, data));
            assert!(
                hints.iter().any(|h| h["params"]["name"] == to),
                "{} does not lead to {to}: {hints:?}",
                call.tool
            );
        };
        let tools = json!({"tools":[{"name":"python_execute_orient"},{"name":"servitor_orient"}]});
        follow(&call("orient", json!({})), tools, "servitor_orient");
        follow(&call("artifact_orient", json!({})), json!({}), "servitor_orient");
        follow(&call("servitor_orient", json!({})), json!({}), "servitor_new");
        follow(&call("artifact_wasm_orient", json!({})), json!({}), "servitor_new");
        follow(&call("servitor_new", json!({"name":"a"})), json!({}), "artifact_store");
        let stored = json!({"id":"x","media_type":"application/wasm","revision":1});
        follow(&call("artifact_store", json!({})), stored.clone(), "servitor_orient");
        follow(&call("artifact_update", json!({})), stored, "servitor_orient");
        // Storing a picture says nothing about servitors.
        let picture = super::super::success(Ulid::from(7_u128), json!({"media_type":"image/svg+xml"}));
        assert!(next(&call("artifact_store", json!({})), &picture).is_empty());
        // A seat without the tool is never pointed at it.
        let without = super::super::success(Ulid::from(7_u128), json!({"tools":[{"name":"python_execute_orient"}]}));
        assert!(next(&call("orient", json!({})), &without).iter().all(|h| h["params"]["name"] != "servitor_orient"));
    }

    #[test]
    fn mcp_hint_graph_edges_use_role_permitted_tools_and_valid_arguments() {
        for class in [Class::Worker, Class::Oracle] {
            let actor = SeatActor {
                seat_id: Ulid::from(1_u128),
                process_generation: 1,
                swarm_id: Ulid::from(2_u128),
                role: Role {
                    name: "fixture".into(),
                    class,
                },
                grant_epoch: 1,
                issuer_kind: crate::messaging::wire::IssuerKind::LocalDev,
            };
            let catalogue = super::super::tools::catalogue(&actor);
            let tools = catalogue["tools"].as_array().unwrap();
            for source in tools {
                let call = Call {
                    op_id: Ulid::from(3_u128),
                    tool: source["name"].as_str().unwrap().into(),
                    args: json!({"type":"concern","task_path":"tasks/example.md"}),
                };
                for result in [
                    super::super::success(
                        call.op_id,
                        json!({
                            "items":[{"ref":{"path":"notes/example.md"}}],
                            "skills":[{"uri":"bboxy://skills/example"}],
                            "record":{"path":"notes/example.md"},"frontmatter":{"type":"note"}
                        }),
                    ),
                    super::super::error(call.op_id, "invalid_arguments", "correct the arguments"),
                    super::super::error(call.op_id, "unknown", "outcome unknown"),
                ] {
                    for hint in next(&call, &result) {
                        if hint["method"] == "tools/list" {
                            continue;
                        }
                        let target = tools
                            .iter()
                            .find(|t| t["name"] == hint["params"]["name"])
                            .unwrap_or_else(|| panic!("forbidden hint: {hint}"));
                        let validator = jsonschema::validator_for(&target["inputSchema"]).unwrap();
                        assert!(
                            validator.is_valid(&hint["params"]["arguments"]),
                            "invalid hint: {hint}"
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn python_run_completion_wakes_replace_live_polling_hints() {
    let id = crate::Ulid::new();
    for name in ["python_execute", "python_execution_get"] {
        let call = Call {
            op_id: crate::Ulid::new(),
            tool: name.into(),
            args: json!({}),
        };
        let wait = json!({"kind":"completion_wake","reason":"End this turn and wait for the completion wake."});
        let live = json!({"execution_id":id,"status":"running","completion_wake":"pending",
            "next_cursor":"1","hints":[wait]});
        let result = attach(
            &call,
            json!({"structuredContent":live,"content":[{"type":"text","text":live.to_string()}]}),
        );
        assert_eq!(result["structuredContent"]["hints"], json!([wait]));
        assert_eq!(
            serde_json::from_str::<Value>(result["content"][0]["text"].as_str().unwrap()).unwrap(),
            result["structuredContent"]
        );

        let old_runtime =
            json!({"structuredContent":{"execution_id":id, "status":"running", "next_cursor":"1"}});
        assert!(next(&call, &old_runtime).is_empty());

        let finished = json!({"structuredContent":{"execution_id":id, "status":"completed", "next_cursor":"1"}});
        assert_eq!(
            next(&call, &finished)[0]["params"]["name"],
            "python_execution_get"
        );
    }
}

fn orient_tree(tools: &[Value]) -> Value {
    let mut children = tools
        .iter()
        .filter_map(|t| t["name"].as_str())
        .filter(|n| n.ends_with("_orient"))
        .collect::<Vec<_>>();
    children.sort_unstable_by_key(|name| match *name {
        "python_execute_orient" => 0,
        "knowledge_orient" => 1,
        _ => 2,
    });
    json!({"root":"orient","children":children,
        "when":"Use Python for execution, knowledge before KB work, and other branches only as needed. artifact_wasm_orient aliases servitor_orient."})
}

#[test]
fn workbooks_orient_tree_tracks_the_runtime_catalogue() {
    let mut tools = vec![
        json!({"name":"workbooks_orient"}),
        json!({"name":"knowledge_orient"}),
        json!({"name":"seat_list"}),
    ];
    assert_eq!(
        orient_tree(&tools)["children"],
        json!(["knowledge_orient", "workbooks_orient"])
    );
    tools.push(json!({"name":"python_execute_orient"}));
    tools.push(json!({"name":"new_orient"}));
    assert_eq!(
        orient_tree(&tools)["children"],
        json!([
            "python_execute_orient",
            "knowledge_orient",
            "workbooks_orient",
            "new_orient"
        ])
    );
    assert!(
        super::tools::workbooks()["repository"]
            .as_str()
            .unwrap()
            .ends_with("/bboxy450-workbooks")
    );
}
