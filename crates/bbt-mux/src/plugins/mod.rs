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
const WASM_RUNTIME: &str = "bboxy450-term-wasm";

/// Whether `path` holds a WASM module: such a plugin runs inside the runtime.
pub(super) fn is_wasm(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut magic = [0; 4];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut magic))
        .is_ok_and(|()| &magic == b"\0asm")
}

/// The WASM runtime: `BBOXY_WASM_RUNTIME`, else the app's sibling.
fn wasm_runtime() -> Result<std::path::PathBuf, bbt_plugin::Refusal> {
    std::env::var_os("BBOXY_WASM_RUNTIME")
        .map(std::path::PathBuf::from)
        .or_else(|| Some(std::env::current_exe().ok()?.parent()?.join(WASM_RUNTIME)))
        .filter(|path| path.is_file())
        .ok_or_else(|| {
            failure(
                "plugin_spawn_failed",
                "the WASM plugin runtime is not installed",
            )
        })
}

/// Where the machine code of the pinned WASM plugin at `copy` is kept: `native/` beside the
/// directory of pinned copies, private to this user like them.
fn native_dir(copy: &std::path::Path) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let dir = copy.parent()?.parent()?.join("native");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .ok()?;
    Some(dir)
}

/// The program and leading arguments that start the plugin at `copy`: itself, or the WASM
/// runtime running it as machine code compiled ahead of this start ([`precompile`]). The
/// runtime gives a WASM plugin its data directory and, when the host binds it to a `root`,
/// that root's project directory; nothing else of the filesystem.
pub(super) fn launch(
    copy: &std::path::Path,
    root: Option<&std::path::Path>,
) -> Result<(std::path::PathBuf, Vec<std::ffi::OsString>), bbt_plugin::Refusal> {
    if !is_wasm(copy) {
        return Ok((copy.into(), vec![]));
    }
    let mut leading: Vec<std::ffi::OsString> = vec!["run".into()];
    if let Some(native) = native_dir(copy) {
        leading.extend(["--native".into(), native.into()]);
    }
    if let Some(root) = root {
        // A root may name the project's `.bboxy` or `.kb`; the provider serves the project.
        let inside = root
            .file_name()
            .is_some_and(|name| name == ".bboxy" || name == ".kb");
        let project = root.parent().filter(|_| inside).unwrap_or(root);
        leading.extend(["--dir".into(), project.into()]);
    }
    leading.push(copy.into());
    Ok((wasm_runtime()?, leading))
}

/// Compile the pinned WASM plugin at `copy` to machine code now, so that no start pays for
/// it. Best effort: a start compiles what is missing. Blocks for seconds on a large plugin.
pub(super) fn precompile(copy: &std::path::Path) {
    if !is_wasm(copy) {
        return;
    }
    let (Ok(runtime), Some(native)) = (wasm_runtime(), native_dir(copy)) else {
        return;
    };
    let _ = std::process::Command::new(runtime)
        .arg("compile")
        .arg(copy)
        .arg(native)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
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
        assert_eq!(launch(&native, None).unwrap(), (native.clone(), vec![]));
        // No runtime sits beside a test binary: the plugin is refused, never run as a program.
        assert_eq!(launch(&wasm, None).unwrap_err().code, "plugin_spawn_failed");
    }

    #[test]
    fn a_wasm_plugin_starts_in_the_runtime_on_its_own_directories_and_compiled_code() {
        let dir = tempfile::tempdir().unwrap();
        let bins = dir.path().join("plugins/bin");
        std::fs::create_dir_all(&bins).unwrap();
        let copy = bins.join("0123");
        std::fs::write(&copy, b"\0asm\x01\0\0\0").unwrap();
        let runtime = dir.path().join("runtime");
        std::fs::write(&runtime, "").unwrap();
        // SAFETY: nextest runs each test in its own process; nothing else reads the
        // environment here.
        unsafe { std::env::set_var("BBOXY_WASM_RUNTIME", &runtime) };
        let native = dir.path().join("plugins/native");
        let project = dir.path().join("project");
        // A root that names the project's `.bboxy` opens the project; any other root, itself.
        for (root, opened) in [
            (project.join(".bboxy"), project.clone()),
            (project.join(".kb"), project.clone()),
            (project.clone(), project.clone()),
        ] {
            let (program, leading) = launch(&copy, Some(&root)).unwrap();
            assert_eq!(program, runtime);
            let expected: Vec<std::ffi::OsString> = vec![
                "run".into(),
                "--native".into(),
                native.clone().into(),
                "--dir".into(),
                opened.into(),
                copy.clone().into(),
            ];
            assert_eq!(leading, expected);
        }
        // With no root the plugin gets no directory beyond its own.
        let (_, leading) = launch(&copy, None).unwrap();
        assert!(!leading.iter().any(|word| word == "--dir"));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&native).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}
