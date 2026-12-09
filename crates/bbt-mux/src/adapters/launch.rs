// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use super::HarnessRecord;
use crate::{LaunchSpec, registry::SeatRecord, store::Result};
pub use bboxy450_harness_wake_up::launch::{CODEX_HOOK_EVENTS, exec_when_ready};
use std::path::{Path, PathBuf};

pub struct LaunchContext<'a> {
    pub seat: &'a SeatRecord,
    pub cwd: &'a Path,
    pub role_prompt: &'a str,
    pub executable: &'a Path,
    pub overlay_parent: &'a Path,
    pub user_home: &'a Path,
    pub user_zdotdir: Option<&'a Path>,
    pub socket: &'a Path,
    pub capability: [u8; 32],
    pub resume: bool,
}
pub struct LaunchOptions {
    pub transport_argv: Option<Vec<String>>,
    pub via: Option<bbt_proto::TransportSpec>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
    pub role_prompt: String,
    pub executable: PathBuf,
    pub user_home: PathBuf,
    pub user_zdotdir: Option<PathBuf>,
    pub resume: bool,
}
pub struct LaunchPlan {
    pub spec: LaunchSpec,
    pub overlay: PathBuf,
    pub harness_session_id: Option<String>,
    pub notes: Vec<&'static str>,
    pub shared_runtime: Option<PathBuf>,
}

/// Apply the operator's assignments at exec, after login startup has loaded the
/// user's tools. Passing them to the outer shell would let .zprofile overwrite
/// values which the launcher promises to run explicitly.
pub(crate) fn with_environment(spec: &mut LaunchSpec, env: &[(String, String)]) {
    if env.is_empty() {
        return;
    }
    fn wrap(program: &mut String, args: &mut Vec<String>, env: &[(String, String)]) {
        let command = std::mem::replace(program, "/usr/bin/env".into());
        let original = std::mem::take(args);
        *args = env
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        args.push(command);
        args.extend(original);
    }
    wrap(&mut spec.program, &mut spec.args, env);
    if let Some(companion) = &mut spec.companion {
        wrap(&mut companion.program, &mut companion.args, env);
    }
}
impl LaunchPlan {
    /// The owner calls this only after process exit, never at close-grace start.
    pub fn cleanup(self) -> Result<()> {
        bboxy450_harness_wake_up::launch::cleanup_overlay(
            &self.overlay,
            self.spec
                .companion
                .as_ref()
                .map(|c| c.ready_socket.as_path()),
        )?;
        Ok(())
    }
}
pub fn plan(record: &HarnessRecord, context: &LaunchContext<'_>) -> Result<LaunchPlan> {
    bbt_rt::assert_not_ui_thread();
    record.validate()?;
    plan_neutral(&super::mapping::harness(record), context)
}

/// The shell loads the user's tools/settings, then exec keeps the owned PID.
fn user_login_shell() -> String {
    let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut storage = vec![0u8; 16 * 1024];
    let mut found = std::ptr::null_mut();
    // SAFETY: getpwuid_r writes only into the supplied record/buffer; a successful
    // non-null result owns a NUL-terminated pw_shell until storage is dropped.
    let result = unsafe {
        libc::getpwuid_r(
            libc::geteuid(),
            entry.as_mut_ptr(),
            storage.as_mut_ptr().cast(),
            storage.len(),
            &mut found,
        )
    };
    if result == 0 && !found.is_null() {
        let entry = unsafe { entry.assume_init() };
        if !entry.pw_shell.is_null() {
            let shell = unsafe { std::ffi::CStr::from_ptr(entry.pw_shell) }.to_string_lossy();
            if Path::new(shell.as_ref()).is_absolute() {
                return shell.into_owned();
            }
        }
    }
    std::env::var("SHELL")
        .ok()
        .filter(|value| Path::new(value).is_absolute())
        .unwrap_or_else(|| {
            if cfg!(target_os = "macos") {
                "/bin/zsh"
            } else {
                "/bin/sh"
            }
            .into()
        })
}

pub(crate) fn in_login_shell(
    spec: &mut LaunchSpec,
    kind: &str,
    home: &Path,
    zdotdir: Option<&Path>,
) {
    if kind == "zsh" {
        return;
    } // Already an integrated interactive login shell.
    let shell = user_login_shell();
    fn wrap(program: &mut String, args: &mut Vec<String>, shell: &str, kind: &str) {
        let executable = std::mem::replace(program, shell.into());
        let original = std::mem::take(args);
        let missing = "bboxy450-harness is not installed on PATH. In a bboxy450-singularity checkout run make build-harness, then add target/debug to PATH.";
        if Path::new(shell)
            .file_name()
            .is_some_and(|name| name == "fish")
        {
            let script = if kind == "bboxy450-harness" {
                format!(
                    "type -q -- $argv[1]; or begin; printf '%s\\n' '{missing}' >&2; exit 127; end; exec $argv"
                )
            } else {
                "exec $argv".into()
            };
            *args = vec!["-ilc".into(), script, executable];
        } else {
            *args = vec![
                "-ilc".into(),
                if kind == "bboxy450-harness" {
                    format!(
                        "command -v \"$1\" >/dev/null 2>&1 || {{ printf '%s\\n' '{missing}' >&2; exit 127; }}; exec \"$@\""
                    )
                } else {
                    "exec \"$@\"".into()
                },
                "bboxy450-harness".into(),
                executable,
            ];
        }
        args.extend(original);
    }
    fn environment(
        env: &mut std::collections::BTreeMap<String, String>,
        home: &Path,
        zdotdir: Option<&Path>,
        shell: &str,
    ) {
        env.entry("HOME".into())
            .or_insert_with(|| home.to_string_lossy().into_owned());
        if let Some(zdotdir) = zdotdir {
            env.entry("ZDOTDIR".into())
                .or_insert_with(|| zdotdir.to_string_lossy().into_owned());
        }
        env.entry("SHELL".into()).or_insert_with(|| shell.into());
    }
    wrap(&mut spec.program, &mut spec.args, &shell, kind);
    environment(&mut spec.env, home, zdotdir, &shell);
    if let Some(companion) = &mut spec.companion {
        wrap(&mut companion.program, &mut companion.args, &shell, kind);
        environment(&mut companion.env, home, zdotdir, &shell);
    }
}

/// The seat workflow skill, followed by the reply-style rules generated from
/// the emphasis vocabulary the renderer draws (bbt_ui_model::emphasis).
pub(crate) fn workflow_skill(role: &crate::registry::Role) -> Result<String> {
    let skill = bboxy450_harness_wake_up::launch::render_skill(
        include_str!("skills/bboxy450/SKILL.md"),
        &serde_json::to_string(&role.name)?,
        &serde_json::to_string(&role.class)?,
    );
    Ok(format!(
        "{}\n\n{}",
        skill.trim_end(),
        bbt_ui_model::emphasis::guidance()
    ))
}

pub(super) fn plan_neutral(
    record: &bboxy450_harness_wake_up::HarnessRecord,
    context: &LaunchContext<'_>,
) -> Result<LaunchPlan> {
    super::validate_role(&record.kind, &context.seat.role)?;
    let skill = workflow_skill(&context.seat.role)?;
    let executor_prompt;
    let role_prompt = if record.kind == "bboxy450-harness" && context.seat.role.name == "executor" {
        executor_prompt = format!(
            "{}\nKeep the task open while your make land runs until you have its result or its completion wake is pending. When the wake is pending, end the turn and let it resume work.",
            context.role_prompt
        );
        &executor_prompt
    } else {
        context.role_prompt
    };
    // The same role filter the MCP skill tools apply, over the seat's working
    // folder; MCP stays the live view when skills change mid-generation.
    let selected = crate::mcp::skills::launch_skills(context.cwd, &context.seat.role);
    let skills: Vec<_> = selected
        .iter()
        .map(|s| bboxy450_harness_wake_up::launch::SkillFile {
            name: &s.name,
            description: &s.description,
            content: &s.content,
        })
        .collect();
    let plan = bboxy450_harness_wake_up::launch::plan(
        record,
        &bboxy450_harness_wake_up::LaunchContext {
            id: context.seat.id,
            generation: context.seat.generation,
            name: &context.seat.name,
            role_name: &context.seat.role.name,
            harness_session_id: context.seat.harness_session_id.as_deref(),
            skill: &skill,
            skills: &skills,
            cwd: context.cwd,
            role_prompt,
            executable: context.executable,
            overlay_parent: context.overlay_parent,
            user_home: context.user_home,
            user_zdotdir: context.user_zdotdir,
            socket: context.socket,
            capability: context.capability,
            resume: context.resume,
        },
    )?;
    let plan = super::mapping::launch_plan(plan, context.seat.id, context.seat.generation);
    plan.spec.validate()?;
    Ok(plan)
}

/// The agent command of a `bboxy450-harness` seat placed on a machine: this
/// process's sibling `bboxy450-term-remote attach`, carried by ssh or to a
/// Fly.io app, to the machine's remote supervisor for `swarm`, with the
/// machine's directory as the session cwd and `profile` as the harness
/// profile the agent runs on there. The harness GUI stays local.
pub fn remote_agent(
    via: &bbt_proto::TransportSpec,
    swarm: crate::Ulid,
    remote_cwd: &str,
    profile: Option<&str>,
) -> Result<Vec<String>> {
    via.validate().map_err(crate::store::invalid)?;
    let link = std::env::current_exe()?
        .parent()
        .ok_or_else(|| crate::store::invalid("missing sibling directory"))?
        .join("bboxy450-term-remote");
    let mut agent = vec![link.to_string_lossy().into_owned(), "attach".into()];
    match via.kind.as_str() {
        "fly" => agent.extend(["--fly".into(), via.route.clone()]),
        "ssh" => {
            let mut carrier = vec![
                "ssh".to_owned(),
                "-T".into(),
                "-o".into(),
                "BatchMode=yes".into(),
                "-o".into(),
                "ConnectTimeout=10".into(),
                "-o".into(),
                "ServerAliveInterval=15".into(),
            ];
            if let Some(port) = via.port {
                carrier.extend(["-p".into(), port.to_string()]);
            }
            if let Some(key) = via.key.as_deref().filter(|k| !k.is_empty()) {
                carrier.extend(["-i".into(), key.into()]);
            }
            carrier.extend(["--".into(), via.route.clone()]);
            agent.extend(["--via".into(), shell_words::join(carrier)]);
        }
        _ => {
            return Err(crate::store::invalid(
                "a machine is an ssh host or a fly app",
            ));
        }
    }
    agent.extend([
        "--state".into(),
        format!("~/.bboxy450-remote/swarm-{swarm}"),
        "--swarm".into(),
        swarm.to_string(),
        "--cwd".into(),
        remote_cwd.to_owned(),
    ]);
    if let Some(profile) = profile {
        agent.extend(["--profile".into(), profile.to_owned()]);
    }
    Ok(agent)
}

/// The local supervisor owns the transport client. Remote cwd/environment live
/// only in its configured command, never in the local process launch context.
pub fn transport_spec(
    seat: &SeatRecord,
    harness: &HarnessRecord,
    options: &LaunchOptions,
) -> Result<LaunchSpec> {
    let via = options
        .via
        .as_ref()
        .ok_or_else(|| crate::store::invalid("missing transport"))?;
    let argv = if let Some(argv) = &options.transport_argv {
        argv.clone()
    } else {
        via.argv(
            &options.cwd.to_string_lossy(),
            &harness.command,
            &options.env,
        )
        .map_err(crate::store::invalid)?
    };
    if argv.first().is_none_or(String::is_empty) {
        return Err(crate::store::invalid(
            "transport returned an empty executable",
        ));
    }
    let mut spec = LaunchSpec::new(&argv[0], &options.user_home);
    spec.seat = seat.id;
    spec.generation = seat.generation;
    spec.args = argv[1..].to_vec();
    spec.validate()?;
    Ok(spec)
}

#[cfg(test)]
mod login_shell_tests {
    use super::*;
    use std::{
        os::unix::{fs::PermissionsExt, process::CommandExt},
        process::{Command, Stdio},
    };

    fn private_login_shell(program: &str) -> Command {
        let mut command = Command::new(program);
        command.stdin(Stdio::null());
        // An interactive login shell can open /dev/tty even with null stdin.
        // Give it a fresh session before exec so its job control cannot take
        // over the terminal that is running the test.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        command
    }

    #[test]
    fn harness_branding_missing_binary_names_the_canonical_build() {
        let root = tempfile::tempdir().unwrap();
        let mut spec = LaunchSpec::new(
            root.path().join("absent-bboxy-harness").to_string_lossy(),
            root.path(),
        );
        in_login_shell(
            &mut spec,
            "bboxy450-harness",
            root.path(),
            Some(root.path()),
        );
        let output = private_login_shell(&spec.program)
            .args(&spec.args)
            .envs(&spec.env)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(127));
        let reason = String::from_utf8_lossy(&output.stderr);
        assert!(
            reason.contains("bboxy450-harness is not installed on PATH"),
            "{reason}"
        );
        assert!(reason.contains("make build-harness"), "{reason}");
        assert!(reason.contains("add target/debug to PATH"), "{reason}");
    }

    #[test]
    #[ignore = "night: real login-shell exec boundary; make test-boundaries runs it"]
    fn login_shell_exec_keeps_pid_exports_and_literal_arguments_for_harness_and_companion() {
        let root = tempfile::tempdir().unwrap();
        let bin = root.path().join("tools");
        std::fs::create_dir(&bin).unwrap();
        let executable = bin.join("fixture-harness");
        std::fs::write(
            &executable,
            "#!/bin/sh\nprintf '%s\\000' \"$$\" \"$BBT_LOGIN_TOOL\" \"$BBT_RC_TOOL\" \"$@\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(
            root.path().join(".zprofile"),
            "export BBT_LOGIN_TOOL=profile\n",
        )
        .unwrap();
        std::fs::write(
            root.path().join(".zshrc"),
            format!(
                "export BBT_RC_TOOL=rc\nexport PATH='{}:/usr/bin:/bin'\n",
                bin.display()
            ),
        )
        .unwrap();
        let literal = "space 'quote' \"double\" ; $HOME $(echo must-not-expand)";
        let mut spec = LaunchSpec::new("fixture-harness", root.path());
        spec.args = vec![literal.into(), "".into()];
        spec.companion = Some(Box::new(bbt_supervisor::protocol::CompanionSpec {
            program: "fixture-harness".into(),
            args: vec!["app-server".into(), literal.into()],
            env: Default::default(),
            ready_socket: root.path().join("runtime.sock"),
        }));
        in_login_shell(&mut spec, "codex", root.path(), Some(root.path()));
        let companion = spec.companion.as_ref().unwrap();
        for (program, args, env, expected) in [
            (&spec.program, &spec.args, &spec.env, vec![literal, ""]),
            (
                &companion.program,
                &companion.args,
                &companion.env,
                vec!["app-server", literal],
            ),
        ] {
            let child = private_login_shell(program)
                .args(args)
                .env_clear()
                .envs(env)
                .current_dir(root.path())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let pid = child.id();
            let output = child.wait_with_output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let fields: Vec<_> = output
                .stdout
                .split(|byte| *byte == 0)
                .map(|field| String::from_utf8_lossy(field).into_owned())
                .collect();
            assert_eq!(
                fields[0],
                pid.to_string(),
                "shell must exec, not fork the harness"
            );
            assert_eq!(&fields[1..3], ["profile", "rc"]);
            assert_eq!(&fields[3..fields.len() - 1], expected);
        }
    }
}

#[cfg(test)]
mod remote_agent_tests {
    use super::*;
    // State: a machine with route, port and key. Safety: the agent is this
    // process's sibling link over ssh with those options, the swarm's state
    // directory under the remote home, and the machine's directory as cwd;
    // Anything but an ssh host or a fly app is refused.
    #[test]
    fn machine_seat_agent_is_the_sibling_link_over_ssh() {
        let via = bbt_proto::TransportSpec {
            kind: "ssh".into(),
            route: "agent@build-box".into(),
            port: Some(2222),
            key: Some("/Users/me/.ssh/id_ed25519".into()),
            fields: Default::default(),
        };
        let swarm = crate::Ulid::from(7_u128);
        let argv = remote_agent(&via, swarm, "~/work", None).unwrap();
        assert!(argv[0].ends_with("/bboxy450-term-remote"));
        assert_eq!(argv[1], "attach");
        assert_eq!(argv[2], "--via");
        assert_eq!(
            argv[3],
            "ssh -T -o 'BatchMode=yes' -o 'ConnectTimeout=10' -o 'ServerAliveInterval=15' -p 2222 -i /Users/me/.ssh/id_ed25519 -- agent@build-box"
        );
        assert_eq!(
            &argv[4..],
            [
                "--state",
                &format!("~/.bboxy450-remote/swarm-{swarm}"),
                "--swarm",
                &swarm.to_string(),
                "--cwd",
                "~/work"
            ]
        );
        // A Fly.io app is its own carrier; the seat's profile rides along.
        let fly = bbt_proto::TransportSpec {
            kind: "fly".into(),
            route: "my-app".into(),
            port: None,
            key: None,
            fields: Default::default(),
        };
        let argv = remote_agent(&fly, swarm, "~", Some("codex")).unwrap();
        assert_eq!(&argv[1..4], ["attach", "--fly", "my-app"]);
        assert_eq!(&argv[argv.len() - 2..], ["--profile", "codex"]);
        let mosh = bbt_proto::TransportSpec {
            kind: "mosh".into(),
            ..fly
        };
        assert!(remote_agent(&mosh, swarm, "~", None).is_err());
    }
}
