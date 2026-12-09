// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#![allow(
    clippy::disallowed_methods,
    reason = "owned headless conformance fixture IO, never the UI thread"
)]

use std::fs;
use std::process::Command;

#[test]
fn version_does_not_activate_or_create_an_account() {
    let root = tempfile::tempdir().unwrap();
    let run = root.path().join("run");
    for flag in ["--version", "-V"] {
        let output = Command::new(env!("CARGO_BIN_EXE_bboxy450-singularity"))
            .arg(flag)
            .env("BBOXY_RUN_DIR", &run)
            .env("HOME", root.path())
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("bboxy450-singularity {}\n", env!("CARGO_PKG_VERSION"))
        );
        assert!(!run.exists());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }
}

// keeps: spec plugins §5
#[test]
#[ignore = "night: real app/plugin process boundary, test-policy #327 B2"]
fn real_binary_runs_headless_against_a_fixture_without_opening_the_production_root() {
    let root = tempfile::tempdir().unwrap();
    let binary = bbt_plugin_fixture::Knobs::reference()
        .install(&root.path().join("bboxy450-term-data_source-reference"));
    let protected = root.path().join("protected-run-root");
    fs::create_dir(&protected).unwrap();
    fs::write(
        protected.join("sentinel"),
        b"production root must stay unchanged",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_bboxy450-singularity"))
        .args(["plugin", "check"])
        .arg(&binary)
        .env("HOME", root.path())
        .env("BBOXY_RUN_DIR", &protected)
        .env("BBOXY_CAPABILITY", "fixture-secret-not-forwarded")
        .env("ICQ_PLUGIN_FIXTURE", "fixture-secret-not-forwarded")
        .env("LC_API_KEY", "fixture-secret-not-forwarded")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(report["scope"], "isolated-conformance-fixture");
    assert_eq!(report["shape_runs"], 1);
    assert_eq!(fs::read_dir(&protected).unwrap().count(), 1);
    assert_eq!(
        fs::read(protected.join("sentinel")).unwrap(),
        b"production root must stay unchanged"
    );
    let help = Command::new(env!("CARGO_BIN_EXE_bboxy450-singularity"))
        .args(["plugin", "--help"])
        .env("HOME", root.path()).env("BBOXY_RUN_DIR", &protected)
        .output()
        .unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("plugin check <binary>"));
    let production = protected.join("plugins");
    fs::create_dir(&production).unwrap();
    let candidate = production.join(binary.file_name().unwrap());
    fs::copy(&binary, &candidate).unwrap();
    let refused = Command::new(env!("CARGO_BIN_EXE_bboxy450-singularity"))
        .args(["plugin", "check"])
        .arg(&candidate)
        .env("HOME", root.path())
        .env("BBOXY_RUN_DIR", &protected)
        .output()
        .unwrap();
    assert!(!refused.status.success());
    let refusal: serde_json::Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(refusal["refusal"]["code"], "untrusted_production_file");
    assert!(!protected.join("account").exists());
}
