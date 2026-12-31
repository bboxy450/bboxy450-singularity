// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Logic's filtered catalogue and bounded read projections.

use std::collections::BTreeSet;

use petgraph::visit::EdgeRef;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use ulid::Ulid;

use super::SeatActor as Actor;
use crate::index::{Document, GraphKind, Index};
use crate::knowledge::{DataSource, data_source, views};
use crate::registry::{Class, SeatRecord};

/// The host's own tools. Plugins are not listed here: `orient` carries them as
/// objects (`plugin_tools::objects`).
pub(crate) fn catalogue(actor: &Actor) -> Value {
    let oracle = actor.role.class == Class::Oracle;
    let id = json!({"type":"string","pattern":"^[0-7][0-9A-HJKMNP-TV-Z]{25}$"});
    let scope = if oracle {
        json!(["swarm", "account"])
    } else {
        json!(["swarm"])
    };
    let graphs = if oracle {
        json!(["execution", "task", "markdown"])
    } else {
        json!(["task", "markdown"])
    };
    let definitions = [
        (
            "orient",
            "Read your compiled Den agent graph (guidance), authenticated identity, permitted tools and destinations, own tasks, unread and acknowledgement actions, operator routing and retry guidance.",
            json!({}),
            json!([]),
        ),
        (
            "grimoire_orient",
            "Craft a one-off swarm grimoire, inspect its topology and choose standalone e-den or native execution. Discover spells, Python steps and optional plugins.",
            json!({}),
            json!([]),
        ),
        (
            "python_execution_context",
            "Read current authenticated seat/grant, canonical KB/provider and managed source binding for the session-owned Python runtime. Guard version 1 is enforced again atomically when native tools dispatch; a preflight alone grants no authority.",
            json!({}),
            json!([]),
        ),
        (
            "self_status",
            "Read your seat record, current grant epoch, adapter state/grade and lifecycle.",
            json!({}),
            json!([]),
        ),
        (
            "seat_list",
            "List owned seat metadata in your swarm; oracle-class may request another swarm or account scope.",
            json!({"scope":{"type":"string","enum":scope},"swarm_id":id,"after":id,"limit":{"type":"integer","minimum":1,"maximum":128}}),
            json!([]),
        ),
        (
            "seat_get",
            "Read authorized seat metadata and activity; this tool never returns terminal output or a capability.",
            json!({"seat_id":id}),
            json!(["seat_id"]),
        ),
        (
            "graph_read",
            "Read execution, task or markdown. Execution edges travel with their source, so resolve target IDs across pages. Workers see only their own items in task/markdown.",
            json!({"graph":{"type":"string","enum":graphs},"after":{"type":"string","maxLength":256},"limit":{"type":"integer","minimum":1,"maximum":128}}),
            json!(["graph"]),
        ),
    ];
    let mut tools: Vec<Value> = definitions.into_iter().map(|(name,description,properties,required)|json!({
        "name":name,"description":description,
        "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
        "outputSchema":{"type":"object","additionalProperties":true},
        "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}
    })).collect();
    tools.extend(super::messaging::catalogue(&super::Actor::from(actor)));
    tools.extend(super::attention::catalogue());
    tools.extend(super::dream_c1::catalogue());
    tools.extend(super::dream_read::catalogue());
    tools.extend(super::work_items::catalogue(&super::Actor::from(actor)));
    tools.extend(super::seats::catalogue(actor));
    tools.extend(super::sudo::catalogue(actor));
    tools.extend(super::workspaces::catalogue(actor));
    tools.extend(super::knowledge::catalogue(actor));
    tools.extend(super::provenance::catalogue());
    tools.extend(super::artifacts::catalogue());
    tools.extend(super::browser::catalogue());
    tools.extend(super::skills::catalogue());
    if oracle {
        tools.push(super::event_wait::catalogue());
        tools.extend(super::mail::catalogue());
    }
    tools.extend(super::wallet::catalogue());
    tools.push(super::recovery::catalogue());
    tools.push(super::diagnostics::catalogue());
    // Every plugin method goes through this one entry; `orient` lists them.
    tools.push(json!({
        "name": super::plugin_tools::CALL,
        "description": "Call one method of an enabled plugin. orient lists the plugins and their methods under `plugins`. In python_execute use plugins.<name>.<method>(...) instead; plugins.<name>.sql(query) where the plugin has it.",
        "inputSchema": {"type":"object","properties":{
            "plugin":{"type":"string","minLength":1,"maxLength":128},
            "method":{"type":"string","minLength":1,"maxLength":128},
            "arguments":{"type":"object"}},
            "required":["plugin","method"],"additionalProperties":false},
        "outputSchema": {"type":"object","properties":{"result":{}},"required":["result"]},
        "annotations": {"readOnlyHint":false,"destructiveHint":false,"idempotentHint":false,"openWorldHint":true}
    }));
    for tool in &mut tools {
        // Host advice stays outside a plugin's nested `result` schema.
        tool["outputSchema"]["properties"]["hints"] = super::hints::schema();
        let operation = if tool["name"] == "event_wait" {
            "Optional correlation ID. To retry a live read, pass the last handled cursor as after. Reusing the ID does not replay a stored page."
        } else if super::browser::handles(tool["name"].as_str().unwrap_or_default())
            && tool["name"] != "browser_screenshot"
        {
            "Optional correlation ID. Browser commands operate on a live session and are not replayed from storage."
        } else {
            "Optional. Omit unless you are retrying: the server mints and returns it. Reuse with the same arguments returns the first result; different arguments are refused as op_id_reused."
        };
        tool["inputSchema"]["properties"]["op_id"] = json!({
            "type":"string",
            "pattern":"^[0-7][0-9A-HJKMNP-TV-Z]{25}$",
            "description":operation
        });
        tool["inputSchema"]["required"]
            .as_array_mut()
            .unwrap()
            .retain(|field| field != "op_id");
        tool["inputSchema"]["properties"]["intent"] = super::intent_schema();
    }
    json!({"tools":tools})
}

pub(crate) fn parse<T: DeserializeOwned>(value: &Value) -> std::result::Result<T, String> {
    serde_json::from_value(value.clone())
        .map_err(|error| format!("arguments do not match the tool schema: {error}"))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SeatList {
    pub scope: Option<String>,
    pub swarm_id: Option<Ulid>,
    pub after: Option<Ulid>,
    pub limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SeatGet {
    pub seat_id: Ulid,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GraphRead {
    pub graph: String,
    pub after: Option<String>,
    pub limit: Option<usize>,
}
pub(crate) fn page_limit(limit: Option<usize>) -> std::result::Result<usize, String> {
    let limit = limit.unwrap_or(32);
    if !(1..=128).contains(&limit) {
        Err("limit must be 1..128".into())
    } else {
        Ok(limit)
    }
}
pub(crate) fn own_document(doc: &Document, seat: &SeatRecord) -> bool {
    views::owned(&doc.metadata, &doc.id, seat)
}

pub(crate) fn retained_documents(
    source: &dyn DataSource,
    actor: &Actor,
    seat: &SeatRecord,
    call: &super::Call,
    value: &Value,
) -> bool {
    if value["isError"] == true {
        return true;
    }
    let data = &value["structuredContent"];
    match call.tool.as_str() {
        "orient" => views::retained(source, seat, &data["tasks"]["items"], false),
        "graph_read" if actor.role.class != Class::Oracle => {
            views::retained(source, seat, &data["nodes"], true)
        }
        _ => true,
    }
}
pub(crate) fn clip(text: &str, bound: usize) -> &str {
    let mut n = bound.min(text.len());
    while !text.is_char_boundary(n) {
        n -= 1;
    }
    &text[..n]
}

/// Add caller scope after filtering; the caller names why its authorized page is empty.
pub(crate) fn scoped_list(actor: &Actor, mut value: Value, empty_reason: Option<&str>) -> Value {
    value["scope"] = json!({
        "seat":actor.seat_id,"role":actor.role.name,"class":actor.role.class
    });
    if let Some(reason) = empty_reason {
        let message = match reason {
            "nothing_assigned" => "Nothing is assigned to this seat in the requested view.",
            "not_visible_to_role" => {
                "This role sees only its authorized items; none are visible in this view."
            }
            "no_grant" => "No current grant exposes items in this view.",
            "no_swarm" => "No swarm is selected for this view.",
            "nothing_yet" => "No items are available in this authorized view at this cursor.",
            _ => unreachable!("noncanonical MCP empty reason"),
        };
        value["empty_reason"] = json!(reason);
        value["empty_message"] = json!(message);
    }
    value
}

pub(crate) fn graph(
    index: &Index,
    source: &dyn DataSource,
    actor: &Actor,
    seat: &SeatRecord,
    args: &GraphRead,
    own_only: bool,
) -> std::result::Result<Value, String> {
    let value = match args.graph.as_str() {
        "execution" => execution_graph(index, actor, seat, args, own_only),
        "task" | "markdown" => views::graph(
            source,
            seat,
            if args.graph == "task" {
                data_source::DocumentGraph::Task
            } else {
                data_source::DocumentGraph::Markdown
            },
            args.after.as_deref(),
            page_limit(args.limit)?,
            own_only || actor.role.class != Class::Oracle,
        )
        .map_err(|e| e.to_string()),
        _ => Err("graph is unavailable in this catalogue".into()),
    }?;
    let value = super::read_pages::graph_page(value);
    let empty = value["nodes"].as_array().is_some_and(Vec::is_empty);
    let reason = if args.graph == "task" && (own_only || actor.role.class != Class::Oracle) {
        "nothing_assigned"
    } else if actor.role.class != Class::Oracle {
        "not_visible_to_role"
    } else {
        "nothing_yet"
    };
    Ok(scoped_list(actor, value, empty.then_some(reason)))
}

// Page membership belongs to the source. Destination visibility still follows scope.
fn execution_edge(
    selected: &BTreeSet<String>,
    scope: Option<&BTreeSet<String>>,
    from: &str,
    to: &str,
) -> bool {
    selected.contains(from) && scope.is_none_or(|allowed| allowed.contains(to))
}

#[test]
fn execution_edge_pages_preserve_links_without_disclosing_hidden_targets() {
    let first = BTreeSet::from(["task".to_string()]);
    let second = BTreeSet::from(["seat".to_string()]);
    assert!(execution_edge(&first, None, "task", "seat"));
    assert!(execution_edge(&first, Some(&second), "task", "seat"));
    assert!(!execution_edge(&second, None, "task", "seat"));
    assert!(!execution_edge(&first, Some(&first), "task", "seat"));
}

// Execution is host-owned, outside the document data_source contract.
fn execution_graph(
    index: &Index,
    actor: &Actor,
    seat: &SeatRecord,
    args: &GraphRead,
    own_only: bool,
) -> std::result::Result<Value, String> {
    if actor.role.class != Class::Oracle && !own_only {
        return Err("execution graph requires oracle-class authority".into());
    }
    let limit = page_limit(args.limit)?;
    if args.after.as_ref().is_some_and(|s| s.len() > 256) {
        return Err("graph cursor exceeds bound".into());
    }
    let restricted = own_only || actor.role.class != Class::Oracle;
    let mut allowed: BTreeSet<String> = index
        .documents
        .values()
        .filter(|doc| own_document(doc, seat))
        .map(|doc| doc.id.clone())
        .collect();
    allowed.extend([seat.id.to_string(), format!("seat:{}", seat.id)]);
    let graph = index
        .graphs
        .get(&GraphKind::Execution)
        .ok_or("graph unavailable")?;
    let names: BTreeSet<_> = graph
        .node_weights()
        .filter(|id| {
            (!restricted || allowed.contains(*id))
                && args.after.as_ref().is_none_or(|after| *id > after)
        })
        .cloned()
        .collect();
    let more = names.len() > limit;
    let selected: BTreeSet<_> = names.into_iter().take(limit).collect();
    let nodes:Vec<_>=selected.iter().map(|id|{
        let doc=index.documents.values().find(|doc|doc.id==*id);
        json!({"id":id,"path":doc.map(|d|&d.path),"title":doc.and_then(|d|d.metadata["title"].as_str()).map(|s|clip(s,512)),"type":doc.and_then(|d|d.metadata["type"].as_str()).map(|s|clip(s,128))})
    }).collect();
    let mut edges = Vec::new();
    let mut edge_more = false;
    for edge in graph.edge_references() {
        let from = &graph[edge.source()];
        let to = &graph[edge.target()];
        if !execution_edge(&selected, restricted.then_some(&allowed), from, to) {
            continue;
        }
        if edges.len() == 512 {
            edge_more = true;
            break;
        }
        edges.push(json!({"from":from,"to":to,"relation":edge.weight().relation,"weight":edge.weight().weight}));
    }
    Ok(
        json!({"graph":args.graph,"nodes":nodes,"edges":edges,"next":if more {selected.last()}else{None},"edges_truncated":edge_more}),
    )
}

pub(crate) fn agent_template(seat: &SeatRecord, catalog: Option<&bbt_proto::gui::RoleCatalog>) -> String {
    use crate::knowledge::den::quote;
    let role = &seat.role.name;
    let mut source = if let Some(agent) = catalog.and_then(|c| c.agent_source(role)) {
        agent.trim_end().trim_end_matches('}').to_owned()
    } else {
        let direction = catalog.and_then(|c| c.roles.get(role)).map(|r| r.prompt.as_str()).unwrap_or("");
        format!("module agents.Current\nagent Current {{\n  role {}\n  direction {}\n", quote(role), quote(direction))
    };
    source.push_str(&format!("  name {}\n  seat seat\"{}\"\n", quote(&seat.name), seat.id));
    source
}

/// Link only task cards already scoped by the provider. Never read through a role.
pub(crate) fn render_agent(mut source: String, tasks: &Value) -> Value {
    for card in tasks["items"].as_array().into_iter().flatten() {
        if let Some(path) = card["path"].as_str() {
            source.push_str(&format!("  link {}\n", crate::knowledge::den::quote(path)));
        }
    }
    source.push_str("}\n");
    match bboxy450_den::graph::compile("agent.den", |_| Ok(source.clone()), |_| Err("no inference during orient".into())) {
        Ok(graph) => serde_json::from_str(&graph).unwrap_or_else(|_| json!({"unavailable":"invalid agent graph"})),
        Err(error) => json!({"unavailable":error}),
    }
}

pub(crate) fn orient_documents(
    source: &dyn DataSource,
    seat: &SeatRecord,
) -> std::result::Result<Value, String> {
    views::orient(source, seat).map_err(|e| e.to_string())
}

pub(crate) fn grimoire() -> Value {
    json!({
        "swarm": {
            "author": "An Oracle crafts a private, one-off .den file for this task. The grimoire names the organization. Give each swarm an intent and each seat a role and character. Match the requested headcount and team mix. Pick only configured profiles. Model and effort depend on the provider.",
            "steps": "Address every run as Swarm.Seat. Leave independent steps free of dependencies. Use needs for ordering. Use feed for an inline Den record or a single-output Step.port whose reply is one valid Den record. Give every step a named output and a check.",
            "example": include_str!("Shelf.den"),
            "inspect": "Save the example as Shelf.den in a private project. With standalone Electric Den run e-den graph Shelf.den offline. Inspect resolved seats, profiles, inputs and checks. The embedded KB checker uses a different grammar.",
            "execute": "Choose one execution path. For authorized standalone turns run e-den Shelf.den with configured providers. This can spend credits. Inspect e-den Shelf.den --replay RUN_ID using the recorded run ID. Verify answers independently. Seats share the workspace and tools and confer no grants.",
            "native": "For Singularity, map the inspected steps to scoped linked tasks and actual granted seats. Use swarm.spawn for delegated work. SUDO can coordinate across swarms through sudo_swarms and sudo_spawn. Record step, task, seat, evidence and check result in the parent task. Reconcile receipts before retrying. Only release dependent work after its inputs pass. Close owned workers with swarm.banish.",
        },
        "graph": "For a native handler grimoire, compile with knowledge_fetch (compile=true). From the Singularity checkout, pass the grimoire node's steps to scripts.grimoire.Grimoire(steps, handlers, checks). Call ready(), run(name), invalidate(name). Messages signal changes. Only checked outputs unlock consumers. Persist receipts and reconcile external effects in the host.",
        "repository": "https://github.com/bboxy450/bboxy450-grimoire",
        "sources": "Settings > Grimoire manages repositories. The official repository is a removable default. From a trusted checkout run python3 sources.py in sh() to list configured sources, then pass an index to list spells. An empty list disables discovery.",
        "format": "A .den grimoire describes a graph of work. See swarm for named teams and graph for checked handler steps.",
        "init": {
            "command": "From a reviewed official checkout use python3 grimoire.py init my-grimoire acquire transform verify, replacing these names with the actual steps.",
            "design": "Identify the outcome and break it into observable steps. For each, name inputs, output, an executable check, a deliberately broken example and evidence. Mark human judgments explicitly.",
            "portability": "Discover available tools at run time. Use any language or system. Replace the implementation when tools change and preserve the acceptance check. Record missing capabilities as unverified.",
            "proof": "Run each check on real output and show it rejects the broken example. Keep exact commands, versions, exit codes and evidence. den.check checks the document, not the work."
        },
        "start": "Choose a trusted revision. Read the grimoire and its code before running. In python_execute use the matching checker and sh() for the documented commands. Check outputs against acceptance.",
        "plugins": "Inspect optional plugin sources and grants separately. Opening a grimoire runs nothing."
    })
}

#[test]
fn grimoire_orient_teaches_portable_steps() {
    let guide = grimoire();
    let swarm = &guide["swarm"];
    let example = swarm["example"].as_str().unwrap();
    assert!(example.contains("swarm Design") && example.contains("swarm Review"));
    assert!(example.contains(r#"feed "Fit.calculation""#));
    assert!(swarm["inspect"].as_str().unwrap().contains("e-den graph"));
    assert!(swarm["native"].as_str().unwrap().contains("sudo_swarms"));
    let init = &guide["init"];
    assert!(init["command"].as_str().unwrap().contains("grimoire.py init"));
    assert!(init["design"].as_str().unwrap().contains("executable check"));
    assert!(init["portability"].as_str().unwrap().contains("any language"));
    assert!(init["proof"].as_str().unwrap().contains("broken example"));
}
