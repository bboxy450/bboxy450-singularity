// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Restart the app and resume every running seat: `ctl app restart`, the app menu's
//! "Restart (Keep Sessions)", and `make restart-recover` all run this.
//!
//! The work happens in a detached copy of this binary (`--restart-recover <run dir>`),
//! because the restart stops the window, logic and supervisor that started it. It
//! snapshots the running seats, closes the window (which detaches), kills logic before
//! the supervisor so no seat exit is recorded as an orderly stop, then opens the app
//! with `--recover-seats`: each seat relaunches under its own id, role, swarm, tasks
//! and native session. Only the owner PIDs recorded in this run directory are
//! signalled, and only when they are this binary.
#![expect(
    clippy::disallowed_methods,
    reason = "the worker is its own process with no UI thread; `start` only creates the log and spawns it"
)]
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The worker's flag: `bboxy450-singularity --restart-recover [run dir]`.
pub const FLAG: &str = "--restart-recover";

/// The shortest gap between two restarts.
pub const COOLDOWN: Duration = Duration::from_secs(300);

/// The newest `restart-*.json` snapshot younger than `within`, if any.
fn recent_restart(run_dir: &Path, now: std::time::SystemTime, within: Duration) -> Option<PathBuf> {
    std::fs::read_dir(run_dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("restart-") && name.ends_with(".json")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        // A snapshot from the future (clock skew) counts as recent, never as old.
        .filter(|(at, _)| now.duration_since(*at).unwrap_or_default() < within)
        .max()
        .map(|(_, path)| path)
}

/// The run directory logic also uses.
pub fn run_dir() -> Option<PathBuf> {
    bbt_mux::transport::default_socket_path()
        .ok()?
        .parent()
        .map(Path::to_path_buf)
}

/// Seats that are open with a running process, from a `ctl seat ls` reply.
pub fn running(listing: &Value) -> Vec<String> {
    let mut ids: Vec<String> = listing["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|seat| {
            seat["record"]["lifecycle"] == "open" && seat["state"]["process"]["kind"] == "running"
        })
        .filter_map(|seat| seat["record"]["id"].as_str().map(str::to_owned))
        .collect();
    ids.sort();
    ids
}

/// The PID an owner file names: `<run>/<role>.owner.json`.
fn owner(run_dir: &Path, role: &str) -> Result<i32, String> {
    let path = run_dir.join(format!("{role}.owner.json"));
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|value| value["process"]["pid"].as_i64())
        .and_then(|pid| i32::try_from(pid).ok())
        .filter(|pid| *pid > 1)
        .ok_or_else(|| format!("{}: no owner pid", path.display()))
}

/// Whether `pid` is running this binary.
fn ours(pid: i32, exe: &Path) -> bool {
    Command::new("/bin/ps")
        .args(["-o", "command=", "-p", &pid.to_string()])
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains(&*exe.to_string_lossy()))
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

fn signal(pid: i32, signal: i32) {
    // SAFETY: `pid` is an owner PID this run directory recorded and `ours` confirmed.
    unsafe { libc::kill(pid, signal) };
}

fn gone(pid: i32, within: Duration) -> bool {
    let started = Instant::now();
    while alive(pid) {
        if started.elapsed() >= within {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

/// Start the detached worker and return its log. The caller may die with the app.
pub fn start(run_dir: &Path) -> Result<PathBuf, String> {
    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let log = run_dir.join("restart.log");
    let file = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
    let mut worker = Command::new(exe);
    worker
        .arg(FLAG)
        .arg(run_dir)
        .stdin(Stdio::null())
        .stdout(file.try_clone().map_err(|e| e.to_string())?)
        .stderr(file);
    // SAFETY: setsid is async-signal-safe; its own session keeps the worker alive
    // when the window, logic and supervisor that started it are stopped.
    unsafe {
        worker.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    worker.spawn().map_err(|e| e.to_string())?;
    Ok(log)
}

/// The restart itself; `say` receives each line of progress.
pub fn worker(run_dir: &Path, say: &mut dyn FnMut(String)) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let ctl = |args: &[&str]| -> Option<Value> {
        let out = Command::new(&exe).arg("ctl").args(args).output().ok()?;
        out.status
            .success()
            .then(|| serde_json::from_slice(&out.stdout).ok())
            .flatten()
    };
    // Whatever starts the worker (launchd KeepAlive, a script loop, a double click)
    // must not turn one restart into a loop: the snapshot is the record of the last one.
    if let Some(last) = recent_restart(run_dir, std::time::SystemTime::now(), COOLDOWN) {
        return Err(format!(
            "refusing: a restart ran less than {} s ago ({})",
            COOLDOWN.as_secs(),
            last.display()
        ));
    }
    let listing = ctl(&["seat", "ls"]).ok_or("seat list unavailable; is the app running?")?;
    let before = running(&listing);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let snapshot = run_dir.join(format!("restart-{stamp}.json"));
    std::fs::write(&snapshot, listing.to_string())
        .map_err(|e| format!("{}: {e}", snapshot.display()))?;
    say(format!(
        "restart: snapshot {} ({} running seats)",
        snapshot.display(),
        before.len()
    ));
    let (gui, logic, supervisor) = (
        owner(run_dir, "gui")?,
        owner(run_dir, "logic")?,
        owner(run_dir, "supervisor")?,
    );
    for pid in [gui, logic, supervisor] {
        if !ours(pid, &exe) {
            return Err(format!("pid {pid} is not {}; refusing", exe.display()));
        }
    }
    signal(gui, libc::SIGTERM);
    // A window that does not quit within 30 s is killed: stopping half way leaves
    // the seats with no logic and no window.
    if !gone(gui, Duration::from_secs(30)) {
        say(format!("restart: window {gui} did not quit; killing it"));
        signal(gui, libc::SIGKILL);
        gone(gui, Duration::from_secs(30));
    }
    // Logic first: once it is gone no seat exit can be recorded as an orderly stop.
    for pid in [logic, supervisor] {
        signal(pid, libc::SIGKILL);
        gone(pid, Duration::from_secs(30));
    }
    // The bundle when there is one, so macOS treats it as the same app.
    let opened = match exe
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
    {
        Some(bundle) => Command::new("/usr/bin/open")
            .arg(bundle)
            .args(["--args", "--recover-seats"])
            .status()
            .map(|status| status.success()),
        None => Command::new(&exe)
            .arg("--recover-seats")
            .stdin(Stdio::null())
            .spawn()
            .map(|_| true),
    };
    if !opened.unwrap_or(false) {
        return Err("the app could not be opened again".into());
    }
    let wait = |ready: &mut dyn FnMut() -> bool| {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(180) {
            if ready() {
                return true;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        false
    };
    if !wait(&mut || ctl(&["app", "status"]).is_some()) {
        return Err("the app did not come back".into());
    }
    let mut missing = before.clone();
    wait(&mut || {
        let now = ctl(&["seat", "ls"])
            .map(|listing| running(&listing))
            .unwrap_or_default();
        missing.retain(|id| !now.contains(id));
        missing.is_empty()
    });
    if !missing.is_empty() {
        return Err(format!(
            "not running after restart: {} (snapshot {})",
            missing.join(" "),
            snapshot.display()
        ));
    }
    say(format!("restart: all {} seats running again", before.len()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_open_seats_with_a_running_process_must_come_back() {
        let listing = json!({"data": [
            {"record": {"id": "B", "lifecycle": "open"}, "state": {"process": {"kind": "running"}}},
            {"record": {"id": "A", "lifecycle": "open"}, "state": {"process": {"kind": "running"}}},
            {"record": {"id": "C", "lifecycle": "open"}, "state": {"process": {"kind": "exited"}}},
            {"record": {"id": "D", "lifecycle": "closed"}, "state": {"process": {"kind": "running"}}},
            {"record": {"id": "E", "lifecycle": "open"}, "state": {}},
        ]});
        assert_eq!(running(&listing), ["A", "B"]);
        assert!(running(&json!({"error": "x"})).is_empty());
    }

    #[test]
    fn a_second_restart_within_the_cooldown_is_refused() {
        let run = tempfile::tempdir().unwrap();
        let now = std::time::SystemTime::now();
        assert_eq!(recent_restart(run.path(), now, COOLDOWN), None);
        std::fs::write(run.path().join("restart.log"), "").unwrap();
        std::fs::write(run.path().join("restart-1.json.after"), "").unwrap();
        assert_eq!(recent_restart(run.path(), now, COOLDOWN), None);
        let snap = run.path().join("restart-1.json");
        std::fs::write(&snap, "{}").unwrap();
        assert_eq!(recent_restart(run.path(), now, COOLDOWN), Some(snap));
        // Broken control: once the cooldown has passed the worker may run again.
        let later = now + COOLDOWN + Duration::from_secs(1);
        assert_eq!(recent_restart(run.path(), later, COOLDOWN), None);
    }

    #[test]
    fn owner_files_name_a_real_pid_and_another_program_is_never_ours() {
        let run = tempfile::tempdir().unwrap();
        assert!(owner(run.path(), "gui").is_err());
        std::fs::write(
            run.path().join("gui.owner.json"),
            r#"{"process":{"pid":4242}}"#,
        )
        .unwrap();
        assert_eq!(owner(run.path(), "gui"), Ok(4242));
        // Init, zero and garbage are refused before anything is signalled.
        for bad in [
            r#"{"process":{"pid":1}}"#,
            r#"{"process":{"pid":0}}"#,
            r#"{"process":{}}"#,
            "x",
        ] {
            std::fs::write(run.path().join("logic.owner.json"), bad).unwrap();
            assert!(owner(run.path(), "logic").is_err(), "{bad}");
        }
        let me = std::process::id() as i32;
        assert!(ours(me, &std::env::current_exe().unwrap()));
        assert!(!ours(
            me,
            Path::new("/Applications/Other.app/Contents/MacOS/other")
        ));
        assert!(alive(me) && gone(i32::MAX - 1, Duration::from_millis(1)));
    }
}
