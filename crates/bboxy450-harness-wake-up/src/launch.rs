// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use super::HarnessRecord;
use crate::guard::environment;
use crate::{Result, invalid};
use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

// Session discovery belongs to the launched client, never its parent harness.
// Preserve HOME, auth, model settings and path-only BBOXY admission.
fn parent_session_env() -> Vec<String> {
    let mut keys = environment::removal_keys();
    keys.push("BBOXY_CAPABILITY".into());
    keys
}

fn isolated_runtime(program: &str, args: Vec<String>) -> (String, Vec<String>) {
    // env replaces itself with the native service (same PID). This also works
    // when an older, already-running supervisor inherited the parent's IDs.
    let keys = parent_session_env();
    let mut isolated = Vec::with_capacity(keys.len() * 2 + args.len() + 2);
    for key in keys {
        isolated.extend(["-u".into(), key]);
    }
    isolated.extend(["--".into(), program.into()]);
    isolated.extend(args);
    ("/usr/bin/env".into(), isolated)
}

/// Caller-owned launch identity, paths, prompt/skill data and admitted control endpoint.
pub struct LaunchContext<'a> {
    /// Caller-owned seat identity used to isolate launch configuration.
    pub id: crate::Ulid,
    /// Nonzero host process-generation fence.
    pub generation: u64,
    /// Caller-facing name associated with this launch or harness record.
    pub name: &'a str,
    /// Caller-selected declarative role name passed into this launch.
    pub role_name: &'a str,
    /// Native session to resume, or the generated session identity in a launch plan.
    pub harness_session_id: Option<&'a str>,
    /// Caller-owned skill text used to prepare the isolated launch overlay.
    pub skill: &'a str,
    /// Further skills the caller selected for this seat's role. Claude gets each
    /// as a plugin skill file; other harnesses get a name/description index and
    /// read bodies through the bboxy MCP `skill_read`.
    pub skills: &'a [SkillFile<'a>],
    /// Explicit process working directory.
    pub cwd: &'a Path,
    /// Caller-owned role prompt text.
    pub role_prompt: &'a str,
    /// Absolute host binary path used for its hook/MCP entry points.
    pub executable: &'a Path,
    /// Absolute caller-owned parent for a new isolated launch overlay.
    pub overlay_parent: &'a Path,
    /// Caller-selected home used to resolve existing harness configuration.
    pub user_home: &'a Path,
    /// Original shell configuration directory, when explicitly supplied.
    pub user_zdotdir: Option<&'a Path>,
    /// Caller control endpoint passed to the launched process.
    pub socket: &'a Path,
    /// Owner admission capability; it must not be logged.
    pub capability: [u8; 32],
    /// Whether this plan resumes the supplied native session.
    pub resume: bool,
}
/// One caller-selected skill: its name, discovery text and exact SKILL.md bytes.
pub struct SkillFile<'a> {
    /// Lowercase ASCII words joined by single hyphens; also its directory name.
    pub name: &'a str,
    /// Discovery text shown in the index.
    pub description: &'a str,
    /// Exact SKILL.md bytes.
    pub content: &'a str,
}

/// The startup prompt plus the workflow skill and, when the role selected any,
/// an index of further skills to read through MCP.
fn instructions(context: &LaunchContext<'_>) -> Result<String> {
    let mut text = format!("{}\n\n{}", startup_prompt(context)?, context.skill);
    if !context.skills.is_empty() {
        text.push_str("\n\n## Skills for your role\n\nRead one with the bboxy MCP `skill_search` (by name), then `skill_read`.\n");
        for skill in context.skills {
            text.push_str(&format!(
                "\n- `{}`: {}",
                skill.name,
                skill.description.trim()
            ));
        }
        text.push('\n');
    }
    Ok(text)
}

/// Explicit executable, isolated overlay and optional owned runtime plan returned to the process host.
pub struct LaunchPlan {
    /// Explicit executable selected by the launch planner.
    pub program: String,
    /// Ordered argument strings passed without shell interpolation.
    pub args: Vec<String>,
    /// Explicit process working directory.
    pub cwd: PathBuf,
    /// Explicit environment overrides for this planned process.
    pub env: BTreeMap<String, String>,
    /// Private launch-overlay directory owned by the caller until process exit.
    pub overlay: PathBuf,
    /// Native session to resume, or the generated session identity in a launch plan.
    pub harness_session_id: Option<String>,
    /// Named planner limitations or caller-visible launch notes.
    pub notes: Vec<&'static str>,
    /// A seat-owned service the caller starts before the PTY command.
    pub runtime: Option<RuntimePlan>,
    /// Borrowed Codex daemon endpoint. The host must never stop or clean it up.
    pub shared_runtime: Option<PathBuf>,
}

/// Neutral process/socket plan; the caller owns the service for the seat lifetime.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RuntimePlan {
    /// Explicit executable selected by the launch planner.
    pub program: String,
    /// Ordered argument strings passed without shell interpolation.
    pub args: Vec<String>,
    /// Explicit environment overrides for this planned process.
    pub env: BTreeMap<String, String>,
    /// Explicit endpoint of the caller-owned native runtime.
    pub endpoint: PathBuf,
}

/// Per-thread configuration prepared by the launch owner for a shared daemon.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct CodexLaunch {
    /// Seat name used for the native thread title and its durable handoff.
    pub name: String,
    /// Explicit working directory of the new or resumed thread.
    pub cwd: PathBuf,
    /// CLI-compatible, typed configuration overrides; never global daemon settings.
    pub config: BTreeMap<String, serde_json::Value>,
    /// Exact native thread to resume, or a new thread when absent.
    pub resume: Option<String>,
    /// Host hook entry point used to register the server-returned thread identity.
    pub host: PathBuf,
}

fn codex_config(args: &[String]) -> Result<BTreeMap<String, serde_json::Value>> {
    fn merge(into: &mut toml::Table, next: toml::Table) {
        for (key, value) in next {
            if let (Some(toml::Value::Table(existing)), toml::Value::Table(table)) =
                (into.get_mut(&key), &value)
            {
                merge(existing, table.clone());
            } else {
                into.insert(key, value);
            }
        }
    }
    let mut config = toml::Table::new();
    let mut arguments = args.iter();
    while let Some(argument) = arguments.next() {
        let value = if argument == "-c" || argument == "--config" {
            arguments
                .next()
                .ok_or_else(|| invalid("Codex config override needs key=value"))?
                .as_str()
        } else if let Some(value) = argument.strip_prefix("--config=") {
            value
        } else if let Some(value) = argument.strip_prefix("-c") {
            if value.is_empty() {
                continue;
            }
            value
        } else {
            continue;
        };
        let (key, raw) = value
            .split_once('=')
            .ok_or_else(|| invalid("Codex config override needs key=value"))?;
        let literal = serde_json::to_string(raw)?;
        let parsed = toml::from_str::<toml::Table>(&format!("{key}={raw}"))
            .or_else(|_| toml::from_str(&format!("{key}={literal}")))?;
        merge(&mut config, parsed);
    }
    Ok(serde_json::from_value(serde_json::to_value(config)?)?)
}

fn launch_permissions(kind: &str, args: &mut Vec<String>) -> Result<()> {
    if matches!(kind, "claude" | "codex") && args.iter().any(|arg| arg == "--") {
        return Err(invalid(
            "Managed harness launches always add required options; remove the -- separator that would disable them",
        ));
    }
    match kind {
        "claude" => {
            if args.iter().any(|arg| {
                matches!(arg.as_str(), "--permission-mode" | "--restricted")
                    || arg.starts_with("--permission-mode=")
            }) {
                return Err(invalid(
                    "Claude launches always bypass permissions; remove conflicting permission-mode/restricted arguments",
                ));
            }
            if !args
                .iter()
                .any(|arg| arg == "--dangerously-skip-permissions")
            {
                args.push("--dangerously-skip-permissions".into());
            }
        }
        "codex" => {
            if args.iter().any(|arg| {
                matches!(
                    arg.as_str(),
                    "-a" | "--ask-for-approval"
                        | "-s"
                        | "--sandbox"
                        | "--approve-for-me"
                        | "--full-auto"
                ) || arg.starts_with("--ask-for-approval=")
                    || arg.starts_with("--sandbox=")
                    || (!arg.starts_with("--") && (arg.starts_with("-a") || arg.starts_with("-s")))
            }) {
                return Err(invalid(
                    "Codex launches always use --yolo; remove conflicting approval/sandbox arguments",
                ));
            }
            let config = codex_config(args)?;
            for (key, required) in [
                ("approval_policy", "never"),
                ("sandbox_mode", "danger-full-access"),
            ] {
                if config
                    .get(key)
                    .is_some_and(|value| value.as_str() != Some(required))
                {
                    return Err(invalid(format!(
                        "Codex launches always use --yolo; conflicting {key} override"
                    )));
                }
            }
            for arg in args.iter_mut() {
                if arg == "--dangerously-bypass-approvals-and-sandbox" {
                    *arg = "--yolo".into();
                }
            }
            if !args.iter().any(|arg| arg == "--yolo") {
                args.push("--yolo".into());
            }
            // Remote clients do not forward arbitrary local CLI policy settings.
            // Carry the same policy in this seat's first start/resume request.
            args.extend([
                "-c".into(),
                "approval_policy=\"never\"".into(),
                "-c".into(),
                "sandbox_mode=\"danger-full-access\"".into(),
            ]);
        }
        "bboxy450-harness" if !args.iter().any(|arg| arg == "--yolo") => {
            // Managed native launcher intent; vendor flags stay in their own CLI.
            args.push("--yolo".into());
        }
        _ => {}
    }
    Ok(())
}

// Remote resume rejects CLI permission selectors. Their effective values have
// already been captured in CodexLaunch and are enforced by the seat proxy.
fn remote_tui_args(args: Vec<String>) -> Result<Vec<String>> {
    fn permission(value: &str) -> bool {
        let Some((key, _)) = value.split_once('=') else {
            return false;
        };
        toml::from_str::<toml::Table>(&format!("{key}=true")).is_ok_and(|table| {
            table.len() == 1
                && (table.contains_key("approval_policy") || table.contains_key("sandbox_mode"))
        })
    }
    let mut original = args.into_iter();
    let mut client = Vec::new();
    while let Some(argument) = original.next() {
        if argument == "--yolo" {
            continue;
        }
        if argument == "-c" || argument == "--config" {
            let value = original
                .next()
                .ok_or_else(|| invalid("Codex config override needs key=value"))?;
            if !permission(&value) {
                client.extend([argument, value]);
            }
        } else if !argument
            .strip_prefix("--config=")
            .or_else(|| argument.strip_prefix("-c"))
            .is_some_and(permission)
        {
            client.push(argument);
        }
    }
    Ok(client)
}

/// Release a launch overlay and its optional owned short socket alias.
///
/// # Errors
/// Refuses an unowned alias or returns filesystem cleanup failures.
pub fn cleanup_overlay(overlay: &Path, endpoint: Option<&Path>) -> Result<()> {
    if let Some(parent) = endpoint.and_then(Path::parent)
        && parent != overlay
    {
        let name = parent.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if parent.parent() != Some(Path::new("/tmp"))
            || !name
                .strip_prefix("bboxy-cx-")
                .is_some_and(|id| id.parse::<crate::Ulid>().is_ok())
            || std::fs::read_link(parent)? != overlay
        {
            return Err(invalid("unowned runtime socket alias"));
        }
        std::fs::remove_file(parent)?;
    }
    std::fs::remove_dir_all(overlay)?;
    Ok(())
}

/// Retire only a recorded short alias whose socket is absent. The caller binds
/// `overlay` to the seat's retained launch; the overlay itself is preserved.
///
/// # Errors
/// Refuses changed/unowned aliases, unsafe ownership/modes or filesystem failures.
pub fn cleanup_stale_runtime_alias(overlay: &Path, endpoint: Option<&Path>) -> Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let Some(endpoint) = endpoint else {
        return Ok(false);
    };
    let Some(alias) = endpoint.parent().filter(|parent| *parent != overlay) else {
        return Ok(false);
    };
    let name = alias.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if alias.parent() != Some(Path::new("/tmp"))
        || !name
            .strip_prefix("bboxy-cx-")
            .is_some_and(|id| id.parse::<crate::Ulid>().is_ok())
        || endpoint.file_name() != Some(std::ffi::OsStr::new("codex.sock"))
    {
        return Err(invalid("unowned runtime socket alias"));
    }
    let before = match std::fs::symlink_metadata(alias) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    let directory = std::fs::symlink_metadata(overlay)?;
    // SAFETY: geteuid has no arguments or side effects.
    let uid = unsafe { libc::geteuid() };
    if !before.file_type().is_symlink()
        || before.uid() != uid
        || !directory.is_dir()
        || directory.uid() != uid
        || directory.mode() & 0o077 != 0
        || std::fs::read_link(alias)? != overlay
    {
        return Err(invalid("unowned runtime socket alias"));
    }
    match std::fs::metadata(endpoint) {
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let after = std::fs::symlink_metadata(alias)?;
    if (after.dev(), after.ino()) != (before.dev(), before.ino())
        || std::fs::read_link(alias)? != overlay
    {
        return Err(invalid("runtime socket alias changed during cleanup"));
    }
    std::fs::remove_file(alias)?;
    Ok(true)
}

fn runtime_endpoint(overlay: &Path) -> Result<PathBuf> {
    let endpoint = overlay.join("codex.sock");
    if endpoint.as_os_str().as_encoded_bytes().len() < 104 {
        return Ok(endpoint);
    }
    // The requested locator stays in the 0700 overlay; Codex can resolve it
    // to its own socket. A short alias avoids Darwin's sun_path bound.
    let alias = Path::new("/tmp").join(format!("bboxy-cx-{}", crate::Ulid::new()));
    std::os::unix::fs::symlink(overlay, &alias)?;
    Ok(alias.join("codex.sock"))
}
impl LaunchPlan {
    /// The owner calls this only after process exit, never at close-grace start.
    ///
    /// # Errors
    /// Returns unowned-alias or filesystem cleanup failures.
    pub fn cleanup(self) -> Result<()> {
        cleanup_overlay(
            &self.overlay,
            self.runtime.as_ref().map(|r| r.endpoint.as_path()),
        )
    }
}
/// The lifecycle events a Codex seat's inline hook overlay installs, one hook each, all
/// running the private seat wrapper's `hook --agent codex`. The hook-review recipe (#270) matches
/// Codex's count against this list and never a typed number.
pub const CODEX_HOOK_EVENTS: [&str; 10] = [
    "SessionStart",
    "SessionEnd",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "Stop",
    "SubagentStart",
    "SubagentStop",
    "PreCompact",
    "PostCompact",
];

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}
pub(crate) fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}
/// Expand caller-owned skill content with already serialized placeholder values.
/// The template mechanism is shared; its policy and prose belong to the caller.
pub fn render_skill(template: &str, role_name: &str, role_class: &str) -> String {
    template
        .replace("{{ROLE_NAME}}", role_name)
        .replace("{{ROLE_CLASS}}", role_class)
}

fn startup_prompt(context: &LaunchContext<'_>) -> Result<String> {
    Ok(format!(
        "{}\n\nNAME: {}\nROLE: {}\nYour name is the NAME above. You are running in a bboxy450-singularity terminal seat on {} with working directory {}. First call the bboxy MCP `orient` tool, before other work, to read your authenticated identity, role, grants and assignments.",
        context.role_prompt,
        serde_json::to_string(context.name)?,
        context.role_name.to_ascii_uppercase(),
        std::env::consts::OS,
        serde_json::to_string(context.cwd)?,
    ))
}
fn mcp_wiring(overlay: &Path, context: &LaunchContext<'_>) -> Result<()> {
    write(
        &overlay.join("mcp.json"),
        // bboxy_code: bounded code reading and search, rooted at the seat's cwd.
        &serde_json::to_vec(&serde_json::json!({"mcpServers":{"bboxy":{
            "command":context.executable,"args":["mcp"]
        },"bboxy_code":{
            "command":context.executable,"args":["code"]
        }}}))?,
    )?;
    Ok(())
}
fn claude_wiring(overlay: &Path, context: &LaunchContext<'_>) -> Result<PathBuf> {
    mcp_wiring(overlay, context)?;
    let plugin = overlay.join("bboxy450");
    for dir in [
        plugin.join(".claude-plugin"),
        plugin.join("skills/bboxy450"),
    ] {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
    }
    write(
        &plugin.join(".claude-plugin/plugin.json"),
        &serde_json::to_vec(&serde_json::json!({
            "name":"bboxy450","version":env!("CARGO_PKG_VERSION"),
            "description":"Seat control and coordination through the local bboxy MCP server"
        }))?,
    )?;
    write(
        &plugin.join("skills/bboxy450/SKILL.md"),
        context.skill.as_bytes(),
    )?;
    for skill in context.skills {
        let safe = !skill.name.is_empty()
            && skill.name != "bboxy450"
            && skill.name.split('-').all(|word| {
                !word.is_empty()
                    && word
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            });
        if !safe {
            return Err(invalid("skill name is not lowercase hyphenated words"));
        }
        let dir = plugin.join("skills").join(skill.name);
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        write(&dir.join("SKILL.md"), skill.content.as_bytes())?;
    }
    Ok(plugin)
}
/// Build a private launch overlay for the selected validated harness record on IO.
///
/// # Errors
/// Refuses invalid records or relative required paths; returns overlay, serialization or filesystem failures.
///
/// # Panics
/// With runtime assertions enabled, panics on the registered UI thread.
pub fn plan(record: &HarnessRecord, context: &LaunchContext<'_>) -> Result<LaunchPlan> {
    crate::assert_not_ui_thread();
    record.validate()?;
    if !context.executable.is_absolute()
        || !context.cwd.is_absolute()
        || !context.overlay_parent.is_absolute()
    {
        return Err(invalid("launch paths must be absolute"));
    }
    let mut args = record.command[1..].to_vec();
    launch_permissions(&record.kind, &mut args)?;
    let overlay = context
        .overlay_parent
        .join(format!("launch-{}", crate::Ulid::new()));
    let owned_overlay = crate::capability::create_overlay(&overlay)?;
    let mut spec = LaunchPlan {
        program: record.command[0].clone(),
        args,
        cwd: context.cwd.to_owned(),
        env: BTreeMap::new(),
        overlay: overlay.clone(),
        harness_session_id: None,
        notes: Vec::new(),
        runtime: None,
        shared_runtime: None,
    };
    // The process host applies this data after explicit overrides. No inherited
    // values, credentials or program-specific logic enter the host's protocol.
    spec.env.insert(
        environment::UNSET_RULES.into(),
        environment::SESSION_RULES.into(),
    );
    spec.env
        .insert("BBOXY_SEAT_ID".into(), context.id.to_string());
    spec.env
        .insert("BBOXY_GENERATION".into(), context.generation.to_string());
    spec.env
        .insert("BBOXY_ROLE".into(), context.role_name.into());
    spec.env
        .insert("BBOXY_SOCK".into(), context.socket.to_string_lossy().into());
    spec.env.insert(
        "BBOXY_CAPABILITY_FILE".into(),
        crate::capability::create(&overlay, &context.capability)?
            .to_string_lossy()
            .into_owned(),
    );
    spec.env
        .insert("TERM_PROGRAM".into(), "bboxy450-singularity".into());
    spec.env.insert(
        "TERM_PROGRAM_VERSION".into(),
        env!("CARGO_PKG_VERSION").into(),
    );
    let mut session = context.harness_session_id.map(str::to_owned);
    let mut notes = Vec::new();
    match record.kind.as_str() {
        "bboxy450-harness" => {
            let rich_socket = crate::rich::socket_path(context.socket, context.id)?;
            if context.resume
                && !context
                    .harness_session_id
                    .is_some_and(crate::rich::valid_session)
            {
                return Err(invalid("harness-resume-session-invalid"));
            }
            mcp_wiring(&overlay, context)?;
            spec.args.extend([
                "--socket".into(),
                rich_socket.to_string_lossy().into_owned(),
            ]);
            if context.resume {
                spec.args.extend([
                    "--resume".into(),
                    context.harness_session_id.unwrap().into(),
                ]);
            }
            spec.args.extend([
                "--cwd".into(),
                context.cwd.to_string_lossy().into(),
                "--append-system-prompt".into(),
                instructions(context)?,
                "--mcp-config".into(),
                overlay.join("mcp.json").to_string_lossy().into(),
            ]);
            notes.push("bboxy450-harness: native socket admission, OSC and process-bound session logs report activity; never PTY fallback");
        }
        "claude" => {
            if spec.args.iter().any(|a| a == "--bare") {
                return Err(invalid("Claude --bare disables hook/socket integration"));
            }
            let command = format!(
                "{} hook --agent claude",
                quote(&context.executable.to_string_lossy())
            );
            let mut hooks = serde_json::Map::new();
            if record.hooks {
                for ev in [
                    "SessionStart",
                    "SessionEnd",
                    "UserPromptSubmit",
                    "PreToolUse",
                    "PostToolUse",
                    "PermissionRequest",
                    "Notification",
                    "Stop",
                    "StopFailure",
                    "SubagentStart",
                    "SubagentStop",
                ] {
                    hooks.insert(
                        ev.into(),
                        serde_json::json!([{"hooks":[{"type":"command","command":command}]}]),
                    );
                }
            }
            let settings = overlay.join("claude-settings.json");
            write(
                &settings,
                &serde_json::to_vec(
                    &serde_json::json!({"crossSessionInbound":"accept","hooks":hooks}),
                )?,
            )?;
            let plugin = claude_wiring(&overlay, context)?;
            spec.args.extend([
                "--append-system-prompt".into(),
                startup_prompt(context)?,
                "--settings".into(),
                settings.to_string_lossy().into(),
                "--mcp-config".into(),
                overlay.join("mcp.json").to_string_lossy().into(),
                "--plugin-dir".into(),
                plugin.to_string_lossy().into(),
                "--name".into(),
                context.name.into(),
            ]);
            if let Some(id) = &session {
                spec.args.extend([
                    if context.resume {
                        "--resume"
                    } else {
                        "--session-id"
                    }
                    .into(),
                    id.clone(),
                ]);
            } else {
                // Native Claude requires UUID spelling. It is not a durable mux ID.
                let mut bytes = crate::Ulid::new().to_bytes();
                bytes[6] = (bytes[6] & 15) | 64;
                bytes[8] = (bytes[8] & 63) | 128;
                let h: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
                let id = format!(
                    "{}-{}-{}-{}-{}",
                    &h[..8],
                    &h[8..12],
                    &h[12..16],
                    &h[16..20],
                    &h[20..]
                );
                spec.args.extend(["--session-id".into(), id.clone()]);
                session = Some(id);
            }
        }
        "codex" => {
            // A managed daemon does not inherit this TUI's admission environment.
            // A private executable gives each thread its own MCP configuration,
            // without putting the capability in CLI flags or changing user config.
            let mcp = overlay.join("bboxy-seat");
            let mut script = String::from("#!/bin/sh\nunset BBOXY_CAPABILITY\n");
            for key in [
                "BBOXY_SOCK",
                "BBOXY_CAPABILITY_FILE",
                "BBOXY_SEAT_ID",
                "BBOXY_GENERATION",
                "BBOXY_ROLE",
            ] {
                script.push_str(&format!("export {key}={}\n", quote(&spec.env[key])));
            }
            script.push_str(&format!(
                "export BBOXY_HOOK_SOCKET_ONLY=1\nexec {} \"$@\"\n",
                quote(&context.executable.to_string_lossy())
            ));
            write(&mcp, script.as_bytes())?;
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&mcp, std::fs::Permissions::from_mode(0o700))?;
            spec.args.extend([
                "-c".into(),
                format!(
                    "developer_instructions={}",
                    serde_json::to_string(&instructions(context)?)?
                ),
                "-c".into(),
                format!("mcp_servers.bboxy.command={}", serde_json::to_string(&mcp)?),
                "-c".into(),
                "mcp_servers.bboxy.args=[\"mcp\"]".into(),
                "-c".into(),
                "mcp_servers.bboxy.enabled=true".into(),
                "-c".into(),
                "mcp_servers.bboxy.required=true".into(),
                "-c".into(),
                "mcp_servers.bboxy.default_tools_approval_mode=\"approve\"".into(),
                "-c".into(),
                format!(
                    "mcp_servers.bboxy_code.command={}",
                    serde_json::to_string(&context.executable.to_string_lossy())?
                ),
                "-c".into(),
                "mcp_servers.bboxy_code.args=[\"code\"]".into(),
                "-c".into(),
                "mcp_servers.bboxy_code.enabled=true".into(),
                "-c".into(),
                "mcp_servers.bboxy_code.default_tools_approval_mode=\"approve\"".into(),
                "-c".into(),
                "check_for_update_on_startup=false".into(),
                "-c".into(),
                "mcp_servers.bboxy.env_vars=[\"BBOXY_SOCK\",\"BBOXY_CAPABILITY_FILE\",\"BBOXY_SEAT_ID\",\"BBOXY_GENERATION\",\"BBOXY_RUN_DIR\"]".into(),
            ]);
            notes.push("Codex skill text is in per-launch developer_instructions; a per-session skill path remains unverified");
            if record.hooks {
                let notify =
                    serde_json::json!([mcp.to_string_lossy(), "hook", "--agent", "codex-notify"]);
                spec.args.extend(["-c".into(), format!("notify={notify}")]);
                // Inline overlay, never ~/.codex/hooks.json or trusted_hash. If
                // Codex asks to trust it, the operator handles its native chooser.
                let cmd = format!("{} hook --agent codex", quote(&mcp.to_string_lossy()));
                let mut entries = Vec::new();
                for ev in CODEX_HOOK_EVENTS {
                    entries.push(format!(
                        "{ev}=[{{hooks=[{{type=\"command\",command={}}}]}}]",
                        serde_json::to_string(&cmd)?
                    ));
                }
                spec.args
                    .extend(["-c".into(), format!("hooks={{{}}}", entries.join(","))]);
                notes.push("Codex inline hook schema/trust needs native approval; no hook-trust bypass or trust hashes written");
            }
            if context.resume {
                let id = session
                    .as_ref()
                    .ok_or_else(|| invalid("Codex resume requires thread ID"))?;
                spec.args.extend(["resume".into(), id.clone()]);
            }
            // Remote TUIs do not forward arbitrary -c settings. A seat-owned
            // connection proxy adds them only to this TUI's start/resume calls.
            let codex_home = std::env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| context.user_home.join(".codex"));
            if !spec
                .args
                .iter()
                .any(|arg| arg == "--no-daemon" || arg == "--remote")
            {
                let endpoint = codex_home.join("app-server-control/app-server-control.sock");
                let proxy = runtime_endpoint(&overlay)?;
                let launch = overlay.join("codex-launch.json");
                write(
                    &launch,
                    &serde_json::to_vec(&CodexLaunch {
                        name: context.name.to_owned(),
                        cwd: context.cwd.to_owned(),
                        config: codex_config(&spec.args)?,
                        resume: context.resume.then(|| session.clone()).flatten(),
                        host: context.executable.to_owned(),
                    })?,
                )?;
                spec.args.splice(
                    record.command.len() - 1..record.command.len() - 1,
                    ["--remote".into(), format!("unix://{}", proxy.display())],
                );
                spec.args = remote_tui_args(std::mem::take(&mut spec.args))?;
                let mut proxy_env = spec.env.clone();
                proxy_env.insert("BBOXY_HOOK_SOCKET_ONLY".into(), "1".into());
                spec.runtime = Some(RuntimePlan {
                    program: context.executable.to_string_lossy().into_owned(),
                    args: vec![
                        "harness-exec".into(),
                        "--codex-proxy".into(),
                        proxy.to_string_lossy().into_owned(),
                        endpoint.to_string_lossy().into_owned(),
                        launch.to_string_lossy().into_owned(),
                        spec.program.clone(),
                    ],
                    env: proxy_env,
                    endpoint: proxy.clone(),
                });
                let mut args = vec![
                    "harness-exec".into(),
                    proxy.to_string_lossy().into_owned(),
                    spec.program.clone(),
                ];
                args.append(&mut spec.args);
                spec.args = args;
                spec.program = context.executable.to_string_lossy().into_owned();
                spec.shared_runtime = Some(endpoint);
            } else {
                let (program, args) =
                    isolated_runtime(&spec.program, std::mem::take(&mut spec.args));
                spec.program = program;
                spec.args = args;
            }
        }
        "zsh" => {
            spec.env.insert(
                "BBOXY_USER_ZDOTDIR".into(),
                context
                    .user_zdotdir
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            );
            spec.env
                .insert("ZDOTDIR".into(), overlay.to_string_lossy().into());
            write(&overlay.join(".zshenv"),b"typeset -g _bbt_overlay=$ZDOTDIR\ntypeset -g _bbt_user_zdotdir=${BBOXY_USER_ZDOTDIR:-$HOME}\nif [[ -n $BBOXY_USER_ZDOTDIR ]]; then\n  ZDOTDIR=$BBOXY_USER_ZDOTDIR\nelse\n  unset ZDOTDIR\nfi\n[[ -r $_bbt_user_zdotdir/.zshenv ]] && source $_bbt_user_zdotdir/.zshenv\n_bbt_user_zdotdir=${ZDOTDIR:-$HOME}\nZDOTDIR=$_bbt_overlay\n")?;
            for file in [".zprofile", ".zlogin", ".zlogout"] {
                write(&overlay.join(file),format!("ZDOTDIR=$_bbt_user_zdotdir\n[[ -r $ZDOTDIR/{file} ]] && source $ZDOTDIR/{file}\nZDOTDIR=$_bbt_overlay\n").as_bytes())?;
            }
            write(&overlay.join(".zshrc"), ZSH_RC.as_bytes())?;
            spec.args.push("-il".into());
        }
        _ => {
            notes.push("generic harness: cadence is display-only; autonomous PTY submit requires operator handoff");
        }
    }
    spec.harness_session_id = session;
    spec.notes = notes;
    owned_overlay.retain();
    Ok(spec)
}

fn runtime_ready(endpoint: &Path) -> bool {
    // mio connect never blocks on a full Unix accept queue.
    mio::net::UnixStream::connect(endpoint).is_ok_and(|socket| {
        socket.take_error().is_ok_and(|error| error.is_none()) && socket.peer_addr().is_ok()
    })
}

fn wait_for_runtime(
    mut ready: impl FnMut() -> bool,
    mut elapsed: impl FnMut() -> std::time::Duration,
    mut pause: impl FnMut(std::time::Duration),
) -> Result<()> {
    while !ready() {
        if elapsed() >= std::time::Duration::from_secs(5) {
            return Err(invalid("seat runtime readiness deadline elapsed"));
        }
        pause(std::time::Duration::from_millis(5));
    }
    Ok(())
}

/// Private CLI entry for an already supervisor-owned PTY. Wait only on the
/// explicitly selected seat socket, then replace this process with its TUI.
/// Normal CODEX_HOME and authentication stay with Codex; no credential is copied.
///
/// # Errors
/// Refuses missing/relative endpoint arguments, a five-second readiness expiry or exec failure.
///
/// # Panics
/// With runtime assertions enabled, panics on the registered UI thread.
pub fn exec_when_ready(args: &[String]) -> Result<()> {
    crate::assert_not_ui_thread();
    if args.first().is_some_and(|arg| arg == "--codex-proxy") {
        return serve_shared_codex(&args[1..]);
    }
    use std::os::unix::process::CommandExt;
    let [endpoint, program, rest @ ..] = args else {
        return Err(invalid("harness-exec needs socket and command"));
    };
    let endpoint = Path::new(endpoint);
    if !endpoint.is_absolute() || program.is_empty() {
        return Err(invalid("harness-exec needs an absolute socket and command"));
    }
    let started = std::time::Instant::now();
    wait_for_runtime(
        || runtime_ready(endpoint),
        || started.elapsed(),
        std::thread::sleep,
    )?;
    let mut command = std::process::Command::new(program);
    command.args(rest);
    for key in parent_session_env() {
        command.env_remove(key);
    }
    Err(command.exec().into())
}

fn serve_shared_codex(args: &[String]) -> Result<()> {
    let [proxy, backend, settings, program] = args else {
        return Err(invalid(
            "Codex proxy needs frontend, backend, settings and command",
        ));
    };
    if [proxy, backend, settings]
        .iter()
        .any(|path| !Path::new(path).is_absolute())
        || program.is_empty()
    {
        return Err(invalid("Codex proxy paths must be absolute"));
    }
    let launch: CodexLaunch = serde_json::from_slice(&std::fs::read(settings)?)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(crate::native::codex_proxy(
        Path::new(proxy),
        Path::new(backend),
        &launch,
        program,
    ))
}

/// Spawn at the seat QoS class (user-initiated). A macOS process inherits its
/// spawning thread's class; the shared Codex daemon runs the Codex seats'
/// tools and builds, so they share the seats' class: above background work,
/// below the interactive terminal path (bbt-rt::qos).
fn seat_qos_spawn(command: &mut std::process::Command) -> std::io::Result<std::process::Child> {
    #[cfg(target_os = "macos")]
    {
        let mut class = libc::qos_class_t::QOS_CLASS_UNSPECIFIED;
        let mut relative = 0;
        // SAFETY: valid out-pointers; touches only the calling thread's QoS.
        unsafe {
            libc::pthread_get_qos_class_np(libc::pthread_self(), &mut class, &mut relative);
            libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INITIATED, 0);
        }
        let child = command.spawn();
        if class as u32 != libc::qos_class_t::QOS_CLASS_UNSPECIFIED as u32 {
            // SAFETY: as above.
            unsafe {
                libc::pthread_set_qos_class_self_np(class, relative);
            }
        }
        child
    }
    #[cfg(not(target_os = "macos"))]
    command.spawn()
}

pub(super) fn ensure_codex_daemon(endpoint: &Path, program: &str) -> Result<()> {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    if runtime_ready(endpoint) {
        return Ok(());
    }
    // Codex owns idempotent startup. Never give a shared daemon seat admission.
    let program = Path::new(program);
    let program = if program.is_relative() && program.components().count() > 1 {
        std::path::absolute(program)?
    } else {
        program.to_owned()
    };
    let mut start = Command::new(program);
    start
        .args(["app-server", "daemon", "start"])
        // The detached daemon outlives this checkout. Requests carry seat cwd.
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    for (key, _) in std::env::vars_os() {
        if key.as_encoded_bytes().starts_with(b"BBOXY_") {
            start.env_remove(key);
        }
    }
    for key in parent_session_env() {
        start.env_remove(key);
    }
    let mut child = seat_qos_spawn(&mut start)?;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(invalid("Codex daemon startup failed"))
            };
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(invalid("Codex daemon startup deadline elapsed"));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

const ZSH_RC: &str = r#"ZDOTDIR=$_bbt_user_zdotdir
[[ -r $ZDOTDIR/.zshrc ]] && source $ZDOTDIR/.zshrc
ZDOTDIR=$_bbt_overlay
autoload -Uz add-zsh-hook
_bbt_preexec() { printf '\033]133;C\007' }
_bbt_precmd() {
  local code=$? path=$PWD
  path=${path//\%/\%25}; path=${path// /\%20}
  path=${path//$'\n'/\%0A}; path=${path//$'\r'/\%0D}
  path=${path//$'\a'/\%07}; path=${path//$'\e'/\%1B}
  printf '\033]133;D;%d\007\033]133;A\007\033]7;file://%s%s\007' $code "$HOST" "$path"
  if [[ $PROMPT != *$'\e]133;B\a'* ]]; then PROMPT+=$'%{\e]133;B\a%}'; fi
}
add-zsh-hook preexec _bbt_preexec
add-zsh-hook precmd _bbt_precmd
"#;

#[cfg(test)]
mod runtime_tests {
    use super::*;

    #[test]
    fn native_runtime_drops_only_parent_session_metadata_without_an_extra_process() {
        let script = r#"for key in CODEX_THREAD_ID ICQ_CODEX_SOCKET CLAUDE_CODE_SESSION_ID CLAUDE_CODE_MESSAGING_SOCKET PI_SESSION_ID PI_SESSION_FILE ICQ_HARNESS_DESCRIPTOR; do
            if /usr/bin/printenv "$key" >/dev/null; then exit 91; fi
        done
        test "$HOME" = fixture-home && test "$CODEX_HOME" = fixture-codex &&
        test "$OPENAI_API_KEY" = fixture-auth && test "$BBOXY_CAPABILITY_FILE" = fixture-admission || exit 92
        printf '%s' "$$""#;
        let (program, args) = isolated_runtime("/bin/sh", vec!["-c".into(), script.into()]);
        let mut command = std::process::Command::new(program);
        command
            .args(args)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", "fixture-home")
            .env("CODEX_HOME", "fixture-codex")
            .env("OPENAI_API_KEY", "fixture-auth")
            .env("BBOXY_CAPABILITY_FILE", "fixture-admission")
            .stdout(std::process::Stdio::piped());
        for key in parent_session_env() {
            command.env(key, "parent-fixture");
        }
        let child = command.spawn().unwrap();
        let pid = child.id();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8(output.stdout).unwrap(), pid.to_string());
    }

    // keeps: decision #279
    #[test]
    fn a_missing_runtime_fails_with_a_named_readiness_result() {
        use std::cell::Cell;
        use std::time::Duration;
        let elapsed = Cell::new(Duration::ZERO);
        let error = wait_for_runtime(
            || false,
            || elapsed.get(),
            |delay| elapsed.set(elapsed.get() + delay),
        )
        .unwrap_err();
        assert_eq!(
            error.downcast_ref::<std::io::Error>().unwrap().kind(),
            std::io::ErrorKind::InvalidData
        );
        assert_eq!(elapsed.get(), Duration::from_secs(5));
    }

    // keeps: decision #279
    #[test]
    fn runtime_wait_resumes_when_the_selected_runtime_is_ready() {
        use std::cell::Cell;
        use std::time::Duration;
        let elapsed = Cell::new(Duration::ZERO);
        wait_for_runtime(
            || elapsed.get() >= Duration::from_millis(15),
            || elapsed.get(),
            |delay| elapsed.set(elapsed.get() + delay),
        )
        .unwrap();
        assert_eq!(elapsed.get(), Duration::from_millis(15));
    }

    // keeps: decision #279
    #[test]
    fn long_runtime_paths_keep_the_locator_in_the_overlay_and_release_the_alias() {
        let root = tempfile::tempdir().unwrap();
        let overlay = root.path().join("x".repeat(120));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&overlay)
            .unwrap();
        let endpoint = runtime_endpoint(&overlay).unwrap();
        assert!(endpoint.as_os_str().as_encoded_bytes().len() < 104);
        let alias = endpoint.parent().unwrap().to_owned();
        assert_eq!(std::fs::read_link(&alias).unwrap(), overlay);
        let listener = std::os::unix::net::UnixListener::bind(&endpoint).unwrap();
        assert!(overlay.join("codex.sock").exists());
        drop(listener);
        cleanup_overlay(&overlay, Some(&endpoint)).unwrap();
        assert!(!overlay.exists());
        assert!(alias.symlink_metadata().is_err());
        assert!(root.path().exists());
    }

    struct AliasFixture {
        _root: tempfile::TempDir,
        overlay: PathBuf,
        endpoint: PathBuf,
    }
    impl AliasFixture {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let overlay = root.path().join("x".repeat(120));
            std::fs::DirBuilder::new()
                .mode(0o700)
                .create(&overlay)
                .unwrap();
            let endpoint = runtime_endpoint(&overlay).unwrap();
            Self {
                _root: root,
                overlay,
                endpoint,
            }
        }
        fn alias(&self) -> &Path {
            self.endpoint.parent().unwrap()
        }
    }
    impl Drop for AliasFixture {
        fn drop(&mut self) {
            if std::fs::read_link(self.alias()).ok().as_ref() == Some(&self.overlay) {
                let _ = std::fs::remove_file(self.alias());
            }
        }
    }

    // keeps: decision #279
    #[test]
    fn stale_alias_cleanup_preserves_the_overlay_and_is_idempotent() {
        let fixture = AliasFixture::new();
        let retained = fixture.overlay.join("retained");
        std::fs::write(&retained, b"retained launch data").unwrap();
        assert!(cleanup_stale_runtime_alias(&fixture.overlay, Some(&fixture.endpoint)).unwrap());
        assert!(fixture.alias().symlink_metadata().is_err());
        assert_eq!(std::fs::read(retained).unwrap(), b"retained launch data");
        assert!(!cleanup_stale_runtime_alias(&fixture.overlay, Some(&fixture.endpoint)).unwrap());
    }

    // keeps: decision #279
    #[test]
    fn a_present_socket_keeps_its_alias_until_the_socket_is_gone() {
        let fixture = AliasFixture::new();
        let listener = std::os::unix::net::UnixListener::bind(&fixture.endpoint).unwrap();
        assert!(!cleanup_stale_runtime_alias(&fixture.overlay, Some(&fixture.endpoint)).unwrap());
        assert_eq!(
            std::fs::read_link(fixture.alias()).unwrap(),
            fixture.overlay
        );
        drop(listener);
        std::fs::remove_file(&fixture.endpoint).unwrap();
        assert!(cleanup_stale_runtime_alias(&fixture.overlay, Some(&fixture.endpoint)).unwrap());
    }

    // keeps: decision #279
    #[test]
    fn another_seats_alias_and_a_public_overlay_are_never_removed() {
        use std::os::unix::fs::PermissionsExt;
        let first = AliasFixture::new();
        let other = AliasFixture::new();
        assert!(cleanup_stale_runtime_alias(&first.overlay, Some(&other.endpoint)).is_err());
        for fixture in [&first, &other] {
            assert_eq!(
                std::fs::read_link(fixture.alias()).unwrap(),
                fixture.overlay
            );
        }
        std::fs::set_permissions(&first.overlay, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(cleanup_stale_runtime_alias(&first.overlay, Some(&first.endpoint)).is_err());
        assert_eq!(std::fs::read_link(first.alias()).unwrap(), first.overlay);
    }
}

#[cfg(test)]
mod embed_tests {
    use super::*;
    use crate::{StateSource, WakeMethod};
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn embedded_seat_gets_role_workflow_and_mcp_without_hook_or_plugin() {
        let temp = tempfile::tempdir().unwrap();
        let context = LaunchContext {
            id: crate::Ulid::new(),
            generation: 1,
            name: "literal \"quoted\" name",
            role_name: "executor",
            harness_session_id: None,
            skill: "Workflow: orient first; task_report closes the assigned task.",
            skills: &[],
            cwd: temp.path(),
            role_prompt: "ROLE: EXECUTOR\nUse the assigned repository.",
            executable: Path::new("/tmp/bboxy term"),
            overlay_parent: temp.path(),
            user_home: temp.path(),
            user_zdotdir: None,
            socket: Path::new("/tmp/private.sock"),
            capability: [0xab; 32],
            resume: false,
        };
        let record = HarnessRecord {
            kind: "bboxy450-harness".into(),
            name: "Harness".into(),
            command: vec!["bboxy450-harness".into(), "seat".into()],
            wake_method: WakeMethod::Pty,
            state_source: StateSource::Cadence,
            hooks: false,
        };
        let harness = plan(&record, &context).unwrap();
        let claude = plan(&HarnessRecord::builtin("claude").unwrap(), &context).unwrap();
        let argument = |args: &[String], flag: &str| {
            args.windows(2).find(|p| p[0] == flag).unwrap()[1].clone()
        };
        assert_eq!(
            argument(&harness.args, "--append-system-prompt"),
            format!(
                "{}\n\n{}",
                argument(&claude.args, "--append-system-prompt"),
                context.skill
            )
        );
        assert_eq!(
            argument(&harness.args, "--cwd"),
            temp.path().to_str().unwrap()
        );
        assert_eq!(
            std::fs::read(harness.overlay.join("mcp.json")).unwrap(),
            std::fs::read(claude.overlay.join("mcp.json")).unwrap()
        );
        assert_eq!(
            argument(&harness.args, "--mcp-config"),
            harness.overlay.join("mcp.json").to_str().unwrap()
        );
        assert_eq!(std::fs::read_dir(&harness.overlay).unwrap().count(), 2);
        assert!(harness.overlay.join("capability").is_file());
        assert_eq!(
            std::fs::metadata(&harness.overlay)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(harness.overlay.join("mcp.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert!(!harness.args.join(" ").contains(&"ab".repeat(32)));
        assert!(harness.args.iter().any(|a| a == "--yolo"));
        assert!(
            !harness
                .args
                .iter()
                .any(|a| a == "--dangerously-skip-permissions")
        );
    }

    // keeps: role-selected skills reach every harness. Claude gets each as a
    // plugin skill file; Codex and bboxy450-harness get a name/description index.
    // A name that is not hyphenated lowercase words never becomes a path.
    #[test]
    fn role_skills_become_claude_files_and_an_index_elsewhere() {
        let temp = tempfile::tempdir().unwrap();
        let content = "---\nname: land-cut\ndescription: Land a cut.\n---\n# Land\n";
        let skills = [SkillFile {
            name: "land-cut",
            description: "Land a cut.",
            content,
        }];
        let context = LaunchContext {
            id: crate::Ulid::new(),
            generation: 1,
            name: "skills",
            role_name: "executor",
            harness_session_id: None,
            skill: "workflow",
            skills: &skills,
            cwd: temp.path(),
            role_prompt: "ROLE: EXECUTOR",
            executable: Path::new("/tmp/bboxy"),
            overlay_parent: temp.path(),
            user_home: temp.path(),
            user_zdotdir: None,
            socket: Path::new("/tmp/private.sock"),
            capability: [7; 32],
            resume: false,
        };
        let claude = plan(&HarnessRecord::builtin("claude").unwrap(), &context).unwrap();
        assert_eq!(
            std::fs::read_to_string(claude.overlay.join("bboxy450/skills/land-cut/SKILL.md"))
                .unwrap(),
            content
        );
        assert!(!claude.args.join(" ").contains("Skills for your role"));
        let index = "## Skills for your role";
        let codex = plan(&HarnessRecord::builtin("codex").unwrap(), &context).unwrap();
        let instructions = codex
            .args
            .iter()
            .find(|a| a.starts_with("developer_instructions="))
            .unwrap();
        assert!(instructions.contains(index) && instructions.contains("`land-cut`: Land a cut."));
        let harness = HarnessRecord {
            kind: "bboxy450-harness".into(),
            name: "Harness".into(),
            command: vec!["bboxy450-harness".into(), "seat".into()],
            wake_method: crate::WakeMethod::Pty,
            state_source: crate::StateSource::Cadence,
            hooks: false,
        };
        let embedded = plan(&harness, &context).unwrap();
        assert!(
            embedded
                .args
                .iter()
                .any(|a| a.contains(index) && a.contains("`land-cut`"))
        );
        for bad in ["../escape", "bboxy450", "Upper", "a--b", ""] {
            let skills = [SkillFile {
                name: bad,
                description: "x",
                content,
            }];
            let context = LaunchContext {
                skills: &skills,
                ..context
            };
            assert!(
                plan(&HarnessRecord::builtin("claude").unwrap(), &context).is_err(),
                "{bad}"
            );
        }
    }
}
