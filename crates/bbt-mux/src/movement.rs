// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

//! Read the harness's disposable log index and any records appended since
//! its last Python query. Never advance the index or send log bodies to UI.
use bbt_proto::gui::{Movement, MovementBin, MovementSession};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Seek, SeekFrom},
    path::Path,
    time::SystemTime,
};

const BIN: u64 = 600_000;
const DAY: u64 = BIN * 144;

pub fn snapshot() -> Result<Movement, String> {
    let home = std::env::home_dir()
        .ok_or("missing home")?
        .join(".bboxy450-harness");
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis() as u64;
    read(&home, now).map_err(|e| e.to_string())
}

fn read(home: &Path, now: u64) -> Result<Movement, Box<dyn std::error::Error>> {
    let start = now.saturating_sub(DAY);
    let index = home.join("sql/sessions-v1.sqlite");
    let db = index
        .exists()
        .then(|| Connection::open_with_flags(index, OpenFlags::SQLITE_OPEN_READ_ONLY))
        .transpose()?;
    let mut paths = Vec::new();
    for entry in fs::read_dir(home.join("sessions"))? {
        let file = entry?;
        let path = file.path();
        if path.extension().is_none_or(|ext| ext != "jsonl") || !file.file_type()?.is_file() {
            continue;
        }
        let modified = file
            .metadata()?
            .modified()?
            .duration_since(SystemTime::UNIX_EPOCH)?
            .as_millis() as u64;
        if modified >= start {
            paths.push((modified, path));
        }
    }
    paths.sort_unstable_by(|a, b| b.cmp(a));
    let mut sessions = Vec::new();
    for (_, path) in paths.into_iter().take(256) {
        let Some(session) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| s.len() <= 64)
        else {
            continue;
        };
        let mut bins = BTreeMap::new();
        let mut last = None;
        let mut record = |ms: u64, ty: &str, kind: Option<&str>, status: Option<&str>| {
            if !(start..=now).contains(&ms) {
                return;
            }
            last = Some(ms.max(last.unwrap_or(0)));
            let index = ((ms - start) / BIN).min(143) as u8;
            let bin = bins.entry(index).or_insert_with(|| MovementBin {
                index,
                ..Default::default()
            });
            match (ty, kind) {
                ("item_started", Some("tool_call")) => bin.calls += 1,
                ("item_started", Some("agent_message")) => bin.messages += 1,
                ("item_started", Some("question")) => bin.questions += 1,
                ("item_completed", Some("tool_call"))
                    if matches!(status, Some("failed" | "error")) =>
                {
                    bin.failed += 1
                }
                _ => {}
            }
        };
        let mut offset = 0;
        if let Some(db) = &db {
            // Offset and indexed rows must come from the same WAL snapshot.
            let tx = db.unchecked_transaction()?;
            offset = tx
                .query_row(
                    "SELECT offset FROM files WHERE session=?1",
                    [session],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?
                .unwrap_or(0)
                .try_into()?;
            let mut stmt = tx.prepare(
                "SELECT ts_ms,type,kind,status FROM log
                 WHERE session=?1 AND ts_ms BETWEEN ?2 AND ?3",
            )?;
            let mut rows = stmt.query(rusqlite::params![
                session,
                i64::try_from(start)?,
                i64::try_from(now)?
            ])?;
            while let Some(row) = rows.next()? {
                record(
                    row.get::<_, i64>(0)?.try_into()?,
                    row.get_ref(1)?.as_str()?,
                    row.get_ref(2)?.as_str_or_null()?,
                    row.get_ref(3)?.as_str_or_null()?,
                );
            }
        }
        let mut file = fs::File::open(path.as_path())?;
        file.seek(SeekFrom::Start(offset))?;
        let mut input = BufReader::new(file);
        let mut line = String::new();
        loop {
            line.clear();
            if input.read_line(&mut line)? == 0 || !line.ends_with('\n') {
                break;
            }
            let Ok(row) = serde_json::from_str::<serde_json::Value>(&line) else {
                continue;
            };
            let e = &row["event"];
            if let (Some(ms), Some(ty)) = (row["ts_ms"].as_u64(), e["type"].as_str()) {
                record(
                    ms,
                    ty,
                    e["kind"].as_str().or_else(|| e["body"]["kind"].as_str()),
                    e["status"]["status"].as_str(),
                );
            }
        }
        if let Some(last_ms) = last {
            sessions.push(MovementSession {
                session: session.into(),
                last_ms,
                bins: bins.into_values().collect(),
            });
        }
    }
    // Birth order, newest on top: a session id is a ULID, so a row keeps its place while others work.
    // Sorting by last activity made rows overtake each other every second (operator, 2026-12-28).
    sessions.sort_by(|a, b| b.session.cmp(&a.session));
    Ok(Movement {
        now_ms: now,
        sessions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn movement_index_and_live_tail_count_starts_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("sessions")).unwrap();
        fs::create_dir(root.join("sql")).unwrap();
        let db = Connection::open(root.join("sql/sessions-v1.sqlite")).unwrap();
        db.execute_batch(
            "CREATE TABLE files(session,offset);
            CREATE TABLE log(session,ts_ms,type,kind,status);
            INSERT INTO files VALUES ('A',0);
            INSERT INTO log VALUES ('A',1,'item_started','question',NULL),
            ('A',2,'item_started','tool_call',NULL),
            ('A',600002,'item_completed','tool_call','failed');",
        )
        .unwrap();
        let a = root.join("sessions/A.jsonl");
        fs::write(&a, "").unwrap();
        fs::write(
            root.join("sessions/B.jsonl"),
            "{\"ts_ms\":800000,\"event\":{\"type\":\"item_started\",\"kind\":\"agent_message\"}}\n",
        )
        .unwrap();
        let rows = read(root, DAY + 2).unwrap().sessions;
        assert_eq!(rows[0].session, "B");
        assert_eq!(rows[0].bins[0].messages, 1);
        assert_eq!(rows[1].bins[0].calls, 1);
        assert_eq!(rows[1].bins[0].questions, 0);
        assert_eq!(rows[1].bins[1].failed, 1);
        fs::write(
            a,
            "{\"ts_ms\":86400002,\"event\":{\"type\":\"item_started\",\"kind\":\"question\"}}\n",
        )
        .unwrap();
        let rows = read(root, DAY + 2).unwrap().sessions;
        // A is now the most recently active, and still below B: rows never overtake.
        assert!(rows[1].last_ms > rows[0].last_ms);
        assert_eq!(rows[1].session, "A");
        assert_eq!(rows[1].bins.last().unwrap().index, 143);
        assert_eq!(rows[1].bins.last().unwrap().questions, 1);
    }
}
