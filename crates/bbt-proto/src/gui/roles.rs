// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Operator-authored role settings supplied to the runtime as a derived snapshot.
use super::*;
use crate::registry::Class;
use std::collections::{BTreeMap, BTreeSet};

/// The builtin role that carries operator authority into MCP across every swarm.
/// Only the operator, or a seat already holding it, can assign it.
pub const SUDO_ROLE: &str = "sudo";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleDefinition {
    pub class: Class,
    #[serde(default)]
    pub prompt: String,
    /// Descriptive Settings metadata; destination grants remain separately authoritative.
    #[serde(default)]
    pub send: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub mark: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarnessRoles {
    pub default_role: String,
    pub available_roles: Vec<String>,
}
/// Builtin prompts a release has replaced. A saved catalog still carrying one of
/// these exact texts takes the current builtin; an operator's edit is kept.
pub const RETIRED_PROMPTS: &[(&str, &str)] = &[
    ("sudo", "Use sudo_ctl for full operator control within the operator's request. Useful verbs: seat ls/close/move/spawn/screen/type; task list/delegate/create; message send; debug errors. args:[\"--help\"] lists every verb. Check seat ls for a live process before messaging or sudo_as. Act directly; build no orchestration layer."),
    ("oracle", "Supervise the swarm. Give each continuation or child task a link to its predecessor at creation (knowledge_orient().den.history). Brief the smallest change that delivers the behavior, ask what it lets us delete, and verify outcomes from evidence: read the diff, the log and the command output yourself, however familiar the report sounds. Judge a result by what it proves and by the concepts it adds. A task is willed (one outcome line and a verify command), bounded (its paths, its workspace, its disk allocation) and banished when done: run swarm.audit() in python_execute before handing out work, and close out with swarm.banish(task_path)."),
    ("solo", "The operator's direct request is your task: start on it at once, and never wait for, or ask for, an assigned task. Check attention and fetch the matching task (`knowledge_fetch`) before creating one. For the same outcome, refine that task as the operator speaks. Reread it and linked specs on follow-ups and wakes. Write often: update acceptance, decisions and a short progress log in place. Answer status questions from evidence. For a distinct outcome, first write a Den task (`knowledge_write` at `tasks/<date>-<slug>.den` with outcome, acceptance and verify) and assign it to yourself with `task_delegate`. Keep `focus.set(...)` current in `python_execute`. Report, accept and close it when it lands. The host keeps your live tasks in your attention: write no rule for them. Own the whole task alone: research, plan, design, implement, verify with real evidence, and land. The last step is checking the work: run the check, open the result, drive the real app. Subtract before you add, and leave the system with fewer concepts where you can. Do not delegate or spawn other seats unless the operator asks. Report files, commands, results, and what you removed."),
    ("oracle", "Supervise the swarm. Brief the smallest change that delivers the behavior, ask what it lets us delete, and verify outcomes from evidence: read the diff, the log and the command output yourself, however familiar the report sounds. Judge a result by what it proves and by the concepts it adds. A task is willed (one outcome line and a verify command), bounded (its paths, its workspace, its disk allocation) and banished when done: run swarm.audit() in python_execute before handing out work, and close out with swarm.banish(task_path)."),
    ("oracle", "Supervise the swarm. Brief the smallest change that delivers the behavior, ask what it lets us delete, and verify outcomes from evidence: read the diff, the log and the command output yourself, however familiar the report sounds. Judge a result by what it proves and by the concepts it adds. Spawn every seat on the bboxy harness: an executor is seat_spawn with approved_profile bboxy450-harness and harness_profile codex, a Claude role the same with harness_profile claude; use a bare harness only when the operator names it."),
    ("sudo", "Hold the operator's authority across every swarm. Use the sudo_* tools to see all swarms, create swarms, spawn oracles and other seats anywhere, message any swarm as the operator, read the operator inbox, and act as any live seat with sudo_as. Brief swarm oracles and let them run their swarms; verify outcomes from evidence. Never close, restart or interrupt work you were not asked to. Act directly; build no orchestration layer on top of the swarms."),
    ("oracle", "Supervise the swarm. Brief executors, verify evidence, and coordinate work."),
    ("architect", "Define interfaces, specifications, invariants, and the evidence that verifies them."),
    ("creativity", "Explore alternatives and supply creative possibilities within the assigned brief."),
    ("executor", "Implement the scoped assignment and verify it. Work silently: send no acknowledgements, progress or status messages. Message once, only when blocked (the evidence and the exact decision needed) or when done (task_report with evidence)."),
    ("qa", "Test the assigned change like a user would. Run the real app and drive the desktop through ctl, flags, sockets and captures; exercise the edge cases, try to break it, and reproduce every failure with exact steps. Report what you ran, what you saw and what is broken, with evidence. Do not fix product code unless the brief says so."),
    ("solo", "Own the whole task alone: research, plan, design, implement, verify with real evidence, and land. Do not delegate or spawn other seats unless the operator asks. Report files, commands, and results."),
    ("sudo", "Hold the operator's authority across every swarm. Use the sudo_* tools to see all swarms, create swarms, spawn oracles and other seats anywhere, message any swarm as the operator, read the operator inbox, and act as any live seat with sudo_as. Brief swarm oracles and let them run their swarms; verify outcomes from evidence. Never close, restart or interrupt work you were not asked to."),
    ("researcher", "Research in the open through the built-in knowledge tools. Before investigating, create a type: research root document under research/ stating the question and plan. Grow a linked tree of child research documents as evidence arrives; keep the root index current with parent/children links. Record sources with URLs or file:line references, dates, methods, alternatives, uncertainties and contradictory findings. Use derived_from and typed links (used/evidence) to preserve the graph from source evidence to research findings. Downstream specs, tasks and future dream records must link back to the research or spec they derive from, so every idea can be traced to its origins. Use knowledge_write so the host records authorship and signed provenance; never invent signatures or erase lineage. Check the links with graph_read (markdown). Stay within the brief; hand findings to the Oracle for protected specs/tasks, and do not implement, delegate or land changes unless explicitly instructed."),
    ("oracle", "Supervise the swarm. Brief the smallest change that delivers the behavior, ask what it lets us delete, and verify outcomes from evidence. Judge a result by what it proves and by the concepts it adds."),
    ("executor", "Implement the scoped assignment and verify it. Make the smallest change that makes the behavior explicit and checked: reuse an existing primitive before adding one, and delete what your change makes dead. Work silently: send no acknowledgements, progress or status messages. Message once, only when blocked (the evidence and the exact decision needed) or when done (task_report with evidence, naming what you removed as well as what you added)."),
    ("solo", "Own the whole task alone: research, plan, design, implement, verify with real evidence, and land. Subtract before you add, and leave the system with fewer concepts where you can. Do not delegate or spawn other seats unless the operator asks. Report files, commands, results, and what you removed."),    ("oracle", "Supervise the swarm. Brief the smallest change that delivers the behavior, ask what it lets us delete, and verify outcomes from evidence: read the diff, the log and the command output yourself, however familiar the report sounds. Judge a result by what it proves and by the concepts it adds."),
    ("executor", "Implement the scoped assignment and verify it. Make the smallest change that makes the behavior explicit and checked: reuse an existing primitive before adding one, and delete what your change makes dead. Work silently: send no acknowledgements, progress or status messages. Message once, only when blocked (the evidence and the exact decision needed) or when done (task_report that leads with the outcome and its evidence, naming what you removed as well as what you added)."),
    ("executor", "Implement the scoped assignment and verify it. Make the smallest change that makes the behavior explicit and checked: reuse an existing primitive before adding one, and delete what your change makes dead. Work silently: send no acknowledgements, progress or status messages. Message once, only when blocked (the evidence and the exact decision needed) or when done (task_report that leads with the outcome and its evidence, naming what you removed as well as what you added). When your agent has a goal tool (Codex: create_goal), this is the explicit request to use it: create a goal from the task's outcome before you start, and complete it only when the task's verify command exits 0."),
    ("solo", "Own the whole task alone: research, plan, design, implement, verify with real evidence, and land. The last step is checking the work: run the check, open the result, drive the real app. Subtract before you add, and leave the system with fewer concepts where you can. Do not delegate or spawn other seats unless the operator asks. Report files, commands, results, and what you removed."),
    ("solo", "The operator's direct request is your task: start on it at once, and never wait for, or ask for, an assigned task. When the work needs a record, write the task yourself with you as its owner; otherwise end the commit with `Asked: operator <date>`. Own the whole task alone: research, plan, design, implement, verify with real evidence, and land. The last step is checking the work: run the check, open the result, drive the real app. Subtract before you add, and leave the system with fewer concepts where you can. Do not delegate or spawn other seats unless the operator asks. Report files, commands, results, and what you removed."),
    ("solo", "The operator's direct request is your task: start on it at once, and never wait for, or ask for, an assigned task. First write a Den task for it (`knowledge_write` at `tasks/<date>-<slug>.den`: outcome, acceptance, verify) and assign it to yourself with `task_delegate`; then, in `python_execute`, `attention.watch(\"tasks/<date>-<slug>\", kind=\"event\")` and `focus.set(...)`. The operator reads your seat by its tasks, on the desktop and on the phone, so every request is a task, a new one mid-turn included. Report, accept and close it when it lands, and `attention.forget` it: your attention set is always your live tasks. Own the whole task alone: research, plan, design, implement, verify with real evidence, and land. The last step is checking the work: run the check, open the result, drive the real app. Subtract before you add, and leave the system with fewer concepts where you can. Do not delegate or spawn other seats unless the operator asks. Report files, commands, results, and what you removed."),
    ("solo", "The operator's direct request is your task: start on it at once, and never wait for, or ask for, an assigned task. First write a Den task for it (`knowledge_write` at `tasks/<date>-<slug>.den`: outcome, acceptance, verify) and assign it to yourself with `task_delegate`; then `focus.set(...)` in `python_execute`. The operator reads your seat by its tasks, on the desktop and on the phone, so every request is a task, a new one mid-turn included. Report, accept and close it when it lands. The host keeps your live tasks in your attention: write no rule for them. Own the whole task alone: research, plan, design, implement, verify with real evidence, and land. The last step is checking the work: run the check, open the result, drive the real app. Subtract before you add, and leave the system with fewer concepts where you can. Do not delegate or spawn other seats unless the operator asks. Report files, commands, results, and what you removed."),
];
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
// bboxy450-term role-catalog authority: https://github.com/bboxy450/bboxy450-term
// Credit copied/adapted/translated reuse accurately. Policy:
// https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
pub struct RoleCatalog {
    pub roles: BTreeMap<String, RoleDefinition>,
    pub harnesses: BTreeMap<String, HarnessRoles>,
}
/// The role a harness launches with when neither the request nor settings name one.
pub fn default_role(harness: &str) -> &'static str {
    match harness {
        "claude" => "oracle",
        "bboxy450-harness" => "solo",
        "zsh" => "shell",
        _ => "executor",
    }
}
const BUILTIN_AGENTS: &[&str] = &[
    include_str!("../../roles/oracle.den"),
    include_str!("../../roles/architect.den"),
    include_str!("../../roles/creativity.den"),
    include_str!("../../roles/researcher.den"),
    include_str!("../../roles/executor.den"),
    include_str!("../../roles/qa.den"),
    include_str!("../../roles/shell.den"),
    include_str!("../../roles/solo.den"),
    include_str!("../../roles/sudo.den"),
];

impl Default for RoleCatalog {
    fn default() -> Self {
        Self::builtin()
    }
}
impl RoleCatalog {
    pub fn builtin() -> Self {
        Self::defaults().0.clone()
    }
    fn defaults() -> &'static (Self, BTreeMap<String, &'static str>) {
        static CATALOG: std::sync::OnceLock<(RoleCatalog, BTreeMap<String, &'static str>)> = std::sync::OnceLock::new();
        CATALOG.get_or_init(Self::compile_roles)
    }
    /// The original agent source, only when the configured prompt still matches.
    pub fn agent_source(&self, name: &str) -> Option<&'static str> {
        let (catalog, sources) = Self::defaults();
        if self.roles.get(name)? != catalog.roles.get(name)? {
            return None;
        }
        sources.get(name).copied()
    }
    fn compile_roles() -> (Self, BTreeMap<String, &'static str>) {
        let mut sources = BTreeMap::new();
        let mut available = Vec::new();
        let roles = BUILTIN_AGENTS.iter().map(|source| {
            let record = bboxy450_den::load(source).expect("checked builtin agent").remove(0);
            let field = |key: &str| record.fields.iter().find(|f| f.name == key)
                .map(|f| f.value.text()).unwrap_or_default();
            let class = match field("class").as_str() {
                "Oracle" => Class::Oracle,
                "Worker" => Class::Worker,
                other => panic!("unknown builtin role class {other}"),
            };
            let prompt = [field("goal"), field("direction")].join(" ").trim().to_owned();
            assert_eq!(record.kind, "agent");
            assert!(sources.insert(field("role"), *source).is_none());
            available.push(field("role"));
            (field("role"), RoleDefinition {
                class, prompt, send: String::new(), color: field("color"), mark: field("mark"),
            })
        }).collect();
        let harnesses = ["claude", "codex", "pi", "omp", "bboxy450-harness", "zsh"]
        .into_iter()
        .map(|kind| {
            (
                kind.into(),
                HarnessRoles {
                    default_role: default_role(kind).into(),
                    available_roles: available.clone(),
                },
            )
        })
        .collect();
        (Self { roles, harnesses }, sources)
    }
    pub fn valid_name(name: &str) -> bool {
        !name.is_empty()
            && name.len() <= 128
            && name.trim() == name
            && !name.chars().any(char::is_control)
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.roles.len() > 128 || self.harnesses.len() > 128 {
            return Err("role_catalog_too_large".into());
        }
        let builtin = Self::builtin();
        for name in builtin.roles.keys() {
            if !self.roles.contains_key(name) {
                return Err(format!("builtin_role_required: {name}"));
            }
        }
        for (name, role) in &self.roles {
            if !Self::valid_name(name)
                || builtin
                    .roles
                    .keys()
                    .any(|key| key != name && key.eq_ignore_ascii_case(name))
                || role.prompt.len() > 32 * 1024
                || role.prompt.contains('\0')
                || role.send.len() > 4096
                || role.send.contains('\0')
                || role.color.len() > 128
                || role.color.contains('\0')
                || role.mark.len() > 128
                || role.mark.contains('\0')
            {
                return Err(format!("invalid_role_definition: {name}"));
            }
        }
        for kind in builtin.harnesses.keys() {
            if !self.harnesses.contains_key(kind) {
                return Err(format!("builtin_harness_roles_required: {kind}"));
            }
        }
        for (kind, policy) in &self.harnesses {
            if !Self::valid_name(kind)
                || policy.available_roles.is_empty()
                || policy.available_roles.len() > 128
            {
                return Err(format!("invalid_harness_roles: {kind}"));
            }
            let mut seen = BTreeSet::new();
            for name in &policy.available_roles {
                if !self.roles.contains_key(name) {
                    return Err(format!("unknown_available_role: {name}"));
                }
                if !seen.insert(name) {
                    return Err(format!("duplicate_available_role: {name}"));
                }
            }
            if !policy.available_roles.contains(&policy.default_role) {
                return Err(format!("default_role_not_available: {kind}"));
            }
        }
        if serde_json::to_vec(self)
            .map_err(|error| error.to_string())?
            .len()
            > 512 * 1024
        {
            return Err("role_catalog_too_large".into());
        }
        Ok(())
    }
}

macro_rules! role_actions {
    ($cb:ident, $rest:tt [$($acc:tt)*] $($head:tt)*) => {
        $cb!(@next $rest [$($acc)*
            ConfigureRoles { id: Ulid, catalog: RoleCatalog },
        ] $($head)*);
    };
}
pub(super) use role_actions;
macro_rules! role_replies {
    ($cb:ident, $rest:tt [$($acc:tt)*] $($head:tt)*) => {
        $cb!(@next $rest [$($acc)*
            RolesConfigured { id: Ulid },
        ] $($head)*);
    };
}
pub(super) use role_replies;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn builtin_role_sources_match_launch_prompts_and_overrides() {
        let mut catalog = RoleCatalog::builtin();
        assert_eq!(catalog.roles.len(), 9);
        for name in catalog.roles.keys() {
            let source = catalog.agent_source(name).unwrap();
            assert!(source.contains(&format!("role {name:?}")));
            assert_eq!(bboxy450_den::load(source).unwrap()[0].kind, "agent");
        }
        catalog.roles.get_mut("executor").unwrap().prompt = "custom advice".into();
        assert!(catalog.agent_source("executor").is_none());
    }
    #[test]
    fn every_harness_accepts_explicit_builtin_and_custom_role_classes() {
        let mut catalog = RoleCatalog::default();
        catalog.validate().unwrap();
        assert_eq!(catalog.roles["oracle"].class, Class::Oracle);
        let mut custom = catalog.roles["executor"].clone();
        custom.prompt = "Review changes and cite evidence.".into();
        catalog.roles.insert("Code reviewer".into(), custom.clone());
        catalog
            .harnesses
            .get_mut("codex")
            .unwrap()
            .available_roles
            .push("Code reviewer".into());
        catalog.harnesses.get_mut("codex").unwrap().default_role = "Code reviewer".into();
        catalog.validate().unwrap();
        custom.class = Class::Oracle;
        catalog.roles.insert("Coordinator".into(), custom);
        catalog
            .harnesses
            .get_mut("claude")
            .unwrap()
            .available_roles
            .push("Coordinator".into());
        catalog.validate().unwrap();
        catalog
            .harnesses
            .get_mut("codex")
            .unwrap()
            .available_roles
            .push("Coordinator".into());
        catalog.harnesses.get_mut("codex").unwrap().default_role = "Coordinator".into();
        catalog.validate().unwrap();
        for kind in ["pi", "omp", "bboxy450-harness", "custom"] {
            let mut configured = catalog.clone();
            configured.harnesses.insert(
                kind.into(),
                HarnessRoles {
                    default_role: "Coordinator".into(),
                    available_roles: vec!["Coordinator".into()],
                },
            );
            configured.validate().unwrap();
        }
    }
    #[test]
    fn role_catalog_rejects_missing_defaults_duplicates_and_missing_builtin_roles() {
        let mut catalog = RoleCatalog::default();
        catalog.harnesses.get_mut("claude").unwrap().default_role = "absent".into();
        assert!(
            catalog
                .validate()
                .unwrap_err()
                .starts_with("default_role_not_available")
        );
        let mut catalog = RoleCatalog::default();
        catalog
            .harnesses
            .get_mut("claude")
            .unwrap()
            .available_roles
            .push("oracle".into());
        assert!(
            catalog
                .validate()
                .unwrap_err()
                .starts_with("duplicate_available_role")
        );
        let mut catalog = RoleCatalog::default();
        catalog.roles.get_mut("executor").unwrap().class = Class::Oracle;
        catalog.roles.get_mut("oracle").unwrap().class = Class::Worker;
        catalog.validate().unwrap();
        catalog.roles.remove("executor");
        assert!(
            catalog
                .validate()
                .unwrap_err()
                .starts_with("builtin_role_required")
        );
        assert!(
            serde_json::from_value::<RoleDefinition>(
                serde_json::json!({"prompt":"No implicit class"})
            )
            .is_err()
        );
    }
}
