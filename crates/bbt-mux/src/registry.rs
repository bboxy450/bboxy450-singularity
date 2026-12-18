// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Stable seat/session metadata. Activity and close lifecycle are separate axes.

mod routing;
pub(crate) mod dream_c1;

use rusqlite::OptionalExtension;
use ulid::Ulid;

use crate::store::{Result, Store, invalid, sqlite::SqliteStore};

pub use bbt_proto::registry::{
    AttentionPolicy, AttentionRule, Class, CloseRecord, Lifecycle, Location, Position, Role,
    SeatRecord, SwarmRecord,
};

#[derive(Clone)]
pub struct Registry {
    store: SqliteStore,
    routing: std::sync::Arc<routing::Cache>,
}

// Native account bootstrap builds this additive index before any sending lookup.
// Its predicate also keeps malformed/unrelated KV values out of JSON extraction.
const SWARM_SEATS: &str = "key GLOB 'seat/*' AND json_valid(CAST(value AS TEXT))";
const OPEN_SWARM_SEATS: &str = "SELECT value FROM kv INDEXED BY registry_seat_swarm_lifecycle
    WHERE key GLOB 'seat/*' AND json_valid(CAST(value AS TEXT))
      AND json_extract(CAST(value AS TEXT),'$.swarm')=?1
      AND json_extract(CAST(value AS TEXT),'$.lifecycle')='open' ORDER BY key";

fn valid_swarm(id: Ulid) -> Result<()> {
    if id == Ulid::nil() {
        Err(invalid("invalid swarm identity"))
    } else {
        Ok(())
    }
}

fn canonical_workdir(path: &str) -> Result<String> {
    if !bbt_proto::gui::valid_workdir(path) {
        return Err(invalid(
            "invalid_swarm_workdir: expected an absolute folder path",
        ));
    }
    let path = std::path::Path::new(path)
        .canonicalize()
        .map_err(|error| invalid(format!("swarm_workdir_unavailable: {error}")))?;
    if !path.is_dir() {
        return Err(invalid(
            "swarm_workdir_unavailable: expected an existing directory",
        ));
    }
    let path = path
        .to_str()
        .filter(|path| bbt_proto::gui::valid_workdir(path))
        .ok_or_else(|| invalid("invalid_swarm_workdir: expected a bounded UTF-8 folder path"))?;
    Ok(path.to_owned())
}

impl Registry {
    pub fn new(store: SqliteStore) -> Self {
        let routing = routing::Cache::for_path(&store.path);
        Self { store, routing }
    }
    /// Off the UI and first-send paths; old version-1 clients keep their tables and writes.
    pub(crate) fn prepare_swarm_index(&self) -> Result<()> {
        self.store.connection()?.execute_batch(&format!(
            "CREATE INDEX IF NOT EXISTS registry_seat_swarm_lifecycle ON kv(
                json_extract(CAST(value AS TEXT),'$.swarm'),
                json_extract(CAST(value AS TEXT),'$.lifecycle'),key) WHERE {SWARM_SEATS};"
        ))?;
        Ok(())
    }
    /// Fresh open members only. A missing index refuses instead of falling back to an account scan.
    pub(crate) fn open_in_swarm(&self, swarm: Ulid) -> Result<Vec<SeatRecord>> {
        valid_swarm(swarm)?;
        let db = self.store.connection()?;
        let mut query = db.prepare(OPEN_SWARM_SEATS)?;
        query
            .query_map([swarm.to_string()], |row| row.get::<_, Vec<u8>>(0))?
            .map(|bytes| Ok(serde_json::from_slice(&bytes?)?))
            .collect()
    }
    pub(crate) fn has_open_swarm_seats(&self, swarm: Ulid) -> Result<bool> {
        valid_swarm(swarm)?;
        let db = self.store.connection()?;
        let mut query = db.prepare_cached(OPEN_SWARM_SEATS)?;
        Ok(query.exists([swarm.to_string()])?)
    }
    pub(crate) fn open_swarm_memberships(
        &self,
        swarms: impl Iterator<Item = Ulid>,
    ) -> Result<Vec<(Ulid, bool, bool)>> {
        let db = self.store.connection()?;
        let mut query = db.prepare_cached(&format!(
            "SELECT EXISTS({OPEN_SWARM_SEATS}), COALESCE(
                (SELECT json_extract(CAST(value AS TEXT),'$.archived') FROM kv WHERE key=?2), 0)"
        ))?;
        swarms
            .map(|swarm| {
                Ok(query.query_row([swarm.to_string(), format!("swarm/{swarm}")], |row| {
                    Ok((swarm, row.get(0)?, row.get(1)?))
                })?)
            })
            .collect()
    }
    /// Operator history remains admissible even when every member is closed.
    pub(crate) fn has_swarm_seats(&self, swarm: Ulid) -> Result<bool> {
        valid_swarm(swarm)?;
        let db = self.store.connection()?;
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM kv INDEXED BY registry_seat_swarm_lifecycle
             WHERE key GLOB 'seat/*' AND json_valid(CAST(value AS TEXT))
               AND json_extract(CAST(value AS TEXT),'$.swarm')=?1)",
            [swarm.to_string()],
            |row| row.get(0),
        )?)
    }
    pub fn swarm(&self, id: Ulid) -> Result<Option<SwarmRecord>> {
        valid_swarm(id)?;
        self.store
            .get(&format!("swarm/{id}"))?
            .map(|bytes| serde_json::from_slice(&bytes).map_err(Into::into))
            .transpose()
    }
    pub fn swarms(&self) -> Result<Vec<SwarmRecord>> {
        Ok(self
            .swarms_with_archived()?
            .into_iter()
            .filter(|record| !record.archived)
            .collect())
    }
    /// Every swarm record. The window needs the archived ones to drop their rows.
    pub fn swarms_with_archived(&self) -> Result<Vec<SwarmRecord>> {
        self.store
            .list("swarm/")?
            .into_iter()
            .map(|(_, bytes)| Ok(serde_json::from_slice(&bytes)?))
            .collect()
    }
    /// Preserve metadata (and therefore legacy-import custody), hiding only an empty swarm.
    pub(crate) fn archive_empty_swarm(&self, id: Ulid) -> Result<SwarmRecord> {
        valid_swarm(id)?;
        let mut db = self.store.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        {
            // A grace past its deadline cannot be undone (see `undo`). Its seat can stay
            // ClosedGrace for good when no exit receipt ever arrives (the process died
            // across a restart), and must not pin the swarm undeletable (2026-12-08).
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(u64::MAX, |d| d.as_millis() as u64);
            let mut query = tx.prepare("SELECT value FROM kv WHERE key GLOB 'seat/*'")?;
            for bytes in query.query_map([], |row| row.get::<_, Vec<u8>>(0))? {
                let record: SeatRecord = serde_json::from_slice(&bytes?)?;
                let undoable = record.lifecycle == Lifecycle::ClosedGrace
                    && record.close.as_ref().is_none_or(|c| now < c.deadline_ms);
                if record.swarm == id && (record.lifecycle == Lifecycle::Open || undoable) {
                    return Err(invalid("swarm still has open or undoable seats"));
                }
            }
        }
        let key = format!("swarm/{id}");
        let bytes: Option<Vec<u8>> = tx
            .query_row("SELECT value FROM kv WHERE key=?1", [&key], |row| {
                row.get(0)
            })
            .optional()?;
        let mut record: SwarmRecord = bytes
            .map(|bytes| serde_json::from_slice(&bytes))
            .transpose()?
            .unwrap_or_else(|| SwarmRecord::new(id));
        if !record.archived {
            record.archived = true;
            record.revision = record
                .revision
                .checked_add(1)
                .ok_or_else(|| invalid("swarm revision exhausted"))?;
        }
        tx.execute("INSERT INTO kv(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", rusqlite::params![key,serde_json::to_vec(&record)?])?;
        tx.commit()?;
        self.routing.invalidate();
        Ok(record)
    }
    /// A new live assignment reopens its swarm in the same transaction as the seat.
    fn activate_swarm(tx: &rusqlite::Transaction<'_>, id: Ulid) -> Result<()> {
        let key = format!("swarm/{id}");
        let bytes: Option<Vec<u8>> = tx
            .query_row("SELECT value FROM kv WHERE key=?1", [&key], |row| {
                row.get(0)
            })
            .optional()?;
        if let Some(bytes) = bytes {
            let mut record: SwarmRecord = serde_json::from_slice(&bytes)?;
            if record.archived {
                record.archived = false;
                record.revision = record
                    .revision
                    .checked_add(1)
                    .ok_or_else(|| invalid("swarm revision exhausted"))?;
                tx.execute(
                    "UPDATE kv SET value=?2 WHERE key=?1",
                    rusqlite::params![key, serde_json::to_vec(&record)?],
                )?;
            }
        }
        Ok(())
    }
    /// A no-op keeps its revision, but still records an explicit initial reset.
    fn change_swarm(
        &self,
        id: Ulid,
        inherit_legacy_workdir: bool,
        change: impl FnOnce(&mut SwarmRecord),
    ) -> Result<SwarmRecord> {
        valid_swarm(id)?;
        let mut db = self.store.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let key = format!("swarm/{id}");
        let bytes: Option<Vec<u8>> = tx
            .query_row("SELECT value FROM kv WHERE key=?1", [&key], |row| {
                row.get(0)
            })
            .optional()?;
        let mut record = match bytes {
            Some(bytes) => serde_json::from_slice(&bytes)?,
            None => {
                let mut record = SwarmRecord::new(id);
                if inherit_legacy_workdir {
                    record.workdir = crate::window_journal::saved_swarm_workdir(&tx, id)?;
                }
                record
            }
        };
        let previous = record.clone();
        record.archived = false;
        change(&mut record);
        if record != previous {
            record.revision = record
                .revision
                .checked_add(1)
                .ok_or_else(|| invalid("swarm revision exhausted"))?;
        }
        tx.execute("INSERT INTO kv(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", rusqlite::params![key, serde_json::to_vec(&record)?])?;
        tx.commit()?;
        self.routing.invalidate();
        Ok(record)
    }
    pub fn rename_swarm(&self, id: Ulid, name: &str) -> Result<SwarmRecord> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
            return Err(invalid("a swarm name is 1 to 64 printable characters"));
        }
        self.change_swarm(id, true, |record| record.name = Some(name.to_owned()))
    }
    pub fn update_swarm_workdir(&self, id: Ulid, path: Option<&str>) -> Result<SwarmRecord> {
        let path = path.map(canonical_workdir).transpose()?;
        self.change_swarm(id, false, |record| record.workdir = path)
    }
    /// Import only absent metadata without probing legacy folders at bootstrap.
    /// Root mounting resolves these paths; explicit metadata edits always win.
    pub(crate) fn import_swarm_workdir(&self, id: Ulid, path: &str) -> Result<()> {
        valid_swarm(id)?;
        if self.swarm(id)?.is_some() {
            return Ok(());
        }
        if !bbt_proto::gui::valid_workdir(path) {
            return Err(invalid(
                "invalid_swarm_workdir: expected an absolute folder path",
            ));
        }
        let record = SwarmRecord {
            workdir: Some(path.to_owned()),
            revision: 1,
            ..SwarmRecord::new(id)
        };
        self.store.connection()?.execute(
            "INSERT INTO kv(key,value) VALUES(?1,?2) ON CONFLICT(key) DO NOTHING",
            rusqlite::params![format!("swarm/{id}"), serde_json::to_vec(&record)?],
        )?;
        self.routing.invalidate();
        Ok(())
    }
    pub fn insert(&self, record: &SeatRecord) -> Result<()> {
        if record.id == Ulid::nil() || record.swarm == Ulid::nil() || record.generation == 0 {
            return Err(invalid("invalid seat identity"));
        }
        let mut db = self.store.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if matches!(record.lifecycle, Lifecycle::Open | Lifecycle::ClosedGrace) {
            Self::activate_swarm(&tx, record.swarm)?;
        }
        tx.execute(
            "INSERT INTO kv VALUES(?1,?2)",
            rusqlite::params![format!("seat/{}", record.id), serde_json::to_vec(record)?],
        )?;
        tx.commit()?;
        self.routing.invalidate();
        Ok(())
    }
    /// Discard only the exact record inserted for a launch with proven no effect.
    pub(crate) fn discard_unstarted(&self, record: &SeatRecord) -> Result<()> {
        self.store.connection()?.execute(
            "DELETE FROM kv WHERE key=?1 AND value=?2",
            rusqlite::params![format!("seat/{}", record.id), serde_json::to_vec(record)?],
        )?;
        self.routing.invalidate();
        Ok(())
    }
    pub fn get(&self, id: Ulid) -> Result<SeatRecord> {
        self.find(id)?.ok_or_else(|| invalid("unknown seat"))
    }
    pub(crate) fn find(&self, id: Ulid) -> Result<Option<SeatRecord>> {
        self.store
            .get(&format!("seat/{id}"))?
            .map(|bytes| serde_json::from_slice(&bytes).map_err(Into::into))
            .transpose()
    }
    pub fn list(&self) -> Result<Vec<SeatRecord>> {
        self.store
            .list("seat/")?
            .into_iter()
            .map(|(_, b)| Ok(serde_json::from_slice(&b)?))
            .collect()
    }
    pub fn update<T>(&self, id: Ulid, f: impl FnOnce(&mut SeatRecord) -> Result<T>) -> Result<T> {
        let mut db = self.store.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let key = format!("seat/{id}");
        let bytes: Vec<u8> =
            tx.query_row("SELECT value FROM kv WHERE key=?1", [&key], |r| r.get(0))?;
        let mut record: SeatRecord = serde_json::from_slice(&bytes)?;
        let result = f(&mut record)?;
        if matches!(record.lifecycle, Lifecycle::Open | Lifecycle::ClosedGrace) {
            Self::activate_swarm(&tx, record.swarm)?;
        }
        tx.execute(
            "UPDATE kv SET value=?2 WHERE key=?1",
            rusqlite::params![key, serde_json::to_vec(&record)?],
        )?;
        tx.commit()?;
        self.routing.invalidate();
        Ok(result)
    }
    /// Only the admitted control owner supplies this seat and generation.
    pub fn set_attention(
        &self,
        id: Ulid,
        generation: u64,
        rule: AttentionRule,
    ) -> Result<AttentionPolicy> {
        self.update(id, |record| {
            if record.generation != generation {
                return Err(invalid("stale attention process generation"));
            }
            let policy = crate::messaging::attention::updated(record.attention.as_ref(), rule)?;
            record.attention = Some(policy.clone());
            Ok(policy)
        })
    }
    /// A seat sets or clears its own focus; at most 200 characters, one line.
    pub fn set_focus(
        &self,
        id: Ulid,
        generation: u64,
        focus: Option<String>,
    ) -> Result<Option<String>> {
        let focus = focus
            .map(|goal| goal.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|goal| !goal.is_empty())
            .map(|goal| goal.chars().take(200).collect::<String>());
        self.update(id, |record| {
            if record.generation != generation {
                return Err(invalid("stale focus process generation"));
            }
            record.focus = focus.clone();
            Ok(focus)
        })
    }
    /// Trusted operator path, distinct from a seat's own MCP mutation.
    /// Only a confirmed publication advances the public registry view.
    pub fn change_attention(&self, id: Ulid, edit: &bbt_proto::gui::AttentionEdit) -> Result<()> {
        self.edit_attention(id, edit).map(drop)
    }
    pub(crate) fn edit_attention(
        &self,
        id: Ulid,
        edit: &bbt_proto::gui::AttentionEdit,
    ) -> Result<AttentionPolicy> {
        self.update(id, |record| {
            if record.generation != edit.generation {
                return Err(invalid("stale attention process generation"));
            }
            let destination = crate::messaging::attention::destination(&edit.destination)?;
            let defaults = crate::messaging::attention::defaults(&record.role);
            let default = if edit.class == bbt_proto::messaging::MessageClass::Event {
                defaults.event
            } else if destination == format!("seats/{id}/inbox") {
                defaults.direct_conversation
            } else {
                defaults.conversation
            };
            let mut policy = record.attention.clone().unwrap_or_default();
            crate::messaging::attention::validate(&policy)?;
            policy
                .rules
                .retain(|rule| rule.destination != destination || rule.class != edit.class);
            if let Some(mode) = edit.mode.filter(|mode| *mode != default) {
                policy = crate::messaging::attention::updated(
                    Some(&policy),
                    AttentionRule {
                        destination,
                        class: edit.class,
                        mode,
                    },
                )?;
            }
            record.attention = (!policy.rules.is_empty()).then(|| policy.clone());
            Ok(policy)
        })
    }
    pub fn close(
        &self,
        id: Ulid,
        generation: u64,
        operation: Ulid,
        position: Position,
        now: u64,
        grace_ms: u64,
    ) -> Result<CloseRecord> {
        if grace_ms > 86_400_000
            || operation == Ulid::nil()
            || position
                .ratios
                .iter()
                .any(|r| !r.is_finite() || *r <= 0. || *r >= 1.)
        {
            return Err(invalid("invalid close window or layout"));
        }
        self.update(id, |record| {
            if record.generation != generation {
                return Err(invalid("process replaced"));
            }
            if let Some(close) = &record.close
                && close.operation == operation
            {
                return Ok(close.clone());
            }
            if record.lifecycle != Lifecycle::Open {
                return Err(invalid("seat already closed"));
            }
            record.lifecycle_revision = record
                .lifecycle_revision
                .checked_add(1)
                .ok_or_else(|| invalid("lifecycle exhausted"))?;
            let close = CloseRecord {
                operation,
                revision: record.lifecycle_revision,
                deadline_ms: now
                    .checked_add(grace_ms)
                    .ok_or_else(|| invalid("deadline overflow"))?,
                position,
            };
            record.lifecycle = Lifecycle::ClosedGrace;
            record.close = Some(close.clone());
            Ok(close)
        })
    }
    pub fn undo(
        &self,
        id: Ulid,
        generation: u64,
        revision: u64,
        layout_revision: u64,
        now: u64,
    ) -> Result<Position> {
        self.update(id, |record| {
            let close = record
                .close
                .as_ref()
                .ok_or_else(|| invalid("seat has no close record"))?;
            if record.generation != generation {
                return Err(invalid("process replaced"));
            }
            if close.revision != revision {
                return Err(invalid("stale close revision"));
            }
            if close.position.layout_revision != layout_revision {
                return Err(invalid("layout conflict"));
            }
            if record.lifecycle != Lifecycle::ClosedGrace || now >= close.deadline_ms {
                return Err(invalid("close window expired"));
            }
            let position = close.position.clone();
            record.lifecycle = Lifecycle::Open;
            record.lifecycle_revision += 1;
            Ok(position)
        })
    }
    /// Supervisor exit receipt, not a speculative clock tick, makes this retained.
    pub fn exited(&self, id: Ulid, generation: u64) -> Result<()> {
        self.update(id, |record| {
            if record.generation != generation {
                return Err(invalid("stale exit generation"));
            }
            if record.lifecycle == Lifecycle::ClosedGrace {
                record.lifecycle = Lifecycle::ClosedRetained;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod mentions_tests {
    use super::*;

    // keeps: a ClosedGrace seat whose undo window has passed never pins its swarm.
    #[test]
    fn an_expired_grace_seat_does_not_block_swarm_delete() {
        let temp = tempfile::tempdir().unwrap();
        let registry = Registry::new(SqliteStore::open(temp.path()).unwrap());
        let swarm = Ulid::from(30);
        let mut seat = SeatRecord::new(Ulid::from(31), swarm, "Ghost", "zsh");
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let grace = |deadline_ms| CloseRecord {
            operation: Ulid::from(32),
            revision: 1,
            deadline_ms,
            position: Position {
                swarm,
                tab: seat.id,
                split_path: vec![],
                ratios: vec![],
                layout_revision: 1,
            },
        };
        seat.lifecycle = Lifecycle::ClosedGrace;
        seat.close = Some(grace(now + 60_000));
        registry.insert(&seat).unwrap();
        let refused = registry.archive_empty_swarm(swarm).unwrap_err();
        assert!(refused.to_string().contains("undoable"), "{refused}");

        registry
            .update(seat.id, |r| {
                r.close = Some(grace(now - 1));
                Ok(())
            })
            .unwrap();
        assert!(registry.archive_empty_swarm(swarm).unwrap().archived);
    }

    // keeps: scoped mentions use a native index, ignore foreign corruption and see legacy writes.
    #[test]
    fn mentions_roster_is_indexed_scoped_and_current_without_a_schema_version_change() {
        let temp = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(temp.path()).unwrap();
        let registry = Registry::new(store.clone());
        let swarm = Ulid::from(20);
        let foreign = Ulid::from(21);
        let local = SeatRecord::new(Ulid::from(1), swarm, "Local", "zsh");
        let mut closed = SeatRecord::new(Ulid::from(2), swarm, "Closed", "zsh");
        closed.lifecycle = Lifecycle::ClosedRetained;
        let mut moved = SeatRecord::new(Ulid::from(3), foreign, "Moved", "zsh");
        for record in [&local, &closed, &moved] {
            registry.insert(record).unwrap();
        }
        {
            let mut db = store.connection().unwrap();
            let tx = db.transaction().unwrap();
            for id in 100u128..1124 {
                let seat = SeatRecord::new(Ulid::from(id), foreign, "Foreign", "zsh");
                tx.execute(
                    "INSERT INTO kv VALUES(?1,?2)",
                    rusqlite::params![
                        format!("seat/{}", seat.id),
                        serde_json::to_vec(&seat).unwrap()
                    ],
                )
                .unwrap();
            }
            tx.execute(
                "INSERT INTO kv VALUES(?1,?2)",
                rusqlite::params![
                    "seat/malformed-foreign",
                    serde_json::to_vec(
                        &serde_json::json!({"swarm":foreign,"lifecycle":"open","role":false})
                    )
                    .unwrap()
                ],
            )
            .unwrap();
            tx.execute(
                "INSERT INTO kv VALUES(?1,?2)",
                rusqlite::params!["seat/invalid-json", b"{invalid-json".as_slice()],
            )
            .unwrap();
            tx.commit().unwrap();
        }
        assert!(
            registry.list().is_err(),
            "ordinary list retains its existing semantics"
        );
        // This is an existing unindexed version-1 account, including bad foreign data.
        registry.prepare_swarm_index().unwrap();
        assert_eq!(
            registry.open_in_swarm(swarm).unwrap().as_slice(),
            std::slice::from_ref(&local)
        );
        let db = store.connection().unwrap();
        let plan: Vec<String> = db
            .prepare(&format!("EXPLAIN QUERY PLAN {OPEN_SWARM_SEATS}"))
            .unwrap()
            .query_map([swarm.to_string()], |row| row.get(3))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        assert!(
            plan.iter()
                .any(|line| line.contains("SEARCH kv USING INDEX registry_seat_swarm_lifecycle")),
            "{plan:?}"
        );
        assert!(
            plan.iter().all(|line| !line.contains("SCAN kv")),
            "{plan:?}"
        );
        println!("mention roster query plan: {plan:?}");
        drop(db);
        // A retained old client knows only kv/version and never rebuilds a name cache.
        let legacy = rusqlite::Connection::open(&store.path).unwrap();
        assert_eq!(
            legacy
                .pragma_query_value::<i64, _>(None, "user_version", |row| row.get(0))
                .unwrap(),
            1
        );
        assert_eq!(
            legacy
                .query_row("SELECT version FROM version", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            1
        );
        let mut renamed = local.clone();
        renamed.name = "Renamed local".into();
        legacy
            .execute(
                "UPDATE kv SET value=?2 WHERE key=?1",
                rusqlite::params![
                    format!("seat/{}", local.id),
                    serde_json::to_vec(&renamed).unwrap()
                ],
            )
            .unwrap();
        assert_eq!(
            registry.open_in_swarm(swarm).unwrap()[0].name,
            "Renamed local"
        );
        registry
            .update(local.id, |seat| {
                seat.lifecycle = Lifecycle::ClosedGrace;
                Ok(())
            })
            .unwrap();
        assert!(registry.open_in_swarm(swarm).unwrap().is_empty());
        assert!(
            registry.has_swarm_seats(swarm).unwrap(),
            "closed history remains admitted"
        );
        moved.swarm = swarm;
        legacy
            .execute(
                "UPDATE kv SET value=?2 WHERE key=?1",
                rusqlite::params![
                    format!("seat/{}", moved.id),
                    serde_json::to_vec(&moved).unwrap()
                ],
            )
            .unwrap();
        assert_eq!(
            registry.open_in_swarm(swarm).unwrap().as_slice(),
            std::slice::from_ref(&moved)
        );
        registry
            .update(moved.id, |seat| {
                seat.swarm = foreign;
                Ok(())
            })
            .unwrap();
        assert!(registry.open_in_swarm(swarm).unwrap().is_empty());
        registry
            .update(closed.id, |seat| {
                seat.lifecycle = Lifecycle::Open;
                Ok(())
            })
            .unwrap();
        assert_eq!(registry.open_in_swarm(swarm).unwrap()[0].id, closed.id);
        assert!(!registry.has_swarm_seats(Ulid::from(22)).unwrap());
    }
}

#[cfg(test)]
mod close_policy_tests {
    use super::*;
    use std::time::Duration;

    // keeps: spec c1-live-seats §4 (durable close/undo, exact grace and Position)
    #[tokio::test(start_paused = true)]
    async fn close_keeps_its_deadline_and_position_across_reopen_and_checks_revisions() {
        let temp = tempfile::tempdir().unwrap();
        let registry = Registry::new(SqliteStore::open(temp.path()).unwrap());
        let mut record = SeatRecord::new(Ulid::new(), Ulid::new(), "fixture", "zsh");
        record.harness_session_id = Some("same-process-session".into());
        registry.insert(&record).unwrap();
        let position = Position {
            swarm: record.swarm,
            tab: Ulid::new(),
            split_path: vec![1, 0],
            ratios: vec![0.35, 0.65],
            layout_revision: 7,
        };
        let origin = tokio::time::Instant::now();
        let now = || 1_000 + (tokio::time::Instant::now() - origin).as_millis() as u64;
        let operation = Ulid::new();
        let close = registry
            .close(record.id, 1, operation, position.clone(), now(), 60_000)
            .unwrap();
        assert_eq!(close.deadline_ms, 61_000);
        assert_eq!(close.operation, operation);
        assert_eq!(close.position, position);
        assert_eq!(
            registry.get(record.id).unwrap().lifecycle,
            Lifecycle::ClosedGrace
        );
        tokio::time::advance(Duration::from_secs(30)).await;
        assert_eq!(
            registry
                .close(record.id, 1, operation, position.clone(), now(), 60_000)
                .unwrap(),
            close
        );
        let registry = Registry::new(SqliteStore::open(temp.path()).unwrap());
        assert_eq!(registry.get(record.id).unwrap().close, Some(close.clone()));
        assert!(
            registry
                .undo(record.id, 1, close.revision, 8, now())
                .is_err()
        );
        assert!(
            registry
                .undo(record.id, 2, close.revision, 7, now())
                .is_err()
        );
        assert!(
            registry
                .undo(record.id, 1, close.revision + 1, 7, now())
                .is_err()
        );
        assert_eq!(
            registry.get(record.id).unwrap().lifecycle,
            Lifecycle::ClosedGrace
        );
        assert_eq!(
            registry
                .undo(record.id, 1, close.revision, 7, now())
                .unwrap(),
            position
        );
        let restored = registry.get(record.id).unwrap();
        assert_eq!(restored.lifecycle, Lifecycle::Open);
        assert_eq!(restored.generation, 1);
        assert_eq!(restored.harness_session_id, record.harness_session_id);
        assert_eq!(restored.close, Some(close));
    }

    // keeps: invariant restart-keeps-state (retained close survives reopening)
    #[tokio::test(start_paused = true)]
    async fn expired_undo_is_refused_and_only_the_exit_receipt_makes_the_seat_retained() {
        let temp = tempfile::tempdir().unwrap();
        let registry = Registry::new(SqliteStore::open(temp.path()).unwrap());
        let record = SeatRecord::new(Ulid::new(), Ulid::new(), "fixture", "zsh");
        registry.insert(&record).unwrap();
        let position = Position {
            swarm: record.swarm,
            tab: Ulid::new(),
            split_path: vec![1, 0],
            ratios: vec![0.35, 0.65],
            layout_revision: 7,
        };
        let origin = tokio::time::Instant::now();
        let close = registry
            .close(record.id, 1, Ulid::new(), position, 0, 60_000)
            .unwrap();
        tokio::time::advance(Duration::from_secs(60)).await;
        let elapsed = (tokio::time::Instant::now() - origin).as_millis() as u64;
        assert!(
            registry
                .undo(record.id, 1, close.revision, 7, elapsed)
                .is_err()
        );
        assert_eq!(
            registry.get(record.id).unwrap().lifecycle,
            Lifecycle::ClosedGrace
        );
        registry.exited(record.id, 1).unwrap();
        let registry = Registry::new(SqliteStore::open(temp.path()).unwrap());
        let retained = registry.get(record.id).unwrap();
        assert_eq!(retained.lifecycle, Lifecycle::ClosedRetained);
        assert_eq!(retained.generation, 1);
        assert_eq!(retained.close, Some(close));
        assert!(registry.undo(record.id, 1, 1, 7, elapsed).is_err());
    }
}

pub(crate) mod dream_read;
