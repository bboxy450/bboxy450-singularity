// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Portable provider contracts. This kit owns no process, filesystem, UI or
//! application wire type. The host owns execution, authority and schema checking.
pub mod contracts;
pub mod data_source;
pub mod decision_model;
pub mod event_sink;
#[cfg(feature = "model")]
pub mod models;
pub mod policy;
pub mod provider;
pub mod registry;
pub mod repo_graph;
pub mod session;
pub mod shape;
pub mod skills;
pub mod task_system;
pub mod transport;
pub mod trust;

/// A stable, named refusal suitable for a checker or registry entry.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Refusal {
    pub code: String,
    pub message: String,
}

impl Refusal {
    /// Keep the machine-readable reason separate from its explanation.
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for Refusal {}
