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
    Override(AttentionRule),
    Reset(Reset),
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
            "Read your receiver-owned wake overrides, role defaults and durable automatic wake circuit state. Self-authored messages never wake you; a tripped circuit retains peer messages in your inbox until a fresh direct operator conversation resets it.",
            json!({}),
            json!([]),
            true,
        ),
        (
            "attention_set",
            "Set one destination and class to wake, inbox or digest for your own seat only. Use default to remove that override. Operator conversation always wakes. Peer delegation and own-thread replies override receiver policy, subject to the automatic wake circuit breaker. Self-authored messages stay in the inbox. Policy edits cannot reset the breaker. This never mutes traffic or changes channel grants.",
            json!({
                "destination":{"type":"string","minLength":1,"maxLength":230},
                "class":{"enum":["conversation","event"]},
                "mode":{"enum":["wake","inbox","digest","default"]}
            }),
            json!(["destination","class","mode"]),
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

pub(crate) fn view(record: &SeatRecord) -> Result<Value, String> {
    if let Some(policy) = &record.attention {
        attention::validate(policy).map_err(|e| e.to_string())?;
    }
    Ok(json!({
        "seat_id":record.id,"role":record.role,
        "policy":record.attention.clone().unwrap_or_default(),
        "defaults":attention::defaults(&record.role),
        "always_wake":["operator_conversation","delegated_task","own_thread_reply"],
        // The seat's live tasks, from the one record that holds them: a task
        // brief or amendment always wakes its assignee, so no rule repeats it.
        "tasks":record.tasks,
        "muted":record.muted
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ulid::Ulid;

    // The attention set is the seat's live tasks, read from its record: taking a
    // task adds it and closing removes it with no rule written by the seat.
    #[test]
    fn attention_view_lists_the_seats_live_tasks_without_a_rule() {
        let mut record = SeatRecord::new(Ulid::new(), Ulid::new(), "Solo", "zsh");
        assert_eq!(view(&record).unwrap()["tasks"], json!([]));
        let (first, second) = (Ulid::new(), Ulid::new());
        record.tasks = vec![first, second];
        let seen = view(&record).unwrap();
        assert_eq!(seen["tasks"], json!([first, second]));
        assert_eq!(seen["policy"], json!({"rules":[]}));
        assert!(
            seen["always_wake"]
                .as_array()
                .unwrap()
                .contains(&json!("delegated_task"))
        );
        record.tasks.retain(|task| *task != first);
        assert_eq!(view(&record).unwrap()["tasks"], json!([second]));
    }
}
