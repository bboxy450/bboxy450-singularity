// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Logic-owned plugin discovery, account trust and isolated conformance checks.

pub mod attribution;
mod check;
mod client;
pub(crate) mod control;
mod discovery;
pub(crate) mod lowering;
mod registry;
mod signed;
mod trust;

pub use check::{CheckReport, Measurement, check, measure, run_cli};
pub use client::set_test_budget;
pub use discovery::DiscoveryRoots;
pub use registry::{
    ConformanceJob, ConformanceResult, DataSourceProvider, EnabledSkills, HOOK_QUEUE, HOST_OWNED,
    HookEvent, HookOutcome, InspectionJob, InspectionResult, LoginCommand, LoginRun,
    MAX_CONCURRENT_CALLS, MessageSender, PluginHost, ProviderConfig, ProviderObservation,
    RecordReader, Registry, RegistryConfig, SETUP_LOGIN_BUDGET, SeatTool, SetupJob, SetupRun,
    TransportPlan, Verdict, seat_role,
};

use bbt_plugin::Refusal;

/// Host-only budgets. Wire callers and plugin shapes cannot widen them.
#[derive(Debug, Clone, Copy, Default)]
pub struct HostConfig {
    pub registry: RegistryConfig,
    pub provider: ProviderConfig,
}

fn failure(code: &str, error: impl std::fmt::Display) -> Refusal {
    let message = error.to_string();
    bbt_rt::error_journal::report(bbt_rt::error_journal::Failure::new(
        "plugin", code, &message,
    ));
    Refusal::new(code, message)
}
