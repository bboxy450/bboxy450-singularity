// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The IO owner publishes one observation at a time and replays its Markdown
//! projection independently. A hold never changes the original event's signer.
use super::{
    artifacts::{self, Change},
    author::Author,
    detector::{Detector, Hashed},
};
use crate::{
    Ulid,
    bus::BusHandle,
    identity::IdentityRuntime,
    index::Index,
    store::{
        Events, Result, Store,
        events::{Draft, Envelope},
        sqlite::SqliteStore,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

const OUTBOX: &str = "provenance/observation-outbox";
const CURSOR: &str = "provenance/artifact-projection";
// Artifact Markdown is an eventually consistent projection of the signed log.
// A turn writes until this budget is spent, then rests REST_FACTOR times as
// long (capped). The dedicated IO worker yields between pages; artifacts may
// trail the signed log without holding the cockpit's control thread.
const PROJECTION_BUDGET: Duration = Duration::from_millis(8);
const REST_FACTOR: u32 = 8;
const MAX_REST: Duration = Duration::from_secs(5);

/// Capture custody once at dispatch; background IO never borrows the owner.
pub(super) struct SigningSnapshot {
    key: Option<ed25519_dalek::SigningKey>,
    status: Option<crate::identity::IdentityStatus>,
}
impl SigningSnapshot {
    pub(super) fn capture(identity: &IdentityRuntime) -> Result<Self> {
        let key = identity.bus_signer()?;
        let status = key.as_ref().map(|_| identity.status()).transpose()?;
        Ok(Self { key, status })
    }
}
#[derive(Clone)]
struct Entry {
    id: Ulid,
    digest: Option<String>,
    deleted: bool,
    observed: bool,
}
#[derive(Serialize, Deserialize)]
struct Pending {
    event: Draft,
    change: Change,
}

pub(crate) struct Engine {
    detector: Detector,
    store: SqliteStore,
    entries: BTreeMap<String, Entry>,
    ready: VecDeque<Hashed>,
    diagnostics: VecDeque<String>,
    recovery_cursor: u64,
    recovery_head: u64,
    recovering: bool,
    projection_cursor: u64,
    pending: Option<Pending>,
    holding: Option<bool>,
    projection_due: Option<Instant>,
    refreshed: BTreeSet<String>,
}
impl Engine {
    pub fn open(
        index: &Index,
        repository: &std::path::Path,
        handle: tokio::runtime::Handle,
    ) -> Result<Self> {
        let store = index.mirror();
        let pending = store
            .get(OUTBOX)?
            .map(|bytes| serde_json::from_slice(&bytes))
            .transpose()?;
        let projection_cursor = store
            .get(CURSOR)?
            .map(|bytes| serde_json::from_slice(&bytes))
            .transpose()?
            .unwrap_or(0);
        let head = index.activity().last_sequence()?;
        let mut engine = Self {
            detector: Detector::committed(repository, handle)?,
            store,
            entries: BTreeMap::new(),
            ready: VecDeque::new(),
            diagnostics: VecDeque::from([
                "artifact-watch-started: offline changes require reconciliation".into(),
            ]),
            recovery_cursor: 0,
            recovery_head: head,
            recovering: head != 0,
            projection_cursor,
            pending,
            holding: None,
            projection_due: None,
            refreshed: BTreeSet::new(),
        };
        for doc in index
            .documents
            .values()
            .filter(|doc| doc.metadata["type"] == "artifact")
        {
            engine.note_claim(&doc.metadata);
        }
        Ok(engine)
    }
    pub fn register(&mut self, seat: Ulid, generation: u64, cwd: &std::path::Path, local: bool) {
        if self
            .detector
            .register(seat, generation, cwd, local)
            .is_err()
        {
            self.diagnostic("artifact-worktree-unavailable".into());
        }
    }
    pub fn normalize(&self, seat: Ulid, generation: u64, reference: &str) -> Option<String> {
        if self.entries.contains_key(reference) && self.detector.owns(seat, generation, reference) {
            return Some(reference.into());
        }
        self.detector.normalize(seat, generation, reference)
    }
    pub fn recovering(&self) -> bool {
        self.recovering
    }
    fn diagnostic(&mut self, reason: String) {
        if self.diagnostics.len() < 16 && !self.diagnostics.contains(&reason) {
            self.diagnostics.push_back(reason);
        }
    }
    pub(super) fn reconcile_inputs(&mut self) {
        self.diagnostic("artifact-input-overflow: reconciliation required".into());
        self.detector.reconcile_known(
            self.entries
                .iter()
                .filter(|(_, entry)| entry.observed)
                .map(|(reference, _)| reference.clone()),
        );
    }
    fn apply_catalog(&mut self, change: &Change) {
        let entry = Entry {
            id: change.artifact_id,
            digest: change.digest.clone(),
            deleted: change.kind == "deleted",
            observed: true,
        };
        if let Some(previous) = &change.previous_ref {
            self.entries.remove(previous);
        }
        self.entries.insert(change.reference.clone(), entry);
    }
    /// A row provenance could not use becomes a gap, never a stall. The exact
    /// retained envelope bytes (whatever their shape) are kept in this root's
    /// provenance store under `gap-raw/<seq>`, and the gap event says where the
    /// row came from, so a later reconciler can infer and close it.
    #[allow(clippy::too_many_arguments)] // Each witness records the source, custody and index positions.
    fn record_gap(
        &mut self,
        index: &Index,
        bus: &BusHandle,
        handle: &tokio::runtime::Handle,
        row: &Envelope,
        reason: &str,
        error: &str,
        detail: serde_json::Value,
    ) -> Result<()> {
        let raw = serde_json::to_vec(row)?;
        let key = format!("gap-raw/{}", row.seq);
        self.store.put(&key, &raw)?;
        let digest = format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(&raw));
        let signer: String = row
            .provenance
            .signer
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        eprintln!(
            "ProvenanceGap: {reason} seq={} event={} subject={}: {error}",
            row.seq, row.event.id, row.event.subject
        );
        let event = Draft::new(
            "activity/provenance/gap",
            "provenance",
            json!({
                "reason": reason,
                "complete": false,
                "error": error,
                "detail": detail,
                "origin": {
                    "stream": index.activity_stream(),
                    "seq": row.seq,
                    "event": row.event.id,
                    "subject": row.event.subject,
                    "source": row.event.source,
                    "signer": signer,
                },
                "raw": {"store_key": key, "sha256": digest, "bytes": raw.len()},
            }),
        );
        handle.block_on(bus.publish(index.activity_stream(), event))?;
        Ok(())
    }
    fn change(envelope: &Envelope) -> Option<Change> {
        let change: Change =
            serde_json::from_value(envelope.event.payload.get("observation")?.clone()).ok()?;
        (envelope.event.subject == format!("artifact/{}/{}", change.artifact_id, change.kind))
            .then_some(change)
    }
    fn draft(&self, row: Hashed) -> Option<Pending> {
        let old = row
            .previous_ref
            .as_ref()
            .and_then(|p| self.entries.get(p))
            .or_else(|| self.entries.get(&row.reference));
        if row.kind == "committed"
            && old.is_some_and(|old| old.observed && old.digest == row.digest)
        {
            return None;
        }
        if row.kind == "deleted" && old.is_none() {
            return None;
        }
        if row.source.starts_with("filesystem")
            && row.kind != "renamed"
            && old.is_some_and(|old| {
                old.observed && old.digest == row.digest && old.deleted == (row.kind == "deleted")
            })
            && row.reason.is_none()
        {
            return None;
        }
        // OS hints can arrive after a second edit. Kind follows the known
        // revision state; a repeated Create is not a second birth.
        let kind = match (old, row.kind.as_str()) {
            (None, "modified") => "created".into(),
            (Some(entry), "created") if !entry.deleted => "modified".into(),
            (Some(entry), "modified") if entry.deleted => "created".into(),
            _ => row.kind,
        };
        let id = if let Some(entry) = old.filter(|old| !old.deleted || kind != "created") {
            entry.id
        } else {
            Ulid::new()
        };
        let change = Change {
            artifact_id: id,
            kind,
            reference: row.reference,
            previous_ref: row.previous_ref,
            digest: row.digest,
            before_digest: old
                .filter(|old| old.observed)
                .and_then(|old| old.digest.clone()),
            bytes: row.bytes,
            attribution: row.attribution,
            source: row.source,
            reason: row.reason,
            commit: row.commit,
        };
        let mut event = Draft::new(
            format!("artifact/{id}/{}", change.kind),
            format!("provenance/{}", change.source),
            json!({"observation":change}),
        );
        event.ts = row.at;
        event.seat = change.attribution.seat;
        event.generation = change.attribution.generation;
        Some(Pending { event, change })
    }
    /// One bounded catalog page, one observation and a budgeted, paced run of
    /// artifact projections. All hashes have already completed on the four
    /// bounded IO jobs.
    pub(super) fn step_snapshot(
        &mut self,
        index: &mut Index,
        bus: &BusHandle,
        handle: &tokio::runtime::Handle,
        identity: &SigningSnapshot,
        active: &[(Ulid, u64, u64)],
    ) -> Result<bool> {
        let Some(writer) = index.try_projection_writer()? else {
            return Ok(false);
        };
        let mut index = index.projection_scope(writer)?;
        self.step_owned(&mut index, bus, handle, identity, active)
    }
    fn step_owned(
        &mut self,
        index: &mut Index,
        bus: &BusHandle,
        handle: &tokio::runtime::Handle,
        identity: &SigningSnapshot,
        active: &[(Ulid, u64, u64)],
    ) -> Result<bool> {
        if self.recovering {
            let rows = index.activity().after(self.recovery_cursor, 1024)?;
            let head = self.recovery_head;
            for row in rows.into_iter().take_while(|row| row.seq <= head) {
                if let Some(change) = Self::change(&row)
                    && change.commit.is_some()
                {
                    self.apply_catalog(&change);
                }
                self.recovery_cursor = row.seq;
            }
            if self.recovery_cursor >= self.recovery_head {
                self.recovering = false;
                self.detector.reconcile_known(
                    self.entries
                        .iter()
                        .filter(|(_, entry)| entry.observed)
                        .map(|(reference, _)| reference.clone()),
                );
            }
            index.project_activity()?;
            return Ok(false);
        }
        // Detector yields at most 132 rows, so this queue never exceeds 139.
        if self.ready.len() < 8 {
            let (rows, gaps) = self.detector.poll(active);
            self.ready.extend(rows);
            if gaps.iter().any(|gap| gap.contains("overflow")) {
                self.detector.reconcile_known(
                    self.entries
                        .iter()
                        .filter(|(_, entry)| entry.observed)
                        .map(|(reference, _)| reference.clone()),
                );
            }
            for gap in gaps {
                self.diagnostic(gap);
            }
        }
        if let Some(reason) = self.diagnostics.pop_front() {
            let event = Draft::new(
                "activity/provenance/gap",
                "provenance",
                json!({"reason":reason,"complete":false}),
            );
            handle.block_on(bus.publish(index.activity_stream(), event))?;
        }
        if self.pending.is_none()
            && let Some(row) = self.ready.pop_front()
        {
            if row.reason.as_deref() == Some("artifact-path-unavailable-or-changed") {
                self.diagnostic(
                    "artifact-path-unavailable-or-changed: reconciliation required".into(),
                );
            } else if let Some(pending) = self.draft(row) {
                self.store.put(OUTBOX, &serde_json::to_vec(&pending)?)?;
                self.pending = Some(pending);
            }
        }
        if let Some(pending) = &self.pending {
            let envelope =
                handle.block_on(bus.publish(index.activity_stream(), pending.event.clone()))?;
            envelope.verify()?;
            let change = pending.change.clone();
            self.apply_catalog(&change);
            self.store
                .connection()?
                .execute("DELETE FROM kv WHERE key=?1", [OUTBOX])?;
            self.pending = None;
        }
        let mut changed = false;
        let signer = identity.key.as_ref();
        let held = signer.is_none();
        if self.holding != Some(held) {
            let event = Draft::new(
                "activity/provenance/state",
                "provenance",
                json!({"state":if held{"held"}else{"live"},"reason":held.then_some("artifact-projection-signing-held"),"checkpoint":"pending-root-held"}),
            );
            handle.block_on(bus.publish(index.activity_stream(), event))?;
            self.holding = Some(held);
        }
        let started = Instant::now();
        if let Some(key) = signer
            && self.projection_due.is_none_or(|due| started >= due)
        {
            let status = identity
                .status
                .as_ref()
                .expect("signer has captured status");
            let before_projection = self.projection_cursor;
            let rows = index.activity().after(self.projection_cursor, 128)?;
            for row in rows {
                if row.event.source == "artifact/content" {
                    let author = Author::observer(status, key);
                    let projected = (|| -> Result<bool> {
                        let Some(update) = super::stored::projection(index, &row)? else {
                            return Ok(false);
                        };
                        let path = update.path.clone();
                        index.apply_author(update, &author)?;
                        self.refreshed.insert(path);
                        Ok(true)
                    })();
                    match projected {
                        Ok(wrote) => changed |= wrote,
                        Err(error) => self.record_gap(
                            index,
                            bus,
                            handle,
                            &row,
                            "projection-failed",
                            &error.to_string(),
                            json!({"subject":row.event.subject}),
                        )?,
                    }
                    self.projection_cursor = row.seq;
                    if started.elapsed() >= PROJECTION_BUDGET {
                        break;
                    }
                    continue;
                }
                if let Some(change) = Self::change(&row) {
                    // Older ledgers retain work-in-progress observations. Keep
                    // their audit bytes, but only committed snapshots become
                    // artifacts under the explicit publication boundary.
                    if change.commit.is_none() {
                        self.projection_cursor = row.seq;
                        continue;
                    }
                    if row.event.source == "knowledge/commit" {
                        self.apply_catalog(&change);
                    }
                    let author = Author::observer(status, key);
                    let projected = (|| -> Result<bool> {
                        let update = artifacts::materialize(index, &row, &change)?;
                        // A prior completed write of this observation is already a projection.
                        let already = index.current(&update.path)?.is_some_and(|doc| {
                            doc.metadata["last_observation_sequence"]
                                .as_str()
                                .and_then(|value| value.parse::<u64>().ok())
                                .is_some_and(|sequence| sequence >= row.seq)
                                || doc.metadata["history"].as_array().is_some_and(|history| {
                                    history
                                        .iter()
                                        .any(|entry| entry["id"] == json!(row.event.id))
                                })
                        });
                        if !already {
                            let path = update.path.clone();
                            index.apply_author(update, &author)?;
                            self.refreshed.insert(path);
                        }
                        Ok(!already)
                    })();
                    match projected {
                        Ok(wrote) => changed |= wrote,
                        // One row that cannot be projected (e.g. a record-number
                        // conflict with a hand-written record) must not stall the
                        // engine or the logic worker. It becomes a gap: the trail
                        // names the row so a later reconciler can close it.
                        Err(error) => self.record_gap(
                            index,
                            bus,
                            handle,
                            &row,
                            "projection-failed",
                            &error.to_string(),
                            json!({"artifact": change.artifact_id, "ref": change.reference}),
                        )?,
                    }
                    self.projection_cursor = row.seq;
                    if started.elapsed() >= PROJECTION_BUDGET {
                        break;
                    }
                    continue;
                }
                // An observation we cannot parse is unknown, not ignorable.
                if row.event.payload.get("observation").is_some() {
                    self.record_gap(
                        index,
                        bus,
                        handle,
                        &row,
                        "observation-unparsed",
                        "observation does not parse as an artifact change for its subject",
                        json!({}),
                    )?;
                }
                self.projection_cursor = row.seq;
            }
            if self.projection_cursor != before_projection {
                self.store
                    .put(CURSOR, &serde_json::to_vec(&self.projection_cursor)?)?;
            }
            self.projection_due =
                changed.then(|| Instant::now() + (started.elapsed() * REST_FACTOR).min(MAX_REST));
        } // No legitimate observer key: durable hold events remain, projection is pending.
        index.project_activity()?;
        Ok(changed)
    }
    pub fn take_refreshed(&mut self) -> BTreeSet<String> {
        std::mem::take(&mut self.refreshed)
    }
    pub fn note_claim(&mut self, metadata: &serde_json::Value) {
        let Some(reference) = metadata["ref"].as_str() else {
            return;
        };
        let Some(id) = metadata["id"].as_str().and_then(|id| id.parse().ok()) else {
            return;
        };
        self.entries
            .entry(reference.into())
            .or_insert_with(|| Entry {
                id,
                digest: metadata["digest"].as_str().map(str::to_owned),
                deleted: metadata["deleted"] == true,
                observed: metadata["observed"] == true,
            });
    }
    pub fn claim_ready(
        &self,
        index: &Index,
        original: &str,
        reference: &str,
    ) -> Result<Option<String>> {
        let (reference, checkpoint_id) = if self.entries.contains_key(reference) {
            (reference.to_owned(), None)
        } else {
            let Some((reference, id)) = Self::checkpoint_target(index, original)? else {
                return Ok(None);
            };
            (reference, Some(id))
        };
        let Some(entry) = self.entries.get(&reference) else {
            return Ok(None);
        };
        let path = format!("artifacts/{}.md", entry.id);
        if checkpoint_id.is_some_and(|id| id != entry.id || !index.documents.contains_key(&path)) {
            return Ok(None);
        }
        let ready = index.current(&path)?.is_some_and(|doc| {
            doc.metadata["ref"] == reference
                && doc.metadata["digest"].as_str() == entry.digest.as_deref()
                && (doc.metadata["deleted"] == true) == entry.deleted
        });
        Ok(ready.then_some(reference))
    }

    fn checkpoint_target(index: &Index, original: &str) -> Result<Option<(String, Ulid)>> {
        if let Ok((id, None)) = super::stored::Address::target(original) {
            return Ok(index
                .documents
                .get(&format!("artifacts/{id}.md"))
                .and_then(|doc| doc.metadata["ref"].as_str())
                .filter(|reference| reference.starts_with("knowledge:commit/"))
                .map(|reference| (reference.to_owned(), id)));
        }
        let path = original.strip_prefix(".bboxy/").unwrap_or(original);
        if !index.documents.contains_key(path) {
            return Ok(None);
        }
        let Some(doc) = index.current(path)? else {
            return Ok(None);
        };
        // Publication state checks the current revision against the receipt.
        let publication = crate::knowledge::commit::state(index, &doc.id, &doc.digest)?;
        let checkpoint = &publication["checkpoint"];
        let Some(commit) = checkpoint["commit"].as_str() else {
            return Ok(None);
        };
        let Some(id) = checkpoint["id"].as_str().and_then(|id| id.parse().ok()) else {
            return Ok(None);
        };
        Ok(Some((format!("knowledge:commit/{commit}"), id)))
    }
}
