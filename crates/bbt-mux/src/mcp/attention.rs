// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Own-seat attention tools; receiver identity comes only from admission.

use bbt_proto::registry::AttentionRule;
use serde_json::{Value, json};

use super::{Call, tools};
use crate::{messaging::attention, registry::SeatRecord};

pub(crate) enum Request {
    Get,
    Set(Change),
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
            "Read your focus, live tasks, receiver-owned wake overrides, role defaults and durable automatic wake circuit state. Every wake carries your focus and attention. Self-authored messages never wake you; a tripped circuit retains peer messages in your inbox until a fresh direct operator conversation resets it.",
            json!({}),
            json!([]),
            true,
        ),
        (
            "attention_set",
            "Set your focus ({focus: goal}, or null to clear), or set one destination and class to wake, inbox or digest for your own seat only. Use default to remove that override. Operator conversation always wakes. Peer delegation and own-thread replies override receiver policy, subject to the automatic wake circuit breaker. Self-authored messages stay in the inbox. Policy edits cannot reset the breaker. This never mutes traffic or changes channel grants.",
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
            let _: tools::Empty = tools::parse(&call.args)?;
            Ok(Request::Get)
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
        return format!(
            "<seat-attention>Focus: {focus}. {open} live task{plural}, nothing due.</seat-attention>"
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
    text.push_str("\n</seat-attention>");
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use ulid::Ulid;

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
            "<seat-attention>Focus: \"tasks/ship-it.den\". 1 live task, nothing due.</seat-attention>"
        );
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
