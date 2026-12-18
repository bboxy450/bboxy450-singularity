// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Contract identity and fixed authority, shared by every suite app.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    Refusal,
    policy::{RoleClass, Tier},
};

/// App-owned systems. Describe-only contracts stay at 0.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Contract {
    DataSource,
    TaskSystem,
    EventSink,
    Session,
    RepoGraph,
    DecisionModel,
    Provider,
    Transport,
}

impl Contract {
    /// All known system tokens, also used for longest-token filename matching.
    pub const ALL: [Self; 8] = [
        Self::DataSource,
        Self::TaskSystem,
        Self::EventSink,
        Self::Session,
        Self::RepoGraph,
        Self::DecisionModel,
        Self::Provider,
        Self::Transport,
    ];

    /// A stable wire token; it does not depend on the app's filename prefix.
    pub fn name(self) -> &'static str {
        match self {
            Self::DataSource => "data_source",
            Self::TaskSystem => "task_system",
            Self::EventSink => "event_sink",
            Self::Session => "session",
            Self::RepoGraph => "repo_graph",
            Self::DecisionModel => "decision_model",
            Self::Provider => "provider",
            Self::Transport => "transport",
        }
    }

    /// Unknown contracts are a named refusal at trust, before a first call.
    pub fn named(name: &str) -> Result<Self, Refusal> {
        Self::ALL
            .into_iter()
            .find(|c| c.name() == name)
            .ok_or_else(|| Refusal::new("unknown_contract", format!("unknown contract {name}")))
    }

    /// The contract version supported by this host.
    pub fn version(self) -> &'static str {
        match self {
            Self::Session | Self::Provider => "0.1",
            _ => "1.0",
        }
    }

    /// A plugin cannot lower its contract's trust tier.
    pub fn tier(self) -> Tier {
        match self {
            Self::RepoGraph => Tier::Read,
            Self::Session | Self::Provider | Self::Transport => Tier::Transport,
            _ => Tier::Export,
        }
    }

    /// Canonical method names, without either the wire or host prefix.
    pub fn methods(self) -> &'static [&'static str] {
        match self {
            Self::DataSource => &[
                "resolve",
                "fetch",
                "search",
                "list",
                "links",
                "graph",
                "write",
                "changes_since",
            ],
            Self::TaskSystem => &[
                "list",
                "status",
                "delegate",
                "reassign",
                "report",
                "accept",
                "reject",
                "changes_since",
            ],
            Self::RepoGraph => &["describe", "changes_since"],
            Self::Session | Self::Provider => &["describe"],
            Self::EventSink => &["deliver"],
            Self::Transport => &["wrap"],
            Self::DecisionModel => &["choose"],
        }
    }

    /// Authority comes from the contract; descriptor fields cannot override it.
    pub fn role(self, method: &str) -> Result<RoleClass, Refusal> {
        if !self.methods().contains(&method) && !(self == Self::DataSource && method == "commit") {
            return Err(Refusal::new(
                "unknown_method",
                format!("{} has no callable method {method}", self.name()),
            ));
        }
        Ok(if matches!(self, Self::EventSink | Self::Transport) {
            RoleClass::HostOnly
        } else if self == Self::DecisionModel
            || self == Self::DataSource && method == "commit"
            || self == Self::TaskSystem
                && matches!(method, "delegate" | "reassign" | "accept" | "reject")
        {
            RoleClass::Oracle
        } else {
            RoleClass::Worker
        })
    }

    /// The plugin's MCP tool name is unambiguous across multiple contracts.
    pub fn wire_name(self, method: &str) -> Result<String, Refusal> {
        self.role(method)?;
        Ok(format!("{}_{method}", self.name()))
    }

    /// Select an app-owned schema; the existing data-source schema is reused.
    pub fn method_schema(self, method: &str, result: bool) -> Option<Value> {
        if self == Self::DataSource {
            return crate::data_source::method_schema(method, result);
        }
        let schema: Value = serde_json::from_str(self.schema()).ok()?;
        let selected =
            schema["x-methods"][method][if result { "result" } else { "request" }].as_str()?;
        standalone_schema(&schema, selected)
    }

    /// Decode `value` as the typed result DTO of `method`; the host's checker
    /// and the SDK's plugin doctor both use it after schema validation.
    pub fn decode_result(self, method: &str, value: &Value) -> Result<(), Refusal> {
        use crate::{
            data_source as d, decision_model as dm, event_sink as es, provider as pv,
            repo_graph as rg, session as ss, task_system as ts, transport as tr,
        };
        fn decode<T: serde::de::DeserializeOwned>(value: &Value) -> Result<(), Refusal> {
            serde_json::from_value::<T>(value.clone())
                .map(|_| ())
                .map_err(|e| Refusal::new("result_type_mismatch", e.to_string()))
        }
        match (self, method) {
            (Self::DataSource, "resolve") => decode::<d::RecordRef>(value),
            (Self::DataSource, "fetch") => decode::<d::Record>(value),
            (Self::DataSource, "search") => decode::<d::Page<d::SearchHit>>(value),
            (Self::DataSource, "list") => decode::<d::Page<d::RecordRef>>(value),
            (Self::DataSource, "links") => decode::<d::Links>(value),
            (Self::DataSource, "graph") => decode::<d::GraphPage>(value),
            (Self::DataSource, "write") => decode::<d::WriteResult>(value),
            (Self::DataSource, "commit") => decode::<d::CommitResult>(value),
            (Self::DataSource, "changes_since") => decode::<d::Changes>(value),
            (Self::RepoGraph, "changes_since") => decode::<rg::Changes>(value),
            (Self::TaskSystem, "changes_since") => decode::<ts::Changes>(value),
            (Self::TaskSystem, "list") => decode::<ts::TaskPage>(value),
            (Self::TaskSystem, _) if self.methods().contains(&method) => {
                decode::<ts::TaskRecord>(value)
            }
            (Self::RepoGraph, "describe") => decode::<rg::DescribeResult>(value),
            (Self::Session, "describe") => decode::<ss::DescribeResult>(value),
            (Self::Provider, "describe") => decode::<pv::DescribeResult>(value),
            (Self::DecisionModel, "choose") => decode::<dm::ChooseResult>(value),
            (Self::EventSink, "deliver") => decode::<es::DeliverResult>(value),
            (Self::Transport, "wrap") => decode::<tr::WrapResult>(value),
            _ => Err(Refusal::new(
                "unknown_method",
                format!("{} {method}", self.name()),
            )),
        }
    }

    /// The sole JSON Schema document for this contract and version.
    pub fn schema(self) -> &'static str {
        match self {
            Self::DataSource => crate::data_source::SCHEMA,
            Self::TaskSystem => include_str!("../schemas/task_system-1.0.schema.json"),
            Self::EventSink => include_str!("../schemas/event_sink-1.0.schema.json"),
            Self::Session => include_str!("../schemas/session-0.1.schema.json"),
            Self::RepoGraph => include_str!("../schemas/repo_graph-1.0.schema.json"),
            Self::DecisionModel => include_str!("../schemas/decision_model-1.0.schema.json"),
            Self::Provider => include_str!("../schemas/provider-0.1.schema.json"),
            Self::Transport => include_str!("../schemas/transport-1.0.schema.json"),
        }
    }
}

// Adapted from bboxy450-term, crates/bbt-plugin/src/data_source.rs:
// https://github.com/bboxy450/bboxy450-term
// One projection of canonical definitions serves every contract and method.
pub(crate) fn standalone_schema(schema: &Value, selected: &str) -> Option<Value> {
    fn references(value: &Value, pending: &mut Vec<String>) {
        match value {
            Value::Object(fields) => {
                if let Some(reference) = fields
                    .get("$ref")
                    .and_then(Value::as_str)
                    .and_then(|r| r.strip_prefix("#/$defs/"))
                {
                    pending.push(reference.into());
                }
                for value in fields.values() {
                    references(value, pending);
                }
            }
            Value::Array(items) => {
                for value in items {
                    references(value, pending);
                }
            }
            _ => (),
        }
    }
    let canonical = schema.get("$defs")?.as_object()?;
    let mut defs = serde_json::Map::new();
    let mut pending = vec![selected.strip_prefix("#/$defs/")?.to_owned()];
    while let Some(name) = pending.pop() {
        if defs.contains_key(&name) {
            continue;
        }
        let definition = canonical.get(&name)?.clone();
        references(&definition, &mut pending);
        defs.insert(name, definition);
    }
    Some(serde_json::json!({"$schema":schema["$schema"],"$defs":defs,"$ref":selected}))
}
