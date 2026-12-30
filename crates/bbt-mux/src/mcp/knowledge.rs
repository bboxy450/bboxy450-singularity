// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Seat knowledge tools use the shared provider and the decision #266 table.
use std::path::{Component, Path};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Call, SeatActor};
use crate::knowledge::{DataSource, data_source as d, types::DOCUMENT_TYPES};
use crate::registry::Class;

/// What every knowledge result's identifiers mean (review 5004 finding 4).
const IDENTIFIERS: &str = "Identifiers: id is the bboxy ULID, external_id the provider's native ID (the GitKB UUID), slug the root-relative path without .md.";
/// The locator forms that address one document.
const LOCATOR: &str =
    "A locator is a slug, a path ending .md, #N, the id (ULID) or the external_id.";

pub(crate) fn handles(tool: &str) -> bool {
    matches!(
        tool,
        "knowledge_fetch" | "knowledge_search" | "knowledge_write" | "knowledge_commit"
    )
}
pub(crate) fn catalogue(actor: &SeatActor) -> Vec<Value> {
    let mut write = write_schema();
    let definition = &mut write;
    definition["properties"]["op_id"] =
        json!({"type":"string","pattern":"^[0-7][0-9A-HJKMNP-TV-Z]{25}$"});
    definition["required"]
        .as_array_mut()
        .unwrap()
        .push(json!("op_id"));
    let type_schema = if actor.role.class == Class::Oracle {
        json!({"type":"string","minLength":1,"maxLength":128,"pattern":"^\\S+$"})
    } else {
        json!({"type":"string","enum":WORKER_TYPES})
    };
    definition["properties"]["frontmatter"]["properties"] = json!({"type":type_schema});
    definition["properties"]["frontmatter"]["description"] = json!(format!(
        "Type-specific metadata; call knowledge_types for guidance. Reports require task ([[locator]] or #N), author (seat:{} for this authenticated seat), created (timestamp), commits (full SHA list, possibly empty), and verify (command plus integer exit_code).",
        actor.seat_id
    ));
    let write_help = if actor.role.class == Class::Oracle {
        "Write root-relative records as your seat. See knowledge_orient.den for Den source examples. Protected document types require your Oracle class. Create a decision at decisions/<slug>.den; the Index returns its numbered final path. Reports are append-only at reports/YYYY-MM-DD-slug.den; corrections create a new report with supersedes. Tasks are created open; their delegating Oracle may amend only brief/verify/allowed_paths while nonterminal. A same-swarm Oracle takes over on amendment if the delegating seat is closed or missing. To initialize a provider's blank, open, unowned task reservation, fetch it and write its body (the brief), verify and allowed_paths. The host records you as its delegator in your swarm before delegation. This initialization applies only to blank, unowned reservations. Amendments wake the assignee in the task thread; changed verify requires a fresh report. Lifecycle and assignment use task_*. Artifact claim/observation/lineage fields use their existing tools."
    } else {
        "Create/update e2e, comment, research, note and artifact records as your seat. Create append-only reports at reports/YYYY-MM-DD-slug.den for your assigned task; corrections create a new report with supersedes. For your assigned task retain its body and change only report.summary, report.commit, report.report and verify_result; this runs task_report. Artifact claims/observations/lineage use their existing tools."
    };
    let write_help = format!(
        "{write_help} Call knowledge_orient first. knowledge_types gives each type's purpose, path and writing rules; frontmatter lists the report fields. Create takes a document-type path (tasks/slug.den, specs/slug.den, concerns/slug.md, etc.); top-level slugs are refused. {UPDATE_INPUTS} Writes are drafts that other harnesses can read; knowledge_commit publishes selected records when Den sync is enabled. The host stamps authorship and a signed mutation audit. {IDENTIFIERS}"
    );
    let kinds: Vec<_> = DOCUMENT_TYPES.iter().map(|entry| entry.kind).collect();
    let mut tools = vec![
        json!({"name":"knowledge_types","description":"Read the built-in document type dictionary: short purposes, recommended paths and instructions for writing each type. Omit type to list all, or supply a type such as concern, spec or report. This host help is available independently of the selected knowledge provider; it grants no write authority.",
            "inputSchema":{"type":"object","properties":{"type":{"type":"string","enum":kinds}},"required":[],"additionalProperties":false},
            "outputSchema":{"type":"object","additionalProperties":true},
            "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}}),
        json!({"name":"knowledge_status","description":"Inspect this swarm's selected knowledge provider, root and revision, available providers, plugin activation/check state and failures. Index freshness reports the last relevant filesystem event and successful whole-root metadata reconciliation in Unix milliseconds (null before observation). Read-only; trust, check, enable and selection use operator controls.",
            "inputSchema":{"type":"object","properties":{},"required":[],"additionalProperties":false},
            "outputSchema":{"type":"object","additionalProperties":true},
            "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}}),
        json!({"name":"knowledge_fetch","description":format!("Read a knowledge-root document. Set compile=true for a Den graph. choices maps inference questions to readable KB locators. {LOCATOR} The body comes in pages of at most 16 KiB: while truncated is true, call again with next as body_offset and the returned etag. Other truncated projections are flagged. GitKB records also carry relationships (references, depends_on, blocks, parent) as git-kb show reports them. {IDENTIFIERS}"),
            "inputSchema":{"type":"object","properties":{"locator":{"type":"string","minLength":1,"maxLength":4096},"compile":{"type":"boolean"},"choices":{"type":"object","additionalProperties":{"type":"string"}},"body_offset":{"type":"integer","minimum":0},"etag":{"type":"string","maxLength":4096}},"required":["locator"],"additionalProperties":false},
            "outputSchema":{"type":"object","additionalProperties":true},
            "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}}),
        json!({"name":"knowledge_search","description":format!("Search the current knowledge root using plain text and type:/status:/since: terms. Results are bounded pages; next is an opaque cursor for this query/root snapshot. Each item's ref addresses its document. {IDENTIFIERS}"),
            "inputSchema":{"type":"object","properties":{"query":{"type":"string","maxLength":4096},"cursor":{"type":"string","maxLength":16384},"limit":{"type":"integer","minimum":1,"maximum":128}},"required":["query"],"additionalProperties":false},
            "outputSchema":{"type":"object","additionalProperties":true},
            "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}}),
        json!({"name":"knowledge_write","description":write_help,
            "inputSchema":write,"outputSchema":{"type":"object","additionalProperties":true},
            "annotations":{"readOnlyHint":false,"destructiveHint":false,"idempotentHint":true,"openWorldHint":true}}),
    ];
    tools.push(json!({"name":"knowledge_commit","description":format!("Create an explicit committed artifact checkpoint for named documents. Commit to prepare cross-machine sharing, preserve a substantial chunk of changes, or record finally accepted/done work; do not commit each edit. Draft edits stay visible without artifact processing. Later edits become draft again. Native .bboxy commits go to its own Git repo, which can be shared across projects with a private or public remote. Paths are relative to that root. Workers commit their own records/assigned tasks; Oracle may commit shared records. Local by default. With bboxy.sync=true, pull origin/main before writes and commits, then push the signed commit. On conflict inspect git -C .bboxy status -sb, reconcile changes and refetch. If a commit exists, verify its remote state before retrying. Never force-push. Each of locators: {LOCATOR} {IDENTIFIERS}"),
            "inputSchema":{"type":"object","additionalProperties":false,"properties":{"op_id":{"type":"string"},"locators":{"type":"array","minItems":1,"maxItems":32,"items":{"type":"string","minLength":1,"maxLength":4096}},"message":{"type":"string","minLength":1,"maxLength":4096}},"required":["op_id","locators","message"]},
            "outputSchema":{"type":"object","additionalProperties":true},"annotations":{"readOnlyHint":false,"idempotentHint":true,"destructiveHint":false,"openWorldHint":true}}));
    tools
}

const UPDATE_INPUTS: &str = "On update, retain frontmatter.type and supply ref as the fetched id or path string with its etag, or pass the full RecordRef. Use top-level path only on create. Omitted protected fields keep their values. Each supplied protected value must match the current record.";

fn write_schema() -> Value {
    let contract = d::method_schema("write", false).expect("contract write schema");
    let mut write = contract["$defs"]["WriteRequest"].clone();
    // Shorthand belongs to the seat API. Providers still receive a RecordRef.
    write.as_object_mut().unwrap().remove("allOf");
    write["$defs"] = json!({"RecordRef":contract["$defs"]["RecordRef"]});
    write["additionalProperties"] = json!(false);
    write["properties"]
        .as_object_mut()
        .unwrap()
        .remove("signed_record");
    write["properties"]["ref"] = json!({
        "type":["string","object","null"], "minLength":1, "maxLength":4096,
        "if":{"type":"object"}, "then":{"$ref":"#/$defs/RecordRef"},
        "description":"Fetched id or path string with its etag, or a full RecordRef."
    });
    write["properties"]["frontmatter"]["required"] = json!(["type"]);
    write["properties"]["frontmatter"]["properties"] =
        json!({"type":{"type":"string","minLength":1}});
    write["if"] = json!({"properties":{
        "ref":{"type":"null"},
        "frontmatter":{"properties":{"type":{"const":"task"}}}
    }});
    write["then"] = json!({"properties":{"frontmatter":{
        "required":["title"],
        "properties":{"title":{"type":"string","pattern":r"\S"}}
    }}});
    write
}

/// Static host guidance; never route this read through a workspace or provider.
pub(crate) fn type_info(args: &Value) -> Result<Value, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Query {
        #[serde(rename = "type")]
        kind: Option<String>,
    }
    let query: Query = super::tools::parse(args)?;
    let entries: Vec<_> = DOCUMENT_TYPES
        .iter()
        .filter(|entry| query.kind.as_deref().is_none_or(|kind| kind == entry.kind))
        .collect();
    if entries.is_empty() {
        return Err("unknown built-in document type; omit type to list the dictionary".into());
    }
    Ok(json!({
        "types":entries,
        "writing":{
            "create":"Call knowledge_write with a root-relative Markdown path under a document-type directory (such as concerns/session-continuity.md), frontmatter containing type and title, and a Markdown body. The host assigns identity, number, timestamps, authorship and signatures; do not invent them.",
            "update":format!("Fetch the current record with knowledge_fetch. {UPDATE_INPUTS}"),
            "publication":"Draft -> committed checkpoint -> draft on later edits. Use knowledge_write freely for work in progress. Use knowledge_commit deliberately to prepare cross-machine sharing, preserve substantial document changes, or record finally accepted/done work. Commit creates artifact provenance. Synced Den pulls before writes and commits, then pushes the signed selection. Resolve conflicts in .bboxy. knowledge_fetch exposes publication_state and a matching checkpoint.",
            "authority":"Follow your role-filtered knowledge_write schema and task_* or artifact_* controls. This dictionary describes types and conventions; it grants no permissions and a selected provider may refuse unsupported writes.",
            "custom_types":"Oracle-class writes may also use custom types; these entries describe the built-in vocabulary rather than a closed storage schema."
        }
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fetch {
    locator: String,
    #[serde(default)]
    compile: bool,
    #[serde(default)]
    choices: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    body_offset: usize,
    etag: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    query: String,
    cursor: Option<String>,
    limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Write {
    #[serde(default, rename = "ref")]
    reference: Option<WriteRef>,
    #[serde(default)]
    path: Option<String>,
    frontmatter: Value,
    body: String,
    #[serde(default)]
    etag: Option<String>,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum WriteRef {
    Locator(String),
    Full(d::RecordRef),
}

pub(crate) enum Request {
    Fetch(String),
    Search(d::SearchRequest),
    Write(Box<d::WriteRequest>, Option<String>),
    Commit {
        locators: Vec<String>,
        message: String,
    },
}

fn permitted(path: &str) -> bool {
    let path = Path::new(path);
    !path.is_absolute()
        && !path.as_os_str().is_empty()
        && path.as_os_str().len() <= 4096
        && crate::index::record_file(path)
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

pub(crate) fn prepare(call: &Call) -> Result<Request, String> {
    match call.tool.as_str() {
        "knowledge_commit" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Commit {
                locators: Vec<String>,
                message: String,
            }
            let args: Commit = super::tools::parse(&call.args)?;
            if args.locators.is_empty()
                || args.locators.len() > 32
                || args
                    .locators
                    .iter()
                    .any(|s| s.trim().is_empty() || s.len() > 4096)
                || args.message.trim().is_empty()
                || args.message.len() > 4096
            {
                return Err("commit requires explicit bounded locators and message".into());
            }
            Ok(Request::Commit {
                locators: args.locators,
                message: args.message,
            })
        }
        "knowledge_fetch" => {
            let args: Fetch = super::tools::parse(&call.args)?;
            if args.locator.is_empty() || args.locator.len() > 4096 {
                return Err("knowledge locator is empty or exceeds its bound".into());
            }
            Ok(Request::Fetch(args.locator))
        }
        "knowledge_search" => {
            let args: Search = super::tools::parse(&call.args)?;
            if args.query.len() > 4096
                || args
                    .cursor
                    .as_ref()
                    .is_some_and(|cursor| cursor.len() > 16384)
                || args
                    .limit
                    .is_some_and(|limit| !(1..=d::MAX_PAGE).contains(&limit))
            {
                return Err("knowledge search query, cursor or limit exceeds its bound".into());
            }
            Ok(Request::Search(d::SearchRequest {
                query: args.query,
                cursor: args.cursor,
                limit: args.limit,
            }))
        }
        "knowledge_write" => {
            let args: Write = super::tools::parse(&call.args)
                .map_err(|fallback| write_schema_error(&call.args).unwrap_or(fallback))?;
            if args.reference.is_some() && args.path.is_some() {
                return Err("path is only for create; an update uses ref".into());
            }
            if !args.frontmatter.is_object()
                || args.frontmatter["type"].as_str().is_none_or(str::is_empty)
            {
                return Err(write_schema_error(&call.args)
                    .expect("the write schema requires an object with a nonempty type"));
            }
            if args.reference.is_none()
                && args.frontmatter["type"] == "task"
                && let Some(error) = write_schema_error(&call.args)
            {
                return Err(error);
            }
            let (reference, locator) = match args.reference {
                Some(WriteRef::Locator(locator)) => {
                    if !permitted(&locator)
                        && !locator.parse::<crate::Ulid>().is_ok_and(|id| !id.is_nil())
                    {
                        return Err("ref must be a record ULID, a root-relative record path, or a full RecordRef".into());
                    }
                    if args.etag.as_deref().is_none_or(str::is_empty) {
                        return Err("etag must be the fetched record's etag when ref is an id or path string".into());
                    }
                    (None, Some(locator))
                }
                Some(WriteRef::Full(reference)) => (Some(reference), None),
                None => (None, None),
            };
            let mut request = Box::new(d::WriteRequest {
                reference,
                path: args.path,
                frontmatter: args.frontmatter,
                body: args.body,
                etag: args.etag,
            });
            if locator.is_none() {
                write_target(&mut request, call.op_id)?;
            }
            Ok(Request::Write(request, locator))
        }
        _ => Err("knowledge tool is unavailable".into()),
    }
}

fn write_schema_error(args: &Value) -> Option<String> {
    static SCHEMA: std::sync::LazyLock<jsonschema::Validator> = std::sync::LazyLock::new(|| {
        jsonschema::validator_for(&write_schema()).expect("valid knowledge write schema")
    });
    let error = SCHEMA.validate(args).err()?;
    let field = error.instance_path();
    Some(format!(
        "arguments do not match the tool schema: {field} {}",
        error.masked()
    ))
}

pub(crate) fn write_target(request: &mut d::WriteRequest, op: crate::Ulid) -> Result<(), String> {
    let path = request
        .reference
        .as_ref()
        .map(|r| r.path.as_str())
        .or(request.path.as_deref())
        .ok_or("path must be a root-relative Markdown or Den path on create")?;
    if !permitted(path) {
        return Err("knowledge write requires a relative Markdown path inside the root".into());
    }
    crate::knowledge::validate_document_path(
        path,
        request.frontmatter["type"].as_str().unwrap_or_default(),
    )
    .map_err(|error| format!("{}: {}", error.code, error.message))?;
    let id = request
        .reference
        .as_ref()
        .map_or_else(|| op.to_string(), |r| r.id.clone());
    if !id.parse::<crate::Ulid>().is_ok_and(|id| !id.is_nil()) {
        return Err("ref.id must be a non-nil record ULID".into());
    }
    if request
        .frontmatter
        .get("id")
        .is_some_and(|value| value.as_str() != Some(id.as_str()))
    {
        return Err("knowledge create id must equal op_id; update id cannot change".into());
    }
    request.frontmatter["id"] = json!(id);
    Ok(())
}

fn fetch_page_args(call: &Call) -> Result<Fetch, String> {
    let args: Fetch = super::tools::parse(&call.args)?;
    if args.etag.as_ref().is_some_and(|e| e.len() > 4096) {
        return Err("etag exceeds bound".into());
    }
    if args.compile && args.body_offset != 0 || !args.compile && !args.choices.is_empty() {
        return Err("compile only the first page and pass choices with compile=true".into());
    }
    Ok(args)
}

pub(crate) fn fetch_page(
    source: &dyn DataSource,
    locator: String,
    call: &Call,
) -> d::Result<Value> {
    let args = fetch_page_args(call).map_err(|e| d::CommandError::new("invalid_arguments", e))?;
    let root = fetch(source, locator)?;
    let value = serde_json::to_value(&root)
        .map_err(|e| d::CommandError::new("invalid_record", e.to_string()))?;
    let mut page = super::read_pages::body_page(value, args.body_offset, args.etag.as_deref())?;
    if args.compile {
        let mut budget = super::read_pages::BUDGET;
        let graph = bboxy450_den::graph::compile_with(
            &root.reference.path,
            |id, den| {
                let fetched;
                let record = if id == root.reference.path {
                    &root
                } else {
                    fetched = fetch(source, id.to_owned()).map_err(|e| e.message)?;
                    &fetched
                };
                if let Some(error) = &record.parse_error {
                    return Err(error.clone());
                }
                let text = if !den {
                    record.body.clone()
                } else if matches!(record.frontmatter["type"].as_str(), Some("spec" | "grimoire" | "principle"))
                    && let Some(machine) = record.body.trim().strip_prefix("```den\n").and_then(|s| s.strip_suffix("```"))
                {
                    machine.to_owned()
                } else {
                    crate::knowledge::den::render(&record.reference.path, &record.frontmatter, &record.body, None)?
                };
                budget = budget.checked_sub(text.len()).ok_or("Den inputs exceed response budget")?;
                Ok(text)
            },
            |q| args.choices.get(q).cloned().ok_or_else(|| format!("selection required for {q}")),
        ).map_err(|e| d::CommandError::new("den_compile", e))?;
        if graph.len() + page.to_string().len() > super::read_pages::BUDGET {
            return Err(d::CommandError::new("den_compile", "graph exceeds response budget"));
        }
        page["graph"] = serde_json::from_str(&graph)
            .map_err(|e| d::CommandError::new("den_compile", e.to_string()))?;
    }
    Ok(page)
}

/// Strip presentation syntax at the host boundary, including task/report reads.
/// Strict providers receive record identity, never wiki brackets or anchors.
pub(crate) fn record_locator(locator: &str) -> &str {
    let target = bbt_doc::links::locator(locator);
    let target = if target.starts_with('#') {
        target
    } else {
        target.split_once('#').map_or(target, |(path, _)| path)
    };
    target.strip_prefix(".bboxy/").unwrap_or(target)
}

pub(crate) fn resolve(source: &dyn DataSource, locator: String) -> d::Result<d::RecordRef> {
    // Do not reflect outside-root candidates or parse failures into a scoped
    // tool response. The lower provider still retains its full command error.
    let locator = record_locator(&locator).to_owned();
    let reference = source
        .resolve(d::ResolveRequest { locator })
        .map_err(|error| {
            d::CommandError::new(
                &error.code,
                format!("knowledge lookup refused: {}", error.code),
            )
        })?;
    if !permitted(&reference.path) {
        return Err(d::CommandError::new(
            "invalid_path",
            "knowledge records require a relative Markdown path inside the root",
        ));
    }
    Ok(reference)
}

pub(crate) fn fetch(source: &dyn DataSource, locator: String) -> d::Result<d::Record> {
    let reference = resolve(source, locator)?;
    source
        .fetch(d::FetchRequest { reference })
        .map_err(|error| {
            d::CommandError::new(
                &error.code,
                format!("knowledge fetch refused: {}", error.code),
            )
        })
}

const WORKER_TYPES: &[&str] = &[
    "e2e", "comment", "research", "note", "artifact", "report", "task", "bug", "epic",
];

pub(crate) enum WritePlan {
    Record(Box<d::WriteRequest>),
    Report(Call),
}

/// Number allocation may leave an empty or title-only provider placeholder. Only an
/// unowned open reservation can acquire its first delegator through a fenced
/// knowledge_write; an existing brief or any custody/evidence prevents adoption.
fn task_reservation(record: &d::Record) -> bool {
    let body = record.body.trim();
    (body.is_empty()
        || record.frontmatter["title"]
            .as_str()
            .is_some_and(|title| body.strip_prefix("# ") == Some(title)))
        && record.frontmatter["status"] == "open"
        && [
            "delegated_by",
            "assignee",
            "swarm",
            "created_by",
            "updated_by",
            "authorship",
            "report",
            "verify_result",
        ]
        .iter()
        .all(|field| {
            record
                .frontmatter
                .get(*field)
                .is_none_or(|value| value.is_null() || value.as_str() == Some("none"))
        })
        && ["brief", "verify"].iter().all(|field| {
            record.frontmatter.get(*field).is_none_or(|value| {
                value.is_null() || value.as_str().is_some_and(|s| s.trim().is_empty())
            })
        })
        && record
            .frontmatter
            .get("allowed_paths")
            .is_none_or(|value| value.is_null() || value.as_array().is_some_and(Vec::is_empty))
}

fn denied(code: &str, reason: &str) -> d::CommandError {
    d::CommandError::new(code, reason)
}

/// Authorize the actual current and proposed record, never its directory name.
/// Task reports remain canonical task transitions; artifacts retain their lineage.
pub(crate) fn write_plan(
    actor: &SeatActor,
    call: &Call,
    mut request: d::WriteRequest,
    current: Option<&d::Record>,
) -> d::Result<WritePlan> {
    let kind = request.frontmatter["type"].as_str().unwrap_or_default();
    if current.is_some_and(|old| old.frontmatter["type"] != kind) {
        return Err(denied(
            "type_immutable",
            "an update must retain the current record type",
        ));
    }
    if kind.is_empty()
        || kind.len() > 128
        || kind.chars().any(|c| c.is_whitespace() || c.is_control())
        || (actor.role.class == Class::Worker && !WORKER_TYPES.contains(&kind))
    {
        return Err(denied(
            "knowledge_write_denied",
            "record type is outside the caller's write table",
        ));
    }
    if kind == "report" && current.is_some() {
        return Err(denied(
            "report_append_only",
            "reports are append-only; create a new report with supersedes",
        ));
    }
    if matches!(kind, "task" | "bug" | "epic") {
        if actor.role.class == Class::Worker {
            let old = current.ok_or_else(|| {
                denied(
                    "task_field_protected",
                    "task creation requires Oracle-class authority",
                )
            })?;
            if request.body != old.body
                || protected_report_fields_changed(&request.frontmatter, &old.frontmatter)?
            {
                return Err(denied(
                    "task_field_protected",
                    "only report.summary, report.commit, report.report and verify_result may change; the task brief is protected",
                ));
            }
            let mut args = json!({"task_path":old.reference.path,"summary":request.frontmatter["report"]["summary"]});
            if let Some(commit) = request.frontmatter["report"].get("commit") {
                args["commit"] = commit.clone();
            }
            if let Some(report) = request.frontmatter["report"].get("report") {
                args["report"] = report.clone();
            }
            if let Some(verification) = request.frontmatter.get("verify_result") {
                args["verify_result"] = verification.clone();
            }
            return Ok(WritePlan::Report(Call {
                op_id: call.op_id,
                tool: "task_report".into(),
                args,
            }));
        }
        if let Some(old) = current {
            let reservation = task_reservation(old);
            let after = request
                .frontmatter
                .as_object_mut()
                .expect("validated frontmatter");
            let before = old.frontmatter.as_object().expect("record frontmatter");
            let differences: std::collections::BTreeSet<_> = after
                .iter()
                .filter(|(field, value)| {
                    !matches!(field.as_str(), "verify" | "allowed_paths")
                        && before.get(*field) != Some(*value)
                })
                .map(|(field, _)| field.as_str())
                .collect();
            if !differences.is_empty() {
                return Err(denied(
                    "task_field_protected",
                    &format!(
                        "protected task fields differ: {}; only body (the brief), verify and allowed_paths may change; use task_* for lifecycle and assignment",
                        differences.into_iter().collect::<Vec<_>>().join(", ")
                    ),
                ));
            }
            for (field, value) in before {
                after.entry(field).or_insert_with(|| value.clone());
            }
            if !reservation
                && !matches!(
                    old.frontmatter["status"].as_str(),
                    Some("open" | "claimed" | "running" | "reported" | "rejected" | "blocked")
                )
            {
                return Err(denied(
                    "task_field_protected",
                    "terminal task status cannot be amended",
                ));
            }
            if reservation {
                if request.body.trim().is_empty()
                    || request.frontmatter["verify"]
                        .as_str()
                        .is_none_or(|s| s.trim().is_empty())
                {
                    return Err(denied(
                        "task_field_protected",
                        "initialize a reserved task with a nonempty brief and verify command",
                    ));
                }
                // The host supplies custody. Caller-supplied ownership cannot
                // slip through the unchanged-frontmatter comparison above.
                request.frontmatter["delegated_by"] = json!(format!("seat:{}", actor.seat_id));
                request.frontmatter["swarm"] = json!(actor.swarm_id);
            }
        } else {
            let metadata = request
                .frontmatter
                .as_object_mut()
                .expect("validated frontmatter");
            if metadata.contains_key("queued_by_user") {
                return Err(denied("task_field_protected", "queued_by_user requires an operator submission"));
            }
            if metadata.get("status").is_none() {
                metadata.insert("status".into(), json!("open"));
            }
            if metadata["status"] != "open"
                || metadata
                    .get("assignee")
                    .is_some_and(|value| !value.is_null() && value != "none")
                || metadata
                    .get("delegated_by")
                    .is_some_and(|value| value != &json!(format!("seat:{}", actor.seat_id)))
            {
                return Err(denied(
                    "task_field_protected",
                    "create tasks open and unassigned; delegation uses task_delegate",
                ));
            }
            metadata.insert(
                "delegated_by".into(),
                json!(format!("seat:{}", actor.seat_id)),
            );
            metadata.insert("swarm".into(), json!(actor.swarm_id));
        }
    } else {
        let artifact = kind == "artifact";
        let old = current.map(|record| &record.frontmatter);
        if let Some(old) = old {
            retain_host_fields(&mut request.frontmatter, old)?;
        }
        if artifact {
            artifact_fields(actor, &mut request.frontmatter, old)?;
        }
    }
    Ok(WritePlan::Record(Box::new(request)))
}

/// The operator's task create (ctl `task create`, #266 addendum): open and unassigned under
/// `tasks/`, with a title and a verify command, delegated by the operator device. Edits and
/// lifecycle keep the task_* tools; delegation assigns it later.
pub(crate) fn operator_task(request: &mut d::WriteRequest, device: crate::Ulid) -> d::Result<()> {
    let protected = |message: &str| Err(denied("task_field_protected", message));
    if request.reference.is_some() {
        return protected("operator task edits use the task_* tools");
    }
    if !request
        .path
        .as_deref()
        .is_some_and(|path| path.starts_with("tasks/"))
    {
        return protected("an operator task is created under tasks/");
    }
    let delegator = json!(format!("operator:{device}"));
    let metadata = request
        .frontmatter
        .as_object_mut()
        .expect("validated frontmatter");
    for field in ["title", "verify"] {
        if metadata
            .get(field)
            .and_then(Value::as_str)
            .is_none_or(|v| v.trim().is_empty())
        {
            return protected("a task needs a title and a verify command");
        }
    }
    metadata.entry("status").or_insert_with(|| json!("open"));
    metadata.entry("assignee").or_insert_with(|| json!("none"));
    if metadata["status"] != "open"
        || !(metadata["assignee"].is_null() || metadata["assignee"] == "none")
    {
        return protected("create tasks open and unassigned; delegation uses task delegate");
    }
    if metadata
        .get("delegated_by")
        .is_some_and(|value| *value != delegator)
    {
        return protected("an operator task is delegated by the operator device");
    }
    metadata.insert("delegated_by".into(), delegator);
    Ok(())
}

fn protected_report_fields_changed(metadata: &Value, old: &Value) -> d::Result<bool> {
    let object = metadata.as_object().expect("validated frontmatter");
    if let Some(report) = object.get("report") {
        let report = report
            .as_object()
            .ok_or_else(|| denied("task_field_protected", "report must be an object"))?;
        if report.iter().any(|(field, value)| {
            !matches!(field.as_str(), "summary" | "commit" | "report")
                && old["report"].get(field) != Some(value)
        }) {
            return Ok(true);
        }
    }
    Ok(object.iter().any(|(field, value)| {
        !matches!(field.as_str(), "report" | "verify_result") && old.get(field) != Some(value)
    }))
}

pub(crate) fn retain_host_fields(metadata: &mut Value, old: &Value) -> d::Result<()> {
    for field in [
        "number",
        "created",
        "updated",
        "created_by",
        "updated_by",
        "authorship",
        "provenance",
        "issued_by",
    ] {
        if !retain_field(metadata, old, field) {
            return Err(d::CommandError::new(
                "frontmatter_field_protected",
                format!("frontmatter.{field} is managed by the host"),
            ));
        }
    }
    Ok(())
}

fn retain_field(metadata: &mut Value, old: &Value, field: &str) -> bool {
    if let Some(supplied) = metadata.get(field) {
        return old.get(field) == Some(supplied);
    }
    if let Some(value) = old.get(field) {
        metadata[field] = value.clone();
    }
    true
}

fn artifact_fields(actor: &SeatActor, metadata: &mut Value, old: Option<&Value>) -> d::Result<()> {
    // The observation marker cannot be cleared to make ref/digest mutable again.
    let protected = [
        "claimed",
        "produced_by",
        "grade",
        "history",
        "for",
        "derived_from",
        "observed",
    ];
    if let Some(old) = old {
        if protected
            .iter()
            .any(|field| !retain_field(metadata, old, field))
        {
            return Err(denied(
                "artifact_field_protected",
                "claim, observation and lineage fields require their existing artifact/detector path",
            ));
        }
        if (old["claimed"] == true
            || old["observed"] == true
            || old["produced_by"] != format!("seat:{}", actor.seat_id))
            && ["ref", "digest"]
                .iter()
                .any(|field| !retain_field(metadata, old, field))
        {
            return Err(denied(
                "artifact_field_protected",
                "only the creator may correct ref/digest while unclaimed and unobserved",
            ));
        }
    } else {
        let defaults = json!({"claimed":false,"produced_by":format!("seat:{}",actor.seat_id),"grade":"inferred","history":[],"for":[],"derived_from":[],"observed":false});
        let object = metadata.as_object_mut().expect("validated frontmatter");
        for field in protected {
            let expected = defaults.get(field).expect("all protected defaults");
            if object.get(field).is_some_and(|value| value != expected) {
                return Err(denied(
                    "artifact_field_protected",
                    "a generic artifact create is unclaimed; claim and lineage fields are host-owned",
                ));
            }
            object.insert(field.into(), expected.clone());
        }
    }
    Ok(())
}

pub(crate) fn bounded(op: crate::Ulid, value: Value, applied: bool) -> Value {
    match serde_json::to_vec(&value) {
        Ok(bytes) if bytes.len() <= super::MAX_RESULT => value,
        _ if applied => super::error(
            op,
            "unknown",
            "knowledge write applied but its result is unavailable; inspect the original operation, never redispatch it",
        ),
        _ => super::error(
            op,
            "response_bound",
            "knowledge result exceeds the MCP response bound",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messaging::wire::IssuerKind;
    use crate::registry::Role;

    #[test]
    fn task_title_is_required_on_create() {
        let mut args = json!({"path":"tasks/a.den","frontmatter":{"type":"task"},"body":"brief"});
        assert!(write_schema_error(&args).is_some());
        for title in [json!(null), json!(42), json!(""), json!(" \t\n\u{2003}")] {
            args["frontmatter"]["title"] = title;
            assert!(write_schema_error(&args).is_some());
        }
        args["frontmatter"]["title"] = json!("Fix task names");
        assert_eq!(write_schema_error(&args), None);
        let edit = json!({"ref":"tasks/a.den","etag":"abc","frontmatter":{"type":"task"},"body":"updated"});
        assert_eq!(write_schema_error(&edit), None);
    }

    #[test]
    fn document_type_prefix_is_required_for_create_and_update() {
        for update in [false, true] {
            let mut args = json!({"frontmatter":{"type":"note"},"body":"body"});
            if update {
                args["ref"] = json!({"id":crate::Ulid::from(4_u128).to_string(),"number":1,"slug":"a","path":"a.md","digest":"0".repeat(64)});
            } else {
                args["path"] = json!("a.md");
            }
            let call = Call {
                op_id: crate::Ulid::from(5_u128),
                tool: "knowledge_write".into(),
                args,
            };
            assert!(
                prepare(&call)
                    .err()
                    .unwrap()
                    .contains("document_type_prefix_required")
            );
        }
    }

    // keeps: review 5004 finding 4 — every knowledge tool says which identifiers it takes.
    #[test]
    fn every_knowledge_tool_names_the_identifiers_it_accepts() {
        let actor = SeatActor {
            seat_id: crate::Ulid::from(1_u128),
            process_generation: 1,
            swarm_id: crate::Ulid::from(2_u128),
            role: Role {
                name: "oracle".into(),
                class: Class::Oracle,
            },
            grant_epoch: 1,
            issuer_kind: IssuerKind::LocalDev,
        };
        let tools = catalogue(&actor);
        for name in [
            "knowledge_fetch",
            "knowledge_search",
            "knowledge_write",
            "knowledge_commit",
        ] {
            let tool = tools.iter().find(|t| t["name"] == name).unwrap();
            let text = tool["description"].as_str().unwrap();
            for term in ["ULID", "external_id", "slug"] {
                assert!(
                    text.contains(term),
                    "{name} description lacks {term}: {text}"
                );
            }
        }
        let fetch = tools
            .iter()
            .find(|t| t["name"] == "knowledge_fetch")
            .unwrap();
        assert!(fetch["description"].as_str().unwrap().contains("truncated"));
    }

    #[test]
    fn wiki_report_links_reach_a_strict_provider_as_record_locators() {
        use crate::knowledge::{BboxySource, WriteContext};
        struct Strict<'a>(BboxySource<'a>);
        impl DataSource for Strict<'_> {
            fn resolve(&self, r: d::ResolveRequest) -> d::Result<d::RecordRef> {
                if ![
                    "tasks/work",
                    "tasks/work.md",
                    "#3096",
                    "reports/2026-11-06-work",
                ]
                .contains(&r.locator.as_str())
                {
                    return Err(d::CommandError::new(
                        "invalid_path",
                        "strict provider requires an unwrapped locator",
                    ));
                }
                self.0.resolve(r)
            }
            fn fetch(&self, r: d::FetchRequest) -> d::Result<d::Record> {
                self.0.fetch(r)
            }
            fn search(&self, r: d::SearchRequest) -> d::Result<d::Page<d::SearchHit>> {
                self.0.search(r)
            }
            fn list(&self, r: d::ListRequest) -> d::Result<d::Page<d::RecordRef>> {
                self.0.list(r)
            }
            fn links(&self, r: d::FetchRequest) -> d::Result<d::Links> {
                self.0.links(r)
            }
            fn graph(&self, r: d::GraphRequest) -> d::Result<d::GraphPage> {
                self.0.graph(r)
            }
            fn write(&self, r: d::WriteRequest, c: &WriteContext<'_>) -> d::Result<d::WriteResult> {
                self.0.write(r, c)
            }
            fn changes_since(&self, r: d::ChangesRequest) -> d::Result<d::Changes> {
                self.0.changes_since(r)
            }
        }
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join(".bboxy");
        std::fs::create_dir_all(root.join("tasks")).unwrap();
        std::fs::create_dir_all(root.join("reports")).unwrap();
        let id = crate::Ulid::from(11_u128).to_string();
        let metadata = json!({"id":id,"number":3096,"type":"task","status":"open","verify":"true"});
        std::fs::write(
            root.join("tasks/work.md"),
            format!("---\n{metadata}\n---\nTask body"),
        )
        .unwrap();
        let report = json!({
            "id":crate::Ulid::from(12_u128).to_string(), "number":3097,
            "type":"report", "task":"[[tasks/work|Task]]", "commits":[],
            "author":format!("seat:{}", crate::Ulid::from(1_u128)),
            "created":"2026-11-06T00:00:00Z", "verify":{"command":"true","exit_code":0}
        });
        std::fs::write(
            root.join("reports/2026-11-06-work.md"),
            format!("---\n{report}\n---\nReport body"),
        )
        .unwrap();
        let mut index = crate::index::Index::open(
            &root,
            crate::store::sqlite::SqliteStore::open(&temp.path().join("store")).unwrap(),
        )
        .unwrap();
        index.scan().unwrap();
        let source = Strict(BboxySource::new(&index));
        for locator in [
            "[[tasks/work]]",
            "[[tasks/work|Task]]",
            "[[.bboxy/tasks/work.md#Evidence|Task]]",
            "[[#3096]]",
            "#3096",
        ] {
            let record =
                fetch(&source, locator.into()).unwrap_or_else(|e| panic!("{locator}: {e}"));
            assert_eq!(record.reference.id, id);
        }
        assert!(fetch(&source, "[[../outside]]".into()).is_err());
        use crate::mcp::work_items::{ProviderTasks, TaskDocuments, linked_report};
        let tasks = ProviderTasks(&source, None);
        let mut task = tasks.locate("[[tasks/work|Task]]").unwrap();
        task.metadata["report"] = json!({"report":"[[reports/2026-11-06-work|Evidence]]"});
        linked_report(&tasks, &task).unwrap();
        assert_eq!(
            tasks
                .locate_before(
                    "[[.bboxy/tasks/work.md#Evidence]]",
                    std::time::Instant::now() + std::time::Duration::from_secs(1)
                )
                .unwrap()
                .id,
            id
        );
        task.id = crate::Ulid::from(13_u128).to_string();
        assert!(
            linked_report(&tasks, &task)
                .unwrap_err()
                .contains("different task")
        );
    }
}
