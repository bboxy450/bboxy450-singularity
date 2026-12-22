// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Seat controls are explicit, generation-bound and independent of GUI focus.
//! Origin/credit: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use ulid::Ulid;

use super::{Call, SeatActor as Actor, tools};
use crate::{
    adapters::{Evidence, WakeCause, WakeOutcome},
    registry::{Class, SeatRecord},
};

pub(crate) const DEFAULT_APPROVED_PROFILE: &str = "bboxy450-harness";
/// The default name of a seat spawned into a task's workspace: the task's slug without
/// its date, as words. `2026-11-27-browser-pane` is `browser pane`.
pub(crate) fn task_seat_name(slug: &str) -> String {
    let dated = slug.len() > 11
        && slug.as_bytes()[..10]
            .iter()
            .enumerate()
            .all(|(i, b)| if matches!(i, 4 | 7) { *b == b'-' } else { b.is_ascii_digit() })
        && slug.as_bytes()[10] == b'-';
    let words = if dated { &slug[11..] } else { slug }.replace('-', " ");
    let name: String = words.trim().chars().take(64).collect();
    if name.is_empty() { "task".into() } else { name }
}
/// A seat's process as the supervisor reports it. It travels beside the adapter's
/// activity label, so `idle` never stands in for a process that has exited.
pub(crate) fn process_view(exited: Option<(u32, Option<&str>)>) -> serde_json::Value {
    match exited {
        Some((code, signal)) => json!({"state":"exited","code":code,"signal":signal}),
        None => json!({"state":"running"}),
    }
}
#[cfg(test)]
mod process_view_tests {
    use serde_json::json;
    #[test]
    fn process_label_reports_an_exit_and_never_calls_it_running() {
        assert_eq!(super::process_view(None), json!({"state":"running"}));
        assert_eq!(
            super::process_view(Some((0, None))),
            json!({"state":"exited","code":0,"signal":null})
        );
        assert_eq!(
            super::process_view(Some((137, Some("SIGKILL")))),
            json!({"state":"exited","code":137,"signal":"SIGKILL"})
        );
    }
}
#[cfg(test)]
mod task_seat_name_tests {
    #[test]
    fn a_task_seat_is_named_for_its_task() {
        assert_eq!(super::task_seat_name("2026-11-27-browser-pane"), "browser pane");
        assert_eq!(super::task_seat_name("harmony-plugin-host"), "harmony plugin host");
        assert_eq!(super::task_seat_name("2026-11-27-"), "2026 11 27");
        assert_eq!(super::task_seat_name(""), "task");
        assert_eq!(super::task_seat_name(&"x".repeat(200)).chars().count(), 64);
    }
}
const APPROVED_PROFILES: [&str; 6] = [
    DEFAULT_APPROVED_PROFILE,
    "claude",
    "codex",
    "pi",
    "omp",
    "zsh",
];

pub(super) fn default_approved_profile() -> String {
    DEFAULT_APPROVED_PROFILE.into()
}

pub(super) fn spawn_profile_properties(mut properties: Value) -> Value {
    properties["approved_profile"] = json!({
        "enum": APPROVED_PROFILES, "default": DEFAULT_APPROVED_PROFILE
    });
    properties["machine"] = json!({
        "type": "string", "minLength": 1, "maxLength": 256,
        "description": "Run the seat on this machine (see machine_list): bboxy450-harness only, cwd is a directory there (absolute or ~/…), harness_profile is the agent signed in there."
    });
    properties["harness_profile"] = json!({
        "type": "string", "pattern": "^[A-Za-z0-9_-]{1,64}$",
        "description": "Profile for bboxy450-harness. Omit for the role's default. See harness_profiles."
    });
    properties["fork"] = json!({
        "type": "string", "minLength": 26, "maxLength": 26,
        "description": "Start the seat as a fork of this bboxy450-harness session (a seat's harness_session_id): the same conversation up to its last finished turn, on harness_profile. The session forked from keeps running untouched."
    });
    properties
}

pub(crate) fn validate_spawn_profiles(approved: &str, profile: Option<&str>) -> Result<(), String> {
    if !APPROVED_PROFILES.contains(&approved) {
        return Err("unapproved spawn profile".into());
    }
    if let Some(name) = profile {
        if approved != DEFAULT_APPROVED_PROFILE {
            return Err("harness_profile applies to bboxy450-harness".into());
        }
        if name.is_empty()
            || name.len() > 64
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return Err("harness_profile: 1 to 64 letters, digits, - or _".into());
        }
    }
    Ok(())
}

pub(crate) fn handles(name: &str) -> bool {
    mutation(name)
        || matches!(
            name,
            "screen_read"
                | "history_read"
                | "layout_read"
                | "harness_profiles"
                | "machine_list"
                | "usage_read"
                | "ctl"
        )
}
pub(crate) fn mutation(name: &str) -> bool {
    matches!(
        name,
        "seat_input_text"
            | "seat_spawn"
            | "seat_split"
            | "seat_focus"
            | "seat_close"
            | "seat_mute"
            | "seat_unmute"
            | "seat_interrupt"
    )
}
pub(crate) fn catalogue(actor: &Actor) -> Vec<Value> {
    let id = json!({"type":"string","pattern":"^[0-7][0-9A-HJKMNP-TV-Z]{25}$"});
    let revision = json!({"type":"string","pattern":"^[1-9][0-9]{0,19}$"});
    let text = json!({"type":"string","minLength":1,"maxLength":16384});
    let mut defs = vec![
        (
            "screen_read",
            "Read bounded viewport text from this process generation. Workers can read only their own seat.",
            json!({"view_cursor":{"type":"string","maxLength":512},"limit_rows":{"type":"integer","minimum":1,"maximum":128}}),
            vec![],
        ),
        (
            "history_read",
            "Page captured records, not semantic terminal rows. Output payloads are base64; gaps and capture cursors are explicit. Workers read only their own seat.",
            json!({"cursor":{"type":"string","maxLength":512},"limit_records":{"type":"integer","minimum":1,"maximum":128}}),
            vec![],
        ),
        (
            "usage_read",
            "Read the resources available now: this machine's CPU, memory and disk percent, and each signed-in AI account's usage (Claude, Codex, ...): percent used of every limit window, pace by reset and reset time (unix seconds). This is the window's usage strip as last sampled; age_seconds says how fresh it is.",
            json!({}),
            vec![],
        ),
        (
            "harness_profiles",
            "List bboxy450-harness profiles on this machine (~/.bboxy450-harness/profiles): name, kind (model or acp-agent), model, agent command and the names of agent environment variables, plus the default profile. Never keys or environment values. Spawn a harness seat on one with seat_spawn harness_profile; switch a live harness seat by sending `/profile NAME` with seat_input_text.",
            json!({}),
            vec![],
        ),
    ];
    if actor.role.class == Class::Oracle {
        let spawn = spawn_profile_properties(
            json!({"swarm_id":id,"cwd":{"type":"string","minLength":1,"maxLength":4096},"workspace":{"type":"object","properties":{"id":id,"expected_revision":{"type":"integer","minimum":1}},"required":["id","expected_revision"],"additionalProperties":false},"role":{"type":"string","minLength":1,"maxLength":128},"name":{"type":"string","minLength":1,"maxLength":128},"tab_id":id,"resume":{"type":"string","minLength":1,"maxLength":128}}),
        );
        let mut split = spawn.clone();
        split["side"] = json!({"enum":["right","bottom"]});
        defs.extend([
            ("seat_input_text","Paste literal text only through the live positive-readiness guard. submit explicitly chooses Enter; rejected input is not queued.",json!({"text":text,"submit":{"type":"boolean"}}),vec!["text","submit"]),
            ("seat_spawn","Launch a seat in a new tab in your swarm. Optional tab_id names the new tab. resume continues an existing Claude, Codex or bboxy450-harness session. For managed workers use workspace {id, expected_revision} from workspace_prepare instead of cwd. The canonical KB stays with the swarm.",spawn,vec!["swarm_id"]),
            ("seat_split","Launch a seat to the right of or below an exact live seat in your swarm, even while the UI is detached. Optional tab_id asserts the anchor tab. Uses the same launch options as seat_spawn.",split,vec!["swarm_id","side"]),
            ("machine_list","List the machines the operator set up in Settings, where bboxy450-harness seats can run besides this computer: id, kind (ssh host or fly app), route and default directory. Never keys. Spawn a seat on one with seat_spawn machine; nothing needs installing there first.",json!({}),vec![]),
            ("seat_focus","Focus a seat in your swarm, acknowledging a completed frame. Unavailable while the UI is detached.",json!({}),vec![]),
            ("layout_read","Read your swarm's saved tab membership and durable seat placements, with exact process generations for orchestration. Saved membership can lag the attached UI.",json!({"after":id,"limit":{"type":"integer","minimum":1,"maximum":128}}),vec![]),
            ("seat_close","Close a different seat in your swarm through the window's close control (60 s undo), even when its process has exited. Without a viewport, a confirmed supervisor-absent orphan is retained closed without a window or process signal. Missing views never authorize closing a supervisor-owned process. Ordinary window closure is unavailable while the UI is detached.",json!({}),vec![]),
            ("seat_mute","Set current target mute policy once under the expected policy epoch and process generation.",json!({"expected_policy_epoch":revision}),vec!["expected_policy_epoch"]),
            ("seat_unmute","Clear mute under the current policy epoch; existing eligible held traffic resumes without replaying unknown attempts.",json!({"expected_policy_epoch":revision}),vec!["expected_policy_epoch"]),
            ("seat_interrupt","Send text through a verified native Now/steer endpoint. Unavailable harnesses are named; this never sends a PTY control key.",json!({"text":text}),vec!["text"]),
        ]);
    }
    defs.into_iter().map(|(name,description,mut properties,mut required)| {
        if !matches!(name,"seat_spawn" | "layout_read" | "harness_profiles" | "usage_read" | "machine_list") {
            properties["seat_id"]=id.clone();properties["expected_process_generation"]=revision.clone();
            required.extend(["seat_id","expected_process_generation"]);
        }
        if mutation(name) { properties["op_id"]=id.clone();required.insert(0,"op_id"); }
        json!({"name":name,"description":description,
            "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false,"oneOf":if matches!(name,"seat_spawn"|"seat_split"){json!([{"required":["cwd"],"not":{"required":["workspace"]}},{"required":["workspace"],"not":{"required":["cwd"]}}])}else{json!([{}])}},
            "outputSchema":{"type":"object","additionalProperties":true},
            "annotations":{"readOnlyHint":!mutation(name),"destructiveHint":mutation(name),"idempotentHint":true,"openWorldHint":false}})
    }).chain((actor.role.class == Class::Oracle).then(|| json!({
        "name":"ctl","description":"Oracle seat control through MCP, under your authenticated seat identity and swarm grants. command is a tool name; arguments use that tool's schema. This never executes a shell or grants device-operator authority.",
        "inputSchema":{"type":"object","properties":{"command":{"enum":CTL_COMMANDS},"arguments":{"type":"object"}},"required":["command","arguments"],"additionalProperties":false},
        "annotations":{"readOnlyHint":false,"destructiveHint":true,"idempotentHint":true,"openWorldHint":false}
    }))).collect()
}
const CTL_COMMANDS: &[&str] = &[
    "orient",
    "self_status",
    "seat_list",
    "seat_get",
    "layout_read",
    "screen_read",
    "history_read",
    "harness_profiles",
    "machine_list",
    "usage_read",
    "workspace_orient",
    "workspace_prepare",
    "workspace_get",
    "workspace_list",
    "workspace_release",
    "seat_spawn",
    "seat_split",
    "seat_focus",
    "seat_close",
    "seat_input_text",
    "seat_interrupt",
    "seat_mute",
    "seat_unmute",
];
/// A typed alias, never a process launch or an operator-principal conversion.
pub(crate) fn canonical(actor: &Actor, call: &Call) -> Result<Call, String> {
    if call.tool != "ctl" {
        return Ok(call.clone());
    }
    if actor.role.class != Class::Oracle {
        return Err("tool requires oracle-class authority".into());
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Control {
        command: String,
        arguments: Value,
    }
    let control: Control = tools::parse(&call.args)?;
    if !CTL_COMMANDS.contains(&control.command.as_str()) || !control.arguments.is_object() {
        return Err("unsupported ctl command or arguments".into());
    }
    Ok(Call {
        op_id: call.op_id,
        tool: control.command,
        args: control.arguments,
    })
}

#[derive(Deserialize)]
#[serde(try_from = "String")]
struct Revision(u64);
impl TryFrom<String> for Revision {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.is_empty()
            || value.len() > 20
            || value.starts_with('0')
            || !value.bytes().all(|b| b.is_ascii_digit())
        {
            return Err("expected a positive decimal-string revision");
        }
        value.parse().map(Self).map_err(|_| "revision exceeds u64")
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Target {
    pub seat: Ulid,
    pub generation: u64,
}
impl Target {
    fn new(seat: Ulid, generation: Revision) -> Result<Self, String> {
        if seat == Ulid::nil() {
            return Err("target seat must be nonnil".into());
        }
        Ok(Self {
            seat,
            generation: generation.0,
        })
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Screen {
    seat_id: Ulid,
    expected_process_generation: Revision,
    view_cursor: Option<String>,
    limit_rows: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    seat_id: Ulid,
    expected_process_generation: Revision,
    cursor: Option<String>,
    limit_records: Option<usize>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    seat_id: Ulid,
    expected_process_generation: Revision,
    text: String,
    submit: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Spawn {
    pub swarm_id: Ulid,
    #[serde(default = "default_approved_profile")]
    pub approved_profile: String,
    #[serde(default)]
    pub cwd: PathBuf,
    pub workspace: Option<super::workspaces::Reference>,
    pub role: Option<String>,
    pub name: Option<String>,
    pub tab_id: Option<Ulid>,
    pub resume: Option<String>,
    /// A bboxy450-harness profile name; the seat starts on it.
    pub harness_profile: Option<String>,
    /// A bboxy450-harness session; the seat starts as a fork of it.
    pub fork: Option<String>,
    /// A machine id from Settings; the seat's agent runs there.
    pub machine: Option<String>,
    seat_id: Option<Ulid>,
    expected_process_generation: Option<Revision>,
    pub side: Option<bbt_proto::seat_state::Side>,
}
impl Spawn {
    pub fn target(&self) -> Option<Target> {
        self.seat_id
            .zip(self.expected_process_generation.as_ref())
            .map(|(seat, generation)| Target {
                seat,
                generation: generation.0,
            })
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Focus {
    seat_id: Ulid,
    expected_process_generation: Revision,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mute {
    seat_id: Ulid,
    expected_process_generation: Revision,
    expected_policy_epoch: Revision,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Interrupt {
    seat_id: Ulid,
    expected_process_generation: Revision,
    text: String,
}

pub(crate) enum Request {
    HarnessProfiles,
    Machines,
    Usage,
    Layout {
        swarm: Ulid,
        after: Option<Ulid>,
        limit: usize,
    },
    Focus {
        target: Target,
    },
    Close {
        target: Target,
    },
    Screen {
        target: Target,
        cursor: Option<String>,
        limit: usize,
    },
    History {
        target: Target,
        cursor: Option<String>,
        limit: usize,
    },
    Input {
        target: Target,
        text: String,
        submit: bool,
    },
    Spawn(Box<Spawn>),
    Mute {
        target: Target,
        epoch: u64,
        muted: bool,
    },
    Interrupt {
        target: Target,
        text: String,
    },
}
impl Request {
    pub fn target(&self) -> Option<Target> {
        match self {
            Self::Focus { target }
            | Self::Close { target }
            | Self::Screen { target, .. }
            | Self::History { target, .. }
            | Self::Input { target, .. }
            | Self::Mute { target, .. }
            | Self::Interrupt { target, .. } => Some(*target),
            Self::Spawn(args) => args.target(),
            Self::Layout { .. } | Self::HarnessProfiles | Self::Machines | Self::Usage => None,
        }
    }
    pub fn is_read(&self) -> bool {
        matches!(
            self,
            Self::Layout { .. }
                | Self::Screen { .. }
                | Self::History { .. }
                | Self::HarnessProfiles
                | Self::Machines
                | Self::Usage
        )
    }
}
pub(crate) fn request(actor: &Actor, call: &Call) -> Result<Request, String> {
    if (mutation(&call.tool) || matches!(call.tool.as_str(), "layout_read" | "machine_list" | "ctl"))
        && actor.role.class != Class::Oracle
    {
        return Err("tool requires oracle-class authority".into());
    }
    Ok(match call.tool.as_str() {
        "screen_read" => {
            let a: Screen = tools::parse(&call.args)?;
            cursor_bound(&a.view_cursor)?;
            Request::Screen {
                target: Target::new(a.seat_id, a.expected_process_generation)?,
                cursor: a.view_cursor,
                limit: tools::page_limit(a.limit_rows)?,
            }
        }
        "history_read" => {
            let a: History = tools::parse(&call.args)?;
            cursor_bound(&a.cursor)?;
            Request::History {
                target: Target::new(a.seat_id, a.expected_process_generation)?,
                cursor: a.cursor,
                limit: tools::page_limit(a.limit_records)?,
            }
        }
        "harness_profiles" => {
            tools::parse::<tools::Empty>(&call.args)?;
            Request::HarnessProfiles
        }
        "machine_list" => {
            tools::parse::<tools::Empty>(&call.args)?;
            Request::Machines
        }
        "usage_read" => {
            tools::parse::<tools::Empty>(&call.args)?;
            Request::Usage
        }
        "seat_input_text" => {
            let a: Input = tools::parse(&call.args)?;
            text(&a.text)?;
            Request::Input {
                target: Target::new(a.seat_id, a.expected_process_generation)?,
                text: a.text,
                submit: a.submit,
            }
        }
        "layout_read" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Layout {
                after: Option<Ulid>,
                limit: Option<usize>,
            }
            let a: Layout = tools::parse(&call.args)?;
            Request::Layout {
                swarm: actor.swarm_id,
                after: a.after,
                limit: tools::page_limit(a.limit)?,
            }
        }
        "seat_focus" => {
            let a: Focus = tools::parse(&call.args)?;
            Request::Focus {
                target: Target::new(a.seat_id, a.expected_process_generation)?,
            }
        }
        "seat_close" => {
            let a: Focus = tools::parse(&call.args)?;
            Request::Close {
                target: Target::new(a.seat_id, a.expected_process_generation)?,
            }
        }
        "seat_spawn" | "seat_split" => {
            let a: Spawn = tools::parse(&call.args)?;
            if a.swarm_id != actor.swarm_id || a.swarm_id == Ulid::nil() {
                return Err("spawn outside caller swarm".into());
            }
            validate_spawn_profiles(&a.approved_profile, a.harness_profile.as_deref())?;
            if a.workspace.is_some() == !a.cwd.as_os_str().is_empty() {
                return Err("supply exactly one of workspace or cwd".into());
            }
            if a.workspace
                .as_ref()
                .is_some_and(|r| r.id.is_nil() || r.expected_revision == 0)
            {
                return Err("invalid workspace reference".into());
            }
            if let Some(machine) = &a.machine {
                if a.approved_profile != DEFAULT_APPROVED_PROFILE {
                    return Err("only bboxy450-harness runs on a machine".into());
                }
                if a.workspace.is_some() || a.resume.is_some() {
                    return Err("a machine seat takes cwd, not workspace or resume".into());
                }
                if machine.is_empty() || machine.len() > 256 || machine.contains('\0') {
                    return Err("invalid machine id".into());
                }
                bbt_ui_model::transport::remote_directory(&a.cwd.to_string_lossy())
                    .map_err(|e| format!("cwd on a machine: {e}"))?;
            } else if a.workspace.is_none()
                && (!a.cwd.is_absolute() || a.cwd.as_os_str().len() > 4096)
            {
                return Err("cwd must be an explicit absolute directory".into());
            }
            if a.role.as_ref().is_some_and(|s| {
                s.trim().is_empty() || s.len() > 128 || s.chars().any(char::is_control)
            }) {
                return Err("invalid role name".into());
            }
            if a.name.as_ref().is_some_and(|name| {
                name.trim().is_empty() || name.len() > 128 || name.chars().any(char::is_control)
            }) {
                return Err("invalid seat name".into());
            }
            if a.tab_id == Some(Ulid::nil()) {
                return Err("tab_id must be nonnil".into());
            }
            if a.approved_profile == "bboxy450-harness"
                && a.resume
                    .as_deref()
                    .is_some_and(|id| !bboxy450_harness_wake_up::rich::valid_session(id))
            {
                return Err(
                    "resume: bboxy450-harness requires a canonical nonzero session ULID".into(),
                );
            }
            if let Some(id) = &a.fork {
                if a.approved_profile != DEFAULT_APPROVED_PROFILE
                    || a.resume.is_some()
                    || a.machine.is_some()
                {
                    return Err(
                        "fork applies to a local bboxy450-harness seat, without resume".into(),
                    );
                }
                if !bboxy450_harness_wake_up::rich::valid_session(id) {
                    return Err("fork: a bboxy450-harness session ULID".into());
                }
            }
            if let Some(id) = &a.resume {
                if !matches!(
                    a.approved_profile.as_str(),
                    "claude" | "codex" | "bboxy450-harness"
                ) {
                    return Err("resume applies to claude, codex and bboxy450-harness".into());
                }
                if id.is_empty()
                    || id.len() > 128
                    || id.chars().any(|c| c.is_whitespace() || c.is_control())
                {
                    return Err("resume: a session id of 1 to 128 characters, no spaces or control characters".into());
                }
            }
            if call.tool == "seat_split" {
                if a.target().is_none() || a.seat_id == Some(Ulid::nil()) || a.side.is_none() {
                    return Err(
                        "split requires seat_id, expected_process_generation and side".into(),
                    );
                }
            } else if a.seat_id.is_some()
                || a.expected_process_generation.is_some()
                || a.side.is_some()
            {
                return Err("use seat_split for anchor placement".into());
            }
            Request::Spawn(Box::new(a))
        }
        "seat_mute" | "seat_unmute" => {
            let a: Mute = tools::parse(&call.args)?;
            Request::Mute {
                target: Target::new(a.seat_id, a.expected_process_generation)?,
                epoch: a.expected_policy_epoch.0,
                muted: call.tool == "seat_mute",
            }
        }
        "seat_interrupt" => {
            let a: Interrupt = tools::parse(&call.args)?;
            text(&a.text)?;
            Request::Interrupt {
                target: Target::new(a.seat_id, a.expected_process_generation)?,
                text: a.text,
            }
        }
        "ctl" => {
            return Err(canonical(actor, call)
                .err()
                .unwrap_or_else(|| "invalid ctl dispatch".into()));
        }
        _ => return Err("unknown seat tool".into()),
    })
}
fn cursor_bound(cursor: &Option<String>) -> Result<(), String> {
    if cursor
        .as_ref()
        .is_some_and(|s| s.is_empty() || s.len() > 512)
    {
        Err("invalid cursor bound".into())
    } else {
        Ok(())
    }
}
fn text(value: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > 16384
        || value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        Err("invalid literal text or terminal control bytes".into())
    } else {
        Ok(())
    }
}
pub(crate) fn authorize(
    actor: &Actor,
    caller: &SeatRecord,
    request: &Request,
    target: Option<&SeatRecord>,
) -> Result<(), String> {
    if matches!(
        request,
        Request::Input { .. } | Request::Spawn(_) | Request::Interrupt { .. }
    ) && caller.muted
    {
        return Err("muted caller cannot input, interrupt or spawn".into());
    }
    if let Some(expected) = request.target() {
        let record = target.ok_or("target unavailable")?;
        if record.id != expected.seat || record.generation != expected.generation {
            return Err("stale target process generation".into());
        }
        if record.swarm != actor.swarm_id {
            return Err("target outside caller swarm".into());
        }
        if actor.role.class != Class::Oracle && (!request.is_read() || record.id != actor.seat_id) {
            return Err("workers read only their own seat".into());
        }
        if matches!(request, Request::Close { .. }) && record.id == actor.seat_id {
            return Err("a seat cannot close itself".into());
        }
        if record.muted && matches!(request, Request::Input { .. } | Request::Interrupt { .. }) {
            return Err("muted target receives no MCP input or interrupt".into());
        }
    }
    Ok(())
}
pub(crate) fn effect_id(actor: &Actor, call: &Call, target: Option<Target>) -> Ulid {
    let mut hash = Sha256::new();
    hash.update(b"bboxy450/mcp-seat-effect/v1");
    hash.update(call.tool.as_bytes());
    hash.update(actor.seat_id.to_bytes());
    hash.update(actor.process_generation.to_be_bytes());
    hash.update(call.op_id.to_bytes());
    if let Some(target) = target {
        hash.update(target.seat.to_bytes());
        hash.update(target.generation.to_be_bytes());
    }
    // Keep the operation's ULID time, hashing only its entropy. Hashing all 16
    // bytes produced seats dated centuries away from their actual launch.
    let mut bytes = call.op_id.to_bytes();
    bytes[6..].copy_from_slice(&hash.finalize()[6..16]);
    Ulid::from_bytes(bytes)
}
pub(crate) fn failure(op: Ulid, code: &str, reason: &str, ids: Value) -> Value {
    let mut result = super::error(op, code, reason);
    if let Some(ids) = ids.as_object() {
        for (key, value) in ids {
            result["structuredContent"][key] = value.clone();
        }
    }
    result["content"][0]["text"] =
        json!(serde_json::to_string(&result["structuredContent"]).unwrap());
    result
}
pub(crate) fn input_result(call: &Call, id: Ulid, outcome: WakeOutcome) -> Value {
    let cause = outcome.cause;
    let mut result = match outcome.evidence {
        Evidence::NativeWritten | Evidence::NativeQueued | Evidence::NativeSteered => {
            super::success(
                call.op_id,
                json!({"status":if outcome.evidence==Evidence::NativeWritten{"applied"}else{"accepted"},"input_id":id,"evidence":outcome.evidence,"native_id":outcome.native_id,"note":outcome.note}),
            )
        }
        Evidence::NativeUnknown => {
            failure(call.op_id, "unknown", &outcome.note, json!({"input_id":id}))
        }
        _ => failure(
            call.op_id,
            "not_submitted",
            &format!(
                "not ready: {}",
                if cause == Some(WakeCause::ComposerReadinessMissing) {
                    "no positive readiness"
                } else {
                    &outcome.note
                }
            ),
            json!({"input_id":id}),
        ),
    };
    if let Some(cause) = cause {
        result["structuredContent"]["cause"] = json!(cause);
        if cause == WakeCause::HarnessBusy {
            result["structuredContent"]["retryable"] = json!(true);
        }
        result["content"][0]["text"] =
            json!(serde_json::to_string(&result["structuredContent"]).unwrap());
    }
    result
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ViewCursor {
    pub seat: Ulid,
    pub generation: u64,
    pub view: Ulid,
    pub sequence: u64,
    pub row: usize,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CaptureCursor {
    pub seat: Ulid,
    pub generation: u64,
    pub next: u64,
    pub to: u64,
}
pub(crate) fn encode_cursor(value: &impl Serialize) -> Result<String, String> {
    use base64::Engine;
    serde_json::to_vec(value)
        .map(|b| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b))
        .map_err(|_| "cursor unavailable".into())
}
pub(crate) fn decode_cursor<T: serde::de::DeserializeOwned>(value: &str) -> Result<T, String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| "invalid cursor")?;
    serde_json::from_slice(&bytes).map_err(|_| "invalid cursor".into())
}

/// Recheck queued native authority on an IO task immediately before the one
/// native attempt. No connection/transaction survives into native I/O.
pub(crate) fn revalidate_native(
    root: &std::path::Path,
    actor: &Actor,
    target: Target,
    harness: &str,
) -> Result<(), String> {
    revalidate(root, actor, target, harness, false)
}
pub(crate) fn revalidate_focus(
    root: &std::path::Path,
    actor: &Actor,
    target: Target,
    harness: &str,
) -> Result<(), String> {
    revalidate(root, actor, target, harness, true)
}
fn revalidate(
    root: &std::path::Path,
    actor: &Actor,
    target: Target,
    harness: &str,
    focus: bool,
) -> Result<(), String> {
    // This account already exists. Authority checks do not initialize schemas
    // or acquire a write lease while several native attempts start together.
    let mut account = rusqlite::Connection::open_with_flags(
        root.join("account/object.sqlite"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|_| "native control authority unavailable")?;
    let tx = account
        .transaction()
        .map_err(|_| "native authority snapshot unavailable")?;
    let record = |seat: Ulid| -> Result<SeatRecord, String> {
        let bytes: Vec<u8> = tx
            .query_row(
                "SELECT value FROM kv WHERE key=?1",
                [format!("seat/{seat}")],
                |row| row.get(0),
            )
            .map_err(|_| "native seat unavailable")?;
        serde_json::from_slice(&bytes).map_err(|_| "native seat metadata unavailable".into())
    };
    let caller = record(actor.seat_id)?;
    if caller.generation != actor.process_generation
        || caller.swarm != actor.swarm_id
        || caller.role != actor.role
        || caller.role.class != Class::Oracle
        || caller.muted
    {
        return Err("native caller authority changed before attempt".into());
    }
    let epoch: i64 = tx
        .query_row(
            "SELECT epoch FROM msg_policies WHERE seat=?1",
            [actor.seat_id.to_string()],
            |row| row.get(0),
        )
        .map_err(|_| "native policy unavailable")?;
    if u64::try_from(epoch).ok() != Some(actor.grant_epoch) {
        return Err("native caller policy epoch changed before attempt".into());
    }
    let record = record(target.seat)?;
    if record.generation != target.generation
        || record.swarm != actor.swarm_id
        || (record.muted && !focus)
        || (focus && record.lifecycle != crate::registry::Lifecycle::Open)
        || record.harness_kind != harness
    {
        return Err("native target authority changed before attempt".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{messaging::wire::IssuerKind, registry::Registry, store::sqlite::SqliteStore};

    // keeps: spec mcp-control-plane
    #[test]
    fn native_attempt_rechecks_canonical_caller_policy_and_target_binding() {
        let temp = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(&temp.path().join("account")).unwrap();
        let registry = Registry::new(store.clone());
        let swarm = Ulid::new();
        let mut caller = SeatRecord::new(Ulid::new(), swarm, "Oracle fixture", "zsh");
        caller.role.class = Class::Oracle;
        let target = SeatRecord::new(Ulid::new(), swarm, "Native fixture", "codex");
        registry.insert(&caller).unwrap();
        registry.insert(&target).unwrap();
        store
            .connection()
            .unwrap()
            .execute_batch(
                "CREATE TABLE msg_policies(seat TEXT PRIMARY KEY,epoch INTEGER NOT NULL)",
            )
            .unwrap();
        store
            .connection()
            .unwrap()
            .execute(
                "INSERT INTO msg_policies VALUES(?1,1)",
                [caller.id.to_string()],
            )
            .unwrap();
        let actor = Actor {
            seat_id: caller.id,
            process_generation: 1,
            swarm_id: swarm,
            role: caller.role.clone(),
            grant_epoch: 1,
            issuer_kind: IssuerKind::LocalDev,
        };
        let binding = Target {
            seat: target.id,
            generation: 1,
        };
        for case in [
            "caller-generation",
            "caller-swarm",
            "caller-role",
            "caller-mute",
            "caller-epoch",
            "target-generation",
            "target-swarm",
            "target-mute",
            "target-harness",
        ] {
            assert!(revalidate_native(temp.path(), &actor, binding, "codex").is_ok());
            registry
                .update(caller.id, |record| {
                    match case {
                        "caller-generation" => record.generation += 1,
                        "caller-swarm" => record.swarm = Ulid::new(),
                        "caller-role" => record.role.class = Class::Worker,
                        "caller-mute" => record.muted = true,
                        _ => {}
                    }
                    Ok(())
                })
                .unwrap();
            registry
                .update(target.id, |record| {
                    match case {
                        "target-generation" => record.generation += 1,
                        "target-swarm" => record.swarm = Ulid::new(),
                        "target-mute" => record.muted = true,
                        "target-harness" => record.harness_kind = "zsh".into(),
                        _ => {}
                    }
                    Ok(())
                })
                .unwrap();
            if case == "caller-epoch" {
                store
                    .connection()
                    .unwrap()
                    .execute("UPDATE msg_policies SET epoch=2", [])
                    .unwrap();
            }
            assert!(
                revalidate_native(temp.path(), &actor, binding, "codex").is_err(),
                "{case} authorized a queued native attempt"
            );
            registry
                .update(caller.id, |record| {
                    *record = caller.clone();
                    Ok(())
                })
                .unwrap();
            registry
                .update(target.id, |record| {
                    *record = target.clone();
                    Ok(())
                })
                .unwrap();
            store
                .connection()
                .unwrap()
                .execute("UPDATE msg_policies SET epoch=1", [])
                .unwrap();
        }
    }
    fn fixture(class: Class) -> Actor {
        Actor {
            seat_id: Ulid::new(),
            process_generation: 1,
            swarm_id: Ulid::new(),
            role: crate::registry::Role {
                name: "fixture".into(),
                class,
            },
            grant_epoch: 1,
            issuer_kind: IssuerKind::LocalDev,
        }
    }
    fn ask(actor: &Actor, tool: &str, args: Value) -> Result<Request, String> {
        request(
            actor,
            &Call {
                op_id: Ulid::new(),
                tool: tool.into(),
                args,
            },
        )
    }

    // Owner: the operator's Settings. Safety: only an Oracle-class seat sees
    // the machines, and the tool is in its catalogue and nobody else's.
    #[test]
    fn machine_list_is_an_oracle_tool() {
        let (oracle, worker) = (fixture(Class::Oracle), fixture(Class::Worker));
        assert!(matches!(
            ask(&oracle, "machine_list", json!({})),
            Ok(Request::Machines)
        ));
        assert_eq!(
            ask(&worker, "machine_list", json!({})).err().unwrap(),
            "tool requires oracle-class authority"
        );
        let names = |actor: &Actor| -> Vec<String> {
            catalogue(actor)
                .iter()
                .map(|d| d["name"].as_str().unwrap().to_owned())
                .collect()
        };
        assert!(names(&oracle).contains(&"machine_list".to_owned()));
        assert!(!names(&worker).contains(&"machine_list".to_owned()));
        assert!(handles("machine_list") && !mutation("machine_list"));
    }

    // A machine seat is bboxy450-harness with a directory on the machine;
    // every other shape is refused before anything is launched.
    #[test]
    fn machine_spawn_takes_a_remote_directory_and_only_the_harness() {
        let oracle = fixture(Class::Oracle);
        let spawn = |extra: Value| {
            let mut args = json!({"swarm_id": oracle.swarm_id, "machine": "box"});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            ask(&oracle, "seat_spawn", args)
        };
        let Ok(Request::Spawn(args)) = spawn(json!({"cwd": "~/work", "harness_profile": "codex"}))
        else {
            panic!("a ~/ directory on the machine is accepted");
        };
        assert_eq!(args.machine.as_deref(), Some("box"));
        assert_eq!(args.cwd, PathBuf::from("~/work"));
        assert!(spawn(json!({"cwd": "/srv/app"})).is_ok());
        for (extra, refused) in [
            (json!({"cwd": "relative"}), "cwd on a machine"),
            (
                json!({"cwd": "~", "approved_profile": "claude"}),
                "only bboxy450-harness runs on a machine",
            ),
            (
                json!({"cwd": "~", "resume": "01M8ZR0F1E314QX0A2V5YX18HQ"}),
                "a machine seat takes cwd",
            ),
        ] {
            let error = spawn(extra).err().unwrap();
            assert!(error.contains(refused), "{error}");
        }
        assert_eq!(
            ask(
                &fixture(Class::Worker),
                "seat_spawn",
                json!({"swarm_id": Ulid::new(), "machine": "box", "cwd": "~"})
            )
            .err()
            .unwrap(),
            "tool requires oracle-class authority"
        );
    }

    // A fork is a new local harness seat on another session's history; it is
    // neither a resume nor a machine seat.
    #[test]
    fn spawn_forks_a_harness_session_into_a_new_local_seat() {
        let oracle = fixture(Class::Oracle);
        let session = "01M8ZR0F1E314QX0A2V5YX18HQ";
        let spawn = |extra: Value| {
            let mut args = json!({"swarm_id": oracle.swarm_id, "cwd": "/tmp", "fork": session});
            args.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            ask(&oracle, "seat_spawn", args)
        };
        let Ok(Request::Spawn(args)) = spawn(json!({"harness_profile": "codex"})) else {
            panic!("a fork onto another profile is accepted");
        };
        assert_eq!(args.fork.as_deref(), Some(session));
        for (extra, refused) in [
            (json!({"resume": session}), "fork applies to a local"),
            (json!({"approved_profile": "claude"}), "fork applies to a local"),
            (json!({"machine": "box", "cwd": "~"}), "fork applies to a local"),
            (json!({"fork": "not-a-session-ulid-at-all!"}), "fork: a bboxy450-harness session"),
        ] {
            let error = spawn(extra).err().unwrap();
            assert!(error.contains(refused), "{error}");
        }
    }
}

#[cfg(test)]
mod wake_cause_tests {
    use super::*;

    fn project(evidence: Evidence, cause: Option<WakeCause>, note: &str) -> Value {
        let call = Call {
            op_id: Ulid::new(),
            tool: "seat_input_text".into(),
            args: json!({}),
        };
        let result = input_result(
            &call,
            Ulid::new(),
            WakeOutcome {
                evidence,
                native_id: None,
                note: note.into(),
                cause,
            },
        );
        let text: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text, result["structuredContent"]);
        result["structuredContent"].clone()
    }

    // keeps: interface app-harness — cause selects the probe; note is not a classifier.
    #[test]
    fn wake_causes_choose_readiness_without_parsing_notes_or_promoting_unknown() {
        let typed = project(
            Evidence::RecipientStored,
            Some(WakeCause::ComposerReadinessMissing),
            "different human wording",
        );
        assert_eq!(typed["error"]["code"], "not_submitted");
        assert_eq!(typed["cause"], "composer-readiness-missing");
        assert_eq!(
            typed["error"]["message"],
            "not ready: no positive readiness"
        );
        for cause in [None, Some(WakeCause::Unrecognized)] {
            let legacy_note = "no positive composer-ready indication";
            let legacy = project(Evidence::RecipientStored, cause, legacy_note);
            assert_eq!(legacy["error"]["code"], "not_submitted");
            assert_eq!(
                legacy["error"]["message"],
                format!("not ready: {legacy_note}")
            );
            if cause.is_none() {
                assert!(legacy.get("cause").is_none());
            }
        }
        for cause in [
            None,
            Some(WakeCause::Unrecognized),
            Some(WakeCause::ComposerReadinessMissing),
            Some(WakeCause::NativeQueueAdmitted),
        ] {
            let unknown = project(Evidence::NativeUnknown, cause, "mutation remains unknown");
            assert_eq!(unknown["error"]["code"], "unknown");
            assert_eq!(unknown["status"], "unknown");
        }
    }
}
