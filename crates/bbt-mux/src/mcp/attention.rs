// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Own-seat attention tools; receiver identity comes only from admission.
//!
//! # Focus and attention
//!
//! Two words, two meanings, one home (this file):
//!
//! - **Focus** is what the seat is working on right now: one line the seat sets
//!   itself (`attention_set {focus}`, Python `focus.set`). It is a statement, not a
//!   claim: it changes neither wakes nor who owns a task.
//! - **Attention** is everything the seat is accountable for: its live tasks, read
//!   from the task records that name it (`knowledge::views::live_tasks`), never
//!   from a list kept beside them. A task leaves attention when it is closed.
//!   The wake rules (`policy`) only decide which messages interrupt the seat.
//!
//! A task in attention that the focus does not name is **due**: the seat set it
//! aside, so the wake says what it owes on it (`due`).
//!
//! `brief` is the text a wake carries in front of its message, and its format is
//! the contract every harness reads:
//!
//! ```text
//! <seat-attention>Focus: "A". 2 live tasks, nothing due: "A" (claimed, your focus); "B" (reported, awaiting acceptance).</seat-attention>
//! <seat-attention>
//! Focus: "A"
//! Due before anything else:
//! - "B" (claimed): what to do next
//! Also in attention: "A" (claimed, your focus)
//! </seat-attention>
//! <seat-attention>Focus: "F". Your tasks could not be read (why): what to do.</seat-attention>
//! ```
//!
//! `Focus:` is `none` when unset. Each task in attention is its quoted title (cut at
//! sixty characters), its status, and `your focus`, `awaiting acceptance` or
//! `awaiting close` where that holds; at most five, then `+N more`. A harness shows the block as it likes and keeps the
//! stored text as sent.

use bbt_proto::registry::AttentionRule;
use serde_json::{Value, json};

use super::{Call, tools};
use crate::{messaging::attention, registry::SeatRecord};

pub(crate) enum Request {
    /// `wake`: the caller is a wake; `result`: a python result. Either way
    /// `reminder.brief` is null when that caller already said it (`gate`).
    Get { wake: bool, result: bool },
    Set(Change),
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Get {
    #[serde(default)]
    wake: bool,
    #[serde(default)]
    result: bool,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
pub(crate) enum Change {
    Focus(Focus),
    Override(AttentionRule),
    Reset(Reset),
}

/// `{"focus": "goal"}` sets the seat's focus; `{"focus": null}` clears it.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Focus {
    pub focus: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reset {
    pub destination: String,
    pub class: bbt_proto::messaging::MessageClass,
    #[serde(rename = "mode")]
    _mode: DefaultMode,
}

#[derive(serde::Deserialize)]
enum DefaultMode {
    #[serde(rename = "default")]
    Default,
}

pub(crate) fn handles(name: &str) -> bool {
    matches!(name, "attention_get" | "attention_set")
}

pub(crate) fn catalogue() -> Vec<Value> {
    [
        (
            "attention_get",
            "Focus is what you are working on right now; attention is everything you are accountable for: your live tasks. Read your focus, live tasks, receiver-owned wake overrides, role defaults and durable automatic wake circuit state. A wake carries your focus, the tasks in your attention and what is due on them when you have not heard them: when they changed, when something due waited past its cooldown, and at least every half hour. Self-authored messages never wake you; a tripped circuit retains peer messages in your inbox until a fresh direct operator conversation resets it.",
            json!({"wake":{"type":"boolean","description":"Ask as a wake does: reminder.brief is null when a wake already said it."},
                "result":{"type":"boolean","description":"Ask as a python result does: reminder.brief is null when a result already said it. A result never silences a wake."}}),
            json!([]),
            true,
        ),
        (
            "attention_set",
            "Set your focus ({focus: what you are working on right now}, or null to clear; it never changes what you are accountable for), or set one destination and class to wake, inbox or digest for your own seat only. Use default to remove that override. Operator conversation always wakes. Peer delegation and own-thread replies override receiver policy, subject to the automatic wake circuit breaker. Self-authored messages stay in the inbox. Policy edits cannot reset the breaker. This never mutes traffic or changes channel grants.",
            json!({
                "focus":{"type":["string","null"],"maxLength":200},
                "destination":{"type":"string","minLength":1,"maxLength":230},
                "class":{"enum":["conversation","event"]},
                "mode":{"enum":["wake","inbox","digest","default"]}
            }),
            json!([]),
            false,
        ),
    ]
    .into_iter()
    .map(|(name, description, properties, required, read)| {
        json!({"name":name,"description":description,
            "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
            "outputSchema":{"type":"object","additionalProperties":true},
            "annotations":{"readOnlyHint":read,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}})
    })
    .collect()
}

pub(crate) fn prepare(call: &Call) -> Result<Request, String> {
    match call.tool.as_str() {
        "attention_get" => {
            let Get { wake, result } = tools::parse(&call.args)?;
            Ok(Request::Get { wake, result })
        }
        "attention_set" => Ok(Request::Set(tools::parse(&call.args)?)),
        _ => Err("unknown attention tool".into()),
    }
}

/// A seat's live tasks from `knowledge::views::live_tasks`, or why they could
/// not be read. A failed read is said, never shown as "no tasks".
pub(crate) type LiveTasks = Result<Value, String>;

/// While the task index settles after a write it cannot answer; a wake waits for
/// it (logic `pump_messages`) and a direct read says so.
pub(crate) const SETTLING: &str = "settling";

/// `tasks` is the seat's live tasks from `knowledge::views::live_tasks`: the task
/// records' assignee, not a list kept beside them.
pub(crate) fn view(record: &SeatRecord, tasks: LiveTasks) -> Result<Value, String> {
    if let Some(policy) = &record.attention {
        attention::validate(policy).map_err(|e| e.to_string())?;
    }
    let mut value = json!({
        "seat_id":record.id,"role":record.role,"focus":record.focus,
        "policy":record.attention.clone().unwrap_or_default(),
        "defaults":attention::defaults(&record.role),
        "always_wake":["operator_conversation","delegated_task","own_thread_reply"],
        // A task brief or amendment always wakes its assignee, so no rule repeats it.
        "tasks":tasks.as_ref().ok(),
        "muted":record.muted,
        "reminder":reminder(record, &tasks),
    });
    if let Err(error) = &tasks {
        value["tasks_error"] = json!(error);
    }
    Ok(value)
}

/// What every wake carries: the seat's focus, its live tasks, what is due on
/// them and `brief`, the text a wake puts in front of its message. Term wakes
/// prepend `brief`; the harness takes it from `attention_get`, so the shape
/// and the words have one home.
pub(crate) fn reminder(record: &SeatRecord, tasks: &LiveTasks) -> Value {
    let titles: Option<Vec<Value>> = tasks.as_ref().ok().map(|tasks| {
        live(tasks)
            .filter_map(|t| title(t))
            .take(5)
            .map(|t| json!(t.chars().take(120).collect::<String>()))
            .collect()
    });
    let due = tasks.as_ref().map(|tasks| due(record, tasks)).unwrap_or_default();
    let mut value = json!({
        "focus": record.focus,
        "attention": {
            "tasks": titles,
            "rules": record.attention.as_ref().map_or(0, |p| p.rules.len()),
            "muted": record.muted,
        },
        "due": due,
        "brief": brief(record, tasks, &due),
    });
    if let Err(error) = tasks {
        value["attention"]["tasks_error"] = json!(error);
    }
    value
}

/// What each seat process was last told, by wakes and by python results apart
/// (`Channel`): a result is a field in a tool reply, a wake is what the seat and
/// the operator read at the top of a turn, and a background run's result lands a
/// moment before its own completion wake, so one ledger left that wake silent
/// (observed 2026-12-19). Each says the brief
/// only when it has not said it: it changed, something due waited past its
/// cooldown (5, 10, 20, then every 30 minutes), or half an hour passed with nothing
/// due, so the goal stays in recent attention. Codex re-sends its turn context only
/// when it changed; a nudge on every call is read past (Claude Code's TodoWrite
/// reminder). A new seat generation has heard nothing.
struct Said {
    brief: String,
    at: std::time::Instant,
    repeats: u32,
}
/// Who says the brief: a wake, or a python result.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Channel {
    Wake,
    Result,
}
type Listener = (ulid::Ulid, u64, Channel);
static SAID: std::sync::Mutex<std::collections::BTreeMap<Listener, Said>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());
const DUE_AGAIN: std::time::Duration = std::time::Duration::from_secs(5 * 60);
const QUIET_AGAIN: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// Whether this seat process already heard `brief` on this channel; when not, it
/// now has.
fn heard(
    said: &mut std::collections::BTreeMap<Listener, Said>,
    seat: Listener,
    brief: &str,
    due: bool,
    now: std::time::Instant,
) -> bool {
    match said.get_mut(&seat) {
        Some(last) if last.brief == brief => {
            let wait = match due {
                true => (DUE_AGAIN * 2u32.pow(last.repeats.min(3))).min(QUIET_AGAIN),
                false => QUIET_AGAIN,
            };
            if now.saturating_duration_since(last.at) < wait {
                return true;
            }
            last.at = now;
            last.repeats += 1;
            false
        }
        _ => {
            said.retain(|(id, _, channel), _| (*id, *channel) != (seat.0, seat.2));
            said.insert(seat, Said { brief: brief.to_owned(), at: now, repeats: 0 });
            false
        }
    }
}

/// Null `reminder.brief` when this channel already said it (see `Said`). Unread
/// tasks count as due: the seat is told again after the cooldown, never silently.
pub(crate) fn gate(record: &SeatRecord, channel: Channel, reminder: &mut Value) {
    let Some(brief) = reminder["brief"].as_str().map(str::to_owned) else {
        return;
    };
    let due = reminder["due"].as_array().is_some_and(|d| !d.is_empty())
        || reminder["attention"].get("tasks_error").is_some();
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let listener = (record.id, record.generation, channel);
    if heard(&mut said, listener, &brief, due, std::time::Instant::now()) {
        reminder["brief"] = Value::Null;
    }
}

fn live(tasks: &Value) -> impl Iterator<Item = &Value> {
    tasks.as_array().into_iter().flatten()
}

fn title(task: &Value) -> Option<&str> {
    task.get("title")
        .and_then(Value::as_str)
        .or_else(|| task.get("path").and_then(Value::as_str))
}

/// The focus names this task: its title or path, either way round, ignoring case.
fn in_focus(focus: &str, task: &Value) -> bool {
    let focus = focus.trim().to_lowercase();
    if focus.is_empty() {
        return false;
    }
    let path = task["path"].as_str().unwrap_or_default().to_lowercase();
    let slug = path
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .trim_end_matches(".den")
        .trim_end_matches(".md");
    let title = title(task).unwrap_or_default().to_lowercase();
    (!title.is_empty() && (focus.contains(&title) || title.contains(&focus)))
        || (!slug.is_empty() && focus.contains(slug))
}

/// What the seat owes on each live task now, from facts the wake already has:
/// the task's status, who delegated it and the seat's focus. A task in focus and
/// being worked is not due; one set aside, reported or accepted is. Empty means a
/// quiet wake.
pub(crate) fn due(record: &SeatRecord, tasks: &Value) -> Vec<Value> {
    let me = format!("seat:{}", record.id);
    let focus = record.focus.as_deref().filter(|f| !f.trim().is_empty());
    let mut out = vec![];
    let mut unfocused = false;
    for task in live(tasks) {
        let own = task["delegated_by"].as_str() == Some(me.as_str());
        let next = match task["status"].as_str().unwrap_or_default() {
            "reported" if own => "accept it (task_accept) and close it (task_close), or reject it",
            "accepted" if own => "close it now (task_close)",
            "open" | "claimed" => match focus {
                Some(focus) if in_focus(focus, task) => continue,
                Some(_) if own => {
                    "not your focus: if its work landed, report, accept and close it now (swarm.banish); otherwise focus on it or say why it waits"
                }
                Some(_) => {
                    "not your focus: if its work landed, report it now (task_report); otherwise focus on it or say why it waits"
                }
                None if !unfocused => {
                    unfocused = true;
                    "no focus set: focus.set(this task) and work it, or close it if it landed"
                }
                None => continue,
            },
            _ => continue,
        };
        out.push(json!({
            "path": task["path"],
            "title": title(task),
            "status": task["status"],
            "next": next,
        }));
    }
    out
}

/// The wake's first lines. Nothing due: one line. Something due: what, and the
/// next step for each, before the message itself.
fn brief(record: &SeatRecord, tasks: &LiveTasks, due: &[Value]) -> String {
    let focus = record
        .focus
        .as_deref()
        .map_or("none".into(), |f| format!("\"{f}\""));
    let tasks = match tasks {
        Ok(tasks) => tasks,
        Err(error) => {
            return format!(
                "<seat-attention>Focus: {focus}. Your tasks could not be read ({error}): run attention.get() before you close or start anything.</seat-attention>"
            );
        }
    };
    let open = live(tasks).count();
    if due.is_empty() {
        let plural = if open == 1 { "" } else { "s" };
        let held = named(record, live(tasks));
        let held = if held.is_empty() { ".".into() } else { format!(": {held}.") };
        return format!(
            "<seat-attention>Focus: {focus}. {open} live task{plural}, nothing due{held}</seat-attention>"
        );
    }
    let mut text = format!("<seat-attention>\nFocus: {focus}\nDue before anything else:");
    for item in due {
        text.push_str(&format!(
            "\n- \"{}\" ({}): {}",
            item["title"].as_str().unwrap_or_default(),
            item["status"].as_str().unwrap_or_default(),
            item["next"].as_str().unwrap_or_default(),
        ));
    }
    // Focus is what the seat works on now; attention is all it answers for. The
    // tasks not due are named too, so the wake shows the whole of it.
    let rest = named(
        record,
        live(tasks).filter(|t| due.iter().all(|d| d["path"] != t["path"])),
    );
    if !rest.is_empty() {
        text.push_str(&format!("\nAlso in attention: {rest}"));
    }
    text.push_str("\n</seat-attention>");
    text
}

/// The tasks in attention for the brief: each title quoted and cut at sixty
/// characters, its status, and whether it is the focus or waits on someone else;
/// at most five, then a count.
fn named<'a>(record: &SeatRecord, tasks: impl Iterator<Item = &'a Value>) -> String {
    let focus = record.focus.as_deref().unwrap_or_default();
    let tasks: Vec<&Value> = tasks.collect();
    let mut out: Vec<String> = tasks
        .iter()
        .take(5)
        .map(|task| {
            let name = title(task).unwrap_or_default();
            let name = match name.char_indices().nth(60) {
                Some((at, _)) => format!("{}…", &name[..at]),
                None => name.to_owned(),
            };
            let status = task["status"].as_str().unwrap_or("unknown");
            let note = match status {
                _ if in_focus(focus, task) => ", your focus",
                "reported" => ", awaiting acceptance",
                "accepted" => ", awaiting close",
                _ => "",
            };
            format!("\"{name}\" ({status}{note})")
        })
        .collect();
    if tasks.len() > 5 {
        out.push(format!("+{} more", tasks.len() - 5));
    }
    out.join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ulid::Ulid;

    // Said once, quiet until it changes or its cooldown passes; due items come back
    // sooner and back off; a new seat generation hears it at once.
    #[test]
    fn a_brief_is_said_when_unheard_changed_or_due_again() {
        use std::time::{Duration, Instant};
        let mut said = std::collections::BTreeMap::new();
        let seat = (Ulid::new(), 1, Channel::Wake);
        let t = Instant::now();
        let min = |m: u64| t + Duration::from_secs(m * 60);
        assert!(!heard(&mut said, seat, "quiet", false, t), "first time is said");
        assert!(heard(&mut said, seat, "quiet", false, min(29)), "same, inside half an hour");
        assert!(!heard(&mut said, seat, "quiet", false, min(31)), "recited after half an hour");
        assert!(!heard(&mut said, seat, "changed", false, min(32)), "a change is said at once");
        assert!(!heard(&mut said, seat, "due", true, min(33)));
        assert!(heard(&mut said, seat, "due", true, min(37)), "due waits 5 minutes");
        assert!(!heard(&mut said, seat, "due", true, min(39)), "then is said again");
        assert!(heard(&mut said, seat, "due", true, min(48)), "and backs off to 10");
        assert!(!heard(&mut said, seat, "due", true, min(50)));
        assert!(!heard(&mut said, (seat.0, 2, seat.2), "due", true, min(51)), "a restarted seat heard nothing");
        assert_eq!(said.len(), 1, "one entry per seat");
    }

    // The failure this exists for: a background python run's own result read the
    // brief a moment before its completion wake, and the wake arrived without it.
    #[test]
    fn a_result_never_silences_a_wake() {
        use std::time::{Duration, Instant};
        let mut said = std::collections::BTreeMap::new();
        let id = Ulid::new();
        let (wake, result) = ((id, 1, Channel::Wake), (id, 1, Channel::Result));
        let t = Instant::now();
        let sec = |s: u64| t + Duration::from_secs(s);
        assert!(!heard(&mut said, result, "b", false, t), "the result says it");
        assert!(!heard(&mut said, wake, "b", false, sec(1)), "and so does the wake after it");
        assert!(heard(&mut said, wake, "b", false, sec(2)), "the next wake is quiet");
        assert!(heard(&mut said, result, "b", false, sec(3)), "the next result is quiet");
        // A change on one channel leaves the other's memory alone.
        assert!(!heard(&mut said, result, "c", false, sec(4)));
        assert!(!heard(&mut said, wake, "c", false, sec(5)));
        assert!(heard(&mut said, result, "c", false, sec(6)));
        assert_eq!(said.len(), 2, "one entry per seat and channel");
        // A restart forgets both.
        assert!(!heard(&mut said, (id, 2, Channel::Wake), "c", false, sec(7)));
        assert!(!heard(&mut said, (id, 2, Channel::Result), "c", false, sec(8)));
        assert_eq!(said.len(), 2);
    }

    // The gate itself, through the process ledger: each channel nulls only its own.
    #[test]
    fn gate_nulls_the_brief_per_channel() {
        let mut record = SeatRecord::new(Ulid::new(), Ulid::new(), "Solo", "zsh");
        record.focus = Some("F".into());
        let fresh = || reminder(&record, &Ok(json!([task("T", "claimed", "seat:other")])));
        let mut seen = fresh();
        gate(&record, Channel::Result, &mut seen);
        assert!(seen["brief"].is_string(), "first result says it");
        let mut seen = fresh();
        gate(&record, Channel::Result, &mut seen);
        assert!(seen["brief"].is_null(), "second result is quiet");
        let mut seen = fresh();
        gate(&record, Channel::Wake, &mut seen);
        assert!(seen["brief"].is_string(), "the wake still says it");
        let mut seen = fresh();
        gate(&record, Channel::Wake, &mut seen);
        assert!(seen["brief"].is_null(), "the next wake is quiet");
        record.focus = Some("G".into());
        let mut seen = reminder(&record, &Ok(json!([task("T", "claimed", "seat:other")])));
        gate(&record, Channel::Wake, &mut seen);
        assert!(seen["brief"].as_str().unwrap().contains("Due before anything else"), "a focus change is said, with what is now due");
    }

    #[test]
    fn attention_get_takes_wake_and_result() {
        let parse = |v: Value| serde_json::from_value::<Get>(v);
        let both = parse(json!({})).unwrap();
        assert!(!both.wake && !both.result);
        assert!(parse(json!({"wake":true})).unwrap().wake);
        assert!(parse(json!({"result":true})).unwrap().result);
        assert!(parse(json!({"other":true})).is_err());
    }

    // The view shows the live tasks it is given and never a list kept on the record.
    #[test]
    fn attention_view_shows_the_given_live_tasks() {
        let mut record = SeatRecord::new(Ulid::new(), Ulid::new(), "Solo", "zsh");
        record.tasks = vec![Ulid::new()];
        assert_eq!(view(&record, Ok(json!([]))).unwrap()["tasks"], json!([]));
        let live = json!([{"path":"tasks/a.den","title":"A","status":"claimed"}]);
        let seen = view(&record, Ok(live.clone())).unwrap();
        assert_eq!(seen["tasks"], live);
        assert_eq!(seen["policy"], json!({"rules":[]}));
        assert!(
            seen["always_wake"]
                .as_array()
                .unwrap()
                .contains(&json!("delegated_task"))
        );
    }

    // A task index that cannot answer is reported as such: the reminder never
    // claims "no tasks" when it did not read them.
    #[test]
    fn reminder_says_when_tasks_could_not_be_read() {
        let mut record = SeatRecord::new(Ulid::new(), Ulid::new(), "Solo", "zsh");
        record.focus = Some("F".into());
        let ok = reminder(&record, &Ok(json!([{"title":"T1","path":"tasks/t1.den"}])));
        assert_eq!(ok["focus"], "F");
        assert_eq!(ok["attention"], json!({"tasks":["T1"],"rules":0,"muted":false}));
        let empty = reminder(&record, &Ok(json!([])));
        assert_eq!(empty["attention"]["tasks"], json!([]));
        assert!(empty["attention"].get("tasks_error").is_none());
        let settling = reminder(&record, &Err(SETTLING.into()));
        assert_eq!(settling["attention"]["tasks"], Value::Null);
        assert_eq!(settling["attention"]["tasks_error"], SETTLING);
        let seen = view(&record, Err("index unavailable".into())).unwrap();
        assert_eq!(seen["tasks"], Value::Null);
        assert_eq!(seen["tasks_error"], "index unavailable");
        assert_eq!(seen["reminder"]["attention"]["tasks_error"], "index unavailable");
    }

    fn task(title: &str, status: &str, by: &str) -> Value {
        json!({"path":format!("tasks/{}.den", title.to_lowercase().replace(' ', "-")),
            "title":title,"status":status,"delegated_by":by})
    }

    // The failure this exists for: a landed task left claimed while the seat
    // focused on the next one. Every wake listed it; none said it was due.
    #[test]
    fn a_task_set_aside_is_due_and_the_focused_one_is_not() {
        let mut record = SeatRecord::new(Ulid::new(), Ulid::new(), "Solo", "zsh");
        let me = format!("seat:{}", record.id);
        record.focus = Some("Singularity 0.3.11 release".into());
        let tasks = json!([
            task("Singularity 0.3.11 release: old harness sessions open fast", "claimed", &me),
            task("Old harness sessions open fast", "claimed", &me),
        ]);
        let due = due(&record, &tasks);
        assert_eq!(due.len(), 1, "{due:?}");
        assert_eq!(due[0]["title"], "Old harness sessions open fast");
        assert!(due[0]["next"].as_str().unwrap().contains("swarm.banish"));
        let seen = reminder(&record, &Ok(tasks));
        let brief = seen["brief"].as_str().unwrap();
        assert!(brief.starts_with("<seat-attention>\nFocus: \"Singularity 0.3.11 release\""), "{brief}");
        assert!(brief.contains("Due before anything else:\n- \"Old harness sessions open fast\" (claimed): not your focus"), "{brief}");
        assert!(brief.ends_with("\nAlso in attention: \"Singularity 0.3.11 release: old harness sessions open fast\" (claimed, your focus)\n</seat-attention>"), "{brief}");
    }

    // Nominal is one quiet line; a report or acceptance the seat owns is due; a
    // report waiting on someone else's acceptance is not this seat's to act on.
    #[test]
    fn nothing_due_is_one_line_and_only_own_reports_are_due() {
        let mut record = SeatRecord::new(Ulid::new(), Ulid::new(), "Solo", "zsh");
        let me = format!("seat:{}", record.id);
        record.focus = Some("tasks/ship-it.den".into());
        let quiet = reminder(&record, &Ok(json!([task("Ship it", "claimed", "seat:other")])));
        assert_eq!(quiet["due"], json!([]));
        assert_eq!(
            quiet["brief"],
            "<seat-attention>Focus: \"tasks/ship-it.den\". 1 live task, nothing due: \"Ship it\" (claimed, your focus).</seat-attention>"
        );
        // No tasks: the count alone. Many: five named, the rest counted, long ones cut.
        let none = reminder(&record, &Ok(json!([])));
        assert_eq!(
            none["brief"],
            "<seat-attention>Focus: \"tasks/ship-it.den\". 0 live tasks, nothing due.</seat-attention>"
        );
        let long = "x".repeat(70);
        let many: Vec<Value> = ["Ship it", long.as_str(), "Zq1", "Zq2", "Zq3", "Zq4", "Zq5"]
            .iter()
            .map(|t| json!({"path":format!("tasks/{}.den", t.to_lowercase().replace(' ', "-")),"title":t,"status":"reported","delegated_by":"seat:other"}))
            .collect();
        let many = reminder(&record, &Ok(json!(many)));
        let brief = many["brief"].as_str().unwrap();
        assert!(brief.contains(&format!("7 live tasks, nothing due: \"Ship it\" (reported, your focus); \"{}…\" (reported, awaiting acceptance); \"Zq1\" (reported, awaiting acceptance); \"Zq2\" (reported, awaiting acceptance); \"Zq3\" (reported, awaiting acceptance); +2 more.", "x".repeat(60))), "{brief}");
        let tasks = json!([
            task("Ship it", "claimed", &me),
            task("Mine", "reported", &me),
            task("Theirs", "reported", "seat:oracle"),
            task("Done soon", "accepted", &me),
        ]);
        let due = due(&record, &tasks);
        let titles: Vec<_> = due.iter().map(|d| d["title"].clone()).collect();
        assert_eq!(titles, vec![json!("Mine"), json!("Done soon")]);
        assert_eq!(due[1]["next"], "close it now (task_close)");
        // An executor's own claimed task set aside asks for a report, not a close.
        record.focus = Some("something else".into());
        let executor = super::due(&record, &json!([task("Fix", "claimed", "seat:oracle")]));
        assert!(executor[0]["next"].as_str().unwrap().contains("task_report"));
        // No focus: the first unfocused task is due, once.
        record.focus = None;
        let unset = super::due(&record, &json!([task("A", "claimed", &me), task("B", "open", &me)]));
        assert_eq!(unset.len(), 1);
        assert!(unset[0]["next"].as_str().unwrap().starts_with("no focus set"));
        // Unread tasks are said, never shown as nothing due.
        let unread = reminder(&record, &Err(SETTLING.into()));
        assert!(unread["brief"].as_str().unwrap().contains("could not be read (settling)"));
    }
}
