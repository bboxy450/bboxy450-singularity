// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#![allow(clippy::disallowed_methods)] // Fixture IO only.
use bboxy450_harness_wake_up::{
    HarnessRecord, Ulid,
    launch::{LaunchContext, plan},
};
use std::path::Path;
const PROMPT: &str =
    "ROLE: EXECUTOR\nFollow the assigned settings prompt: \"literal\" \\ path · next line.\n";

#[test]
fn overlay_creation_refuses_existing_symlinks_and_directories() {
    use bboxy450_harness_wake_up::capability::{Refusal, create_overlay};
    use std::{fs, os::unix::fs::PermissionsExt};
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("unrelated");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("keep"), b"unrelated contents").unwrap();
    let path = root.path().join(format!("launch-{}", Ulid::new()));
    std::os::unix::fs::symlink(&target, &path).unwrap();
    let error = create_overlay(&path).err().unwrap();
    assert_eq!(
        error.get_ref().unwrap().downcast_ref::<Refusal>(),
        Some(&Refusal::OverlaySymlink)
    );
    assert_eq!(
        fs::read(target.join("keep")).unwrap(),
        b"unrelated contents"
    );
    assert!(
        fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert_eq!(
        create_overlay(&path).err().unwrap().to_string(),
        "seat_admission_overlay_exists"
    );
    fs::remove_dir(&path).unwrap();
    let owned = create_overlay(&path).unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o7777,
        0o700
    );
    drop(owned);
    assert!(!path.exists(), "unretained overlay must be removed");
}

#[test]
fn a_failed_plan_removes_its_capability_overlay() {
    let root = tempfile::tempdir().unwrap();
    let mut record = HarnessRecord::builtin("claude").unwrap();
    // Rejected in the Claude wiring branch, after the capability has been created.
    record.command.push("--bare".into());
    let result = plan(
        &record,
        &LaunchContext {
            id: Ulid::new(),
            generation: 1,
            name: "failed plan",
            role_name: "executor",
            harness_session_id: None,
            skill: "fixture",
            skills: &[],
            cwd: root.path(),
            role_prompt: PROMPT,
            executable: Path::new("/tmp/owned app"),
            overlay_parent: root.path(),
            user_home: root.path(),
            user_zdotdir: None,
            socket: Path::new("/tmp/owned.sock"),
            capability: [31; 32],
            resume: false,
        },
    );
    assert!(result.is_err());
    assert_eq!(
        std::fs::read_dir(root.path()).unwrap().count(),
        0,
        "FailedPlanRemovesOwnedOverlay"
    );
}

#[test]
fn a_wiring_write_failure_removes_its_capability_overlay() {
    let root = tempfile::tempdir().unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .env_clear()
        .env("HOME", root.path())
        .env("CAPABILITY_FAILURE_ROOT", root.path())
        .args(["--ignored", "--exact", "failed_wiring_child"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "owned file-limit fixture: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        std::fs::read_dir(root.path()).unwrap().count(),
        0,
        "FailedWiringRemovesOwnedOverlay"
    );
}

#[test]
#[ignore = "owned subprocess with a private file-size limit"]
fn failed_wiring_child() {
    let root = std::path::PathBuf::from(std::env::var_os("CAPABILITY_FAILURE_ROOT").unwrap());
    let limit = libc::rlimit {
        rlim_cur: 65,
        rlim_max: 65,
    };
    // SAFETY: only this owned subprocess is affected; the pointer is initialized.
    assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_FSIZE, &limit) }, 0);
    // SAFETY: SIG_IGN is a valid handler; only this fixture process is affected.
    unsafe {
        libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
    }
    let record = HarnessRecord::builtin("claude").unwrap();
    let error = plan(
        &record,
        &LaunchContext {
            id: Ulid::new(),
            generation: 1,
            name: "failed wiring",
            role_name: "executor",
            harness_session_id: None,
            skill: "fixture",
            skills: &[],
            cwd: &root,
            role_prompt: PROMPT,
            executable: Path::new("/tmp/owned app"),
            overlay_parent: &root,
            user_home: &root,
            user_zdotdir: None,
            socket: Path::new("/tmp/owned.sock"),
            capability: [31; 32],
            resume: false,
        },
    )
    .err()
    .unwrap();
    // The first write (65-byte capability) fits; subsequent Claude wiring fails.
    assert_eq!(
        error
            .downcast_ref::<std::io::Error>()
            .unwrap()
            .raw_os_error(),
        Some(libc::EFBIG)
    );
    assert_eq!(
        std::fs::read_dir(root).unwrap().count(),
        0,
        "FailedWiringRemovesOwnedOverlay"
    );
}
// keeps: spec harness-kits §5
#[test]
fn resumed_generation_gets_a_fresh_overlay_and_keeps_the_native_resume_path() {
    let temp = tempfile::tempdir().unwrap();
    for kind in ["claude", "codex"] {
        let id = Ulid::new();
        let session = "00000000-0000-4000-8000-000000000001";
        let record = HarnessRecord::builtin(kind).unwrap();
        let first = plan(
            &record,
            &LaunchContext {
                id,
                generation: 1,
                name: "resumed fixture",
                role_name: "executor",
                harness_session_id: Some(session),
                skill: "caller-owned skill content",
                skills: &[],
                cwd: temp.path(),
                role_prompt: PROMPT,
                executable: Path::new("/tmp/our app"),
                overlay_parent: temp.path(),
                user_home: temp.path(),
                user_zdotdir: None,
                socket: Path::new("/tmp/first.sock"),
                capability: [31; 32],
                resume: false,
            },
        )
        .unwrap();
        let resumed = plan(
            &record,
            &LaunchContext {
                id,
                generation: 2,
                name: "resumed fixture",
                role_name: "executor",
                harness_session_id: Some(session),
                skill: "caller-owned skill content",
                skills: &[],
                cwd: temp.path(),
                role_prompt: PROMPT,
                executable: Path::new("/tmp/our app"),
                overlay_parent: temp.path(),
                user_home: temp.path(),
                user_zdotdir: None,
                socket: Path::new("/tmp/second.sock"),
                capability: [32; 32],
                resume: true,
            },
        )
        .unwrap();
        assert_ne!(first.overlay, resumed.overlay);
        assert_eq!(resumed.env["BBOXY_GENERATION"], "2");
        assert_eq!(resumed.env["BBOXY_SOCK"], "/tmp/second.sock");
        assert_ne!(
            bboxy450_harness_wake_up::capability::read(Path::new(
                &first.env["BBOXY_CAPABILITY_FILE"]
            ))
            .unwrap(),
            bboxy450_harness_wake_up::capability::read(Path::new(
                &resumed.env["BBOXY_CAPABILITY_FILE"]
            ))
            .unwrap()
        );
        assert!(!resumed.env.contains_key("HOME"));
        assert!(!resumed.env.contains_key("CODEX_HOME"));
        let args = &resumed.args;
        assert_eq!(
            &args[args.len() - 2..],
            [
                if kind == "claude" {
                    "--resume"
                } else {
                    "resume"
                },
                session
            ]
        );
        assert!(!args.iter().any(|arg| arg == "--strict-mcp-config"));
        // A resumed seat never also claims a fresh native session id.
        assert!(!args.iter().any(|arg| arg == "--session-id"), "{kind}: {args:?}");
        assert_eq!(resumed.harness_session_id.as_deref(), Some(session));
        first.cleanup().unwrap();
        assert!(resumed.overlay.is_dir());
        resumed.cleanup().unwrap();
    }
}

/// Independent fixture client inspects the actual argv, JSON/TOML, quoted hook
/// command and inherited MCP env. The mux keeps the same client's real-PTY test.
// keeps: spec harness-kits §5
#[test]
fn first_launch_fixture_checks_wiring_and_preserves_user_config() {
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("operator home");
    let files = [
        (".claude/settings.json", "operator settings"),
        (".claude/settings.local.json", "operator local settings"),
        (".claude/plugins/operator/plugin.json", "operator plugin"),
        (".claude/skills/operator/SKILL.md", "operator skill"),
        (".codex/config.toml", "operator config"),
        (".codex/hooks.json", "operator hooks"),
    ];
    for (name, content) in files {
        let path = home.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let shim = temp.path().join("our 'quoted' app");
    fs::write(&shim, include_bytes!("fixtures/seat_wiring.py")).unwrap();
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o700)).unwrap();
    let skill = bboxy450_harness_wake_up::launch::render_skill(
        "Role {{ROLE_NAME}} ({{ROLE_CLASS}}).\n1. **Orient.\n2. **Tasks.\n3. **Messages.\n4. **Artifacts.\nStorage does not prove model receipt",
        "\"executor\"",
        "\"worker\"",
    );
    for (kind, pre_released) in [("claude", true), ("codex", true), ("claude", false)] {
        let id = Ulid::new();
        let output = temp.path().join(format!("{kind}-{pre_released}.json"));
        let release = output.with_extension("release");
        if pre_released {
            fs::write(&release, "exit").unwrap();
        }
        let mut record = HarnessRecord::builtin(kind).unwrap();
        record.command = vec![
            shim.to_string_lossy().into(),
            kind.into(),
            output.to_string_lossy().into(),
            shim.to_string_lossy().into(),
            PROMPT.into(),
        ];
        let plan = plan(
            &record,
            &LaunchContext {
                id,
                generation: 1,
                name: "wiring fixture",
                role_name: "executor",
                harness_session_id: None,
                skill: &skill,
                skills: &[],
                cwd: temp.path(),
                role_prompt: PROMPT,
                executable: &shim,
                overlay_parent: temp.path(),
                user_home: &home,
                user_zdotdir: None,
                socket: Path::new("/tmp/fixture.sock"),
                capability: [74; 32],
                resume: false,
            },
        )
        .unwrap();
        struct Owned(std::process::Child);
        impl Drop for Owned {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let _runtime = plan.runtime.as_ref().map(|runtime| {
            Owned(
                Command::new(&runtime.program)
                    .args(&runtime.args)
                    .envs(&plan.env)
                    .envs(&runtime.env)
                    .current_dir(&plan.cwd)
                    .spawn()
                    .unwrap(),
            )
        });
        let mut command = Command::new(&plan.program);
        command
            .args(&plan.args)
            .envs(&plan.env)
            .current_dir(&plan.cwd);
        if pre_released {
            let child = command.output().unwrap();
            assert!(
                child.status.success(),
                "{kind}: {}",
                String::from_utf8_lossy(&child.stderr)
            );
        } else {
            use std::io::BufRead;
            use std::os::fd::AsRawFd;
            let mut child = Owned(
                command
                    .env("BBT_FIXTURE_REPORT_READY", "1")
                    .stdout(std::process::Stdio::piped())
                    .spawn()
                    .unwrap(),
            );
            let stdout = child.0.stdout.take().unwrap();
            let mut descriptor = libc::pollfd {
                fd: stdout.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: stdout belongs to this live private fixture child.
            assert!(
                unsafe { libc::poll(&mut descriptor, 1, 30_000) } > 0,
                "fixture report hung"
            );
            let mut line = String::new();
            std::io::BufReader::new(stdout)
                .read_line(&mut line)
                .unwrap();
            assert_eq!(line, "fixture-report-ready\n");
            eprintln!("owned fixture killed before release: {}", child.0.id());
            child.0.kill().unwrap();
            child.0.wait().unwrap();
            // A release remains an ordinary parent-created file even if its
            // receiver has died. A FIFO would leave fs::write waiting forever.
            assert!(!release.exists(), "release must not be a precreated FIFO");
            fs::write(&release, "exit").unwrap();
            assert!(release.is_file());
        }
        let report: serde_json::Value = serde_json::from_slice(&fs::read(output).unwrap()).unwrap();
        assert_eq!(report["identity"]["seat"], id.to_string());
        assert_eq!(report["identity"]["generation"], "1");
        assert_eq!(report["identity"]["role"], "executor");
        assert_eq!(report["identity"]["capability_present"], true);
        assert_eq!(report["identity"]["socket"], "/tmp/fixture.sock");
        assert_eq!(report["mcp"]["argv"], serde_json::json!(["mcp"]));
        assert_eq!(report["skill_present"], true);
        assert_eq!(report["role_prompt_preserved"], true);
        assert_eq!(
            fs::metadata(&plan.overlay).unwrap().permissions().mode() & 0o777,
            0o700
        );
        plan.cleanup().unwrap();
    }
    for (name, content) in files {
        assert_eq!(
            fs::read(home.join(name)).unwrap(),
            content.as_bytes(),
            "{name}"
        );
    }
}
