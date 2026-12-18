// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
// The project license applies to Rust integration additions; translated provider portions retain MIT.
// Translated from Tachyon (MIT), Sources/Tachyon/Providers/AntigravityProvider.swift:
// https://github.com/Gonzih/tachyon — Copyright (c) 2026 Maksim Soltan / Wild Honey on the Porch, LLC.
// Full upstream notice: ../LICENSE-TACHYON. Changes: Rust, the `agy usage` subcommand, no desktop-app probe.
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// Credit policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Google Antigravity usage through AGY's own `agy usage --json`. AGY owns its
//! sign-in and makes the request itself: this provider reads no credential, so it
//! is never `Ready` and its reading is the fallback.
//!
//! Tachyon runs `agy --print /usage`. Signed out, that form starts an interactive
//! Google sign-in and waits 60 s (agy 1.5.24, witnessed 2026-12-04); `agy usage`
//! exits at once with an error, which a five-minute poll needs.
use crate::*;
use std::path::PathBuf;

pub const USAGE_ARGS: [&str; 2] = ["usage", "--json"];

pub struct Antigravity;
fn cli(r: &dyn CredentialReader) -> Option<PathBuf> {
    let path = r.env("PATH").unwrap_or_default();
    [
        r.home().join(".local/bin"),
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
    ]
    .into_iter()
    .chain(
        std::env::split_paths(&path)
            .filter(|p| p.is_absolute())
            .take(64),
    )
    .map(|dir| dir.join("agy"))
    .find(|candidate| r.exists(candidate))
}
impl Provider for Antigravity {
    fn id(&self) -> &'static str {
        "antigravity"
    }
    fn login_hint(&self) -> &'static str {
        "Run `agy` to sign in"
    }
    fn credential(&self, r: &dyn CredentialReader) -> Result<Presence, Failure> {
        Ok(if cli(r).is_some() {
            Presence::SignedOut
        } else {
            Presence::Missing
        })
    }
    /// Never sent: this provider holds no credential.
    fn request(&self, _: &Credential) -> Request {
        Request {
            url: "",
            headers: Vec::new(),
        }
    }
    fn decode(&self, body: &[u8]) -> Result<Vec<Window>, Failure> {
        let root = json(body)?;
        let mut windows = Vec::new();
        // `--print /usage` wraps the groups in `command.data`; accept the bare forms too.
        let groups = ["/command/data/groups", "/data/groups", "/groups"]
            .into_iter()
            .find_map(|path| root.pointer(path)?.as_array());
        for group in groups.into_iter().flatten() {
            let pool = group_label(group);
            for bucket in group["buckets"].as_array().into_iter().flatten() {
                let Some(remaining) =
                    number(&bucket["remaining_fraction"]).filter(|n| (0. ..=1.).contains(n))
                else {
                    continue;
                };
                windows.push(Window::timed(
                    &window_label(bucket, &pool),
                    (1. - remaining) * 100.,
                    iso_seconds(&bucket["reset_time"]).or_else(|| bucket["reset_time"].as_f64()),
                    duration_seconds(&bucket["window"]),
                ));
            }
        }
        worst_first(windows)
    }
    fn fallback(&self, r: &dyn CredentialReader) -> Option<Reading> {
        let body = r.tool(&cli(r)?, &USAGE_ARGS)?;
        self.reading(&body).ok()
    }
}

fn display(value: &Value) -> String {
    let text = value.as_str().unwrap_or_default();
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(80)
        .collect()
}
fn named(value: &Value, keys: [&str; 2]) -> String {
    keys.into_iter()
        .map(|key| display(&value[key]))
        .find(|text| !text.is_empty())
        .unwrap_or_default()
}
fn group_label(group: &Value) -> String {
    let label = named(group, ["name", "label"]);
    match label.to_lowercase().as_str() {
        "gemini models" => "Gemini".into(),
        "claude and gpt models" => "Claude / GPT".into(),
        "model quotas" | "usage" => String::new(),
        _ => label,
    }
}
/// The group says which models share a quota; bucket names alone repeat across
/// groups, and "Remaining" contradicts a percent-used meter. Keep the pool and a
/// neutral period.
fn window_label(bucket: &Value, group: &str) -> String {
    let mut period = named(bucket, ["name", "description"]);
    for suffix in [" limit remaining", " remaining"] {
        if period.to_lowercase().ends_with(suffix) {
            period.truncate(period.len() - suffix.len());
            period = period.trim().to_owned();
            break;
        }
    }
    if period.eq_ignore_ascii_case("Five Hour") {
        period = "5-hour".into();
    }
    if group.is_empty() {
        return if period.is_empty() {
            "Usage".into()
        } else {
            period
        };
    }
    if period.is_empty() || period.eq_ignore_ascii_case(group) {
        return group.into();
    }
    format!("{group} · {period}")
}
/// A number of seconds, a compact provider form such as `5h`, or `weekly`. Unknown forms
/// give no duration, which disables the pace projection.
fn duration_seconds(value: &Value) -> Option<f64> {
    if let Some(seconds) = value.as_f64() {
        return (seconds > 0.).then_some(seconds);
    }
    let text = value.as_str()?.trim().to_lowercase();
    // `agy usage --json` names the weekly window in a word (agy 1.5.24, witnessed live).
    if text == "weekly" {
        return Some(604800.);
    }
    let unit = text.chars().last()?;
    let amount: f64 = text[..text.len() - unit.len_utf8()].parse().ok()?;
    let seconds = amount
        * match unit {
            's' => 1.,
            'm' => 60.,
            'h' => 3600.,
            'd' => 86400.,
            'w' => 604800.,
            _ => return None,
        };
    (seconds.is_finite() && seconds > 0.).then_some(seconds)
}
