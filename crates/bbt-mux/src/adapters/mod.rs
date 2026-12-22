// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Harness-specific launch, observation and guarded delivery. IO belongs to the
//! mux worker/R1 handle; observations never authorize local tool execution.
pub mod guard;
pub mod hook;
pub mod launch;
pub mod native;
pub mod observe;

use crate::{
    Ulid,
    registry::{Class, Role},
    store::{Result, invalid},
};
use serde::{Deserialize, Serialize};

pub mod mapping;
pub use bboxy450_harness_wake_up::capability;
pub use bboxy450_harness_wake_up::dream_c1;
pub use bboxy450_harness_wake_up::{
    ArbiterView, Binding, Endpoint, NativeAttachment, Priority, Readiness, ReadyToken, StateSource,
    WakeCause, WakeMethod, native_available,
};
pub use launch::{LaunchContext, LaunchPlan};
pub use observe::{Grade, Observation, OscTap, Session, State, Status, WaitingKind};

/// `kind` is open: custom harnesses use the generic adapter, never an enum cast.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessRecord {
    pub kind: String,
    pub name: String,
    pub command: Vec<String>,
    pub tile: String,
    pub icon: String,
    pub default_role: Role,
    pub wake_method: WakeMethod,
    pub state_source: StateSource,
    pub hooks: bool,
}

/// Enforce harness authority before admitting a launch, including direct PTYs.
// bboxy450-term harness role admission: https://github.com/bboxy450/bboxy450-term
// Credit copied/adapted/translated reuse accurately. Policy:
// https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
pub fn validate_role(_kind: &str, role: &Role) -> Result<()> {
    if !bbt_proto::gui::RoleCatalog::valid_name(&role.name) {
        return Err(invalid("invalid_custom_role_name"));
    }
    // All names carry an explicit typed class. The logic owner validates
    // that assignment against the operator's persisted catalog before grants;
    // rendering or a role's display name can never supply new authority.
    Ok(())
}

/// Standalone starting presets; runtime authority comes from the saved catalog.
pub fn role_preset(name: &str) -> Result<Role> {
    let class = match name {
        "oracle" | "architect" | "solo" | "sudo" => Class::Oracle,
        "creativity" | "researcher" | "executor" | "qa" | "shell" => Class::Worker,
        _ => return Err(invalid("unknown_role_preset")),
    };
    Ok(Role {
        name: name.into(),
        class,
    })
}

/// The app bundle ships bboxy450-harness beside its own executable; prefer it to PATH.
pub fn bundled_harness() -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::current_exe()
        .ok()?
        .parent()?
        .join("bboxy450-harness");
    std::fs::metadata(&path)
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        .then(|| path.to_string_lossy().into_owned())
}

impl HarnessRecord {
    /// Standalone builtin preset resolution. The logic owner resolves runtime
    /// launches through its persisted operator role catalog.
    pub fn resolve_role(&self, preset: Option<&str>) -> Result<Role> {
        let role = role_preset(preset.unwrap_or(&self.default_role.name))?;
        validate_role(&self.kind, &role)?;
        Ok(role)
    }

    pub fn builtin(kind: &str) -> Result<Self> {
        if matches!(kind, "pi" | "omp" | "bboxy450-harness") {
            return Ok(Self {
                kind: kind.into(),
                name: kind.into(),
                command: if kind == "bboxy450-harness" {
                    vec![
                        bundled_harness().unwrap_or_else(|| kind.into()),
                        "seat".into(),
                    ]
                } else {
                    vec![kind.into()]
                },
                tile: if kind == "bboxy450-harness" {
                    "#168BFF"
                } else {
                    "#7397d4"
                }
                .into(),
                icon: if kind == "bboxy450-harness" {
                    "bboxy"
                } else {
                    kind
                }
                .into(),
                default_role: role_preset(bbt_proto::gui::default_role(kind))?,
                wake_method: WakeMethod::Pty,
                state_source: StateSource::Cadence,
                hooks: false,
            });
        }
        let record = bboxy450_harness_wake_up::HarnessRecord::builtin(kind)?;
        Ok(Self {
            kind: record.kind,
            name: record.name,
            command: record.command,
            tile: "#7397d4".into(),
            icon: kind.into(),
            default_role: role_preset(bbt_proto::gui::default_role(kind))?,
            wake_method: record.wake_method,
            state_source: record.state_source,
            hooks: record.hooks,
        })
    }
    pub fn validate(&self) -> Result<()> {
        mapping::harness(self).validate()?;
        validate_role(&self.kind, &self.default_role)
    }
}

pub use bbt_proto::messaging::Evidence;
pub type AdapterFuture<'a, T> = bboxy450_harness_wake_up::AdapterFuture<'a, T>;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeOutcome {
    pub evidence: Evidence,
    pub native_id: Option<String>,
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<WakeCause>,
}
impl WakeOutcome {
    pub fn unknown(note: impl Into<String>) -> Self {
        Self {
            evidence: Evidence::NativeUnknown,
            native_id: None,
            note: note.into(),
            cause: None,
        }
    }
    pub fn unknown_cause(cause: WakeCause, note: impl Into<String>) -> Self {
        Self {
            cause: Some(cause),
            ..Self::unknown(observe::short(&note.into(), 640))
        }
    }
}

pub trait Adapter: Send + Sync {
    fn record(&self) -> &bboxy450_harness_wake_up::HarnessRecord;
    fn launch(&self, context: &LaunchContext<'_>) -> Result<LaunchPlan>;
    fn observe_channels(&self) -> &'static [&'static str];
    fn on_osc(&mut self, params: &[Vec<u8>], sequence: u64, now_ms: u64) -> Vec<Observation>;
    fn on_native(
        &mut self,
        event: &serde_json::Value,
        sequence: u64,
        now_ms: u64,
    ) -> Result<Vec<Observation>>;
    fn input_guard(&self, arbiter: &ArbiterView, now_ms: u64) -> Readiness;
    fn attach(&self, endpoint: Endpoint) -> AdapterFuture<'_, Result<NativeAttachment>>;
    fn wake<'a>(
        &'a mut self,
        attachment: &'a NativeAttachment,
        id: Ulid,
        text: &'a str,
        priority: Priority,
        allow_interrupt: bool,
    ) -> AdapterFuture<'a, WakeOutcome>;
}
impl Adapter for Session {
    fn record(&self) -> &bboxy450_harness_wake_up::HarnessRecord {
        &self.inner.record
    }
    fn launch(&self, context: &LaunchContext<'_>) -> Result<LaunchPlan> {
        launch::plan_neutral(&self.inner.record, context)
    }
    fn observe_channels(&self) -> &'static [&'static str] {
        bboxy450_harness_wake_up::Adapter::observe_channels(&self.inner)
    }
    fn on_osc(&mut self, params: &[Vec<u8>], sequence: u64, now_ms: u64) -> Vec<Observation> {
        bboxy450_harness_wake_up::Adapter::on_osc(&mut self.inner, params, sequence, now_ms)
    }
    fn on_native(
        &mut self,
        event: &serde_json::Value,
        sequence: u64,
        now_ms: u64,
    ) -> Result<Vec<Observation>> {
        bboxy450_harness_wake_up::Adapter::on_native(&mut self.inner, event, sequence, now_ms)
    }
    fn input_guard(&self, arbiter: &ArbiterView, now_ms: u64) -> Readiness {
        bboxy450_harness_wake_up::Adapter::input_guard(&self.inner, arbiter, now_ms)
    }
    fn attach(&self, endpoint: Endpoint) -> AdapterFuture<'_, Result<NativeAttachment>> {
        bboxy450_harness_wake_up::Adapter::attach(&self.inner, endpoint)
    }
    fn wake<'a>(
        &'a mut self,
        attachment: &'a NativeAttachment,
        id: Ulid,
        text: &'a str,
        priority: Priority,
        allow_interrupt: bool,
    ) -> AdapterFuture<'a, WakeOutcome> {
        Box::pin(async move {
            let outcome = bboxy450_harness_wake_up::Adapter::wake(
                &mut self.inner,
                attachment,
                id,
                text,
                priority,
                allow_interrupt,
            )
            .await;
            mapping::outcome(outcome)
        })
    }
}

#[cfg(test)]
mod configured_harness_tests {
    use super::*;
    #[test]
    fn advertised_generic_pty_records() {
        for kind in ["pi", "omp", "bboxy450-harness"] {
            let harness = HarnessRecord::builtin(kind).unwrap();
            harness.validate().unwrap();
            assert_eq!(
                harness.command,
                if kind == "bboxy450-harness" {
                    vec![kind, "seat"]
                } else {
                    vec![kind]
                }
            );
            assert_eq!(harness.wake_method, WakeMethod::Pty);
            assert_eq!(harness.state_source, StateSource::Cadence);
            assert_eq!(
                harness.default_role,
                role_preset(if kind == "bboxy450-harness" { "solo" } else { "executor" }).unwrap()
            );
            assert!(!harness.hooks);
        }
    }
}
