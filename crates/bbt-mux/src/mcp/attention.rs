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

/// What every wake carries: the seat's focus and a short attention summary.
/// Term wakes append it to their text; the harness copies it into its own wakes
/// from `attention_get`, so the shape has one home.
pub(crate) fn reminder(record: &SeatRecord, tasks: &LiveTasks) -> Value {
    let titles: Option<Vec<Value>> = tasks.as_ref().ok().map(|tasks| {
        tasks
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| {
                t.get("title")
                    .or_else(|| t.get("path"))
                    .and_then(Value::as_str)
            })
            .take(5)
            .map(|t| json!(t.chars().take(120).collect::<String>()))
            .collect()
    });
    let mut value = json!({
        "focus": record.focus,
        "attention": {
            "tasks": titles,
            "rules": record.attention.as_ref().map_or(0, |p| p.rules.len()),
            "muted": record.muted,
        },
    });
    if let Err(error) = tasks {
        value["attention"]["tasks_error"] = json!(error);
    }
    value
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
        assert_eq!(ok, json!({"focus":"F","attention":{"tasks":["T1"],"rules":0,"muted":false}}));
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
}
