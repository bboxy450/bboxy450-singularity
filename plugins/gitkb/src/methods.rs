// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The data_source 1.0 methods plus explicit `commit`. Translated from
//! bboxy450-term `plugins/gitkb/adapter.py` (resolve, listing, search_page,
//! links, graph, write, changes, commit). Pages now fill up to `limit` while
//! the call budget lasts instead of examining one record per call. Uses (does
//! not copy) GitKB's workspace.write.v1 contract,
//! https://github.com/gitkb/gitkb-core crates/gitkb-cli/src/commands/workspace.rs.
use std::collections::BTreeSet;

use bbt_plugin_sdk::{Refusal, encoded};
use serde_json::{Map, Value, json};

use crate::index::portable_edge;
use crate::native::{
    TASK_STATUS, digest, native, native_statuses, native_to_portable, number, portable,
    portable_to_native, random_hex, shell_words, slug_path, spaced_json, yaml_key,
};
use crate::store::{
    Catalog, GitKb, PAGE_BYTES, PER_DOC_MS, RESERVE, Summary, reference, store_signed, truthy,
};

const MAX_PAGE: u64 = 128;
const MAX_EDGES: usize = 512;

fn invalid(message: &str) -> Refusal {
    Refusal::new("invalid_arguments", message.to_owned())
}

fn required<'a>(args: &'a Value, key: &str) -> Result<&'a Value, Refusal> {
    args.get(key)
        .ok_or_else(|| invalid(&format!("missing argument {key}")))
}

fn string<'a>(value: &'a Value, what: &str) -> Result<&'a str, Refusal> {
    value
        .as_str()
        .ok_or_else(|| invalid(&format!("{what} must be a string")))
}

/// A page item's size, accumulated against the page byte budget.
struct Budget(usize, usize);

impl Budget {
    fn admit(&mut self, item: &Value, empty: bool) -> bool {
        let size = encoded(item).len() + 1;
        if self.0 + size > self.1 && !empty {
            return false;
        }
        self.0 += size;
        true
    }
}

impl GitKb {
    pub fn check_ref(&mut self, reference: &Value) -> Result<Value, Refusal> {
        if !reference.is_object() {
            return Err(Refusal::new("invalid_ref", "ref must be an object"));
        }
        let record = self.read(&reference["slug"], None)?;
        if ["id", "slug", "path", "digest"]
            .iter()
            .any(|k| record[*k] != reference[*k])
        {
            return Err(Refusal::new(
                "stale_ref",
                "record or source changed; resolve again",
            ));
        }
        if !reference["external_id"].is_null() && reference["external_id"] != record["external_id"]
        {
            return Err(Refusal::new("stale_ref", "native identity changed"));
        }
        Ok(record)
    }

    pub fn resolve(&mut self, args: &Value) -> Result<Value, Refusal> {
        let locator = required(args, "locator")?
            .as_str()
            .filter(|l| !l.is_empty() && l.chars().count() <= 4096)
            .ok_or_else(|| {
                Refusal::new(
                    "invalid_locator",
                    "locator must be a bounded nonempty string",
                )
            })?
            .to_owned();
        let records = if let Some(digits) = locator.strip_prefix('#') {
            if digits.is_empty()
                || digits.starts_with('0')
                || !digits.bytes().all(|b| b.is_ascii_digit())
            {
                return Err(Refusal::new(
                    "invalid_number",
                    "expected # followed by a positive number",
                ));
            }
            let target: Value = digits.parse::<u64>().map_or(Value::Null, Value::from);
            let catalog = self.catalog(&[])?;
            let mut candidates: BTreeSet<String> = catalog
                .rows
                .keys()
                .filter(|s| number(None, s).is_ok_and(|n| n == target))
                .cloned()
                .collect();
            // Explicit native numbers take precedence within each record.
            let rows = crate::store::listed(
                self.cli(&["list", "--where", &format!("number = {digits}"), "--json"])?,
            )?;
            for row in &rows {
                if let Some(slug) = row["slug"].as_str() {
                    candidates.insert(slug.into());
                }
            }
            let mut records = Vec::new();
            for slug in candidates {
                let record = self.read(&slug.into(), None)?;
                if record["number"] == target && !target.is_null() {
                    records.push(record);
                }
            }
            records
        } else if let Ok(identifier) = native(&locator) {
            let catalog = self.catalog(&[])?;
            let mut records = Vec::new();
            for slug in &catalog.order {
                let listed = &catalog.rows[slug]["id"];
                if listed == &identifier {
                    records.push(self.read(&slug.as_str().into(), None)?);
                } else if listed.is_null() {
                    // GitKB 1.0 lists no id before commit; the record's header has it.
                    let record = self.read(&slug.as_str().into(), None)?;
                    if record["external_id"] == identifier {
                        records.push(record);
                    }
                }
            }
            records
        } else {
            let slug = slug_path(&locator.clone().into())?;
            match self.read(&slug.clone().into(), None) {
                Ok(record) => vec![record],
                Err(refusal) if refusal.code == "not_found" => {
                    let catalog = self.catalog(&[])?;
                    let mut records = Vec::new();
                    for candidate in &catalog.order {
                        if candidate.rsplit('/').next() == Some(slug.as_str()) {
                            records.push(self.read(&candidate.as_str().into(), None)?);
                        }
                    }
                    records
                }
                Err(refusal) => return Err(refusal),
            }
        };
        match records.as_slice() {
            [] => Err(Refusal::new(
                "not_found",
                "no document matches this root-scoped locator",
            )),
            [one] => Ok(reference(one)),
            many => Err(
                Refusal::new("ambiguous_locator", "use the full GitKB slug or native ID").with(
                    "candidates",
                    Value::Array(many.iter().map(reference).collect()),
                ),
            ),
        }
    }

    /// `(offset, limit, cursor state)` for a key/snapshot-bound page.
    fn position(
        &self,
        args: &Value,
        key: &str,
        snapshot: &str,
    ) -> Result<(usize, usize, Option<Value>), Refusal> {
        let limit = match args.get("limit") {
            None | Some(Value::Null) => 32,
            Some(value) => value
                .as_u64()
                .filter(|n| (1..=MAX_PAGE).contains(n))
                .ok_or_else(|| Refusal::new("invalid_limit", "limit must be from 1 through 128"))?,
        } as usize;
        let cursor = args.get("cursor").unwrap_or(&Value::Null);
        if !truthy(cursor) {
            return Ok((0, limit, None));
        }
        let state = cursor
            .as_str()
            .and_then(|token| self.cursors.get(token))
            .filter(|old| old["key"] == key && old["snapshot"] == snapshot)
            .ok_or_else(|| {
                Refusal::new(
                    "stale_cursor",
                    "cursor is expired, belongs to another query/root, or the source changed",
                )
            })?
            .clone();
        let offset = state["offset"].as_u64().unwrap_or(0) as usize;
        Ok((offset, limit, Some(state)))
    }

    /// How many records to read next: what the page still needs, bounded by
    /// the time left before the reply reserve.
    fn chunk(&self, needed: usize, left: usize) -> usize {
        let spare = self.ctx.remaining().saturating_sub(RESERVE).as_millis() / PER_DOC_MS;
        needed
            .clamp(8, 64)
            .min(spare.max(1) as usize)
            .min(left)
            .max(1)
    }

    /// Fill a page from `slugs[offset..]` with accepted items, until `limit`,
    /// the byte budget or the time reserve. Always examines at least one record.
    fn fill(
        &mut self,
        catalog: &Catalog,
        slugs: &[String],
        offset: &mut usize,
        limit: usize,
        accept: impl Fn(&Summary) -> Option<Value>,
    ) -> Result<Vec<Value>, Refusal> {
        let mut items = Vec::new();
        let mut budget = Budget(0, PAGE_BYTES);
        let mut examined = 0;
        while *offset < slugs.len() && items.len() < limit {
            if examined > 0 && self.ctx.remaining() < RESERVE {
                break;
            }
            let n = self.chunk(limit - items.len(), slugs.len() - *offset);
            let summaries = self.summaries(catalog, &slugs[*offset..*offset + n])?;
            if summaries.is_empty() {
                break;
            }
            for summary in summaries {
                if let Some(item) = summary.as_ref().and_then(&accept) {
                    if !budget.admit(&item, items.is_empty()) {
                        return Ok(items);
                    }
                    items.push(item);
                }
                *offset += 1;
                examined += 1;
                if items.len() >= limit {
                    break;
                }
            }
        }
        Ok(items)
    }

    pub fn listing(&mut self, args: &Value, search: bool) -> Result<Value, Refusal> {
        let mut filters = match args.get("filter") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => return Err(invalid("filter must be an object")),
        };
        let mut words = Vec::new();
        if search {
            for word in shell_words(string(required(args, "query")?, "query")?)? {
                match word.split_once(':') {
                    Some((name, value)) if matches!(name, "type" | "status" | "since") => {
                        filters.insert(name.into(), value.into());
                    }
                    _ => words.push(word),
                }
            }
        }
        let wanted = |field: &str| -> Result<Option<String>, Refusal> {
            match filters.get(field) {
                Some(v) if truthy(v) => Ok(Some(string(v, field)?.to_owned())),
                _ => Ok(None),
            }
        };
        let mut flags = Vec::new();
        for field in ["type", "since"] {
            if let Some(value) = wanted(field)? {
                flags.extend([format!("--{field}"), value]);
            }
        }
        // `assignee` and `swarm` are not native prefilters: GitKB 1.0 evaluates
        // `--where` and `--assigned-to` against the committed document, so an
        // uncommitted reassignment would hide the task. The summary filter
        // below reads the workspace record's own fields.
        if let Some(status) = wanted("status")?
            && let Some(natives) = native_statuses(&status)
        {
            flags.extend(["--status".into(), natives.join(",")]);
        }
        let catalog = self.catalog(&flags)?;
        if !words.is_empty() {
            return self.search_page(&catalog, &words, &filters, args);
        }
        let slugs: Vec<String> = catalog.rows.keys().cloned().collect();
        let key = encoded(&json!([
            if search { "search" } else { "list" },
            filters,
            words
        ]));
        let (mut offset, limit, _) = self.position(args, &key, &catalog.snapshot)?;
        let items = self.fill(&catalog, &slugs, &mut offset, limit, |s| {
            s.matches(&filters).then(|| {
                if search {
                    search_item(s, None)
                } else {
                    s.reference.clone()
                }
            })
        })?;
        let next = if offset < slugs.len() {
            self.cursors
                .token(json!({"key": key, "snapshot": catalog.snapshot, "offset": offset}))
                .into()
        } else {
            Value::Null
        };
        Ok(json!({"items": items, "next": next}))
    }

    /// Native strict FTS first, then a paged supplement of workspace sources
    /// that native FTS does not index.
    fn search_page(
        &mut self,
        catalog: &Catalog,
        words: &[String],
        filters: &Map<String, Value>,
        args: &Value,
    ) -> Result<Value, Refusal> {
        let key = encoded(&json!(["search", filters, words]));
        let (mut offset, limit, state) = self.position(args, &key, &catalog.snapshot)?;
        let state = state.unwrap_or_default();
        let mut native_phase = state["phase"].as_str().unwrap_or("native") == "native";
        let mut seen: BTreeSet<String> = state["seen"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s.as_str().map(str::to_owned))
            .collect();
        let lowered: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
        let text_matches = |summary: &Summary| {
            summary
                .haystack
                .as_ref()
                .is_none_or(|text| lowered.iter().all(|w| text.contains(w.as_str())))
        };
        let mut items = Vec::new();
        let mut budget = Budget(0, PAGE_BYTES);
        let mut examined = 0;
        let mut done = false;
        'page: while items.len() < limit {
            if examined > 0 && self.ctx.remaining() < RESERVE {
                break;
            }
            if native_phase {
                let want = (limit - items.len()).to_string();
                let from = offset.to_string();
                let query = words.join(" ");
                let mut cli = vec![
                    "search",
                    &query,
                    "--all-terms",
                    "--limit",
                    &want,
                    "--offset",
                    &from,
                ];
                let kind = filters
                    .get("type")
                    .filter(|v| truthy(v))
                    .and_then(Value::as_str);
                if let Some(kind) = kind {
                    cli.extend(["--type", kind]);
                }
                cli.push("--json");
                let result = self.cli(&cli)?;
                let hits = result["results"].as_array().cloned().unwrap_or_default();
                if hits.is_empty() {
                    native_phase = false;
                    offset = 0;
                    continue;
                }
                let wanted: Vec<String> = hits
                    .iter()
                    .filter_map(|h| h["slug"].as_str())
                    .filter(|s| catalog.rows.contains_key(*s))
                    .map(str::to_owned)
                    .collect();
                let summaries = self.summaries(catalog, &wanted)?;
                let mut ready = wanted.iter().zip(summaries);
                let mut processed = 0;
                for hit in &hits {
                    let slug = hit["slug"].as_str().unwrap_or("");
                    if catalog.rows.contains_key(slug) {
                        let Some((_, summary)) = ready.next() else {
                            break;
                        };
                        if catalog.workspace(slug) {
                            seen.insert(slug.into());
                        }
                        if let Some(summary) = summary
                            && summary.matches(filters)
                            && text_matches(&summary)
                        {
                            let item = search_item(&summary, Some(hit));
                            if !budget.admit(&item, items.is_empty()) {
                                break 'page;
                            }
                            items.push(item);
                        }
                    }
                    offset += 1;
                    processed += 1;
                    examined += 1;
                    if items.len() >= limit {
                        break;
                    }
                }
                if processed == hits.len() && result["pagination"]["next_offset"].is_null() {
                    native_phase = false;
                    offset = 0;
                }
            } else {
                let candidates: Vec<String> = catalog
                    .rows
                    .keys()
                    .filter(|s| catalog.workspace(s) && !seen.contains(*s))
                    .cloned()
                    .collect();
                if offset >= candidates.len() {
                    done = true;
                    break;
                }
                let n = self.chunk(limit - items.len(), candidates.len() - offset);
                let summaries = self.summaries(catalog, &candidates[offset..offset + n])?;
                if summaries.is_empty() {
                    break;
                }
                for summary in summaries {
                    if let Some(summary) = summary
                        && summary.matches(filters)
                        && text_matches(&summary)
                    {
                        let item = search_item(&summary, None);
                        if !budget.admit(&item, items.is_empty()) {
                            break 'page;
                        }
                        items.push(item);
                    }
                    offset += 1;
                    examined += 1;
                    if items.len() >= limit {
                        break;
                    }
                }
                if offset
                    >= catalog
                        .rows
                        .keys()
                        .filter(|s| catalog.workspace(s) && !seen.contains(*s))
                        .count()
                {
                    done = true;
                    break;
                }
            }
        }
        let next = if done {
            Value::Null
        } else {
            self.cursors
                .token(
                    json!({"phase": if native_phase { "native" } else { "workspace" },
                    "offset": offset, "key": key, "snapshot": catalog.snapshot, "seen": seen}),
                )
                .into()
        };
        Ok(json!({"items": items, "next": next}))
    }

    /// Outgoing edges of these page members: committed-only members from the
    /// committed layer, workspace-backed members from their per-document
    /// native read made in the background at the same file stat, and any
    /// other member from one native read of just those members.
    pub fn member_edges(
        &mut self,
        catalog: &Catalog,
        members: &[String],
    ) -> Result<Vec<Value>, Refusal> {
        let committed = self.index_committed();
        let mut edges = Vec::new();
        let mut unknown = Vec::new();
        for slug in members {
            let row = &catalog.rows[slug];
            let known = if !self.index.enabled() {
                None
            } else if catalog.workspace(slug) {
                self.index
                    .prepared(slug, &row["workspace_stat"])
                    .and_then(|record| {
                        if record["clean"] == true {
                            // A clean checkout: its committed relationships.
                            let id = record["id"].as_str()?.to_owned();
                            committed
                                .as_ref()
                                .filter(|c| c.doc(slug, &row["id"]).is_some())
                                .map(|c| c.outgoing(&id).to_vec())
                        } else {
                            record["edges"].as_array().cloned()
                        }
                    })
            } else {
                committed
                    .as_ref()
                    .filter(|c| c.doc(slug, &row["id"]).is_some())
                    .and_then(|c| {
                        let id = portable(row["id"].as_str()?).ok()?;
                        Some(c.outgoing(&id).to_vec())
                    })
            };
            match known {
                Some(known) => edges.extend(known),
                None => unknown.push(slug.clone()),
            }
        }
        if !unknown.is_empty() {
            edges.extend(self.edges(&unknown, 1)?.0);
        }
        Ok(edges)
    }

    fn edges(&mut self, slugs: &[String], depth: u64) -> Result<(Vec<Value>, Vec<Value>), Refusal> {
        if slugs.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let depth = depth.to_string();
        let mut args = vec!["graph", "--json", "--depth", &depth, "--"];
        args.extend(slugs.iter().map(String::as_str));
        let result = self.cli(&args)?;
        let mut edges = Vec::new();
        for edge in result["edges"].as_array().into_iter().flatten() {
            let (Some(from), Some(to)) = (
                edge["from"].as_str().and_then(|id| self.native_graph_id(id)),
                edge["to"].as_str().and_then(|id| self.native_graph_id(id)),
            ) else {
                continue;
            };
            let mut edge = edge.clone();
            edge["from"] = from.into();
            edge["to"] = to.into();
            edges.extend(portable_edge(&edge));
        }
        let mut nodes = result["nodes"].as_array().cloned().unwrap_or_default();
        for node in &mut nodes {
            if let Some(id) = node["id"].as_str().and_then(|id| self.native_graph_id(id)) {
                node["id"] = id.into();
            }
        }
        Ok((edges, nodes))
    }

    /// A graph id as GitKB's native document id. GitKB 1.0 names an
    /// uncommitted document `new:<slug>`; its identity is its own header's.
    fn native_graph_id(&mut self, id: &str) -> Option<String> {
        let Some(slug) = id.strip_prefix("new:") else {
            return Some(id.to_owned());
        };
        self.read(&slug.into(), None).ok()?["external_id"]
            .as_str()
            .map(str::to_owned)
    }

    pub fn links(&mut self, args: &Value) -> Result<Value, Refusal> {
        let record = self.check_ref(required(args, "ref")?)?;
        let slug = record["slug"].as_str().unwrap_or("").to_owned();
        let (edges, _) = self.edges(&[slug], 1)?;
        let id = &record["id"];
        let outgoing: Vec<&Value> = edges.iter().filter(|e| &e["from"] == id).collect();
        let incoming: Vec<&Value> = edges.iter().filter(|e| &e["to"] == id).collect();
        Ok(json!({"outgoing": outgoing, "incoming": incoming}))
    }

    pub fn graph(&mut self, args: &Value) -> Result<Value, Refusal> {
        let scope = required(args, "scope")?;
        if !scope.is_object() {
            return Err(invalid("scope must be an object"));
        }
        let graph = scope["graph"].as_str().unwrap_or("");
        if !matches!(graph, "markdown" | "task" | "artifact") {
            return Err(Refusal::new(
                "unsupported_graph",
                "execution, channel and messaging graphs belong to the host",
            ));
        }
        let catalog = self.catalog(&[])?;
        // Committed nodes come from the index: a cold process's first pages
        // wait briefly for its build; a page whose wait ran out holds one
        // node (each call examines at least one record), so the caller's next
        // page meets the finished build instead of reading every record.
        let building =
            (self.wait_committed().is_none() && self.index.building()) || !self.wait_prepared();
        let typed = |slug: &String, kind: &str| catalog.rows[slug]["type"] == kind;
        let mut selected: BTreeSet<String> = catalog
            .rows
            .keys()
            .filter(|s| graph == "markdown" || typed(s, graph))
            .cloned()
            .collect();
        let kind = scope["kind"].as_str().unwrap_or("");
        match kind {
            "neighborhood" => {
                let depth = scope["depth"].as_u64().filter(|d| *d <= 8).ok_or_else(|| {
                    Refusal::new("invalid_depth", "neighborhood depth must be 0 through 8")
                })?;
                let record = self.check_ref(&scope["ref"])?;
                let slug = record["slug"].as_str().unwrap_or("").to_owned();
                let (_, nodes) = self.edges(&[slug], depth)?;
                let near: BTreeSet<&str> =
                    nodes.iter().filter_map(|n| n["slug"].as_str()).collect();
                selected.retain(|s| near.contains(s.as_str()));
            }
            "type" => {
                let kind = scope["type"].as_str().unwrap_or("");
                selected.retain(|s| typed(s, kind));
            }
            "swarm" => {
                let swarm = string(&scope["swarm"], "scope.swarm")?;
                let rows = crate::store::listed(
                    self.cli(&["list", "--where", &format!("swarm = {swarm}"), "--json"])?,
                )?;
                let member: BTreeSet<&str> = rows.iter().filter_map(|r| r["slug"].as_str()).collect();
                selected.retain(|s| member.contains(s.as_str()));
            }
            "all" => {}
            _ => return Err(Refusal::new("invalid_scope", "unknown graph scope")),
        }
        let slugs: Vec<String> = selected.into_iter().collect();
        let key = encoded(&json!(["graph", scope]));
        let (mut offset, limit, _) = self.position(args, &key, &catalog.snapshot)?;
        let limit = if building { 1 } else { limit };
        let swarm_filter: Map<String, Value> = if kind == "swarm" {
            [("swarm".to_owned(), scope["swarm"].clone())]
                .into_iter()
                .collect()
        } else {
            Map::new()
        };
        // Nodes carry the frontmatter an exact read returns: committed-only
        // records build it from one batched read, workspace records read
        // exactly. Half the result budget stays for up to 512 edges.
        let mut nodes = Vec::new();
        let mut members = Vec::new();
        let mut budget = Budget(0, PAGE_BYTES / 2);
        let mut examined = 0;
        'page: while offset < slugs.len() && nodes.len() < limit {
            // Twice the reserve: the native edge read still follows.
            if examined > 0 && self.ctx.remaining() < RESERVE * 2 {
                break;
            }
            let n = self.chunk(limit - nodes.len(), slugs.len() - offset);
            let found = self.nodes(&catalog, &slugs[offset..offset + n], RESERVE * 2)?;
            if found.is_empty() {
                break;
            }
            for found in found {
                if let Some((summary, frontmatter)) = found
                    && summary.matches(&swarm_filter)
                {
                    let node = json!({"id": summary.reference["id"], "ref": summary.reference,
                        "title": frontmatter["title"], "type": frontmatter["type"],
                        "frontmatter": frontmatter});
                    if !budget.admit(&node, nodes.is_empty()) {
                        break 'page;
                    }
                    members.push(slugs[offset].clone());
                    nodes.push(node);
                }
                offset += 1;
                examined += 1;
                if nodes.len() >= limit {
                    break;
                }
            }
        }
        let ids: BTreeSet<&str> = nodes.iter().filter_map(|n| n["id"].as_str()).collect();
        let edges = self.member_edges(&catalog, &members)?;
        let mut outgoing: Vec<&Value> = edges
            .iter()
            .filter(|e| e["from"].as_str().is_some_and(|id| ids.contains(id)))
            .collect();
        // One order for both sources: by source, target, relationship, weight.
        outgoing.sort_by_key(|e| encoded(e));
        outgoing.dedup();
        let next = if offset < slugs.len() {
            self.cursors
                .token(json!({"key": key, "snapshot": catalog.snapshot, "offset": offset}))
                .into()
        } else {
            Value::Null
        };
        Ok(
            json!({"nodes": nodes, "edges": &outgoing[..outgoing.len().min(MAX_EDGES)],
            "next": next, "edges_truncated": outgoing.len() > MAX_EDGES}),
        )
    }

    pub fn write(&mut self, args: &Value) -> Result<Value, Refusal> {
        let mut signed = args.get("signed_record").cloned().unwrap_or(Value::Null);
        if !truthy(&signed) && self.fixture {
            signed = "disposable unsigned conformance fixture".into();
        }
        let Some(signed) = signed.as_str().filter(|s| !s.is_empty()).map(str::to_owned) else {
            return Err(Refusal::new(
                "signed_writer_unavailable",
                "write requires a host-admitted signed_record; use the host knowledge writer",
            ));
        };
        let mut requested = required(args, "frontmatter")?
            .as_object()
            .ok_or_else(|| invalid("frontmatter must be an object"))?
            .clone();
        // Source timestamps are derived on read, including when frontmatter
        // from a prior fetch is submitted to write a new version.
        requested.remove("created");
        requested.remove("updated");
        let body = required(args, "body")?;
        let mut fm = requested.clone();
        if !body.is_string()
            || !fm.get("title").is_some_and(truthy)
            || !fm.get("type").is_some_and(truthy)
        {
            return Err(Refusal::new(
                "invalid_record",
                "title, type and Markdown body are required",
            ));
        }
        let body = body.as_str().unwrap_or("").to_owned();
        let reference = args.get("ref").filter(|r| truthy(r));
        let mut create_workspace = false;
        let mut current_native = Value::Null;
        let slug;
        let generation: Value;
        if let Some(reference) = reference {
            if !args.get("path").unwrap_or(&Value::Null).is_null() {
                return Err(Refusal::new(
                    "invalid_write",
                    "updates use ref with no path",
                ));
            }
            let old = self.check_ref(reference)?;
            if args.get("etag").unwrap_or(&Value::Null) != &old["etag"] {
                return Err(Refusal::new(
                    "etag_mismatch",
                    "update requires the current source etag",
                ));
            }
            slug = old["slug"].as_str().unwrap_or("").to_owned();
            let id = fm.get("id").unwrap_or(&old["id"]);
            if id != &old["id"] && id != &old["external_id"] {
                return Err(Refusal::new(
                    "immutable_id",
                    "record identity cannot change",
                ));
            }
            if old["gitkb"]["source"]["kind"] == "committed" {
                // Native CAS binds the absent workspace generation to the
                // current committed revision. Materialize+write in one native
                // transaction, rather than checkout/read/write CLI sequences.
                generation = old["gitkb"]["workspace_generation"].clone();
                create_workspace = true;
            } else {
                generation = old["etag"].clone();
            }
            fm.insert("id".into(), old["external_id"].clone());
            current_native = old["gitkb"]["native_status"].clone();
        } else {
            let path = args
                .get("path")
                .and_then(Value::as_str)
                .filter(|p| p.ends_with(".md"))
                .ok_or_else(|| {
                    Refusal::new("path_required", "create requires a relative .md path")
                })?;
            slug = slug_path(&path.into())?;
            if self.catalog(&[])?.rows.contains_key(&slug) {
                return Err(Refusal::new(
                    "path_exists",
                    "a GitKB document already occupies this slug",
                ));
            }
            generation = Value::Null;
            // GitKB 1.0 assigns no id before commit, so a new record carries
            // its own: the caller's, else a fresh one. Commit may replace it.
            let id = match fm.get("id").filter(|v| truthy(v)) {
                Some(id) => native(string(id, "frontmatter.id")?)?,
                None => crate::native::fresh_native(),
            };
            fm.insert("id".into(), id.into());
        }
        if fm.get("slug").is_some_and(|s| s != slug.as_str()) {
            return Err(Refusal::new(
                "slug_mismatch",
                "frontmatter.slug must match the addressed path",
            ));
        }
        fm.insert("slug".into(), slug.clone().into());
        // Only GitKB's native status is stored, mapped through the one table.
        fm.remove("bboxy_status");
        fm.remove("bboxy_signed_record");
        if fm["type"] == "task" {
            let status = fm.get("status").cloned().unwrap_or_else(|| "open".into());
            let native_status = status
                .as_str()
                .and_then(portable_to_native)
                .ok_or_else(|| {
                    Refusal::new(
                        "unmappable_status",
                        format!(
                            "task status {status} is not a host task state ({})",
                            TASK_STATUS
                                .iter()
                                .map(|(host, _)| *host)
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    )
                })?;
            // A native status outside the table reads as open; an update that
            // keeps it open keeps the document's raw value.
            let kept = current_native
                .as_str()
                .filter(|raw| native_to_portable(raw).is_none() && status == "open");
            fm.insert("status".into(), kept.unwrap_or(native_status).into());
        }
        // Flow-style JSON values are YAML 1.2. Plain top-level keys also let
        // GitKB's exact ID/slug guard see the supplied identity before parsing.
        let header: Vec<String> = fm
            .iter()
            .map(|(k, v)| format!("{}: {}", yaml_key(k), spaced_json(v)))
            .collect();
        let raw = format!("---\n{}\n---\n{body}", header.join("\n"));
        let origin = format!("bboxy-{}", random_hex(12));
        let mut cli = vec![
            "workspace",
            "write",
            &slug,
            "--stdin",
            "--origin-id",
            &origin,
        ];
        let generation_text = generation.as_str().unwrap_or("").to_owned();
        if truthy(&generation) {
            cli.extend(["--if-generation", &generation_text]);
        } else {
            cli.push("--create-if-missing");
        }
        if create_workspace {
            cli.push("--create-if-missing");
        }
        cli.push("--json");
        self.cli_stdin(&cli, &raw)?;
        self.forget(&slug);
        let mut record = self.read(&slug.clone().into(), Some("workspace"))?;
        // The proof stays out of the document: it is kept for exactly this
        // version in the plugin data dir, where fetch finds it.
        let (id, version) = (
            record["external_id"].as_str().unwrap_or(""),
            record["digest"].as_str().unwrap_or(""),
        );
        store_signed(&self.backend.cwd, id, version, &signed)?;
        record["signed_record"] = signed.clone().into();
        record["relationships"] = self.relationships(&slug)?;
        self.derive_timestamps(&mut record)?;
        let lossy = record["body"] != body
            || requested
                .iter()
                .any(|(k, v)| record["frontmatter"].get(k) != Some(v));
        Ok(json!({"record": record, "lossy": lossy, "signed_record": signed}))
    }

    /// A fetched record: confined resources plus GitKB's resolved
    /// relationships, as `git-kb show <slug> --json` reports them.
    pub fn fetch(&mut self, record: Value) -> Result<Value, Refusal> {
        let slug = record["slug"].as_str().unwrap_or("").to_owned();
        let mut record = self.resources(record)?;
        record["relationships"] = self.relationships(&slug)?;
        self.derive_timestamps(&mut record)?;
        Ok(record)
    }

    /// Expose GitKB's source timestamps as portable frontmatter. A checkout
    /// of a committed document keeps its original creation time and uses the
    /// workspace file's modification time for the latest version.
    fn derive_timestamps(&mut self, record: &mut Value) -> Result<(), Refusal> {
        if record["gitkb"]["source"]["kind"] == "workspace"
            && !record["gitkb"]["committed_revision"].is_null()
        {
            let slug = record["slug"].as_str().unwrap_or_default().to_owned();
            let committed = self.cli(&[
                "show",
                "--source",
                "committed",
                "--raw-content",
                "--json",
                "--",
                &slug,
            ])?;
            if committed["exists"] == true
                && committed["document"]["id"] == record["external_id"]
                && committed["document"]["created_at"].is_string()
            {
                record["gitkb"]["created_at"] = committed["document"]["created_at"].clone();
            }
        }
        for (field, native) in [("created", "created_at"), ("updated", "modified_at")] {
            let timestamp = record["gitkb"][native].clone();
            if timestamp.as_str().is_some_and(|value| !value.is_empty()) {
                record["frontmatter"][field] = timestamp;
            } else if let Some(frontmatter) = record["frontmatter"].as_object_mut() {
                frontmatter.remove(field);
            }
        }
        Ok(())
    }

    /// `references`, `depends_on`, `blocks` and `parent` exactly as
    /// `git-kb show <slug> --json` reports them. They can differ from the
    /// frontmatter's source YAML: GitKB drops a `parent` whose target does
    /// not exist (the `tasks/harmony-2119` case), and resolves `references`
    /// from the committed body.
    fn relationships(&mut self, slug: &str) -> Result<Value, Refusal> {
        let shown = self.cli(&["show", "--json", "--", slug])?;
        let doc = shown["documents"]
            .as_array()
            .and_then(|docs| docs.iter().find(|doc| doc["slug"] == slug))
            .ok_or_else(|| Refusal::new("not_found", "GitKB show returned no document"))?;
        Ok(
            json!({"references": doc["references"], "depends_on": doc["depends_on"],
            "blocks": doc["blocks"], "parent": doc["parent"]}),
        )
    }

    /// Discover naming policy for this exact bound repository, not shell cwd.
    pub fn task_conventions(&mut self, args: &Value) -> Result<Value, Refusal> {
        if args.as_object().is_none_or(|args| !args.is_empty()) {
            return Err(invalid("task_conventions takes no arguments"));
        }
        let authority = self.backend.task_slug_authority(&self.ctx)?;
        Ok(json!({
            "source": {"repository": self.root_text, "path": ".kb/config.toml", "key": "slug_authority"},
            "slug_authority_toml": authority,
            "references": {
                "numbered": "#N",
                "full_slug": "<configured prefix>-<N>",
                "guidance": "Use #N with knowledge_fetch/task tools, or the exact returned full slug/ref. Bare numbers are not slugs. A native frontmatter number takes precedence over a slug suffix; ambiguities require an explicit full slug or ID. The built-in bboxy KB also supports #N, independently of its descriptive task filenames."
            },
            "creation": {
                "tool": "plugin_tool_gitkb_create_next",
                "guidance": "Read prefix from slug_authority.families in the native TOML above, then pass that exact prefix as family with a title. GitKB allocates the number. If several task families exist, select explicitly; if none is configured, supply an explicitly chosen family. Never guess from the repository name, calculate max+1, or hardcode Harmony for other roots. Preserve returned slug, authority and sync_required."
            }
        }))
    }

    /// Create the next numbered task of `family` with `title` through
    /// `git-kb create task --next`, returning the CLI's `slug`, `authority`
    /// and `sync_required` unchanged plus the new record's reference.
    pub fn create_next(&mut self, args: &Value) -> Result<Value, Refusal> {
        let family = slug_path(required(args, "family")?)?;
        let title = string(required(args, "title")?, "title")?;
        if title.trim().is_empty() || title.chars().count() > 4096 {
            return Err(invalid(
                "title must be a nonempty string of at most 4096 characters",
            ));
        }
        let (family_flag, title_flag) = (format!("--next={family}"), format!("--title={title}"));
        let created = self.cli(&["create", "task", &family_flag, &title_flag, "--json"])?;
        let slug = created["slug"]
            .as_str()
            .ok_or_else(|| Refusal::new("backend_protocol_error", "GitKB create returned no slug"))?
            .to_owned();
        let record = self.read(&slug.into(), None)?;
        Ok(
            json!({"slug": created["slug"], "authority": created["authority"],
            "sync_required": created.get("sync_required").cloned().unwrap_or(Value::Null),
            "ref": reference(&record)}),
        )
    }

    /// Read-only remote sync health for one pathspec: `git-kb sync status
    /// <remote> <pathspec> --json`, with its JSON and exit code. The remote is
    /// one the KB configures: the only one, or the one named. It never pushes,
    /// pulls or repairs.
    pub fn sync_status(&mut self, args: &Value) -> Result<Value, Refusal> {
        let pathspec = string(required(args, "pathspec")?, "pathspec")?.to_owned();
        if pathspec.is_empty() || pathspec.starts_with('-') || pathspec.chars().count() > 4096 {
            return Err(invalid(
                "pathspec must be a bounded string that is not a flag",
            ));
        }
        let listed = self.cli(&["remote", "list", "--json"])?;
        let remotes: Vec<String> = listed
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| r["name"].as_str().map(str::to_owned))
            .collect();
        let remote = match args.get("remote").filter(|r| !r.is_null()) {
            Some(named) => {
                let named = string(named, "remote")?;
                remotes
                    .iter()
                    .find(|r| *r == named)
                    .cloned()
                    .ok_or_else(|| {
                        Refusal::new("unknown_remote", "name a remote this KB configures")
                            .with("remotes", json!(remotes))
                    })?
            }
            None => match remotes.as_slice() {
                [] => {
                    return Err(Refusal::new(
                        "remote_unconfigured",
                        "this KB configures no sync remote",
                    ));
                }
                [only] => only.clone(),
                _ => {
                    return Err(Refusal::new(
                        "remote_required",
                        "this KB configures several remotes; name one",
                    )
                    .with("remotes", json!(remotes)));
                }
            },
        };
        let command = [
            "sync",
            "status",
            remote.as_str(),
            pathspec.as_str(),
            "--json",
        ];
        let (exit, status) = self.backend.cli_report(&self.ctx, &command)?;
        Ok(
            json!({"remote": remote, "pathspec": pathspec, "command": command,
            "exit": exit, "status": status}),
        )
    }

    pub fn changes(&mut self, args: &Value) -> Result<Value, Refusal> {
        let catalog = self.catalog(&[])?;
        let manifest: Map<String, Value> = catalog
            .rows
            .iter()
            .map(|(slug, row)| {
                (
                    slug.clone(),
                    json!({"id": row["id"], "state": digest(&encoded(row))}),
                )
            })
            .collect();
        let cursor = string(required(args, "cursor")?, "cursor")?;
        let (_, limit, _) = self.position(
            &json!({"limit": args.get("limit").cloned().unwrap_or(Value::Null)}),
            "",
            "",
        )?;
        let baseline = || json!({"rows": manifest, "snapshot": catalog.snapshot, "changes": true});
        if cursor.is_empty() || cursor == "0" {
            let token = self.cursors.token(baseline());
            return Ok(json!({"changed": [], "next": token}));
        }
        let old = self
            .cursors
            .get(cursor)
            .filter(|old| old["changes"] == true)
            .cloned()
            .ok_or_else(|| {
                Refusal::new(
                    "stale_cursor",
                    "unknown change cursor; start a new baseline with cursor 0",
                )
            })?;
        let empty = Map::new();
        let old_rows = old["rows"].as_object().unwrap_or(&empty);
        let pending: Vec<String> = if let Some(pending) = old["pending"].as_array() {
            if old["snapshot"] != catalog.snapshot.as_str() {
                return Err(Refusal::new(
                    "stale_cursor",
                    "source changed while paging changes; resync the root",
                ));
            }
            pending
                .iter()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        } else {
            manifest
                .keys()
                .chain(old_rows.keys())
                .filter(|s| manifest.get(*s) != old_rows.get(*s))
                .cloned()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        };
        let tombstone = |slug: &str| -> Result<Value, Refusal> {
            let id = old_rows
                .get(slug)
                .or_else(|| manifest.get(slug))
                .and_then(|r| r["id"].as_str())
                .unwrap_or("");
            Ok(json!({"id": portable(id)?, "external_id": id, "slug": slug,
                "path": format!("{slug}.md"), "number": number(None, slug)?,
                "digest": digest(&format!("deleted:{id}"))}))
        };
        let mut changed = Vec::new();
        let mut processed = 0;
        while processed < pending.len() && changed.len() < limit {
            if processed > 0 && self.ctx.remaining() < RESERVE {
                break;
            }
            let n = self.chunk(limit - changed.len(), pending.len() - processed);
            let chunk = &pending[processed..processed + n];
            let live: Vec<String> = chunk
                .iter()
                .filter(|s| catalog.rows.contains_key(*s))
                .cloned()
                .collect();
            let summaries = self.summaries(&catalog, &live)?;
            let mut ready = summaries.into_iter();
            for slug in chunk {
                if catalog.rows.contains_key(slug) {
                    let Some(summary) = ready.next() else {
                        break;
                    };
                    changed.push(match summary {
                        Some(summary) => summary.reference,
                        None => tombstone(slug)?,
                    });
                } else {
                    changed.push(tombstone(slug)?);
                }
                processed += 1;
            }
        }
        let mut following = baseline();
        if processed < pending.len() {
            following["pending"] = json!(pending[processed..]);
            following["rows"] = old["rows"].clone();
        }
        Ok(json!({"changed": changed, "next": self.cursors.token(following)}))
    }

    pub fn commit(&mut self, args: &Value) -> Result<Value, Refusal> {
        let refs = args
            .get("refs")
            .and_then(Value::as_array)
            .filter(|r| (1..=32).contains(&r.len()))
            .ok_or_else(|| {
                Refusal::new(
                    "invalid_commit",
                    "commit requires from 1 through 32 explicit references",
                )
            })?
            .clone();
        let message = args
            .get("message")
            .and_then(Value::as_str)
            .filter(|m| !m.trim().is_empty() && m.chars().count() <= 4096)
            .ok_or_else(|| {
                Refusal::new(
                    "invalid_commit",
                    "commit requires a nonempty message of at most 4096 characters",
                )
            })?
            .to_owned();
        let mut slugs = Vec::new();
        for reference in &refs {
            let record = self.check_ref(reference)?;
            slugs.push(record["slug"].as_str().unwrap_or("").to_owned());
        }
        if slugs.iter().collect::<BTreeSet<_>>().len() != slugs.len() {
            return Err(Refusal::new(
                "invalid_commit",
                "duplicate document references",
            ));
        }
        let mut cli = vec!["commit", "--json", "-m", &message, "--"];
        cli.extend(slugs.iter().map(String::as_str));
        let result = self.cli(&cli)?;
        if result["changes"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|c| !slugs.iter().any(|s| c["slug"] == s.as_str()))
        {
            return Err(Refusal::new(
                "unexpected_commit_scope",
                "GitKB returned an unexpected document; inspect the native commit",
            ));
        }
        self.call_records.clear();
        for slug in &slugs {
            self.forget(slug);
        }
        Ok(json!({"commit": result["commit_id"], "committed": refs}))
    }
}

fn search_item(summary: &Summary, hit: Option<&Value>) -> Value {
    let snippet = hit
        .and_then(|h| h.get("snippet"))
        .cloned()
        .unwrap_or_else(|| summary.snippet.clone().into());
    let score = hit.and_then(|h| h["score"].as_f64()).unwrap_or(1.0);
    json!({"ref": summary.reference, "title": summary.title, "type": summary.kind,
        "number": summary.reference["number"], "snippet": snippet, "score": score})
}
