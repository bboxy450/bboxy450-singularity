// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The built runner passes the plugin doctor: its shape is valid and it serves
//! `event_sink` as the host calls it.
#[test]
fn the_plugin_doctor_finds_no_gaps() {
    let package = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let binary = std::path::Path::new(env!("CARGO_BIN_EXE_bboxy450-term-event_sink-wasm"));
    // The runner's own runtime is the SDK's, so the model it answers to is the SDK's
    // shipped PluginRuntime with its Broken control.
    let mut options = bbt_plugin_sdk::doctor::Options::package(package);
    options.models = Some(package.join("../../crates/bbt-plugin-sdk/models"));
    bbt_plugin_sdk::testkit::doctor(binary, &options);
}
