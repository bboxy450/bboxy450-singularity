// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The title bar's update button, delivered through Homebrew. Inspired by Discord's
//! top-right update arrow (https://discord.com); no Discord code or assets are used.
//!
//! Every six hours the app reads `version` from the bboxy450/homebrew-tap cask. When
//! it is newer than this build, a green arrow appears. A click runs
//! `brew upgrade --cask bboxy450/tap/singularity` (`brew install` when the cask is
//! not installed yet), logging to `<run>/update.log`. Success turns the arrow into a
//! restart arrow; that click restarts through `restart.rs`, which keeps every seat.
#![allow(
    clippy::disallowed_methods,
    reason = "curl and brew run only inside spawn_blocking, never on the UI thread"
)]
use bbt_ui::modules::title_bar::Update;
use std::path::PathBuf;
use std::time::Duration;

const CASK: &str = "bboxy450/tap/singularity";
const CASK_URL: &str =
    "https://raw.githubusercontent.com/bboxy450/homebrew-tap/main/Casks/singularity.rb";
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// The `version "x.y.z"` line of a cask.
fn cask_version(cask: &str) -> Option<String> {
    cask.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("version ")?.trim();
        Some(rest.strip_prefix('"')?.strip_suffix('"')?.to_owned())
    })
}

/// Dotted numeric comparison; anything unparsable is never newer.
fn newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| {
        v.split('.')
            .map(|part| part.parse::<u64>().ok())
            .collect::<Option<Vec<_>>>()
    };
    match (parse(candidate), parse(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// A periodic check never downgrades a click already in progress or done.
fn merge(current: Option<&Update>, incoming: Update) -> Option<Update> {
    match (current, &incoming) {
        (Some(Update::Installing(_) | Update::Ready(_)), Update::Available(_)) => None,
        _ => Some(incoming),
    }
}

fn brew() -> Option<PathBuf> {
    ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.is_file())
}

fn latest() -> Option<String> {
    let out = std::process::Command::new("/usr/bin/curl")
        .args(["-fsSL", "--max-time", "20", CASK_URL])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| cask_version(&String::from_utf8_lossy(&out.stdout)))
        .flatten()
}

/// Install the newest cask; the error is the line a person reads on the button.
fn install(log: Option<PathBuf>) -> Result<(), String> {
    let brew = brew().ok_or("Homebrew is not installed: see brew.sh, then click again")?;
    let installed = std::process::Command::new(&brew)
        .args(["list", "--cask", CASK])
        .stdin(std::process::Stdio::null())
        .output()
        .is_ok_and(|out| out.status.success());
    // An app Homebrew does not own (a `make install` build, a copied ZIP) is not
    // replaced behind its back: installing the cask would add a second copy.
    let in_applications =
        std::env::current_exe().is_ok_and(|exe| exe.starts_with("/Applications/Singularity.app"));
    if !installed && !in_applications {
        return Err(format!(
            "This copy is not from Homebrew: brew install --cask {CASK}, then use that app"
        ));
    }
    let verb = if installed { "upgrade" } else { "install" };
    let out = std::process::Command::new(&brew)
        .args([verb, "--cask", CASK])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("brew could not start: {e}"))?;
    if let Some(log) = log {
        let mut text = format!("$ brew {verb} --cask {CASK}\n").into_bytes();
        text.extend_from_slice(&out.stdout);
        text.extend_from_slice(&out.stderr);
        let _ = std::fs::write(log, text);
    }
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("brew {verb} failed; see update.log"))
    }
}

impl crate::App {
    pub(super) fn start_updater(&mut self) {
        let proxy = self.proxy.clone();
        bbt_rt::handle().spawn(async move {
            loop {
                if let Ok(Some(version)) = tokio::task::spawn_blocking(latest).await
                    && newer(&version, CURRENT)
                {
                    let _ =
                        proxy.send_event(crate::UiEvent::Update(Some(Update::Available(version))));
                }
                tokio::time::sleep(EVERY).await;
            }
        });
    }

    pub(super) fn update_arrived(&mut self, update: Option<Update>) {
        let next = match update {
            Some(update) => match merge(self.scene.update.as_ref(), update) {
                Some(next) => Some(next),
                None => return,
            },
            None => None,
        };
        self.scene.apply_update(next);
        self.request_redraw();
    }

    pub(super) fn update_clicked(&mut self) {
        match self.scene.update.clone() {
            Some(Update::Available(version) | Update::Failed(version)) => {
                self.scene
                    .apply_update(Some(Update::Installing(version.clone())));
                self.request_redraw();
                let proxy = self.proxy.clone();
                let log = bboxy450_term::restart::run_dir().map(|dir| dir.join("update.log"));
                bbt_rt::handle().spawn(async move {
                    let done = tokio::task::spawn_blocking(move || install(log))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()));
                    let next = match done {
                        Ok(()) => Update::Ready(version),
                        Err(reason) => Update::Failed(reason),
                    };
                    let _ = proxy.send_event(crate::UiEvent::Update(Some(next)));
                });
            }
            Some(Update::Ready(_)) => {
                let started = bboxy450_term::restart::run_dir()
                    .ok_or_else(|| "run directory unavailable".to_owned())
                    .and_then(|dir| bboxy450_term::restart::start(&dir).map(|_| ()));
                if let Err(reason) = started {
                    self.logger.write(format!("update restart: {reason}"));
                    self.scene.apply_update(Some(Update::Failed(reason)));
                    self.request_redraw();
                }
            }
            Some(Update::Installing(_)) | None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cask_version_decides_and_a_click_in_flight_is_kept() {
        let cask = "cask \"singularity\" do\n  version \"0.3.1\"\n  sha256 \"ab\"\nend\n";
        assert_eq!(cask_version(cask).as_deref(), Some("0.3.1"));
        assert_eq!(cask_version("cask do\nend"), None);
        assert!(newer("0.3.1", "0.3.0"));
        assert!(newer("0.10.0", "0.9.9"));
        assert!(!newer("0.3.0", "0.3.0"));
        assert!(!newer("0.2.9", "0.3.0"));
        assert!(!newer("0.4.0-beta", "0.3.0"));
        let available = Update::Available("0.3.1".into());
        for kept in [
            Update::Installing("0.3.1".into()),
            Update::Ready("0.3.1".into()),
        ] {
            assert_eq!(merge(Some(&kept), available.clone()), None);
        }
        assert_eq!(merge(None, available.clone()), Some(available.clone()));
        let failed = Update::Failed("brew upgrade failed; see update.log".into());
        assert_eq!(merge(Some(&failed), available.clone()), Some(available));
    }
}
