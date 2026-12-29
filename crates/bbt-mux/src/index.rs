// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Repository-local Markdown mirror and weighted graph projections.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use ed25519_dalek::{Signer, SigningKey};
use petgraph::graph::{DiGraph, NodeIndex};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ulid::Ulid;

use crate::store::{Result, Store, digest, events::Draft, invalid, sqlite::SqliteStore};

const MAX_DOCUMENT: u64 = 2 * 1024 * 1024;
pub(crate) const RESCAN_INTERVAL: Duration = Duration::from_secs(5);

pub mod migration;

#[derive(Debug)]
pub(crate) struct IndexBusy;
impl std::fmt::Display for IndexBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("index_busy: root publication is occupied; retry without waiting")
    }
}
impl std::error::Error for IndexBusy {}

/// Confined to one number; never a reason to disable the whole knowledge root.
#[derive(Debug)]
pub(crate) struct NumberConflict {
    number: u64,
    paths: Vec<String>,
}
impl std::fmt::Display for NumberConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "duplicate record number {}: {}; reconciliation required",
            self.number,
            self.paths
                .iter()
                .take(8)
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}
impl std::error::Error for NumberConflict {}

/// A decision name refused before any intent, file or number is committed.
#[derive(Debug)]
pub(crate) struct DecisionFilenameRequired {
    expected: String,
}

impl std::fmt::Display for DecisionFilenameRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "decision filename required: {}; create with decisions/<slug>.md to let the Index assign its number",
            self.expected
        )
    }
}

impl std::error::Error for DecisionFilenameRequired {}

fn decision_birth_path(path: &str, number: u64) -> Result<String> {
    let path = Path::new(path);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let prefixed = stem
        .strip_prefix('d')
        .and_then(|rest| rest.split_once('-'))
        .filter(|(digits, _)| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()));
    let slug = prefixed.map_or(stem, |(_, slug)| slug);
    let expected = format!(
        "decisions/d{number}-{}.{}",
        if slug.is_empty() { "<slug>" } else { slug },
        if path.extension().is_some_and(|e| e == "den") {
            "den"
        } else {
            "md"
        }
    );
    if path.parent() != Some(Path::new("decisions"))
        || slug.is_empty()
        || prefixed.is_some_and(|(digits, _)| digits.parse::<u64>() != Ok(number))
    {
        return Err(Box::new(DecisionFilenameRequired { expected }));
    }
    Ok(expected)
}

/// A record is one Markdown or one Den file.
pub(crate) fn record_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "md" || extension == "den")
}
/// The path without its record extension: the name links and locators use.
pub(crate) fn record_key(path: &str) -> &str {
    path.strip_suffix(".md")
        .or_else(|| path.strip_suffix(".den"))
        .unwrap_or(path)
}
/// The same record in the other format, which may not exist beside it.
fn twin(path: &str) -> Option<String> {
    let (stem, extension) = path.rsplit_once('.')?;
    match extension {
        "md" => Some(format!("{stem}.den")),
        "den" => Some(format!("{stem}.md")),
        _ => None,
    }
}

fn record_number(metadata: &Value) -> Option<u64> {
    metadata
        .get("number")
        .and_then(Value::as_u64)
        .filter(|number| *number > 0)
}

/// Inode, size, mtime and ctime of an unchanged file. A write, rename or
/// in-place edit changes at least one, so a matching stamp needs no re-parse.
type Stamp = (u64, u64, u64, i64, i64, i64, i64);
fn file_stamp(metadata: &std::fs::Metadata) -> Stamp {
    use std::os::unix::fs::MetadataExt;
    (
        metadata.dev(),
        metadata.ino(),
        metadata.len(),
        metadata.mtime(),
        metadata.mtime_nsec(),
        metadata.ctime(),
        metadata.ctime_nsec(),
    )
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub to: String,
    pub relation: String,
    pub weight: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub id: String,
    pub path: String,
    pub metadata: Value,
    pub body: String,
    pub digest: String,
    pub error: Option<String>,
    pub links: Vec<Link>,
    /// SHA-256 of the YAML header exactly as written, without its top-level
    /// `provenance` block. A host built with `serde_json/preserve_order` signed
    /// that text in insertion order; re-serialising the parsed (sorted) map
    /// cannot reproduce it, so the verifier also accepts this digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written_header: Option<String>,
}

/// The header text a signer hashed: every line but the top-level
/// `provenance:` block, which the host appends after signing.
fn written_header(front: &str) -> String {
    let mut kept = String::with_capacity(front.len());
    let mut skipping = false;
    for line in front.split_inclusive('\n') {
        if line.starts_with("provenance:") {
            skipping = true;
            continue;
        }
        if skipping && (line.starts_with(' ') || line.starts_with('-')) {
            continue;
        }
        skipping = false;
        kept.push_str(line);
    }
    digest(kept.as_bytes())
}

pub fn wikilinks(text: &str) -> Vec<Link> {
    let mut result = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find("]]") else { break };
        let label = &rest[..end];
        let target = label
            .split_once('|')
            .map_or(label, |(target, _)| {
                target.strip_suffix('\\').unwrap_or(target)
            })
            .trim();
        rest = &rest[end + 2..];
        if target.is_empty() {
            continue;
        }
        let (mut relation, mut weight) = ("ref".to_string(), 1.);
        if let Some(annotation) = rest.strip_prefix('{').and_then(|s| s.split_once('}')) {
            let (rel, w) = annotation.0.split_once(':').unwrap_or((annotation.0, "1"));
            if !rel.is_empty()
                && let Ok(value) = w.parse::<f64>()
                && value.is_finite()
                && value > 0.
            {
                relation = rel.to_string();
                weight = value;
            }
            rest = annotation.1;
        }
        result.push(Link {
            to: target.to_string(),
            relation,
            weight,
        });
    }
    result
}

/// Each record file's stamp and number; `None` for an unstamped record.
type NumberCache = BTreeMap<PathBuf, (Stamp, Option<u64>)>;
/// The parse error of a record that reads cleanly but was never numbered.
const MISSING_NUMBER: &str = "frontmatter number must be a positive integer";
/// A Den record the host has not stamped yet (an author's new `.den` file):
/// it reads cleanly and has no `number` at all. It holds no number, and its
/// first write gives it one. A Markdown record without a number still blocks
/// writes: it is legacy data to repair, not a new record.
fn unstamped(doc: &Document) -> bool {
    crate::knowledge::den::is_path(&doc.path)
        && doc.error.as_deref() == Some(MISSING_NUMBER)
        && doc.metadata.get("number").is_none()
}

impl Document {
    pub fn parse(path: &str, text: &str) -> Self {
        use sha2::{Digest, Sha256};
        let hash = Sha256::digest(path.as_bytes());
        let fallback = Ulid::from_bytes(hash[..16].try_into().unwrap()).to_string();
        let mut doc = Self {
            id: fallback,
            path: path.into(),
            metadata: json!({}),
            body: text.into(),
            digest: digest(text.as_bytes()),
            error: None,
            links: Vec::new(),
            written_header: None,
        };
        let source = text.strip_prefix('\u{feff}').unwrap_or(text);
        if crate::knowledge::den::is_path(path) {
            match crate::knowledge::den::parse(source) {
                Ok((metadata, body)) => {
                    doc.metadata = metadata;
                    doc.body = body;
                }
                Err(error) => doc.error = Some(format!("unsound Den: {error}")),
            }
        } else if let Some(after) = source
            .strip_prefix("---\n")
            .or_else(|| source.strip_prefix("---\r\n"))
        {
            let mut offset = 0;
            let closing = after.split_inclusive('\n').find_map(|line| {
                let start = offset;
                offset += line.len();
                matches!(line.trim_end_matches(['\r', '\n']), "---" | "...")
                    .then_some((start, offset))
            });
            if let Some((end, body_start)) = closing {
                let (front, body) = (&after[..end], &after[body_start..]);
                match serde_yaml::from_str::<Value>(front) {
                    Ok(value) if value.is_object() => {
                        doc.metadata = value;
                        doc.body = body.into();
                        doc.written_header = Some(written_header(front));
                    }
                    Ok(_) => doc.error = Some("frontmatter must be a mapping".into()),
                    Err(error) => doc.error = Some(format!("broken frontmatter: {error}")),
                }
            } else {
                doc.error = Some("frontmatter has no closing delimiter".into());
            }
        }
        if let Some(id) = doc.metadata.get("id").and_then(Value::as_str) {
            if id.parse::<Ulid>().is_ok() {
                doc.id = id.into();
            } else {
                doc.error = Some("frontmatter id is not a ULID".into());
            }
        }
        if doc.error.is_none() && record_number(&doc.metadata).is_none() {
            doc.error = Some(MISSING_NUMBER.into());
        }
        doc.links = wikilinks(text);
        if let Some(links) = doc.metadata.get("links").and_then(Value::as_array) {
            for link in links {
                if let Some(to) = link.get("to").and_then(Value::as_str) {
                    let target = wikilinks(to)
                        .first()
                        .map(|l| l.to.clone())
                        .unwrap_or_else(|| to.into());
                    doc.links.push(Link {
                        to: target,
                        relation: link
                            .get("rel")
                            .and_then(Value::as_str)
                            .unwrap_or("ref")
                            .into(),
                        weight: link
                            .get("weight")
                            .and_then(Value::as_f64)
                            .filter(|w| w.is_finite() && *w > 0.)
                            .unwrap_or(1.),
                    });
                }
            }
        }
        for (field, rel) in [
            ("parent", "parent"),
            ("depends_on", "depends"),
            ("children", "child"),
            ("assignee", "assignee"),
            ("delegated_by", "delegated_by"),
            ("produced_by", "produced_by"),
            ("for", "for"),
            ("derived_from", "derived_from"),
            ("created_by", "wasAttributedTo"),
            ("updated_by", "wasAttributedTo"),
        ] {
            let Some(value) = doc.metadata.get(field) else {
                continue;
            };
            let values: Vec<&Value> = value
                .as_array()
                .map(|a| a.iter().collect())
                .unwrap_or_else(|| vec![value]);
            for value in values {
                if let Some(to) = value.as_str() {
                    doc.links.push(Link {
                        to: to.into(),
                        relation: rel.into(),
                        weight: if rel == "parent" { 3. } else { 2. },
                    });
                }
            }
        }
        let mut seen = BTreeSet::new();
        doc.links.retain(|link| {
            seen.insert((
                link.to.clone(),
                link.relation.clone(),
                link.weight.to_bits(),
            ))
        });
        doc
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GraphKind {
    Markdown,
    Task,
    Execution,
    Artifact,
    Provenance,
}

#[derive(Clone)]
pub struct Index {
    root: PathBuf,
    store: SqliteStore,
    activity: crate::store::events::EventLog,
    activity_sink: Option<(crate::bus::BusHandle, tokio::runtime::Handle, String)>,
    writer: Option<Arc<crate::provenance::projection::WriterLease>>,
    issued_by: Option<String>,
    // Shared copy-on-write: cloning an Index for a scan or provenance step is
    // cheap, and only the first mutation of a clone copies the map.
    pub documents: Arc<BTreeMap<String, Document>>,
    pub graphs: Arc<BTreeMap<GraphKind, DiGraph<String, Link>>>,
    // A reopened index cold-reconciles its root. Persisted documents alone do
    // not prove that an on-disk file still has the same contents.
    file_states: BTreeMap<String, Stamp>,
    last_event_ms: Arc<AtomicU64>,
    last_rescan: Option<(Instant, u64)>,
    // Shared by clones of this root; each entry is checked against a fresh stat.
    numbers: Arc<Mutex<NumberCache>>,
    #[cfg(test)]
    pub(crate) document_reads: usize,
    #[cfg(test)]
    pub(crate) rescan_disabled: bool,
}

/// Temporarily lend the claim to nested artifact/document projection calls.
/// Restores the prior claim on every exit, including unwinding.
pub(crate) struct ProjectionScope<'a> {
    index: &'a mut Index,
    previous: Option<Arc<crate::provenance::projection::WriterLease>>,
}
impl std::ops::Deref for ProjectionScope<'_> {
    type Target = Index;
    fn deref(&self) -> &Index {
        self.index
    }
}
impl std::ops::DerefMut for ProjectionScope<'_> {
    fn deref_mut(&mut self) -> &mut Index {
        self.index
    }
}
impl Drop for ProjectionScope<'_> {
    fn drop(&mut self) {
        self.index.writer = self.previous.take();
    }
}

/// A checked write expects either these exact source bytes or a new path.
pub(crate) struct Update {
    pub path: String,
    pub metadata: Value,
    pub body: String,
    pub expected: Option<String>,
}

impl Index {
    /// Called only with attribution derived by the admitted identity provider.
    pub(crate) fn set_issued_by(&mut self, issued_by: Option<String>) {
        self.issued_by = issued_by;
    }
    /// The bundled knowledge provider's data directory is this existing root.
    pub(crate) fn knowledge_root(&self) -> &Path {
        &self.root
    }

    pub fn open(root: &Path, store: SqliteStore) -> Result<Self> {
        bbt_rt::assert_not_ui_thread();
        std::fs::create_dir_all(root)?;
        // Shared intent (specs, decisions, tasks, skills) is committed. What only
        // this machine indexes stays out of the host repository: the activity log,
        // artifact records, installed plugins and notices, reports and run evidence.
        const GITIGNORE: &[u8] =
            b"log/\nartifacts/\nplugins/\nplugin-notices/\nreports/\nruns/\n";
        let gitignore = root.join(".gitignore");
        // Keep project rules in a shared Den clone. Never follow a link out of it.
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut rules = std::fs::OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(gitignore)?;
        if !rules.metadata()?.is_file() {
            return Err(invalid("Den .gitignore must be a regular file"));
        }
        let mut existing = Vec::new();
        (&rules).take(MAX_DOCUMENT + 1).read_to_end(&mut existing)?;
        if existing.len() as u64 > MAX_DOCUMENT {
            return Err(invalid("Den .gitignore exceeds the document limit"));
        }
        if !existing.ends_with(GITIGNORE) {
            if !existing.is_empty() && !existing.ends_with(b"\n") {
                rules.write_all(b"\n")?;
            }
            rules.write_all(GITIGNORE)?;
        }
        let mut index = Self {
            root: root.canonicalize()?,
            activity: crate::store::events::EventLog::open(
                store
                    .path
                    .parent()
                    .ok_or_else(|| invalid("index store has no object directory"))?,
            )?,
            activity_sink: None,
            writer: None,
            issued_by: None,
            store,
            documents: Arc::default(),
            graphs: Arc::default(),
            file_states: BTreeMap::new(),
            last_event_ms: Arc::default(),
            last_rescan: None,
            numbers: Arc::default(),
            #[cfg(test)]
            document_reads: 0,
            #[cfg(test)]
            rescan_disabled: false,
        };
        index.store.connection()?.execute_batch("CREATE TABLE IF NOT EXISTS document_outbox(seq INTEGER PRIMARY KEY AUTOINCREMENT,id TEXT NOT NULL UNIQUE,payload BLOB NOT NULL)")?;
        for (_, bytes) in index.store.list("doc/")? {
            let doc: Document = serde_json::from_slice(&bytes)?;
            Arc::make_mut(&mut index.documents).insert(doc.path.clone(), doc);
        }
        index.rebuild_graphs();
        Ok(index)
    }
    pub fn scan(&mut self) -> Result<Vec<Draft>> {
        self.scan_tree(&mut || {})
    }
    fn scan_tree(&mut self, rest: &mut impl FnMut()) -> Result<Vec<Draft>> {
        bbt_rt::assert_not_ui_thread();
        let mut paths = Vec::new();
        collect_in(&self.root, &self.root, &mut paths, rest)?;
        let events = self.reconcile_files(paths, None, rest)?;
        self.last_rescan = Some((Instant::now(), bbt_rt::error_journal::now_ms()));
        Ok(events)
    }
    pub(crate) fn start_watch(&self) -> Result<FileWatch> {
        FileWatch::start_observing(&self.root, self.last_event_ms.clone())
    }
    pub(crate) fn last_event_ms(&self) -> Option<u64> {
        let stamp = self.last_event_ms.load(Ordering::Acquire);
        (stamp != 0).then_some(stamp)
    }
    pub(crate) fn last_rescan_ms(&self) -> Option<u64> {
        self.last_rescan.map(|(_, stamp)| stamp)
    }
    pub(crate) fn rescan_due(&self, now: Instant) -> bool {
        #[cfg(test)]
        if self.rescan_disabled {
            return false;
        }
        self.last_rescan
            .is_some_and(|(at, _)| now.duration_since(at) >= RESCAN_INTERVAL)
    }
    /// Periodic metadata reconciliation shares the normal index and outbox.
    pub(crate) fn rescan(&mut self, hints: Option<ScanBatch>) -> Result<Vec<Draft>> {
        if let Some(ScanBatch::Paths(paths)) = hints {
            // Preserve the forced read of an explicitly observed change.
            for path in paths {
                self.file_states.remove(&path);
            }
        }
        const SLICE: Duration = Duration::from_millis(1);
        let mut started = Instant::now();
        self.scan_tree(&mut || {
            if started.elapsed() >= SLICE {
                std::thread::sleep(SLICE);
                started = Instant::now();
            }
        })
    }
    /// Re-read only the final filesystem state of dirty record paths. Unknown
    /// namespace changes fall back to the existing complete reconciliation.
    pub(crate) fn scan_paths(&mut self, dirty: &BTreeSet<String>) -> Result<Vec<Draft>> {
        bbt_rt::assert_not_ui_thread();
        let mut paths = Vec::new();
        for relative in dirty {
            let relative_path = Path::new(relative);
            if relative_path.as_os_str().is_empty()
                || relative_path
                    .components()
                    .any(|part| !matches!(part, Component::Normal(_)))
            {
                return self.scan();
            }
            let mut path = self.root.clone();
            let mut metadata = None;
            for component in relative_path.components() {
                path.push(component);
                match path.symlink_metadata() {
                    Ok(current) if current.file_type().is_symlink() => return self.scan(),
                    Ok(current) => metadata = Some(current),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        metadata = None;
                        break;
                    }
                    Err(error) => return Err(error.into()),
                }
            }
            if metadata.as_ref().is_some_and(|metadata| metadata.is_dir())
                || self
                    .documents
                    .range(format!("{relative}/")..)
                    .next()
                    .is_some_and(|(name, _)| name.starts_with(&format!("{relative}/")))
            {
                return self.scan();
            }
            if let Some(metadata) = metadata.filter(|metadata| {
                metadata.is_file()
                    && metadata.len() <= MAX_DOCUMENT
                    && record_file(relative_path)
            }) {
                paths.push((path, metadata));
            }
            // An observed change must be read even if size/mtime were restored.
            self.file_states.remove(relative);
        }
        self.reconcile_files(paths, Some(dirty), &mut || {})
    }
    fn reconcile_files(
        &mut self,
        paths: Vec<(PathBuf, std::fs::Metadata)>,
        scope: Option<&BTreeSet<String>>,
        rest: &mut impl FnMut(),
    ) -> Result<Vec<Draft>> {
        let mut seen = BTreeSet::new();
        let mut changed = false;
        let mut events = self.pending_events()?;
        for (path, metadata) in paths {
            rest();
            let relative = path.strip_prefix(&self.root)?.to_string_lossy().to_string();
            if generated_log_path(Path::new(&relative)) {
                continue;
            }
            let state = file_stamp(&metadata);
            if self.file_states.get(&relative) == Some(&state) {
                seen.insert(relative);
                continue;
            }
            #[cfg(test)]
            {
                self.document_reads += 1;
            }
            let mut bytes = Vec::new();
            std::fs::File::open(&path)?
                .take(MAX_DOCUMENT + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() as u64 > MAX_DOCUMENT {
                oversized(&path, bytes.len() as u64);
                continue;
            }
            seen.insert(relative.clone());
            let text = String::from_utf8(bytes)?;
            if self
                .documents
                .get(&relative)
                .is_some_and(|old| old.digest == digest(text.as_bytes()))
            {
                self.file_states.insert(relative, state);
                continue;
            }
            let doc = Document::parse(&relative, &text);
            let event_start = events.len();
            let kind = if self.documents.contains_key(&relative) {
                "modified"
            } else {
                "created"
            };
            let previous = self
                .documents
                .get(&relative)
                .map(|d| d.metadata["status"].clone())
                .unwrap_or(Value::Null);
            if matches!(doc.metadata["type"].as_str(), Some("task" | "epic" | "bug"))
                && doc.metadata["status"].is_string()
                && previous != doc.metadata["status"]
            {
                events.push(Draft::new(format!("task/{}/status",doc.id),"index",json!({"from":previous,"to":doc.metadata["status"],"path":relative,"swarm_id":doc.metadata["swarm_id"]})));
            }
            // Both files of one stem stay indexed; the collision is named, never resolved silently.
            if let Some(other) = twin(&relative).filter(|other| self.root.join(other).is_file()) {
                events.push(Draft::new(
                    format!("doc/path/{relative}/collision"),
                    "index",
                    json!({"path":relative,"other":other,"error":format!("record already exists as {other}")}),
                ));
            }
            let payload = json!({"path":relative,"digest":doc.digest,"frontmatter":doc.metadata,"error":doc.error});
            events.push(Draft::new(
                format!("doc/{}/{kind}", doc.id),
                "index",
                payload.clone(),
            ));
            events.push(Draft::new(
                format!("doc/path/{relative}/{kind}"),
                "index",
                payload,
            ));
            let mut db = self.store.connection()?;
            let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            tx.execute(
                "INSERT INTO kv VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                rusqlite::params![format!("doc/{relative}"), serde_json::to_vec(&doc)?],
            )?;
            for event in &events[event_start..] {
                tx.execute(
                    "INSERT INTO document_outbox(id,payload) VALUES(?1,?2)",
                    rusqlite::params![event.id.to_string(), serde_json::to_vec(event)?],
                )?;
            }
            tx.commit()?;
            self.file_states.insert(relative.clone(), state);
            Arc::make_mut(&mut self.documents).insert(relative, doc);
            changed = true;
        }
        let removed: Vec<_> = match scope {
            Some(scope) => scope
                .iter()
                .filter(|path| self.documents.contains_key(*path) && !seen.contains(*path))
                .cloned()
                .collect(),
            None => self
                .documents
                .keys()
                .filter(|path| !seen.contains(*path))
                .cloned()
                .collect(),
        };
        for path in removed {
            rest();
            if let Some(doc) = Arc::make_mut(&mut self.documents).remove(&path) {
                let event_start = events.len();
                events.push(Draft::new(
                    format!("doc/{}/deleted", doc.id),
                    "index",
                    json!({"path":path,"digest":doc.digest}),
                ));
                events.push(Draft::new(
                    format!("doc/path/{path}/deleted"),
                    "index",
                    json!({"path":path}),
                ));
                let mut db = self.store.connection()?;
                let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                tx.execute("DELETE FROM kv WHERE key=?1", [format!("doc/{path}")])?;
                for event in &events[event_start..] {
                    tx.execute(
                        "INSERT INTO document_outbox(id,payload) VALUES(?1,?2)",
                        rusqlite::params![event.id.to_string(), serde_json::to_vec(event)?],
                    )?;
                }
                tx.commit()?;
                changed = true;
            }
        }
        if let Some(scope) = scope {
            for path in scope.iter().filter(|path| !seen.contains(*path)) {
                self.file_states.remove(path);
            }
        } else {
            self.file_states.retain(|path, _| seen.contains(path));
        }
        if changed {
            self.rebuild_graphs();
        }
        Ok(events)
    }
    pub(crate) fn outbox(&self) -> DocumentOutbox {
        DocumentOutbox(self.store.clone())
    }
    pub(crate) fn pending_events(&self) -> Result<Vec<Draft>> {
        self.outbox().page(usize::MAX)
    }
    /// Called only after the bus confirms append; retry uses the same event ID.
    pub fn acknowledge(&self, event: Ulid) -> Result<()> {
        self.outbox().acknowledge(event)
    }
    pub fn rebuild_graphs(&mut self) {
        self.graphs = Arc::new(
            [
                GraphKind::Markdown,
                GraphKind::Task,
                GraphKind::Execution,
                GraphKind::Artifact,
                GraphKind::Provenance,
            ]
            .into_iter()
            .map(|kind| (kind, DiGraph::new()))
            .collect(),
        );
        let mut aliases: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for doc in self.documents.values() {
            for alias in [
                doc.id.clone(),
                record_key(&doc.path).to_string(),
                Path::new(&doc.path)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string(),
            ] {
                aliases.entry(alias).or_default().push(doc.id.clone());
            }
            if let Some(number) = doc.metadata.get("number").and_then(Value::as_u64)
                && number > 0
            {
                aliases
                    .entry(format!("#{number}"))
                    .or_default()
                    .push(doc.id.clone());
            }
        }
        let mut nodes: BTreeMap<GraphKind, BTreeMap<String, NodeIndex>> = BTreeMap::new();
        for doc in self.documents.values() {
            for graph in Arc::make_mut(&mut self.graphs).values_mut() {
                graph.add_node(doc.id.clone());
            }
        }
        for (kind, graph) in self.graphs.iter() {
            nodes.insert(
                *kind,
                graph
                    .node_indices()
                    .map(|n| (graph[n].clone(), n))
                    .collect(),
            );
        }
        for doc in self.documents.values() {
            for link in &doc.links {
                let mut target = wikilinks(&link.to)
                    .first()
                    .map(|l| l.to.clone())
                    .unwrap_or_else(|| link.to.clone());
                if let Some(ids) = aliases.get(&target) {
                    let unique: BTreeSet<_> = ids.iter().collect();
                    if unique.len() == 1 {
                        target = ids[0].clone();
                    }
                }
                let mut kinds = vec![GraphKind::Markdown];
                match link.relation.as_str() {
                    "parent" | "child" | "depends" | "blocks" => kinds.push(GraphKind::Task),
                    "assignee" | "delegated_by" => kinds.push(GraphKind::Execution),
                    "produced_by" | "for" => kinds.push(GraphKind::Artifact),
                    "revision" | "evidence" | "derived_from" | "generated" | "used"
                    | "wasAttributedTo" => kinds.push(GraphKind::Provenance),
                    _ => (),
                }
                for kind in kinds {
                    let graph = Arc::make_mut(&mut self.graphs).get_mut(&kind).unwrap();
                    let map = nodes.get_mut(&kind).unwrap();
                    let from = map[&doc.id];
                    let to = *map
                        .entry(target.clone())
                        .or_insert_with(|| graph.add_node(target.clone()));
                    graph.add_edge(from, to, link.clone());
                }
            }
        }
    }
    /// Only mux-authored writes are stamped; watching an external edit does not
    /// attribute it to this signer. The caller supplies its actual seat leaf.
    pub fn write(
        &self,
        path: &str,
        metadata: Value,
        body: &str,
        seat: Ulid,
        key: &SigningKey,
    ) -> Result<()> {
        self.write_inner(
            Update {
                path: path.into(),
                metadata,
                body: body.into(),
                expected: None,
            },
            &crate::provenance::author::Author::seat(seat, None, key),
            false,
        )
        .map(|_| ())
    }
    /// Production activity has one append/sign/route owner; fixtures may append directly.
    pub(crate) fn route_activity(
        &mut self,
        bus: crate::bus::BusHandle,
        handle: tokio::runtime::Handle,
    ) {
        self.route_activity_to(bus, handle, "index".into());
    }
    pub(crate) fn route_activity_to(
        &mut self,
        bus: crate::bus::BusHandle,
        handle: tokio::runtime::Handle,
        stream: String,
    ) {
        self.activity_sink = Some((bus, handle, stream));
    }
    pub(crate) fn activity_stream(&self) -> &str {
        self.activity_sink
            .as_ref()
            .map_or("index", |(_, _, stream)| stream.as_str())
    }
    pub(crate) fn append_activity(
        &self,
        mut event: Draft,
        key: &SigningKey,
    ) -> Result<crate::store::events::Envelope> {
        use crate::store::Events;
        if event.issued_by.is_some() && event.issued_by != self.issued_by {
            return Err(invalid("test_account_label_mismatch: activity attribution"));
        }
        event.issued_by = self.issued_by.clone();
        if let Some((bus, handle, stream)) = &self.activity_sink {
            if stream == "index" {
                handle.block_on(bus.publish_activity(event, key.clone()))
            } else {
                handle.block_on(bus.publish_activity_scoped(stream.clone(), event, key.clone()))
            }
        } else {
            self.activity.append(event, key)
        }
    }
    pub(crate) fn try_projection_writer(
        &self,
    ) -> Result<Option<Arc<crate::provenance::projection::WriterLease>>> {
        if let Some(writer) = &self.writer {
            return Ok(Some(writer.clone()));
        }
        crate::provenance::projection::WriterLease::acquire(&self.root)
    }
    pub(crate) fn owned_projection(
        mut self,
        writer: Arc<crate::provenance::projection::WriterLease>,
    ) -> Result<Self> {
        if writer.root != self.root {
            return Err(invalid("projection lease belongs to another root"));
        }
        self.writer = Some(writer);
        Ok(self)
    }
    pub(crate) fn projection_scope(
        &mut self,
        writer: Arc<crate::provenance::projection::WriterLease>,
    ) -> Result<ProjectionScope<'_>> {
        if writer.root != self.root {
            return Err(invalid("projection lease belongs to another root"));
        }
        let previous = self.writer.replace(writer);
        Ok(ProjectionScope {
            index: self,
            previous,
        })
    }
    pub(crate) fn project_activity(&self) -> Result<crate::provenance::projection::Projection> {
        let _writer = self
            .try_projection_writer()?
            .ok_or_else(|| Box::new(IndexBusy) as crate::store::Error)?;
        crate::provenance::projection::step(&self.root, &self.store, &self.activity)
    }
    pub(crate) fn mirror(&self) -> SqliteStore {
        self.store.clone()
    }
    /// Already scanned Markdown authority; no additional file read per wake.
    pub(crate) fn task_states(&self) -> impl Iterator<Item = (Ulid, &str)> {
        self.documents.values().filter_map(|document| {
            if !matches!(
                document.metadata["type"].as_str(),
                Some("task" | "epic" | "bug")
            ) || document.error.is_some()
            {
                return None;
            }
            Some((
                document.id.parse().ok()?,
                document.metadata["status"].as_str()?,
            ))
        })
    }
    pub(crate) fn activity(&self) -> &crate::store::events::EventLog {
        &self.activity
    }
    /// Read current bounded bytes without trusting the watcher's cached copy.
    pub(crate) fn current(&self, path: &str) -> Result<Option<Document>> {
        bbt_rt::assert_not_ui_thread();
        use std::os::unix::fs::OpenOptionsExt;
        let destination = self.destination(path)?;
        let file = match std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(destination)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if !file.metadata()?.is_file() {
            return Err(invalid("document must be a regular file"));
        }
        let mut bytes = Vec::new();
        file.take(MAX_DOCUMENT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_DOCUMENT {
            return Err(invalid("document exceeds write bound"));
        }
        Ok(Some(Document::parse(path, &String::from_utf8(bytes)?)))
    }
    /// Numbers come from the current files, not the watcher's cached mirror.
    /// Keep every claimant. A collision occupies its number without poisoning
    /// unrelated lookups or guessing an available allocation below the maximum.
    /// Every file is stat-ed per call; only a file whose stamp changed is parsed.
    fn record_numbers(&self) -> Result<BTreeMap<u64, Vec<String>>> {
        let mut paths = Vec::new();
        collect(&self.root, &mut paths)?;
        let mut cache = self.numbers.lock().unwrap_or_else(|e| e.into_inner());
        // The hot path is a root of thousands of unchanged files on the
        // logic owner's thread: one stat each, no sort, no re-allocation of
        // the cache, and the relative path is derived only on a miss.
        let mut numbers: BTreeMap<u64, Vec<String>> = BTreeMap::new();
        let mut seen = std::collections::HashSet::with_capacity(paths.len());
        for (path, metadata) in paths {
            let stamp = file_stamp(&metadata);
            let number = match cache.get(&path) {
                Some((cached, number)) if *cached == stamp => *number,
                _ => {
                    let relative = path
                        .strip_prefix(&self.root)
                        .ok()
                        .and_then(Path::to_str)
                        .ok_or_else(|| invalid("record path is not relative UTF-8"))?;
                    let doc = self
                        .current(relative)?
                        .ok_or_else(|| invalid("record disappeared during number scan"))?;
                    let number = record_number(&doc.metadata);
                    if number.is_none() && !unstamped(&doc) {
                        return Err(invalid(format!(
                            "{relative}: invalid or missing record number"
                        )));
                    }
                    cache.insert(path.clone(), (stamp, number));
                    number
                }
            };
            let Some(number) = number else {
                seen.insert(path);
                continue;
            };
            let relative = path
                .strip_prefix(&self.root)
                .ok()
                .and_then(Path::to_str)
                .ok_or_else(|| invalid("record path is not relative UTF-8"))?;
            numbers.entry(number).or_default().push(relative.to_owned());
            seen.insert(path);
        }
        // Removed files leave the cache, so it never outgrows the root.
        cache.retain(|path, _| seen.contains(path));
        for paths in numbers.values_mut() {
            paths.sort();
        }
        Ok(numbers)
    }
    pub(crate) fn by_number(&self, number: u64) -> Result<Option<Document>> {
        let numbers = self.record_numbers()?;
        let Some(paths) = numbers.get(&number) else {
            return Ok(None);
        };
        if paths.len() != 1 {
            return Err(Box::new(NumberConflict {
                number,
                paths: paths.clone(),
            }));
        }
        let doc = self
            .current(&paths[0])?
            .ok_or_else(|| invalid("numbered record disappeared"))?;
        if record_number(&doc.metadata) != Some(number) {
            return Err(invalid("record number changed during lookup"));
        }
        Ok(Some(doc))
    }
    fn assign_number(&self, update: &mut Update, current: Option<&Document>) -> Result<()> {
        let map = update
            .metadata
            .as_object_mut()
            .ok_or_else(|| invalid("frontmatter must be a mapping"))?;
        let numbers = self.record_numbers()?;
        let number = if let Some(current) = current.filter(|current| !unstamped(current)) {
            let number = record_number(&current.metadata)
                .ok_or_else(|| invalid("existing record has no valid number; repair the record"))?;
            if let Some(paths) = numbers.get(&number).filter(|paths| paths.len() != 1) {
                return Err(Box::new(NumberConflict {
                    number,
                    paths: paths.clone(),
                }));
            }
            number
        } else {
            numbers
                .last_key_value()
                .map_or(0, |(number, _)| *number)
                .checked_add(1)
                .ok_or_else(|| invalid("record number exhausted"))?
        };
        if let Some(supplied) = map.get("number") {
            if supplied.as_u64() != Some(number) {
                return Err(invalid(if current.is_some() {
                    "existing record number is immutable".into()
                } else {
                    format!("new record number must be next free number {number}")
                }));
            }
        } else {
            map.insert("number".into(), json!(number));
        }
        Ok(())
    }
    /// Reject a detected editor conflict; creation never replaces an existing file.
    #[cfg(test)]
    pub(crate) fn apply(&self, update: Update, seat: Ulid, key: &SigningKey) -> Result<()> {
        self.apply_author(
            update,
            &crate::provenance::author::Author::seat(seat, None, key),
        )
    }
    pub(crate) fn apply_author(
        &self,
        update: Update,
        author: &crate::provenance::author::Author<'_>,
    ) -> Result<()> {
        self.apply_author_path(update, author).map(|_| ())
    }
    /// Return the path actually published after assigning a new record's number.
    pub(crate) fn apply_author_path(
        &self,
        mut update: Update,
        author: &crate::provenance::author::Author<'_>,
    ) -> Result<String> {
        if update.metadata["id"]
            .as_str()
            .and_then(|id| id.parse::<Ulid>().ok())
            .is_none()
            || update.metadata["type"].as_str().is_none_or(str::is_empty)
        {
            return Err(invalid("frontmatter requires id and type"));
        }
        let timestamp: String = self.store.connection()?.query_row(
            "SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')",
            [],
            |row| row.get(0),
        )?;
        update.metadata["updated"] = json!(timestamp);
        if update.expected.is_none() {
            update.metadata["created"] = json!(timestamp);
        }
        self.write_inner(update, author, true)
    }
    fn destination(&self, path: &str) -> Result<PathBuf> {
        let path = Path::new(path);
        if matches!(path.components().next(), Some(Component::Normal(name)) if name == "plugins" || name == "plugin-notices")
        {
            return Err(invalid(
                "reserved_knowledge_path: plugin packaging is not a knowledge record",
            ));
        }
        if path.is_absolute()
            || path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
            || !record_file(path)
        {
            return Err(invalid("write must be a relative Markdown or Den path"));
        }
        let mut destination = self.root.clone();
        for component in path.components() {
            destination.push(component);
            match destination.symlink_metadata() {
                Ok(metadata) if metadata.file_type().is_symlink() => {
                    return Err(invalid("symlink in document path"));
                }
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(error.into());
                }
                _ => (),
            }
        }
        Ok(destination)
    }
    fn unchanged(&self, update: &Update) -> Result<()> {
        let current = self.current(&update.path)?;
        if current.as_ref().map(|doc| doc.digest.as_str()) != update.expected.as_deref() {
            return Err(invalid("document changed before write"));
        }
        Ok(())
    }
    fn write_inner(
        &self,
        update: Update,
        author: &crate::provenance::author::Author<'_>,
        guarded: bool,
    ) -> Result<String> {
        bbt_rt::assert_not_ui_thread();
        if self.writer.is_none() {
            // The legacy synchronous API serializes its IO caller before
            // acquiring a projection claim. Owner-loop entry points instead
            // lend a preclaimed Index (Engine/knowledge_effects), and retain
            // the nonblocking number-lock path below.
            let number_lock = std::fs::File::open(&self.root)?;
            number_lock.lock()?;
            let writer = self
                .try_projection_writer()?
                .ok_or_else(|| Box::new(IndexBusy) as crate::store::Error)?;
            return self
                .clone()
                .owned_projection(writer)?
                .write_locked(update, author, guarded, None);
        }
        // One OS lock per store root spans the fresh scan, signature and
        // atomic publication. Closing this descriptor also releases it after
        // an error or process exit; no counter/reservation state is needed.
        let number_lock = std::fs::File::open(&self.root)?;
        number_lock
            .try_lock()
            .map_err(|_| Box::new(IndexBusy) as crate::store::Error)?;
        self.write_locked(update, author, guarded, None)
    }
    pub(crate) fn owns_projection(&self) -> bool {
        self.writer.is_some()
    }

    /// Lend the existing projection lease and take the short root lock for
    /// the authoritative CAS and signed content event.
    pub(crate) fn with_publication<T>(&self, publish: impl FnOnce() -> Result<T>) -> Result<T> {
        bbt_rt::assert_not_ui_thread();
        let _writer = self
            .writer
            .as_ref()
            .ok_or_else(|| Box::new(IndexBusy) as crate::store::Error)?;
        let number_lock = std::fs::File::open(&self.root)?;
        number_lock
            .try_lock()
            .map_err(|_| Box::new(IndexBusy) as crate::store::Error)?;
        publish()
    }

    // Inactive import staging uses a provisional number range; the importer
    // checks it again under the active root's short publication lock.
    fn write_locked(
        &self,
        mut update: Update,
        author: &crate::provenance::author::Author<'_>,
        guarded: bool,
        imported_number: Option<u64>,
    ) -> Result<String> {
        let key = author.key;
        self.destination(&update.path)?;
        if guarded {
            self.unchanged(&update)?;
        }
        let current = self.current(&update.path)?;
        // Enforce immutability at publication too: a create prepared before another
        // writer wins must never replace its report, even without an etag.
        let report_birth = update.metadata["type"] == "report";
        if report_birth
            || current
                .as_ref()
                .is_some_and(|d| d.metadata["type"] == "report")
        {
            if current.is_some() {
                return Err(invalid(
                    "report_append_only: create a correction with supersedes",
                ));
            }
            bbt_doc::reports::validate(&update.path, &update.metadata).map_err(invalid)?;
        }
        if let Some(number) = imported_number {
            update.metadata["number"] = json!(number);
        } else {
            self.assign_number(&mut update, current.as_ref())?;
        }
        let decision_birth =
            imported_number.is_none() && current.is_none() && update.metadata["type"] == "decision";
        if decision_birth {
            update.path = decision_birth_path(
                &update.path,
                record_number(&update.metadata).ok_or_else(|| invalid("record number missing"))?,
            )?;
            self.unchanged(&update)?;
        }
        let destination = self.destination(&update.path)?;
        // A record lives in one format. Refuse the second file at its birth.
        if let Some(other) = twin(&update.path)
            && !destination.exists()
            && self.destination(&other)?.exists()
        {
            return Err(invalid(format!("record already exists as {other}")));
        }
        // A Den record keeps its author's text: the write's body may be the
        // Den source itself, else the file being replaced is the previous text.
        let den = crate::knowledge::den::is_path(&update.path);
        let mut den_previous = None;
        if den {
            if crate::knowledge::den::opens_like_source(&update.body)
                && let Ok((_, prose)) = crate::knowledge::den::source(&update.body)
            {
                den_previous = Some(std::mem::replace(&mut update.body, prose));
            } else {
                den_previous = std::fs::read_to_string(&destination).ok();
            }
        }
        let metadata = &mut update.metadata;
        let body = &update.body;
        let path = Path::new(&update.path);
        let map = metadata
            .as_object_mut()
            .ok_or_else(|| invalid("frontmatter must be a mapping"))?;
        map.remove("provenance");
        map.entry("created_by").or_insert(json!(author.id));
        map.insert("updated_by".into(), json!(author.id));
        let mut authorship = author.public.clone();
        if let Some(label) = &self.issued_by {
            if map.get("issued_by").is_some_and(|value| {
                value.as_str() != Some(label)
                    && current
                        .as_ref()
                        .and_then(|doc| doc.metadata.get("issued_by"))
                        != Some(value)
            }) {
                return Err(invalid("test_account_label_mismatch: record attribution"));
            }
            // A fetched record may retain its previous run's label. Its new
            // signature always uses this receiver's verified account context.
            map.insert("issued_by".into(), json!(label));
            authorship["issued_by"] = json!(label);
        }
        map.insert("authorship".into(), authorship);
        if den {
            // Refuse a record Den cannot hold exactly before anything is signed.
            crate::knowledge::den::render(&update.path, metadata, body, den_previous.as_deref())
                .map_err(invalid)?;
        }
        // Metadata signatures stay sorted independently of retained event order.
        metadata.sort_all_objects();
        let front = serde_yaml::to_string(&metadata)?;
        let body_digest = digest(body.as_bytes());
        let front_digest = digest(front.as_bytes());
        let payload = format!("{front_digest}{body_digest}");
        let domain = b"bboxy/item/v1";
        let mut pae = format!("DSSEv1 {} ", domain.len()).into_bytes();
        pae.extend(domain);
        pae.extend(format!(" {} ", payload.len()).as_bytes());
        pae.extend(payload.as_bytes());
        metadata["provenance"] = json!({"digest":format!("sha256:{body_digest}"),"frontmatter_digest":format!("sha256:{front_digest}"),"signer":author.id,"sig":base64::engine::general_purpose::STANDARD.encode(key.sign(&pae).to_bytes())});
        let parent = destination.parent().ok_or_else(|| invalid("no parent"))?;
        std::fs::create_dir_all(parent)?;
        if !parent.canonicalize()?.starts_with(&self.root)
            || destination
                .symlink_metadata()
                .is_ok_and(|m| m.file_type().is_symlink())
        {
            return Err(invalid("write escapes index root"));
        }
        // The durable signed intent comes first; JSONL remains a projection.
        let mut intent = Draft::new(
            format!(
                "doc/{}/write_prepared",
                metadata["id"].as_str().unwrap_or("legacy")
            ),
            "mux/document",
            json!({"activity":"write","path":path,"body_digest":body_digest,"frontmatter_digest":front_digest,"agent":author.id,"used":metadata["derived_from"]}),
        );
        let artifact = crate::provenance::artifacts::summary(metadata);
        if let Some(artifact) = &artifact {
            intent.payload["artifact"] = artifact.clone();
        }
        intent.seat = author.seat;
        intent.generation = author.generation;
        let prepared = if imported_number.is_some() {
            // The batch's signed receipt binds every staged document hash. It
            // publishes with the documents; no inactive per-file intent leaks
            // into the live root's activity/projection cursor.
            metadata["provenance"]["log"] = json!(format!(
                ".bboxy/{}/receipt.json",
                path.parent()
                    .and_then(Path::to_str)
                    .ok_or_else(|| invalid("import path missing batch"))?
            ));
            None
        } else {
            let prepared = self.append_activity(intent, key)?;
            // The signed SQLite stream is the authority. Draft mutation audit
            // must not synchronously rebuild a historical JSONL view merely to
            // obtain a link; that derived view catches up on the IO worker.
            metadata["provenance"]["log"] = json!(format!(
                "bboxy://activity/{}/{}", self.activity_stream(), prepared.seq));
            metadata["provenance"]["event"] = json!({"id":prepared.event.id,
                "sequence":prepared.seq,"hash":prepared.hash()?});
            Some(prepared)
        };
        let document_id = metadata["id"].as_str().unwrap_or("legacy").to_owned();
        let temp = parent.join(format!(".{}.tmp", Ulid::new()));
        struct Temporary(PathBuf);
        impl Drop for Temporary {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        let _temporary = Temporary(temp.clone());
        let rendered = if den {
            crate::knowledge::den::render(&update.path, metadata, body, den_previous.as_deref())
                .map_err(invalid)?
        } else {
            format!("---\n{}---\n{body}", serde_yaml::to_string(metadata)?)
        };
        if rendered.len() as u64 > MAX_DOCUMENT {
            return Err(invalid("document exceeds write bound"));
        }
        file.write_all(rendered.as_bytes())?;
        file.sync_all()?;
        // This catches edits during preparation. External editors do not share
        // a lock, so their rename after this check remains a documented race.
        self.destination(&update.path)?;
        if guarded {
            self.unchanged(&update)?;
        }
        if (guarded || decision_birth || report_birth) && update.expected.is_none() {
            std::fs::hard_link(&temp, &destination)?;
        } else {
            std::fs::rename(&temp, &destination)?;
        }
        std::fs::File::open(parent)?.sync_all()?;
        if let Some(prepared) = prepared {
            let mut completed = Draft::new(
                format!("doc/{document_id}/written"),
                "mux/document",
                json!({"activity":"write_applied","prepared":prepared.event.id,"generated":[format!("sha256:{body_digest}")]}),
            );
            if let Some(artifact) = artifact {
                completed.payload["artifact"] = artifact;
            }
            completed.seat = author.seat;
            completed.generation = author.generation;
            self.append_activity(completed, key)?;
        }
        Ok(update.path)
    }
}

fn oversized(path: &Path, bytes: u64) {
    eprintln!(
        "IndexDocumentTooLarge: skipped {} ({bytes} bytes, limit {MAX_DOCUMENT})",
        path.display()
    );
}

fn collect(directory: &Path, paths: &mut Vec<(PathBuf, std::fs::Metadata)>) -> Result<()> {
    collect_in(directory, directory, paths, &mut || {})
}

fn collect_in(
    root: &Path,
    directory: &Path,
    paths: &mut Vec<(PathBuf, std::fs::Metadata)>,
    rest: &mut impl FnMut(),
) -> Result<()> {
    for entry in std::fs::read_dir(directory)? {
        rest();
        let entry = entry?;
        if generated_log_path(entry.path().strip_prefix(root)?) {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            // Installed executables and their retained notices are packaging,
            // not knowledge records. Only these root-owned directories are reserved.
            if directory == root
                && matches!(
                    entry.file_name().to_str(),
                    Some("plugins" | "plugin-notices")
                )
            {
                continue;
            }
            collect_in(root, &entry.path(), paths, rest)?;
        } else if record_file(&entry.path()) {
            let metadata = entry.metadata()?;
            if metadata.len() > MAX_DOCUMENT {
                oversized(&entry.path(), metadata.len());
                continue;
            }
            paths.push((entry.path(), metadata));
        }
    }
    Ok(())
}

// Filter changes which cannot affect the Markdown record set before dirtying it.
// The host-owned rebuild namespace is defined by provenance/projection/recovery.rs.
fn generated_log_path(relative: &Path) -> bool {
    let mut parts = relative.components();
    if !matches!(parts.next(), Some(Component::Normal(name)) if name == "log") {
        return false;
    }
    matches!(parts.next(), Some(Component::Normal(name)) if name == ".projection-rebuild-v1")
        || relative.extension().is_some_and(|extension| extension == "jsonl")
}
fn knowledge_event(root: &Path, event: &notify::Event) -> bool {
    !matches!(event.kind, notify::EventKind::Access(_))
        && (event.need_rescan()
            || event.paths.is_empty()
            || event
                .paths
                .iter()
                .any(|path| knowledge_path(root, path, event.kind)))
}
fn knowledge_path(root: &Path, path: &Path, kind: notify::EventKind) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return false;
    };
    if generated_log_path(relative) {
        return false;
    }
    if matches!(relative.components().next(), Some(Component::Normal(name))
        if matches!(name.to_str(), Some("plugins" | "plugin-notices")))
    {
        return false;
    }
    // Changes to existing regular non-Markdown data cannot change the record
    // set. Namespace/rename, missing-path and directory events stay conservative.
    !(matches!(
        kind,
        notify::EventKind::Modify(
            notify::event::ModifyKind::Any
                | notify::event::ModifyKind::Data(_)
                | notify::event::ModifyKind::Metadata(_)
        )
    ) && !record_file(path)
        && path
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.is_file()))
}
mod outbox;
pub(crate) use outbox::DocumentOutbox;
mod watch;
pub use watch::FileWatch;
pub(crate) use watch::ScanBatch;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn scan_indexes_den_records_and_names_a_same_stem_collision() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("records");
        std::fs::create_dir_all(root.join("epics")).unwrap();
        std::fs::write(root.join("epics/e.den"), "module epics.e\nepic E {\n  intent \"Why.\"\n  body \"Prose.\"\n  managed {\n    number = 7\n  }\n}\n").unwrap();
        std::fs::write(root.join("epics/e.md"), "---\nnumber: 8\ntype: epic\n---\nTwin.\n").unwrap();
        std::fs::write(root.join("epics/broken.den"), "module epics.broken\nepic Broken {\n}\n").unwrap();
        let mut index = Index::open(&root, SqliteStore::open(&temp.path().join("db")).unwrap()).unwrap();
        let events = index.scan().unwrap();
        let den = &index.documents["epics/e.den"];
        assert_eq!((den.error.as_deref(), den.body.as_str()), (None, "Prose."));
        assert_eq!(den.metadata, json!({"type":"epic","intent":"Why.","number":7}));
        assert_eq!(index.documents["epics/e.md"].body, "Twin.\n");
        assert!(index.documents["epics/broken.den"].error.as_deref().unwrap().starts_with("unsound Den: X354 line 2:1"));
        let collisions: Vec<_> = events.iter().filter(|event| event.subject.ends_with("/collision")).collect();
        assert_eq!(collisions.len(), 2);
        assert!(collisions.iter().any(|event| event.payload == json!({"path":"epics/e.den","other":"epics/e.md","error":"record already exists as epics/e.md"})));
        // A watcher hint for a Den file is read, and its edit is seen.
        std::fs::write(root.join("epics/e.den"), "module epics.e\nepic E {\n  intent \"Why now.\"\n  managed {\n    number = 7\n  }\n}\n").unwrap();
        index.scan_paths(&BTreeSet::from(["epics/e.den".into()])).unwrap();
        assert_eq!(index.documents["epics/e.den"].metadata["intent"], "Why now.");
    }

    #[test]
    fn shared_den_keeps_custom_ignores_and_one_canonical_root() {
        let temp = tempfile::tempdir().unwrap();
        let den = temp.path().join("shared");
        std::fs::create_dir(&den).unwrap();
        let rules = den.join(".gitignore");
        std::fs::write(&rules, "personal/").unwrap();
        for name in ["first", "second"] {
            let repo = temp.path().join(name);
            std::fs::create_dir(&repo).unwrap();
            let link = repo.join(".bboxy");
            std::os::unix::fs::symlink(&den, &link).unwrap();
            let index = Index::open(&link, SqliteStore::open(&repo.join("db")).unwrap()).unwrap();
            assert_eq!(index.knowledge_root(), den.canonicalize().unwrap());
        }
        let contents = std::fs::read_to_string(rules).unwrap();
        assert!(contents.starts_with("personal/\n"));
        assert_eq!(contents.matches("reports/\n").count(), 1);
    }

    /// The knowledge base's machine specs (copies in `tests/fixtures/den-specs`)
    /// have no number until the host stamps their `managed` block; after one
    /// write each indexes cleanly, keeps every byte of its machine and is signed.
    #[test]
    fn machine_specs_are_stamped_through_the_index() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/den-specs");
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join(".bboxy");
        let mut paths = Vec::new();
        for folder in ["specs/kb", "specs/delivery"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            for entry in std::fs::read_dir(fixtures.join(folder)).unwrap() {
                let name = entry.unwrap().file_name().into_string().unwrap();
                let path = format!("{folder}/{name}");
                std::fs::copy(fixtures.join(&path), root.join(&path)).unwrap();
                paths.push(path);
            }
        }
        assert_eq!(paths.len(), 5);
        let mut index = Index::open(&root, SqliteStore::open(&temp.path().join("db")).unwrap()).unwrap();
        index.scan().unwrap();
        let (seat, key) = (Ulid::new(), SigningKey::from_bytes(&[41; 32]));
        for path in &paths {
            let original = std::fs::read_to_string(root.join(path)).unwrap();
            let doc = index.documents[path].clone();
            assert_eq!(doc.error.as_deref(), Some("frontmatter number must be a positive integer"), "{path}");
            assert_eq!(doc.metadata["type"], "spec");
            index.write(path, doc.metadata.clone(), &original, seat, &key).unwrap();
            let written = std::fs::read_to_string(root.join(path)).unwrap();
            assert_eq!(bboxy450_den::unmanaged(&written), original, "{path}");
            assert!(bboxy450_den::check(&written).is_sound(), "{path}");
            println!("--- {path} as the host wrote it ---\n{written}");
        }
        index.scan().unwrap();
        let mut numbers = BTreeSet::new();
        for path in &paths {
            let doc = &index.documents[path];
            assert_eq!(doc.error, None, "{path}");
            assert!(doc.body.starts_with("```den\nmodule specs."), "{path}");
            assert!(numbers.insert(record_number(&doc.metadata).unwrap()));
            assert_eq!(crate::provenance::queries::document_signature(doc)["status"], "valid", "{path}");
        }
    }

    #[test]
    fn incremental_scan_reads_only_dirty_paths_and_preserves_unrelated_records() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("records");
        std::fs::create_dir(&root).unwrap();
        for n in 1..=100 {
            std::fs::write(root.join(format!("{n}.md")), format!("---\nnumber: {n}\ntype: research\n---\nold body\n")).unwrap();
        }
        let mut index = Index::open(&root, SqliteStore::open(&temp.path().join("db")).unwrap()).unwrap();
        index.scan().unwrap();
        let old_time = root.join("1.md").metadata().unwrap().modified().unwrap();
        std::fs::write(root.join("1.md"), "---\nnumber: 1\ntype: research\n---\nnew body\n").unwrap();
        std::fs::File::options().write(true).open(root.join("1.md")).unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(old_time)).unwrap();
        index.document_reads = 0;
        index.scan_paths(&BTreeSet::from(["1.md".into()])).unwrap();
        assert_eq!(index.document_reads, 1);
        assert_eq!(index.documents.len(), 100);
        assert_eq!(index.documents["1.md"].body, "new body\n");
        assert_eq!(index.documents["2.md"].body, "old body\n");
        // A full scan skips unchanged bytes and detects a same-length edit
        // even when the original modification time was restored.
        let path = root.join("2.md");
        let stamp = path.metadata().unwrap().modified().unwrap();
        std::fs::write(&path, "---\nnumber: 2\ntype: research\n---\nnew body\n").unwrap();
        std::fs::File::options().write(true).open(&path).unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(stamp)).unwrap();
        index.scan().unwrap();
        assert_eq!(index.document_reads, 2);
        assert_eq!(index.documents["2.md"].body, "new body\n");
        std::fs::remove_file(root.join("1.md")).unwrap();
        index.scan().unwrap();
        assert_eq!(index.document_reads, 2);
        assert_eq!(index.documents.len(), 99);
        assert!(!index.documents.contains_key("1.md"));
        assert!(index.documents.contains_key("2.md"));
    }

    #[test]
    fn knowledge_watch_ignores_generated_rebuild_churn_and_keeps_log_markdown() {
        use notify::{
            Event, EventKind,
            event::{CreateKind, ModifyKind, RemoveKind, RenameMode},
        };
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("records");
        let staging = root.join("log/.projection-rebuild-v1");
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(
            root.join("log/notes.md"),
            "---\nnumber: 1\ntype: research\n---\nreal record\n",
        )
        .unwrap();
        std::fs::write(
            staging.join("not-a-record.md"),
            "---\nnumber: 2\ntype: note\n---\ngenerated staging\n",
        )
        .unwrap();
        let mut index =
            Index::open(&root, SqliteStore::open(&temp.path().join("db")).unwrap()).unwrap();
        index.scan().unwrap();
        assert_eq!(index.documents.len(), 1);
        assert!(index.documents.contains_key("log/notes.md"));
        index
            .scan_paths(&BTreeSet::from([
                "log/.projection-rebuild-v1/not-a-record.md".into(),
            ]))
            .unwrap();
        assert_eq!(index.documents.len(), 1);
        for kind in [
            EventKind::Create(CreateKind::File),
            EventKind::Remove(RemoveKind::File),
            EventKind::Modify(ModifyKind::Name(RenameMode::Any)),
            EventKind::Modify(ModifyKind::Any),
        ] {
            assert!(!knowledge_event(
                &root,
                &Event::new(kind).add_path(root.join("log/2026-11-04.jsonl"))
            ));
            assert!(knowledge_event(
                &root,
                &Event::new(kind).add_path(root.join("log/notes.md"))
            ));
        }
        for kind in [
            EventKind::Create(CreateKind::Folder),
            EventKind::Remove(RemoveKind::Folder),
            EventKind::Modify(ModifyKind::Name(RenameMode::Any)),
        ] {
            assert!(!knowledge_event(
                &root,
                &Event::new(kind).add_path(staging.clone())
            ));
        }
    }
    #[test]
    fn knowledge_watch_ignores_jsonl_writes_but_keeps_markdown_and_namespace_changes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        std::fs::create_dir(root.join("log")).unwrap();
        std::fs::create_dir(root.join("research")).unwrap();
        std::fs::write(root.join("log/activity.jsonl"), "{}\n").unwrap();
        std::fs::write(root.join("research/source.md"), "# Evidence\n").unwrap();
        let modification = |path: &str| {
            notify::Event::new(notify::EventKind::Modify(notify::event::ModifyKind::Any))
                .add_path(root.join(path))
        };
        assert!(!knowledge_event(root, &modification("log/activity.jsonl")));
        assert!(knowledge_event(root, &modification("research/source.md")));
        assert!(knowledge_event(root, &modification("research")));
        assert!(knowledge_event(root, &modification("research/removed.md")));
        assert!(!knowledge_event(root, &modification("plugins/provider.md")));
        let rename = notify::Event::new(notify::EventKind::Modify(notify::event::ModifyKind::Name(notify::event::RenameMode::Both)))
            .add_path(root.join("log/activity.jsonl")).add_path(root.join("research/moved.md"));
        assert!(knowledge_event(root, &rename));
        assert!(knowledge_event(root, &notify::Event::new(notify::EventKind::Other)));
    }

    // keeps: spec work-items, optimistic writes retain editor bytes and reject path escapes.
    #[test]
    fn checked_writer_keeps_editor_changes_and_refuses_symlink_escapes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join(".bboxy");
        let index = Index::open(
            &root,
            SqliteStore::open(&temp.path().join("index")).unwrap(),
        )
        .unwrap();
        let seat = Ulid::new();
        let key = SigningKey::from_bytes(&[73; 32]);
        let path = "tasks/fixture.md";
        let metadata = json!({"id":Ulid::new(),"type":"task","status":"running"});
        index
            .apply(
                Update {
                    path: path.into(),
                    metadata: metadata.clone(),
                    body: "first\n".into(),
                    expected: None,
                },
                seat,
                &key,
            )
            .unwrap();
        let before = index.current(path).unwrap().unwrap();
        std::fs::write(root.join(path), "operator edit\n").unwrap();
        assert!(
            index
                .apply(
                    Update {
                        path: path.into(),
                        metadata: metadata.clone(),
                        body: "must not replace edit".into(),
                        expected: Some(before.digest)
                    },
                    seat,
                    &key
                )
                .unwrap_err()
                .downcast_ref::<std::io::Error>()
                .unwrap()
                .kind()
                == std::io::ErrorKind::InvalidData
        );
        assert_eq!(
            std::fs::read_to_string(root.join(path)).unwrap(),
            "operator edit\n"
        );
        let outside = temp.path().join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("escape")).unwrap();
        assert!(
            index
                .apply(
                    Update {
                        path: "escape/never.md".into(),
                        metadata,
                        body: "never".into(),
                        expected: None
                    },
                    seat,
                    &key
                )
                .is_err()
        );
        assert!(std::fs::read_dir(outside).unwrap().next().is_none());
    }

    // keeps: spec work-items
    #[test]
    fn checked_creation_has_one_winner_and_does_not_overwrite_it() {
        let temp = tempfile::tempdir().unwrap();
        let index = Arc::new(
            Index::open(
                &temp.path().join(".bboxy"),
                SqliteStore::open(&temp.path().join("index")).unwrap(),
            )
            .unwrap(),
        );
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let id = Ulid::new();
        let workers: Vec<_> = (0..2)
            .map(|n| {
                let index = index.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    index.apply(
                        Update {
                            path: "artifact.md".into(),
                            metadata: json!({"id":id,"type":"artifact"}),
                            body: format!("creator {n}\n"),
                            expected: None,
                        },
                        Ulid::new(),
                        &SigningKey::from_bytes(&[n + 30; 32]),
                    )
                })
            })
            .collect();
        let successes = workers
            .into_iter()
            .map(|w| usize::from(w.join().unwrap().is_ok()))
            .sum::<usize>();
        assert_eq!(successes, 1);
        assert!(
            index
                .current("artifact.md")
                .unwrap()
                .unwrap()
                .body
                .starts_with("creator ")
        );
    }

    fn scan_and_ack(index: &mut Index) -> Vec<Draft> {
        let events = index.scan().unwrap();
        for event in &events {
            index.acknowledge(event.id).unwrap();
        }
        events
    }

    fn stamp(path: &Path, seconds: u64) {
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }

    #[test]
    fn plugin_packaging_is_preserved_but_not_indexed_as_knowledge() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join(".bboxy");
        let state = temp.path().join("state");
        let mut index = Index::open(&root, SqliteStore::open(&state).unwrap()).unwrap();
        for path in [
            "plugin-notices/gitkb/ATTRIBUTION.md",
            "plugins/gitkb/SKILL.md",
            "notes/plugin-notices/reference.md",
        ] {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "retained attribution\n").unwrap();
        }
        scan_and_ack(&mut index);
        assert_eq!(index.documents.len(), 1);
        assert!(
            index
                .current("notes/plugin-notices/reference.md")
                .unwrap()
                .is_some()
        );
        assert!(
            !index
                .documents
                .contains_key("plugin-notices/gitkb/ATTRIBUTION.md")
        );
        assert!(
            index
                .current("plugin-notices/gitkb/ATTRIBUTION.md")
                .unwrap_err()
                .to_string()
                .contains("reserved_knowledge_path")
        );
        assert_eq!(
            std::fs::read_to_string(root.join("plugin-notices/gitkb/ATTRIBUTION.md")).unwrap(),
            "retained attribution\n"
        );
        drop(index);
        let mut reopened = Index::open(&root, SqliteStore::open(&state).unwrap()).unwrap();
        scan_and_ack(&mut reopened);
        assert_eq!(reopened.documents.len(), 1);
    }

    #[test]
    fn unchanged_documents_are_not_reread_and_same_length_edits_are_indexed() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join(".bboxy");
        let state = temp.path().join("state");
        let mut index = Index::open(&root, SqliteStore::open(&state).unwrap()).unwrap();
        let path = root.join("note.md");
        std::fs::write(&path, "first [[peer]]").unwrap();
        stamp(&path, 10);
        assert_eq!(scan_and_ack(&mut index).len(), 2);
        assert_eq!(index.document_reads, 1);
        for _ in 0..20 {
            assert!(scan_and_ack(&mut index).is_empty());
        }
        assert_eq!(
            index.document_reads, 1,
            "unchanged metadata must bypass file open/read"
        );
        std::fs::write(&path, "other [[peer]]").unwrap();
        stamp(&path, 20);
        assert_eq!(scan_and_ack(&mut index).len(), 2);
        assert_eq!(index.documents["note.md"].body, "other [[peer]]");
        assert_eq!(index.document_reads, 2);
        // A metadata-only change reads once, without reparsing or publishing.
        stamp(&path, 30);
        assert!(scan_and_ack(&mut index).is_empty());
        assert_eq!(index.document_reads, 3);
        assert!(scan_and_ack(&mut index).is_empty());
        assert_eq!(index.document_reads, 3);
        drop(index);
        let mut index = Index::open(&root, SqliteStore::open(&state).unwrap()).unwrap();
        assert!(scan_and_ack(&mut index).is_empty());
        assert_eq!(
            index.document_reads, 1,
            "restart must cold-reconcile persisted documents"
        );
        std::fs::remove_file(&path).unwrap();
        assert_eq!(scan_and_ack(&mut index).len(), 2);
        assert!(index.documents.is_empty());
        assert!(index.file_states.is_empty());
    }

    #[test]
    fn record_numbers_reuse_unchanged_files_and_see_same_length_edits() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join(".bboxy");
        let state = temp.path().join("state");
        let index = Index::open(&root, SqliteStore::open(&state).unwrap()).unwrap();
        let a = root.join("a.md");
        let b = root.join("b.md");
        std::fs::write(&a, "---\nnumber: 1\n---\na").unwrap();
        std::fs::write(&b, "---\nnumber: 2\n---\nb").unwrap();
        stamp(&b, 10);
        let numbers = index.record_numbers().unwrap();
        assert_eq!(numbers.keys().copied().collect::<Vec<_>>(), [1, 2]);
        assert_eq!(index.numbers.lock().unwrap().len(), 2);
        // Same length and restored mtime: only the ctime records the edit.
        std::fs::write(&b, "---\nnumber: 7\n---\nb").unwrap();
        stamp(&b, 10);
        let numbers = index.record_numbers().unwrap();
        assert_eq!(numbers.keys().copied().collect::<Vec<_>>(), [1, 7]);
        std::fs::remove_file(&a).unwrap();
        assert_eq!(
            index
                .record_numbers()
                .unwrap()
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            [7]
        );
        assert_eq!(
            index.numbers.lock().unwrap().len(),
            1,
            "removed files leave the cache"
        );
    }

    #[test]
    fn oversized_documents_are_skipped_without_blocking_valid_edits() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join(".bboxy");
        let mut index = Index::open(
            &root,
            SqliteStore::open(&temp.path().join("state")).unwrap(),
        )
        .unwrap();
        let large = root.join("large.md");
        std::fs::File::create(&large)
            .unwrap()
            .set_len(MAX_DOCUMENT + 1)
            .unwrap();
        std::fs::write(root.join("good.md"), "valid").unwrap();
        assert_eq!(scan_and_ack(&mut index).len(), 2);
        assert_eq!(index.documents.len(), 1);
        assert_eq!(index.documents["good.md"].body, "valid");
        assert_eq!(
            index.document_reads, 1,
            "oversized metadata is rejected before reading"
        );
        std::fs::write(&large, "small again").unwrap();
        assert_eq!(scan_and_ack(&mut index).len(), 2);
        assert_eq!(index.documents["large.md"].body, "small again");
        std::fs::File::options()
            .write(true)
            .open(&large)
            .unwrap()
            .set_len(MAX_DOCUMENT + 1)
            .unwrap();
        std::fs::write(root.join("good.md"), "edited valid").unwrap();
        assert_eq!(scan_and_ack(&mut index).len(), 4);
        assert!(!index.documents.contains_key("large.md"));
        assert_eq!(index.documents["good.md"].body, "edited valid");
    }
}

#[cfg(test)]
mod test_account_attribution {
    use super::*;
    use crate::{
        identity::{AccountHead, Signed, TestAccount},
        store::Events,
    };
    // keeps: decision #313
    #[test]
    fn verified_test_context_is_covered_by_document_and_activity_signatures() {
        let root = tempfile::tempdir().unwrap();
        let run = root.path().join("run");
        let generated = TestAccount::open(&root.path().join("keys"), &run).unwrap();
        let account =
            SqliteStore::open(&crate::store::object_dir(&run, "account").unwrap()).unwrap();
        let head: Signed<AccountHead> =
            serde_json::from_slice(&account.get("identity/head").unwrap().unwrap()).unwrap();
        let device = head.payload.active_devices[0].device_id;
        let key = generated.key_store().load(device).unwrap().unwrap();
        let mut index = Index::open(
            &root.path().join(".bboxy"),
            SqliteStore::open(&root.path().join("index")).unwrap(),
        )
        .unwrap();
        index.set_issued_by(Some(generated.issued_by().into()));
        let author = crate::provenance::author::Author::operator(
            device,
            crate::messaging::wire::IssuerKind::GpgRoot,
            &key,
        );
        index.apply_author(Update {
            path: "notes/fixture.md".into(),
            metadata: json!({"id":Ulid::new().to_string(),"type":"note","title":"Test context",
                "created":"2026-10-24T00:00:00Z","updated":"2026-10-24T00:00:00Z"}),
            body: "private generated fixture\n".into(), expected: None,
        }, &author).unwrap();
        let record = index.current("notes/fixture.md").unwrap().unwrap();
        assert_eq!(record.metadata["issued_by"], generated.issued_by());
        assert_eq!(
            record.metadata["authorship"]["issued_by"],
            generated.issued_by()
        );
        let mut front = record.metadata.clone();
        let signature = front.as_object_mut().unwrap().remove("provenance").unwrap();
        let signed_digest = signature["frontmatter_digest"].as_str().unwrap();
        let signed_digest = signed_digest
            .strip_prefix("sha256:")
            .unwrap_or(signed_digest);
        assert_eq!(
            digest(serde_yaml::to_string(&front).unwrap().as_bytes()),
            signed_digest
        );
        front["issued_by"] = json!("test-account:another-run");
        assert_ne!(
            digest(serde_yaml::to_string(&front).unwrap().as_bytes()),
            signed_digest
        );
        let refused = index
            .apply_author(
                Update {
                    path: record.path.clone(),
                    metadata: front,
                    body: record.body.clone(),
                    expected: Some(record.digest.clone()),
                },
                &author,
            )
            .unwrap_err();
        assert!(refused.to_string().contains("test_account_label_mismatch"));
        assert_eq!(
            index.current(&record.path).unwrap().unwrap().digest,
            record.digest
        );
        let activity = index.activity.after(0, 16).unwrap();
        assert!(!activity.is_empty());
        for row in activity {
            assert_eq!(row.event.issued_by.as_deref(), Some(generated.issued_by()));
            row.verify().unwrap();
        }
        let next_run = root.path().join("next-run");
        let next = TestAccount::open(&root.path().join("next-keys"), &next_run).unwrap();
        let account =
            SqliteStore::open(&crate::store::object_dir(&next_run, "account").unwrap()).unwrap();
        let head: Signed<AccountHead> =
            serde_json::from_slice(&account.get("identity/head").unwrap().unwrap()).unwrap();
        let next_device = head.payload.active_devices[0].device_id;
        let next_key = next.key_store().load(next_device).unwrap().unwrap();
        let next_author = crate::provenance::author::Author::operator(
            next_device,
            crate::messaging::wire::IssuerKind::GpgRoot,
            &next_key,
        );
        index.set_issued_by(Some(next.issued_by().into()));
        index
            .apply_author(
                Update {
                    path: record.path.clone(),
                    metadata: record.metadata,
                    body: record.body,
                    expected: Some(record.digest),
                },
                &next_author,
            )
            .unwrap();
        let updated = index.current(&record.path).unwrap().unwrap();
        assert_eq!(updated.metadata["issued_by"], next.issued_by());
        assert_eq!(
            updated.metadata["authorship"]["issued_by"],
            next.issued_by()
        );
        assert_eq!(updated.metadata["created_by"], author.id);
        assert_eq!(updated.metadata["updated_by"], next_author.id);
    }
}
