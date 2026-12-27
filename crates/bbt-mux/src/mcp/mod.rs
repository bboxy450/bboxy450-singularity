// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! MCP is a client of the admitted seat socket; logic remains the authority.

pub(crate) mod artifact_source;
pub(crate) mod artifacts;
pub(crate) mod attention;
pub mod bridge;
pub(crate) mod browser;
pub(crate) mod diagnostics;
pub(crate) mod dream_c1;
pub(crate) mod hints;
pub(crate) mod journal;
pub(crate) mod knowledge;
#[cfg(feature = "model")]
pub mod live_models;
pub(crate) mod event_wait;
pub(crate) mod mail;
pub(crate) mod messaging;
#[cfg(feature = "model")]
pub mod oracle_hint_model;
pub(crate) mod plugin_tools;
pub(crate) mod provenance;
pub(crate) mod read_pages;
pub(crate) mod recovery;
pub(crate) mod seats;
pub(crate) mod skills;
pub(crate) mod sudo;
pub(crate) mod tools;
pub(crate) mod wallet;
pub(crate) mod work_items;
pub(crate) mod workspaces;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ulid::Ulid;

use crate::messaging::wire::IssuerKind;
use crate::registry::Role;

pub use bridge::{OUTSIDE_HELP, run_cli};

pub const MAX_ARGS: usize = 64 * 1024;
pub const MAX_RESULT: usize = 512 * 1024;

/// The captured cwd for an unmanaged harness is known only to that harness.
/// Every native authority/root/provider field still compares exactly. Managed
/// source cwd is part of its durable workspace record and cannot be ignored.
pub(crate) fn python_context_matches(expected: &Value, current: &Value) -> bool {
    if !expected.is_object()
        || !current.is_object()
        || expected["guard_version"] != 1
        || current["guard_version"] != 1
    {
        return false;
    }
    let mut expected = expected.clone();
    let mut current = current.clone();
    if expected["workspace"].is_null() && current["workspace"].is_null() {
        expected.as_object_mut().unwrap().remove("cwd");
        current.as_object_mut().unwrap().remove("cwd");
    }
    expected == current
}

/// Characters of an intent that are kept.
pub const INTENT_CHARS: usize = 160;

/// Every tool takes `intent`: the caller says in a few words why it is making
/// this call. It never reaches the tool and never changes its result or its
/// retry identity; it is recorded beside the call (a `seat/<id>/control`
/// event whose payload kind is `intent`) so use can be studied. Optional: a call is never refused for it.
pub(crate) fn intent_schema() -> Value {
    json!({"type":"string","description":"Say in a few words why you are making this call, e.g. \"find who owns the failing task\". Recorded for analysis; never changes the result."})
}

/// Take `intent` out of a call's arguments: the trimmed text, cut to
/// [`INTENT_CHARS`], or `None` when absent, empty or not a string.
pub fn take_intent(args: &mut Value) -> Option<String> {
    let given = args.as_object_mut()?.remove("intent")?;
    let text = given.as_str()?.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then(|| text.chars().take(INTENT_CHARS).collect())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub op_id: Ulid,
    pub tool: String,
    pub args: Value,
}
impl Call {
    pub(crate) fn validate(&self) -> crate::store::Result<()> {
        if self.op_id == Ulid::nil()
            || self.tool.is_empty()
            || self.tool.len() > 64
            || !self
                .tool
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            || !self.args.is_object()
            || serde_json::to_vec(&self.args)?.len() > artifacts::argument_limit(&self.tool)
        {
            return Err(crate::store::invalid("malformed or oversized control call"));
        }
        Ok(())
    }
}

/// Resolved by logic from admission and current policy, never from tool input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatActor {
    pub seat_id: Ulid,
    pub process_generation: u64,
    pub swarm_id: Ulid,
    pub role: Role,
    pub grant_epoch: u64,
    pub issuer_kind: IssuerKind,
}

/// Logic resolves authority; GUI input never supplies an operator identity.
/// Seat authority retains its existing fields and untagged journal encoding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Actor {
    Seat(SeatActor),
    Operator {
        device_id: Ulid,
        /// Which door the operator came through (decision #260): the window or `ctl`.
        /// Omitted for the window, so existing journal records keep their bytes.
        #[serde(default, skip_serializing_if = "Door::is_gui")]
        door: Door,
        /// Who issued it through that door (decision #269); attribution, not authority.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        issued_by: Option<String>,
    },
    /// Only the admitted local messaging door constructs this principal.
    /// Its reference never claims a device or signing key.
    OperatorLocal {
        reference: bbt_proto::messaging::OperatorReference,
        #[serde(default, skip_serializing_if = "Door::is_gui")]
        door: Door,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        issued_by: Option<String>,
    },
}
/// The operator's two doors on `gui.sock` (decision #260), told apart on `account/control`.
pub use bbt_proto::messaging::Door;
/// Where an operator request came from: its door and, through `ctl`, who issued it
/// (decision #269). Attribution only; authority is the operator principal's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Origin {
    pub door: Door,
    pub issued_by: Option<String>,
}
impl Actor {
    pub(crate) fn class(&self) -> crate::registry::Class {
        match self {
            Self::Seat(actor) => actor.role.class,
            Self::Operator { .. } => crate::registry::Class::Oracle,
            Self::OperatorLocal { .. } => crate::registry::Class::Oracle,
        }
    }
    pub(crate) fn seat(&self) -> Option<&SeatActor> {
        match self {
            Self::Seat(actor) => Some(actor),
            Self::Operator { .. } => None,
            Self::OperatorLocal { .. } => None,
        }
    }
    /// The same authority for replay: a seat by its whole actor; the operator by device,
    /// whichever door it came through (decision #31: any operator connection on the device).
    pub(crate) fn same_authority(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Operator { device_id: a, .. }, Self::Operator { device_id: b, .. }) => a == b,
            (
                Self::OperatorLocal { reference: a, .. },
                Self::OperatorLocal { reference: b, .. },
            ) => a == b,
            _ => self == other,
        }
    }
    pub(crate) fn reference(&self) -> String {
        match self {
            Self::Seat(actor) => format!("seat:{}", actor.seat_id),
            Self::Operator { device_id, .. } => format!("operator:{device_id}"),
            Self::OperatorLocal { reference, .. } => format!("operator-local:{}", reference.id),
        }
    }
}

pub(crate) type Principal = Actor;

impl From<&SeatActor> for Actor {
    fn from(actor: &SeatActor) -> Self {
        Self::Seat(actor.clone())
    }
}
impl From<&Actor> for Actor {
    fn from(principal: &Actor) -> Self {
        principal.clone()
    }
}

pub(crate) fn success(op_id: Ulid, mut data: Value) -> Value {
    data["op_id"] = json!(op_id);
    json!({"content":[{"type":"text","text":data.to_string()}],"structuredContent":data,"isError":false})
}

pub(crate) fn error(op_id: Ulid, code: &str, message: &str) -> Value {
    let data = json!({"op_id":op_id,"status":if code=="unknown"{"unknown"}else{"rejected"},"error":{"code":code,"message":message}});
    json!({"content":[{"type":"text","text":data.to_string()}],"structuredContent":data,"isError":true})
}

/// [`error`] carrying a provider's retry hint (`error.retry_after_ms`), as a
/// busy plugin connection answers.
pub(crate) fn error_retry(
    op_id: Ulid,
    code: &str,
    message: &str,
    retry_after_ms: Option<u64>,
) -> Value {
    let mut value = error(op_id, code, message);
    if let Some(retry) = retry_after_ms {
        value["structuredContent"]["error"]["retry_after_ms"] = retry.into();
        value["content"][0]["text"] = value["structuredContent"].to_string().into();
    }
    value
}

pub(crate) mod dream_read;
