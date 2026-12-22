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

/// The executable name of the runtime for plugins built as WASM; it ships beside the app.
const WASM_RUNTIME: &str = "bboxy450-term-event_sink-wasm";

/// Whether `path` holds a WASM module: such a plugin runs inside the runtime.
pub(super) fn is_wasm(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut magic = [0; 4];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut magic))
        .is_ok_and(|()| &magic == b"\0asm")
}

/// The program and leading arguments that start the plugin at `copy`: itself, or the WASM
/// runtime (`BBOXY_WASM_RUNTIME`, else the app's sibling) running it.
pub(super) fn launch(
    copy: &std::path::Path,
) -> Result<(std::path::PathBuf, Vec<std::ffi::OsString>), bbt_plugin::Refusal> {
    if !is_wasm(copy) {
        return Ok((copy.into(), vec![]));
    }
    let runtime = std::env::var_os("BBOXY_WASM_RUNTIME")
        .map(std::path::PathBuf::from)
        .or_else(|| Some(std::env::current_exe().ok()?.parent()?.join(WASM_RUNTIME)))
        .filter(|path| path.is_file())
        .ok_or_else(|| {
            failure(
                "plugin_spawn_failed",
                "the WASM plugin runtime is not installed",
            )
        })?;
    Ok((runtime, vec!["run".into(), copy.into()]))
}

#[cfg(test)]
mod wasm_tests {
    use super::*;

    #[test]
    fn a_wasm_plugin_is_found_by_its_name_and_starts_inside_the_runtime() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let plugins = dir.path().join("repo/.bboxy/plugins");
        std::fs::create_dir_all(&plugins).unwrap();
        let wasm = plugins.join("bboxy450-term-data_source-x.wasm");
        std::fs::write(&wasm, b"\0asm\x01\0\0\0").unwrap();
        let native = plugins.join("bboxy450-term-data_source-y");
        std::fs::write(&native, "#!/bin/sh\n").unwrap();
        for file in [&wasm, &native] {
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let found = DiscoveryRoots::new(&dir.path().join("app"), &dir.path().join("repo"))
            .scan(None)
            .unwrap();
        let providers: Vec<_> = found
            .iter()
            .map(|c| {
                (
                    c.name.as_ref().map(|n| n.provider.as_str()),
                    c.refusal.is_none(),
                )
            })
            .collect();
        assert_eq!(providers, [(Some("x"), true), (Some("y"), true)]);
        assert_eq!(launch(&native).unwrap(), (native.clone(), vec![]));
        // No runtime sits beside a test binary: the plugin is refused, never run as a program.
        assert_eq!(launch(&wasm).unwrap_err().code, "plugin_spawn_failed");
    }
}
