// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Skills as one listing: host guides, knowledge-base skills with their supporting
//! files, and plugin skills. The `skill_*` tools, MCP resources and the MCP Skills
//! extension (`skills/list`, `skills/get`, `resources/directory/read`) all read it.
//! Implements SEP-2640, https://modelcontextprotocol.io/seps/2640
use bbt_plugin::skills::Skill;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Call, SeatActor, tools};
use crate::knowledge::{data_source as d, roots::Host};

const KB_SKILL: &str = include_str!("../knowledge/skills/knowledge-base/SKILL.md");
pub(crate) const MAX_URI_BYTES: usize = 512;

/// KB skills: `skills/<name>/SKILL.md` documents in the knowledge root
/// (`.bboxy/skills`), reached only through these tools and the launch overlay.
const KB_SKILLS: &str = "skills";
const MAX_KB_SKILLS: usize = 128;
const MAX_KB_SKILL_BYTES: u64 = 256 * 1024;
const MAX_SEARCH_RESULTS: usize = 32;
/// SEP-2640 limits for one skill: every file counts, `SKILL.md` included.
const MAX_SKILL_FILES: usize = 512;
const MAX_SKILL_BYTES: u64 = 16 * 1024 * 1024;

pub(crate) fn handles(tool: &str) -> bool {
    matches!(
        tool,
        "knowledge_orient" | "skill_list" | "skill_read" | "skill_search"
    )
}

pub(crate) fn catalogue() -> Vec<Value> {
    [
        ("knowledge_orient", "Read the selected knowledge provider's workflow and pinned skill instructions, built-in document types, task/report practices and Den examples for authoring, compilation and next choices before knowledge work. No arguments; refresh after changing workspace or provider. Instructions grant no authority.", json!({}), json!([])),
        ("skill_list", "Discover host workflow skills, knowledge-base skills and the skill instructions of every enabled, checked plugin in your workspace. Each entry lists its files as resources: [{uri, digest, size}]. Read a listed URI with skill_read. provider_error lists plugins whose guidance is unavailable. Instructions do not grant permissions.", json!({}), json!([])),
        ("skill_read", "Read a currently available skill: its SKILL.md URI returns skill.content, and a supporting file URI from its resources returns file.content (text) or file.blob (base64). The host rechecks your seat, workspace and the plugin's enablement and pin; a skill never grants tool or filesystem authority.", json!({"uri":{"type":"string","minLength":1,"maxLength":MAX_URI_BYTES}}), json!(["uri"])),
        ("skill_search", "Search host, knowledge-base (skills/<name>/SKILL.md) and plugin skills by words in their name, description and body. Returns ranked skill metadata and URIs, not bodies; read one with skill_read.", json!({"query":{"type":"string","minLength":1,"maxLength":256},"limit":{"type":"integer","minimum":1,"maximum":MAX_SEARCH_RESULTS}}), json!(["query"])),
    ].into_iter().map(|(name, description, properties, required)| json!({
        "name":name,"description":description,
        "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
        "outputSchema":{"type":"object","additionalProperties":true},
        "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}
    })).collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    uri: String,
}

struct Resolved {
    metadata: Value,
    content: String,
    /// Supporting files: resource URI and where its bytes live.
    files: Vec<(String, std::path::PathBuf)>,
}

/// One supporting file of a knowledge-base skill, relative to the skill root.
struct File {
    rel: String,
    path: std::path::PathBuf,
    size: u64,
    digest: String,
}

fn frontmatter(content: &str) -> Value {
    content
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .and_then(|(header, _)| serde_yaml::from_str::<Value>(header).ok())
        .filter(Value::is_object)
        .unwrap_or(Value::Null)
}

/// A path segment as it appears in a URI: unreserved bytes, the rest escaped.
fn segment(name: &str) -> String {
    name.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub(crate) fn mime(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, ext)| ext) {
        Some("md") => "text/markdown",
        Some("json") => "application/json",
        Some("yaml" | "yml") => "application/yaml",
        Some("py") => "text/x-python",
        Some("sh") => "application/x-sh",
        Some("js") => "text/javascript",
        Some("html") => "text/html",
        Some("css") => "text/css",
        Some("csv") => "text/csv",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("pdf") => "application/pdf",
        Some("wasm") => "application/wasm",
        _ => "text/plain",
    }
}

/// Every regular file under a skill directory except its `SKILL.md`, sorted.
/// Symbolic links and dot entries are not part of a skill, so a link cannot
/// publish a file from outside it.
fn supporting(dir: &std::path::Path, skill_md: u64) -> Result<Vec<File>, &'static str> {
    let mut files = Vec::new();
    let mut total = skill_md;
    let mut stack = vec![(dir.to_owned(), String::new())];
    while let Some((path, prefix)) = stack.pop() {
        for entry in std::fs::read_dir(&path)
            .map_err(|_| "skill_unreadable")?
            .filter_map(Result::ok)
        {
            let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let rel = format!("{prefix}{}", segment(&name));
            if kind.is_dir() {
                stack.push((entry.path(), format!("{rel}/")));
            } else if kind.is_file() && rel != "SKILL.md" {
                total += entry.metadata().map_err(|_| "skill_unreadable")?.len();
                if files.len() + 2 > MAX_SKILL_FILES || total > MAX_SKILL_BYTES {
                    return Err("skill_too_large");
                }
                let bytes = std::fs::read(entry.path()).map_err(|_| "skill_unreadable")?;
                files.push(File {
                    rel,
                    path: entry.path(),
                    size: bytes.len() as u64,
                    digest: format!("sha256:{:x}", Sha256::digest(&bytes)),
                });
            }
        }
    }
    files.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(files)
}

fn error(code: &str, message: impl Into<String>) -> d::CommandError {
    d::CommandError::new(code, message)
}

fn builtin(content: String) -> d::Result<Skill> {
    // These are our embedded files, not a parser for arbitrary provider YAML.
    let header = content
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map(|(header, _)| header)
        .ok_or_else(|| error("invalid_builtin_skill", "missing host skill frontmatter"))?;
    let metadata: Value =
        serde_yaml::from_str(header).map_err(|e| error("invalid_builtin_skill", e.to_string()))?;
    let field = |key: &str| {
        metadata[key]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| error("invalid_builtin_skill", format!("missing host skill {key}")))
    };
    Ok(Skill {
        name: field("name")?,
        description: field("description")?,
        content,
    })
}

fn resolved(
    root: &str,
    origin: &str,
    pin: Option<&str>,
    skill: Skill,
    files: Vec<File>,
) -> Resolved {
    let digest = format!("sha256:{:x}", Sha256::digest(skill.content.as_bytes()));
    // Identity is this server plus the URI, as SEP-2640 defines it; the origin
    // is the server-chosen prefix and the last skill-path segment is the name.
    // Content is bound by the manifest's digests, not by the URI.
    let base = format!("skill://{origin}/{}", skill.name);
    let uri = format!("{base}/SKILL.md");
    let mut resources = vec![json!({"uri":uri,"digest":digest,"size":skill.content.len()})];
    resources.extend(files.iter().map(
        |file| json!({"uri":format!("{base}/{}", file.rel),"digest":file.digest,"size":file.size}),
    ));
    Resolved {
        metadata: json!({"uri":uri,"name":skill.name,"description":skill.description,
            "origin":origin,"root_id":root,"plugin_sha256":pin,
            "digest":digest,"size":skill.content.len(),
            "frontmatter":frontmatter(&skill.content),"resources":resources}),
        content: skill.content,
        files: files
            .into_iter()
            .map(|file| (format!("{base}/{}", file.rel), file.path))
            .collect(),
    }
}

const CONFLICT_OF_THOUGHT: &str = include_str!("../adapters/skills/conflict-of-thought/SKILL.md");

/// Whether a seat in `role` sees this SKILL.md. A skill names its audience in
/// an optional frontmatter list, `roles: [executor, oracle]`, matching a role
/// name or class; without the list every seat sees it. A list that does not
/// parse names nobody, so a typo hides a skill rather than widening it.
pub(crate) fn for_role(content: &str, role: &crate::registry::Role) -> bool {
    let Some(header) = content
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map(|(header, _)| header)
    else {
        return true;
    };
    let Ok(metadata) = serde_yaml::from_str::<Value>(header) else {
        return true;
    };
    let Some(roles) = metadata.get("roles") else {
        return true;
    };
    let class = serde_json::to_value(role.class).unwrap_or_default();
    roles.as_array().is_some_and(|roles| {
        roles
            .iter()
            .any(|r| r.as_str() == Some(role.name.as_str()) || *r == class)
    })
}

/// Skills a launch carries beside its workflow skill, for `role`: the built-in
/// conflict-of-thought skill and the KB skills under `root`, filtered by
/// [`for_role`]. The MCP resolver applies the same filter to its live view.
pub(crate) fn launch_skills(root: &std::path::Path, role: &crate::registry::Role) -> Vec<Skill> {
    let mut skills = builtin(CONFLICT_OF_THOUGHT.into())
        .into_iter()
        .collect::<Vec<_>>();
    skills.extend(kb_skills(root).0.into_iter().map(|(skill, _)| skill));
    skills.retain(|skill| for_role(&skill.content, role));
    skills
}

fn resolve(host: &Host, actor: &SeatActor) -> d::Result<(Vec<Resolved>, Option<Value>)> {
    let workflow = crate::adapters::launch::workflow_skill(&actor.role)
        .map_err(|e| error("skill_unavailable", e.to_string()))?;
    let mut entries = vec![
        resolved(
            host.root_id(),
            "bboxy450-term/workflow",
            None,
            builtin(workflow)?,
            Vec::new(),
        ),
        resolved(
            host.root_id(),
            "bboxy450-term/knowledge",
            None,
            builtin(KB_SKILL.into())?,
            Vec::new(),
        ),
        resolved(
            host.root_id(),
            "bboxy450-term/conflict-of-thought",
            None,
            builtin(CONFLICT_OF_THOUGHT.into())?,
            Vec::new(),
        ),
    ];
    // One entry per failed plugin or KB skill; null when every source resolved.
    let mut errors = Vec::new();
    let (kb, kb_errors) = kb_skills(host.root_path());
    entries.extend(
        kb.into_iter()
            .map(|(skill, files)| resolved(host.root_id(), "bboxy450-term/kb", None, skill, files)),
    );
    errors.extend(kb_errors);
    match host.plugin_skills() {
        Ok(plugins) => {
            for plugin in plugins {
                let skills = plugin
                    .skills
                    .and_then(|skills| bbt_plugin::skills::validate(&skills).map(|()| skills));
                match skills {
                    Ok(skills) => entries.extend(skills.into_iter().map(|skill| {
                        resolved(
                            host.root_id(),
                            &plugin.candidate,
                            Some(&plugin.sha256),
                            skill,
                            Vec::new(),
                        )
                    })),
                    Err(reason) => errors.push(json!({"origin":plugin.candidate,
                        "plugin_sha256":plugin.sha256,"code":reason.code,
                        "message":"Plugin guidance is unavailable; other guidance remains available."})),
                }
            }
        }
        Err(reason) => errors.push(
            json!({"origin":null,"plugin_sha256":null,"code":reason.code,
            "message":"Plugin guidance is unavailable; host guidance remains available."}),
        ),
    }
    entries.retain(|entry| for_role(&entry.content, &actor.role));
    let provider_error = (!errors.is_empty()).then_some(Value::Array(errors));
    Ok((entries, provider_error))
}

/// Repository-crafted skills stored as KB documents. The directory name is the
/// skill name; frontmatter `name` must match it. Bounded and never fatal: an
/// unreadable or invalid skill is reported beside the others. Each skill comes
/// with the supporting files beside its `SKILL.md`.
fn kb_skills(root: &std::path::Path) -> (Vec<(Skill, Vec<File>)>, Vec<Value>) {
    // `root` is the repository at launch and its `.bboxy` in the live view, so
    // look for the skills folder itself: an empty `.bboxy/.bboxy` once hid every
    // KB skill from `skill_list` while launches still named them.
    let dot = root.join(".bboxy").join(KB_SKILLS);
    let base = if dot.is_dir() { dot } else { root.join(KB_SKILLS) };
    let mut skills = Vec::new();
    let mut errors = Vec::new();
    let Ok(dirs) = std::fs::read_dir(&base) else {
        return (skills, errors);
    };
    let mut names: Vec<_> = dirs
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    let refuse = |name: &str, code: &str| {
        json!({"origin":"bboxy450-term/kb","plugin_sha256":null,"skill":name,"code":code,
            "message":"Knowledge-base skill is unavailable; other guidance remains available."})
    };
    for name in names.into_iter().take(MAX_KB_SKILLS) {
        let path = base.join(&name).join("SKILL.md");
        match std::fs::metadata(&path) {
            Ok(m) if m.is_file() && m.len() <= MAX_KB_SKILL_BYTES => {}
            Ok(m) if m.is_file() => {
                errors.push(refuse(&name, "skill_too_large"));
                continue;
            }
            _ => continue,
        }
        let skill = std::fs::read_to_string(&path)
            .map_err(|_| "skill_unreadable")
            .and_then(|content| builtin(content).map_err(|_| "invalid_skill_frontmatter"))
            .and_then(|skill| {
                if skill.name != name {
                    Err("skill_name_mismatch")
                } else {
                    bbt_plugin::skills::validate(std::slice::from_ref(&skill))
                        .map(|()| skill)
                        .map_err(|_| "invalid_skill")
                }
            });
        let skill = skill.and_then(|skill| {
            supporting(&base.join(&name), skill.content.len() as u64).map(|files| (skill, files))
        });
        match skill {
            Ok(skill) => skills.push(skill),
            Err(code) => errors.push(refuse(&name, code)),
        }
    }
    (skills, errors)
}

/// Word-match ranking: name hits outrank description hits outrank body hits.
fn search(entries: Vec<Resolved>, query: &str, limit: usize) -> Vec<Value> {
    let words: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut ranked: Vec<(u64, Value)> = entries
        .into_iter()
        .filter_map(|entry| {
            let name = entry.metadata["name"]
                .as_str()
                .unwrap_or_default()
                .to_lowercase();
            let description = entry.metadata["description"]
                .as_str()
                .unwrap_or_default()
                .to_lowercase();
            let body = entry.content.to_lowercase();
            let mut score = 0;
            for word in &words {
                let hit = 100 * u64::from(name.contains(word.as_str()))
                    + 10 * u64::from(description.contains(word.as_str()))
                    + u64::from(body.contains(word.as_str()));
                if hit == 0 {
                    return None;
                }
                score += hit;
            }
            let mut value = entry.metadata;
            value["score"] = json!(score);
            Some((score, value))
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1["uri"].as_str().cmp(&b.1["uri"].as_str()))
    });
    ranked.into_iter().take(limit).map(|(_, v)| v).collect()
}

fn knowledge_orient(host: &Host, actor: &SeatActor) -> d::Result<Value> {
    let (provider, pin) = host.guidance_provider()?;
    let (entries, errors) = resolve(host, actor)?;
    let mut remaining = 48 * 1024;
    let mut provider_loaded = provider == crate::knowledge::roots::BUNDLED;
    let mut skills = Vec::new();
    for entry in entries {
        let origin = entry.metadata["origin"].as_str().unwrap_or_default();
        // An Oracle loads the challenge prompt only on request.
        if origin == "bboxy450-term/conflict-of-thought" {
            continue;
        }
        let selected = origin == provider && entry.metadata["plugin_sha256"] == json!(pin);
        if !origin.starts_with("bboxy450-term/") && !selected {
            continue;
        }
        let mut value = entry.metadata;
        value["content"] = json!(entry.content);
        let size = serde_json::to_vec(&value)
            .map_err(|e| error("invalid_skill", e.to_string()))?
            .len();
        let inline = size <= remaining;
        if inline {
            remaining -= size;
        } else {
            value.as_object_mut().unwrap().remove("content");
        }
        value["requires_skill_read"] = json!(!inline);
        provider_loaded |= selected && inline;
        skills.push(value);
    }
    let mut provider_errors: Vec<Value> = errors
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e["origin"] == provider || e["origin"].is_null())
        .collect();
    if !provider_loaded && !skills.iter().any(|s| s["origin"] == provider) {
        provider_errors.push(json!({"origin":provider,"code":"selected_provider_guidance_unavailable",
            "message":"Selected provider guidance is unavailable; inspect knowledge_status before provider-specific work."}));
    }
    let types = super::knowledge::type_info(&json!({}))
        .map_err(|e| error("invalid_builtin_guidance", e))?;
    Ok(
        json!({"provider":{"id":provider,"sha256":pin,"guidance_loaded":provider_loaded},
        "den":{
            "grimoire":"Oracle class including SUDO crafts a one-off grimoire for the task. Call grimoire_orient for standalone e-den swarm topology and native checked steps.",
            "principle":"Solve et Coagula. Distill pinned evidence into essence, scope, counterexample and witness. Include the principle and test it again in the new work.",
            "write":"Pass Den source as knowledge_write body with matching path and ONLY type in frontmatter. Put title and verify inside the source. The host owns managed fields. Use knowledge_types for required fields.",
            "task":"module tasks.Review\ntask Review {\n title \"Review selection\"\n link \"tasks/Previous.den\"\n link \"decisions/Selection.den\"\n include den\"specs/Slots.den\"\n include infer\"Which run?\"\n verify $ make test-den\n brief \"Continue the selection test. The first run covered only slot 0. Verify both slots.\"\n}",
            "history":{
                "write": "Amend the live task for the same outcome. For a continuation of accepted or closed work, or a child assignment, put a top-level link to the earlier task in the new task at creation. Repeat link for relevant decisions, specs and durable evidence. Use exact Den-root paths. Leave the original unchanged.",
                "brief": "Name the relationship and remaining acceptance criteria. Log what changed, why and which observation or check supports it. Record the report locator and commit with task_report.",
                "outgoing": "Use knowledge_fetch with compile=true and any required choices. Follow graph.edges with mode link from the new task to earlier records. Fetch each target separately. Read frontmatter.report for the report locator and commit when present.",
                "incoming": "sql(\"select distinct d.path from docs d, json_each(d.metadata,'$.den_inputs') e where d.type='task' and e.value ->> 0='link' and e.value ->> 1='tasks/Previous.den'\")"
            },
            "machine":"module specs.Slots\nspec Slots {\n  intent \"Select one of two slots.\"\n  state { slot: Fin[2] = 0; count: Nat[1] = 0 }\n  event Pick(i: Fin[2])\n  on Pick(i) { case pick if slot != i => { slot = i; count = i }; case same otherwise => ignore Selected }\n  invariant SLOTS_001 \"same bounds\" = slot ≤ 1 ∧ count ≥ 0 ∧ ¬(slot ≠ count)\n  scenario \"upper endpoint\" { Pick(1) ~> accepted; expect slot == 1 }\n}\n",
            "inputs":"link records an edge. include \"path\" reads KB text. include den\"path\" checks a model or expands a record. include infer\"question\" uses your choices map. No effects run.",
            "read":{"tool":"knowledge_fetch","arguments":{"locator":"tasks/Review.den","compile":true,"choices":{"Which run?":"notes/run.md"}}},
            "python":["tasks('Review.den').next","kb('specs/Slots.den').next","den.check(path), den.next(path, trace), den.graph(path, bind=files, choices=answers)"],
            "manifest":"A manifest names intent, servitor (agent locator), ward (checked machine locator) and witness (evidence to collect). See https://den.bboxy450.lol/vessel.den",
            "reference":"https://den.bboxy450.lol/"
        },
        "skills":skills,"document_types":types,
        "provider_error":if provider_errors.is_empty(){Value::Null}else{json!(provider_errors)}}),
    )
}

pub(crate) fn read(host: &Host, actor: &SeatActor, call: &Call) -> d::Result<Value> {
    if call.tool == "knowledge_orient" {
        tools::parse::<tools::Empty>(&call.args).map_err(|e| error("invalid_arguments", e))?;
        return knowledge_orient(host, actor);
    }
    if call.tool == "skill_search" {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Search {
            query: String,
            limit: Option<usize>,
        }
        let args: Search = tools::parse(&call.args).map_err(|e| error("invalid_arguments", e))?;
        if args.query.trim().is_empty() || args.query.len() > 256 {
            return Err(error(
                "invalid_query",
                "query must be 1..256 bytes of words",
            ));
        }
        let limit = args.limit.unwrap_or(10).clamp(1, MAX_SEARCH_RESULTS);
        let (entries, provider_error) = resolve(host, actor)?;
        return Ok(
            json!({"skills":search(entries, &args.query, limit),"provider_error":provider_error}),
        );
    }
    let uri = match call.tool.as_str() {
        "skill_list" => {
            tools::parse::<tools::Empty>(&call.args).map_err(|e| error("invalid_arguments", e))?;
            None
        }
        "skill_read" => {
            let args: Read = tools::parse(&call.args).map_err(|e| error("invalid_arguments", e))?;
            if args.uri.is_empty() || args.uri.len() > MAX_URI_BYTES {
                return Err(error("invalid_skill_uri", "skill URI exceeds its bound"));
            }
            Some(args.uri)
        }
        _ => return Err(error("unknown_tool", "not a skill read")),
    };
    let (entries, provider_error) = resolve(host, actor)?;
    if let Some(uri) = uri {
        let missing = || {
            error(
                "skill_not_found",
                "Skill URI is not available in this seat's current workspace and enabled plugins.",
            )
        };
        if let Some((skill, path)) = entries.iter().find_map(|entry| {
            let (_, path) = entry.files.iter().find(|(file, _)| *file == uri)?;
            Some((&entry.metadata["uri"], path))
        }) {
            // Read what the listing hashed: a regular file, never a link put there since.
            let bytes = std::fs::symlink_metadata(path)
                .ok()
                .filter(|m| m.is_file() && m.len() <= MAX_SKILL_BYTES)
                .and_then(|_| std::fs::read(path).ok())
                .ok_or_else(missing)?;
            let mut file = json!({"uri":uri,"skill":skill,"mimeType":mime(&uri),
                "digest":format!("sha256:{:x}", Sha256::digest(&bytes)),"size":bytes.len()});
            match String::from_utf8(bytes) {
                Ok(text) => file["content"] = json!(text),
                Err(raw) => {
                    use base64::Engine as _;
                    file["blob"] =
                        json!(base64::engine::general_purpose::STANDARD.encode(raw.as_bytes()));
                }
            }
            return Ok(json!({"file":file}));
        }
        let entry = entries
            .into_iter()
            .find(|entry| entry.metadata["uri"] == uri)
            .ok_or_else(missing)?;
        let mut value = entry.metadata;
        value["content"] = json!(entry.content);
        Ok(json!({"skill":value}))
    } else {
        Ok(
            json!({"skills":entries.into_iter().map(|entry| entry.metadata).collect::<Vec<_>>(),"provider_error":provider_error}),
        )
    }
}

pub(crate) fn retained(host: &Host, actor: &SeatActor, call: &Call, old: &Value) -> bool {
    // Re-resolve even a journal hit: trust, enablement and plugin pins may
    // have changed without changing the request's operation ID.
    let Ok(current) = read(host, actor, call) else {
        return false;
    };
    let saved = &old["structuredContent"];
    if call.tool == "knowledge_orient" {
        ["provider", "skills", "document_types", "provider_error"]
            .iter()
            .all(|key| saved[*key] == current[*key])
    } else if call.tool == "skill_read" {
        saved["skill"] == current["skill"] && saved["file"] == current["file"]
    } else if call.tool == "skill_search" {
        saved["skills"] == current["skills"]
    } else {
        saved["skills"] == current["skills"] && saved["provider_error"] == current["provider_error"]
    }
}

/// The MCP Skills extension's results, derived from this seat's `skill_list`.
/// `None` means the URI names no skill or directory here (`-32602`).
pub(crate) fn extension(method: &str, uri: Option<&str>, skills: &Value) -> Option<Value> {
    // A skill is served only with the frontmatter its SKILL.md really carries.
    let mut entries = skills
        .as_array()?
        .iter()
        .filter(|skill| skill["frontmatter"]["name"] == skill["name"])
        .map(|skill| json!({"uri":skill["uri"],"frontmatter":skill["frontmatter"],"resources":skill["resources"]}));
    match method {
        "skills/list" => {
            Some(json!({"resultType":"complete","skills":entries.collect::<Vec<_>>()}))
        }
        "skills/get" => entries
            .find(|entry| entry["uri"].as_str() == uri)
            .map(|skill| json!({"resultType":"complete","skill":skill})),
        _ => {
            // Directories are the path prefixes of the listed files; not recursive.
            let prefix = format!("{}/", uri?);
            let mut children = std::collections::BTreeMap::new();
            for entry in entries {
                for file in entry["resources"].as_array().into_iter().flatten() {
                    let Some(rest) = file["uri"].as_str().and_then(|u| u.strip_prefix(&prefix))
                    else {
                        continue;
                    };
                    let (name, kind) = match rest.split_once('/') {
                        Some((name, _)) => (name, "inode/directory"),
                        None => (rest, mime(rest)),
                    };
                    if !name.is_empty() {
                        children.insert(name.to_owned(), kind);
                    }
                }
            }
            (!children.is_empty()).then(|| {
                let resources: Vec<_> = children
                    .into_iter()
                    .map(|(name, kind)| json!({"uri":format!("{prefix}{name}"),"name":name,"mimeType":kind}))
                    .collect();
                json!({"resultType":"complete","resources":resources})
            })
        }
    }
}
