// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

//! Seven days of recorded work for the Movement views: task steps, receipts,
//! commits and artifacts. Every store is attached read-only; nothing is
//! written and no document body leaves this module. Used by the private
//! preview only: these rows are not on the GUI wire yet.
use rusqlite::{Connection, OpenFlags};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::SystemTime,
};

pub const DAY: u64 = 86_400_000;
pub const WEEK: u64 = 7 * DAY;
/// Brief, Claim, Report, Exit 0, Main, Artifact, Accept.
pub const STEPS: usize = 7;
pub const RUNGS: [&str; 5] = [
    "sender-stored",
    "recipient-stored",
    "native-queued",
    "hinted",
    "application-acknowledged",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    Task,
    Claim,
    Report,
    Accept,
    Done,
    Rejected,
    Commit,
    Doc,
    Message,
    Spawn,
}

/// One recorded event. `seat` is empty when the record names no seat.
#[derive(Debug, Clone)]
pub struct Mark {
    pub ts_ms: u64,
    pub seat: String,
    pub kind: MarkKind,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Step {
    /// No record.
    #[default]
    Missing,
    /// A record exists.
    Recorded,
    /// Something names it, but the record itself is absent.
    Claimed,
    Failed,
}

#[derive(Debug, Clone, Default)]
pub struct TaskRow {
    pub path: String,
    pub time_ms: u64,
    /// When it was closed; 0 while open.
    pub done_ms: u64,
    /// Done with no earlier claim in this root: an import, not work.
    pub imported: bool,
    pub steps: [Step; STEPS],
}

#[derive(Debug, Clone)]
pub struct Receipt {
    pub ts_ms: u64,
    pub seat: String,
    pub rung: u8,
    pub wake: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trailer {
    Task,
    Asked,
    None,
}

#[derive(Debug, Clone)]
pub struct Commit {
    pub ts_ms: u64,
    pub repo: String,
    pub area: String,
    pub added: u32,
    pub removed: u32,
    pub trailer: Trailer,
    pub task: String,
}

#[derive(Debug, Clone, Copy)]
pub struct Artifact {
    pub ts_ms: u64,
    pub reported: bool,
    pub claimed: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Activity {
    pub now_ms: u64,
    pub marks: Vec<Mark>,
    pub tasks: Vec<TaskRow>,
    pub receipts: Vec<Receipt>,
    pub commits: Vec<Commit>,
    /// Artifact updates per UTC day, as (day index, count), oldest first.
    pub artifact_days: Vec<(u64, u32)>,
    pub artifacts: Vec<Artifact>,
    pub artifact_total: u32,
}

/// A task document: path, status, verify exit, has an assignee, names a
/// report, last update, and the commit its report names.
type Doc = (
    String,
    Option<String>,
    Option<i64>,
    bool,
    bool,
    u64,
    Option<String>,
);

pub fn snapshot() -> Result<Activity, String> {
    let run = std::env::home_dir()
        .ok_or("missing home")?
        .join("Library/Application Support/bboxy450-term/run");
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis() as u64;
    let repo = std::env::current_dir().map_err(|e| e.to_string())?;
    read(&run, &repo, now).map_err(|e| e.to_string())
}

/// The stores among `run/<prefix>*`, most recently written first.
fn recent(run: &Path, prefix: &str) -> Vec<(SystemTime, PathBuf)> {
    let mut found: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(run)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .filter_map(|e| {
            let at = e
                .path()
                .join("events.sqlite")
                .metadata()
                .ok()?
                .modified()
                .ok()?;
            Some((at, e.path()))
        })
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    found
}

fn attach(db: &Connection, name: &str, file: PathBuf) -> rusqlite::Result<bool> {
    if !file.exists() {
        return Ok(false);
    }
    let uri = format!(
        "file:{}?mode=ro",
        file.display().to_string().replace(' ', "%20")
    );
    db.execute(&format!("ATTACH DATABASE ?1 AS {name}"), [uri])?;
    Ok(true)
}

fn commits(repo: &Path, name: &str, out: &mut Vec<Commit>) {
    let Ok(log) = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args([
            "log",
            "origin/main",
            "--since=7 days ago",
            "--numstat",
            "--format=@%ct\x1f%(trailers:key=Task,valueonly,separator=;)\x1f%(trailers:key=Asked,valueonly,separator=;)",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return;
    };
    let mut areas: BTreeMap<String, u32> = BTreeMap::new();
    let close = |out: &mut Vec<Commit>, areas: &mut BTreeMap<String, u32>| {
        if let Some(last) = out
            .last_mut()
            .filter(|c| c.area.is_empty() && c.repo == name)
        {
            last.area = areas
                .iter()
                .max_by_key(|(_, n)| **n)
                .map_or("—".into(), |(a, _)| a.clone());
        }
        areas.clear();
    };
    for line in String::from_utf8_lossy(&log.stdout).lines() {
        if let Some(head) = line.strip_prefix('@') {
            close(out, &mut areas);
            let mut f = head.split('\x1f');
            let ts = f.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0) * 1000;
            let task = f.next().unwrap_or("").trim().to_string();
            let asked = !f.next().unwrap_or("").trim().is_empty();
            out.push(Commit {
                ts_ms: ts,
                repo: name.into(),
                area: String::new(),
                added: 0,
                removed: 0,
                trailer: if !task.is_empty() {
                    Trailer::Task
                } else if asked {
                    Trailer::Asked
                } else {
                    Trailer::None
                },
                task: task.trim_end_matches(".den").trim_end_matches(".md").into(),
            });
        } else if let Some(c) = out.last_mut() {
            let mut f = line.split('\t');
            let (Some(a), Some(b), Some(path)) = (f.next(), f.next(), f.next()) else {
                continue;
            };
            c.added += a.parse::<u32>().unwrap_or(0);
            c.removed += b.parse::<u32>().unwrap_or(0);
            let mut parts = path.split('/');
            let first = parts.next().unwrap_or("");
            let area = match (first, parts.next()) {
                ("crates", Some(name)) => name
                    .trim_start_matches("bboxy450-")
                    .trim_start_matches("bbt-")
                    .to_string(),
                (_, None) => "build".into(),
                _ => first.to_string(),
            };
            *areas.entry(area).or_default() += 1;
        }
    }
    close(out, &mut areas);
}

// Finder launches in /. Use the registered Singularity checkout for the
// Singularity and harness charts unless launched from an explicit project.
fn project_dir(run: &Path, cwd: &Path) -> rusqlite::Result<PathBuf> {
    let account = run.join("account/object.sqlite");
    if cwd.join(".bboxy").is_dir() || !account.is_file() {
        return Ok(cwd.to_owned());
    }
    let db = Connection::open_with_flags(account, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query = db.prepare(
        "select distinct json_extract(cast(value as text), '$.workdir') as dir
         from kv where key like 'swarm/%' and dir is not null
         and not coalesce(json_extract(cast(value as text), '$.archived'), 0) order by dir",
    )?;
    for dir in query.query_map([], |row| row.get::<_, String>(0))? {
        let dir = PathBuf::from(dir?);
        if dir.is_absolute()
            && dir.join("crates/bboxy450-term/Cargo.toml").is_file()
            && dir.join(".bboxy").is_dir()
        {
            return Ok(dir);
        }
    }
    Ok(cwd.to_owned())
}

fn read(run: &Path, repo: &Path, now: u64) -> crate::store::Result<Activity> {
    let from = now.saturating_sub(WEEK);
    let db = Connection::open_in_memory_with_flags(
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_URI,
    )?;
    let mut a = Activity {
        now_ms: now,
        ..Default::default()
    };
    let project = project_dir(run, repo)?;
    let repo = project.as_path();
    let root = repo
        .join(".bboxy")
        .canonicalize()
        .ok()
        .map(|path| crate::knowledge::roots::root_identity(&path))
        .transpose()?;
    let index = root.as_ref().map(|id| run.join(format!("index-{id}")));
    // Per task path: [claimed, reported, accepted, done, rejected] timestamps.
    let mut seen: BTreeMap<String, [u64; 5]> = BTreeMap::new();
    let key = |path: &str| {
        path.trim_end_matches(".den")
            .trim_end_matches(".md")
            .to_string()
    };

    if attach(&db, "account", run.join("account/events.sqlite"))? {
        let mut q = db.prepare(
            "select ts, subject, json_extract(p,'$.payload.to'), json_extract(p,'$.payload.path'),
               json_extract(p,'$.payload.knowledge_root_id'), coalesce(json_extract(p,'$.seat'), json_extract(p,'$.payload.seat'))
             from (select ts, subject, cast(payload as text) p from account.events
                   where ts > ?1 and (subject like 'task/%/status' or subject = 'mux/seat_spawned')) order by ts",
        )?;
        let mut rows = q.query([from as i64])?;
        while let Some(r) = rows.next()? {
            let ts = r.get::<_, i64>(0)? as u64;
            let subject: String = r.get(1)?;
            let seat: Option<String> = r.get(5)?;
            let seat = seat.unwrap_or_default();
            if subject == "mux/seat_spawned" {
                a.marks.push(Mark {
                    ts_ms: ts,
                    seat,
                    kind: MarkKind::Spawn,
                });
                continue;
            }
            let (to, path, event_root): (Option<String>, Option<String>, Option<String>) =
                (r.get(2)?, r.get(3)?, r.get(4)?);
            // Task events span every knowledge root on the account; count this root only.
            if root.is_none() || event_root != root {
                continue;
            }
            let (slot, kind) = match to.as_deref() {
                Some("open") => (None, MarkKind::Task),
                Some("claimed") => (Some(0), MarkKind::Claim),
                Some("reported") => (Some(1), MarkKind::Report),
                Some("accepted") => (Some(2), MarkKind::Accept),
                Some("done") => (Some(3), MarkKind::Done),
                Some("rejected") => (Some(4), MarkKind::Rejected),
                _ => continue,
            };
            if let (Some(slot), Some(path)) = (slot, path) {
                seen.entry(key(&path)).or_default()[slot] = ts;
            }
            a.marks.push(Mark {
                ts_ms: ts,
                seat,
                kind,
            });
        }
    }

    // Every swarm written this week, within SQLite's limit of ten attached stores.
    let week = SystemTime::now() - std::time::Duration::from_millis(WEEK);
    for (n, (_, swarm)) in recent(run, "swarm-")
        .into_iter()
        .filter(|(at, _)| *at > week)
        .take(6)
        .enumerate()
    {
        if !attach(&db, &format!("swarm{n}"), swarm.join("events.sqlite"))? {
            continue;
        }
        let mut q = db.prepare(&format!(
            "select ts, json_extract(p,'$.payload.recipient'), json_extract(p,'$.payload.sender'),
               json_extract(p,'$.payload.evidence'), json_extract(p,'$.payload.wake')
             from (select ts, cast(payload as text) p from swarm{n}.events where ts > ?1 and subject like '%/receipt') order by ts"
        ))?;
        let mut rows = q.query([from as i64])?;
        while let Some(r) = rows.next()? {
            let ts = r.get::<_, i64>(0)? as u64;
            let (to, sender, evidence, wake): (
                Option<String>,
                Option<String>,
                Option<String>,
                Option<String>,
            ) = (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
            let Some(rung) = RUNGS.iter().position(|x| Some(*x) == evidence.as_deref()) else {
                continue;
            };
            if rung == 0 {
                a.marks.push(Mark {
                    ts_ms: ts,
                    seat: sender.unwrap_or_default(),
                    kind: MarkKind::Message,
                });
            }
            if let Some(seat) = to {
                a.receipts.push(Receipt {
                    ts_ms: ts,
                    seat,
                    rung: rung as u8,
                    wake: wake.as_deref() == Some("now"),
                });
            }
        }
    }

    let mut reports: BTreeMap<String, Option<i64>> = BTreeMap::new();
    let mut docs: Vec<Doc> = Vec::new();
    if let Some(index) = &index {
        if attach(&db, "kb", index.join("events.sqlite"))? {
            let mut q = db.prepare(
                "select ts, json_extract(cast(payload as text),'$.seat') from kb.events
                 where ts > ?1 and subject like 'doc/%/written' order by ts",
            )?;
            let mut rows = q.query([from as i64])?;
            while let Some(r) = rows.next()? {
                let seat: Option<String> = r.get(1)?;
                a.marks.push(Mark {
                    ts_ms: r.get::<_, i64>(0)? as u64,
                    seat: seat.unwrap_or_default(),
                    kind: MarkKind::Doc,
                });
            }
        }
        if attach(&db, "state", index.join("object.sqlite"))? {
            const MS: &str =
                "cast(strftime('%s', json_extract(v,'$.metadata.{}')) as integer) * 1000";
            let mut q = db.prepare(
                "select json_extract(v,'$.metadata.task'), json_extract(v,'$.metadata.verify.exit_code')
                 from (select cast(value as text) v from state.kv where key like 'doc/reports/%')",
            )?;
            let mut rows = q.query([])?;
            while let Some(r) = rows.next()? {
                let task: Option<String> = r.get(0)?;
                if let Some(task) = task {
                    reports.insert(
                        key(task.trim_start_matches("[[").trim_end_matches("]]")),
                        r.get(1)?,
                    );
                }
            }
            let mut q = db.prepare(&format!(
                "select json_extract(v,'$.path'), json_extract(v,'$.metadata.status'), json_extract(v,'$.metadata.verify_result.exit_code'),
                   json_extract(v,'$.metadata.assignee') is not null, json_extract(v,'$.metadata.report.report') is not null,
                   coalesce({}, 0), json_extract(v,'$.metadata.report.commit')
                 from (select cast(value as text) v from state.kv where key like 'doc/tasks/%' or key like 'doc/bugs/%')",
                MS.replace("{}", "updated")
            ))?;
            let mut rows = q.query([])?;
            while let Some(r) = rows.next()? {
                let path: Option<String> = r.get(0)?;
                if let Some(path) = path {
                    docs.push((
                        key(&path),
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get::<_, i64>(5)? as u64,
                        r.get(6)?,
                    ));
                }
            }
            let mut q = db.prepare(&format!(
                "select t, grade = 'reported', coalesce(claimed, 0) from (select {} t, json_extract(v,'$.metadata.grade') grade,
                   json_extract(v,'$.metadata.claimed') claimed from (select cast(value as text) v from state.kv where key like 'doc/artifacts/%'))
                 where t is not null order by t",
                MS.replace("{}", "updated")
            ))?;
            let mut rows = q.query([])?;
            let mut days: BTreeMap<u64, u32> = BTreeMap::new();
            while let Some(r) = rows.next()? {
                let ts = r.get::<_, i64>(0)? as u64;
                a.artifact_total += 1;
                if ts + 45 * DAY > now {
                    *days.entry(ts / DAY).or_default() += 1;
                }
                if ts > from {
                    a.artifacts.push(Artifact {
                        ts_ms: ts,
                        reported: r.get(1)?,
                        claimed: r.get(2)?,
                    });
                }
            }
            a.artifact_days = days.into_iter().collect();
        }
    }

    commits(repo, "singularity", &mut a.commits);
    commits(
        &repo.join("crates/bboxy450-harness"),
        "harness",
        &mut a.commits,
    );
    a.commits.retain(|c| c.ts_ms > from && c.ts_ms <= now);
    for c in &a.commits {
        a.marks.push(Mark {
            ts_ms: c.ts_ms,
            seat: String::new(),
            kind: MarkKind::Commit,
        });
    }
    a.marks.sort_by_key(|m| m.ts_ms);
    a.receipts.sort_by_key(|x| x.ts_ms);

    for (path, status, exit, assigned, names_report, updated, report_commit) in docs {
        let at = seen.get(&path).copied().unwrap_or_default();
        let last = at.into_iter().max().unwrap_or(0).max(updated);
        if last <= from {
            continue;
        }
        let report = reports.get(&path);
        let exit = exit.or(report.copied().flatten());
        let landed = a
            .commits
            .iter()
            .any(|c| c.trailer == Trailer::Task && c.task == path);
        let mark = |on: bool, named: bool| match (on, named) {
            (true, _) => Step::Recorded,
            (false, true) => Step::Claimed,
            _ => Step::Missing,
        };
        a.tasks.push(TaskRow {
            time_ms: last,
            done_ms: at[3],
            imported: at[3] > 0 && !(at[0] > 0 && at[0] < at[3]),
            steps: [
                Step::Recorded,
                mark(at[0] > 0, assigned),
                mark(report.is_some(), names_report),
                match exit {
                    Some(0) => Step::Recorded,
                    Some(_) => Step::Failed,
                    None => Step::Missing,
                },
                mark(landed, report_commit.is_some()),
                // No record links an artifact to its task yet.
                Step::Missing,
                if at[4] > 0 || status.as_deref() == Some("rejected") {
                    Step::Failed
                } else {
                    mark(at[2] > 0, status.as_deref() == Some("accepted"))
                },
            ],
            path,
        });
    }
    a.tasks
        .sort_by(|x, y| y.imported.cmp(&x.imported).then(x.time_ms.cmp(&y.time_ms)));
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn movement_activity_counts_this_root_and_marks_imports() {
        let dir = tempfile::tempdir().unwrap();
        let run = dir.path();
        let now = 30 * DAY;
        for sub in ["account", "index-other", "swarm-S"] {
            std::fs::create_dir(run.join(sub)).unwrap();
        }
        // Finder launches outside the repository. A different store was touched last.
        let repo = run.join("project");
        std::fs::create_dir_all(repo.join("crates/bboxy450-term")).unwrap();
        std::fs::write(repo.join("crates/bboxy450-term/Cargo.toml"), "").unwrap();
        std::fs::create_dir(repo.join(".bboxy")).unwrap();
        let root =
            crate::knowledge::roots::root_identity(&repo.join(".bboxy").canonicalize().unwrap())
                .unwrap();
        let account = Connection::open(run.join("account/object.sqlite")).unwrap();
        account
            .execute_batch("create table kv(key, value)")
            .unwrap();
        account
            .execute(
                "insert into kv values ('swarm/S', json_object('workdir', ?1))",
                [repo.to_str().unwrap()],
            )
            .unwrap();
        let index = format!("index-{root}");
        std::fs::create_dir(run.join(&index)).unwrap();
        let events = |sub: &str, rows: &[(u64, &str, &str)]| {
            let db = Connection::open(run.join(sub).join("events.sqlite")).unwrap();
            db.execute_batch("CREATE TABLE events(seq integer primary key, ts, subject, payload)")
                .unwrap();
            for (ts, subject, payload) in rows {
                db.execute(
                    "insert into events(ts, subject, payload) values (?1, ?2, ?3)",
                    (*ts as i64, subject, payload),
                )
                .unwrap();
            }
        };
        let status = |to: &str, path: &str, root: &str| {
            format!(
                "{{\"seat\":\"A\",\"payload\":{{\"to\":\"{to}\",\"path\":\"tasks/{path}.den\",\"knowledge_root_id\":\"{root}\"}}}}"
            )
        };
        let t = now - DAY;
        events(&index, &[(t, "doc/1/written", "{\"seat\":\"A\"}")]);
        events(
            "account",
            &[
                (t, "task/1/status", &status("claimed", "worked", &root)),
                (t + 1, "task/1/status", &status("done", "worked", &root)),
                (t + 2, "task/2/status", &status("done", "imported", &root)),
                (
                    t + 3,
                    "task/3/status",
                    &status("done", "elsewhere", "other"),
                ),
            ],
        );
        events(
            "swarm-S",
            &[(
                t,
                "seat/B/receipt",
                "{\"payload\":{\"recipient\":\"B\",\"sender\":\"A\",\"evidence\":\"hinted\",\"wake\":\"now\"}}",
            )],
        );
        let kv = Connection::open(run.join(&index).join("object.sqlite")).unwrap();
        kv.execute_batch(
            "CREATE TABLE kv(key, value);
             insert into kv values ('doc/tasks/worked.den', '{\"path\":\"tasks/worked.den\",\"metadata\":{\"status\":\"done\",\"verify_result\":{\"exit_code\":0}}}'),
               ('doc/tasks/imported.den', '{\"path\":\"tasks/imported.den\",\"metadata\":{\"status\":\"done\"}}'),
               ('doc/artifacts/x', '{\"metadata\":{\"updated\":\"1970-01-30T00:00:00Z\",\"grade\":\"reported\"}}');",
        )
        .unwrap();
        events("index-other", &[]);
        let explicit = run.join("elsewhere");
        std::fs::create_dir_all(explicit.join(".bboxy")).unwrap();
        assert_eq!(project_dir(run, &explicit).unwrap(), explicit);
        assert_eq!(project_dir(run, run).unwrap(), repo);
        let a = read(run, run, now).unwrap();
        assert_eq!(a.tasks.len(), 2, "the other root's task is not counted");
        let worked = a.tasks.iter().find(|t| t.path == "tasks/worked").unwrap();
        assert!(!worked.imported);
        assert_eq!(worked.steps[1], Step::Recorded);
        assert_eq!(worked.steps[3], Step::Recorded);
        assert_eq!(worked.steps[5], Step::Missing, "null stays null");
        assert!(
            a.tasks
                .iter()
                .find(|t| t.path == "tasks/imported")
                .unwrap()
                .imported
        );
        assert_eq!(a.receipts.len(), 1);
        assert_eq!((a.receipts[0].rung, a.receipts[0].wake), (3, true));
        assert_eq!(a.artifacts.len(), 1);
        assert!(a.artifacts[0].reported);
        assert_eq!(
            a.marks.iter().filter(|m| m.kind == MarkKind::Done).count(),
            2
        );
    }
}
