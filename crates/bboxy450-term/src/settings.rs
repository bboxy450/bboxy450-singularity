// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! IO-owned preferences. Explicit patches are the only configuration writer.
#![allow(
    clippy::disallowed_methods,
    reason = "bounded preferences IO owner, guarded against UI-thread calls"
)]
use bbt_ui::modules::settings::{Appearance, Notifications, controller::Patch};
pub mod destinations;
pub mod knowledge;
pub mod messaging;
pub mod phone;
pub mod registry;
pub mod roles;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::watch;
use toml_edit::{DocumentMut, Item, Value};

/// The latest correlated custody response. Revision advances even for a retained result.
#[derive(Debug, Clone)]
pub struct IdentityReply {
    pub revision: u64,
    pub op: bbt_mux::Ulid,
    pub result: Result<bbt_proto::identity::IdentityControl, String>,
}

/// One correlated native intent. Unknown attempts are checked with their original ID.
#[derive(Default)]
pub struct CustodyControl {
    response: Option<bbt_proto::identity::IdentityControl>,
    pending: Option<CustodyRequest>,
    retry: Option<bbt_mux::Ulid>,
    last_unlock: Option<bbt_mux::Ulid>,
    last_outcome: Option<bbt_proto::identity::UnlockOutcome>,
    signing_ready: bool,
    seen: u64,
    notice: Option<String>,
}
struct CustodyRequest {
    op: bbt_mux::Ulid,
    request: bbt_proto::identity::IdentityRequest,
    deadline: std::time::Instant,
    next: Option<std::time::Instant>,
}
impl CustodyControl {
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }
    pub fn request(
        &mut self,
        unlock: bool,
        now: std::time::Instant,
    ) -> Option<crate::cockpit::UiMsg> {
        if self.pending.is_some() {
            return None;
        }
        let request = if unlock && self.retry.is_none() {
            bbt_proto::identity::IdentityRequest::Unlock
        } else {
            bbt_proto::identity::IdentityRequest::Status
        };
        // Ulid::default() is nil; every new act must mint a real operation ID.
        let op = match (unlock, self.retry) {
            (true, Some(op)) => op,
            _ => bbt_mux::Ulid::new(),
        };
        if unlock {
            self.last_unlock = Some(op);
        }
        self.pending = Some(CustodyRequest {
            op,
            request,
            deadline: now + std::time::Duration::from_secs(10),
            next: None,
        });
        self.notice = Some(
            if unlock {
                "Native outcome pending"
            } else {
                "Reading custody status"
            }
            .into(),
        );
        Some(crate::cockpit::UiMsg::IdentityControl { id: op, request })
    }
    pub fn observe(&mut self, reply: &IdentityReply, now: std::time::Instant) {
        if reply.revision <= self.seen {
            return;
        }
        self.seen = reply.revision;
        let Some(pending) = &mut self.pending else {
            return;
        };
        if pending.op != reply.op {
            return;
        }
        match &reply.result {
            Err(reason) => {
                if Some(pending.op) == self.last_unlock {
                    self.retry = Some(pending.op);
                }
                self.notice = Some(format!("Outcome unavailable: {reason}"));
                self.pending = None;
            }
            Ok(response) => {
                if Some(pending.op) == self.last_unlock && response.outcome.is_some() {
                    self.last_outcome = response.outcome;
                }
                self.response = Some(response.clone());
                let admitted = response.pending.iter().any(|row| {
                    row.op == pending.op && row.pending_digest.is_some() && row.in_flight
                });
                if Some(pending.op) == self.last_unlock
                    && response.outcome == Some(bbt_proto::identity::UnlockOutcome::Unknown)
                    && admitted
                {
                    self.retry = Some(pending.op);
                    pending.next = Some(now + std::time::Duration::from_millis(250));
                    self.notice = Some("Native outcome pending".into());
                } else {
                    use bbt_proto::identity::UnlockOutcome;
                    self.notice = response.outcome.map(|outcome| match outcome {
                        UnlockOutcome::Allowed => "Unlock allowed".into(),
                        UnlockOutcome::Cancelled => "Unlock cancelled".into(),
                        UnlockOutcome::Unknown => {
                            "Unlock outcome unknown; check the retained result".into()
                        }
                    });
                    if Some(pending.op) == self.last_unlock {
                        self.retry = (response.outcome.is_none()
                            || response.outcome == Some(UnlockOutcome::Unknown))
                        .then_some(pending.op);
                    }
                    self.pending = None;
                }
            }
        }
    }
    /// Only an acknowledged admission may be polled automatically, using the same ID.
    pub fn next(
        &mut self,
        now: std::time::Instant,
        connected: bool,
    ) -> Option<crate::cockpit::UiMsg> {
        let pending = self.pending.as_mut()?;
        if !connected || now >= pending.deadline {
            if Some(pending.op) == self.last_unlock {
                self.retry = Some(pending.op);
            }
            self.notice = Some("Outcome unknown; reconnect and check the retained result".into());
            self.pending = None;
            return None;
        }
        if pending.next.is_some_and(|at| now >= at) {
            pending.next = None;
            pending.request = bbt_proto::identity::IdentityRequest::Status;
            return Some(crate::cockpit::UiMsg::IdentityControl {
                id: pending.op,
                request: pending.request,
            });
        }
        None
    }
    pub fn wake_at(&self) -> Option<std::time::Instant> {
        self.pending
            .as_ref()
            .map(|pending| pending.next.unwrap_or(pending.deadline))
    }
    /// A ready-state transition refreshes public status only, never native access.
    pub fn signing_changed(
        &mut self,
        ready: bool,
        now: std::time::Instant,
    ) -> Option<crate::cockpit::UiMsg> {
        let changed = self.signing_ready != ready;
        self.signing_ready = ready;
        if changed
            && ready
            && self.last_outcome == Some(bbt_proto::identity::UnlockOutcome::Allowed)
        {
            self.request(false, now)
        } else {
            None
        }
    }
    pub fn view(&self) -> bbt_ui::modules::settings::Custody {
        use bbt_proto::identity::{CustodyAcl as A, UnlockOutcome as O};
        let response = self.response.as_ref();
        let hold = response
            .and_then(|value| value.hold.clone())
            .map(|reason| bbt_ui::modules::settings::CustodyHold { reason });
        let native = response.is_some_and(|value| value.acl != A::NotNative);
        let tier = response
            .and_then(|value| value.custody.as_deref())
            .map_or("unknown", |label| {
                if native {
                    "keychain"
                } else if label.contains("file") {
                    "file"
                } else {
                    "local-dev"
                }
            });
        let attempt = if self.pending.as_ref().is_some_and(|request| {
            request.request == bbt_proto::identity::IdentityRequest::Unlock
                || self.response.as_ref().is_some_and(|response| {
                    response
                        .pending
                        .iter()
                        .any(|row| row.op == request.op && row.in_flight)
                })
        }) {
            Some("pending")
        } else if self.retry.is_some() {
            Some("unknown")
        } else {
            response.and_then(|value| {
                value
                    .outcome
                    .or(self.last_outcome)
                    .map(|outcome| match outcome {
                        O::Allowed => {
                            if value.hold.is_none()
                                && (value.pending.iter().any(|row| {
                                    Some(row.op) == self.last_unlock && row.signature == "device"
                                }) || (value.outcome.is_none()
                                    && self.last_unlock.is_some()
                                    && value
                                        .pending
                                        .iter()
                                        .all(|row| Some(row.op) != self.last_unlock)))
                            {
                                "returned"
                            } else {
                                "granted"
                            }
                        }
                        O::Cancelled => "cancelled",
                        O::Unknown => "unknown",
                    })
            })
        };
        bbt_ui::modules::settings::Custody {
            tier: tier.into(),
            acl: match response.map(|value| value.acl) {
                Some(A::TeamSigned) => "designated",
                Some(A::Legacy) => "legacy",
                _ => "unknown",
            }
            .into(),
            enabled: self.pending.is_none() && ((native && hold.is_some()) || self.retry.is_some()),
            hold,
            attempt: attempt.map(str::to_owned),
            op: self.last_unlock.map(|op| op.to_string()),
        }
    }
}

const MAX_CONFIG: u64 = 1024 * 1024;
static TEMP_ID: AtomicU64 = AtomicU64::new(0);
#[derive(Debug, Clone, PartialEq)]
pub struct Preferences {
    pub grimoire_sources: Vec<String>,
    pub sidebar: bbt_ui::modules::composer::SidebarLayout,
    pub appearance: Appearance,
    pub notifications: Notifications,
    pub harnesses: crate::spawn_params::Harnesses,
    pub machines: BTreeMap<String, bbt_ui::modules::settings::Machine>,
    pub roles: BTreeMap<String, bbt_proto::gui::RoleDefinition>,
    pub disabled_destinations: BTreeSet<String>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            sidebar: Default::default(),
            appearance: Appearance {
                theme: "auto".into(),
                density: "cozy".into(),
                terminal_font_size: 13.,
                rim: bbt_ui_model::TOKENS.glow.rim as f32,
                glow: true,
                subtitle: false,
                opacity: 1.,
                blur: false,
                blur_radius: 20.,
            },
            notifications: Notifications::default(),
            harnesses: Default::default(),
            grimoire_sources: vec!["github://bboxy450/bboxy450-grimoire".into()],
            machines: Default::default(),
            roles: roles::builtin(),
            disabled_destinations: BTreeSet::new(),
        }
    }
}
impl Preferences {
    pub fn apply(&mut self, patch: &Patch) -> Result<(), String> {
        patch.validate()?;
        let mut next = self.clone();
        next.apply_inner(patch)?;
        next.role_catalog().validate()?;
        *self = next;
        Ok(())
    }
    fn apply_inner(&mut self, patch: &Patch) -> Result<(), String> {
        if let Patch::SidebarLayout {
            conversation_fraction,
            composer_body_height,
            tasks_height,
        } = patch
        {
            self.sidebar = bbt_ui::modules::composer::SidebarLayout {
                conversation_fraction: *conversation_fraction,
                composer_body_height: *composer_body_height,
                tasks_height: *tasks_height,
            };
        }
        if let Patch::GrimoireSources(sources) = patch {
            self.grimoire_sources.clone_from(sources);
        }
        self.apply_role_patch(patch)?;
        self.apply_destination_patch(patch)?;
        if let Patch::MachineLaunch { id, machine } = patch {
            self.machines.insert(id.clone(), machine.clone());
        }
        if let Patch::HarnessLaunch {
            harness,
            command,
            arguments,
        } = patch
        {
            let defaults = self.harnesses.entry(harness.clone()).or_default();
            defaults.command = Some(command.clone());
            defaults.arguments = Some(arguments.clone());
        }
        patch.apply(&mut self.appearance, &mut self.notifications);
        Ok(())
    }
    pub fn context(&self, system: bbt_ui::Theme) -> bbt_ui::Context {
        use bbt_ui::{Density, Theme};
        let theme = match self.appearance.theme.as_str() {
            "dark" => Theme::Dark,
            "light" => Theme::Light,
            _ => system,
        };
        let density = match self.appearance.density.as_str() {
            "touch" => Density::Touch,
            "comfortable" => Density::Comfortable,
            "compact" => Density::Compact,
            _ => Density::Cozy,
        };
        bbt_ui::Context::new(theme, density)
    }
}
#[derive(Clone)]
pub struct ContextUpdate {
    pub theme: bbt_ui::Theme,
    pub density: bbt_ui::Density,
    pub snapshot: Arc<Snapshot>,
}

/// One real mute intent; a reply is not a substitute for authoritative metadata.
#[derive(Default)]
pub struct Mute {
    pending: Option<(bbt_mux::Ulid, bbt_ui_model::SeatId, bool, bool)>,
    pub notice: Option<bbt_ui::modules::composer::Notice>,
}
impl Mute {
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }
    pub fn requested(&mut self, message: &crate::cockpit::UiMsg) {
        if let crate::cockpit::UiMsg::Messaging {
            id,
            request: bbt_proto::messaging::Request::Mute { seat, muted },
            ..
        } = message
        {
            self.pending = Some((*id, bbt_ui_model::SeatId::from_u128(seat.0), *muted, false));
            self.notice = Some(bbt_ui::modules::composer::Notice {
                kind: "pending".into(),
                text: "Seat mute change pending".into(),
            });
        }
    }
    pub fn observe(&mut self, model: &crate::model::Model) {
        let Some((op, seat, muted, mut acknowledged)) = self.pending else {
            return;
        };
        if let Some(reply) = model.operation_results.rows().find(|row| row.op == op) {
            match &reply.reply {
                crate::messaging::Reply::Messaging(bbt_proto::messaging::Response::Muted {
                    ..
                }) => acknowledged = true,
                reply => {
                    let reason = match reply {
                        crate::messaging::Reply::Refused(reason) => {
                            format!("Mute refused · {reason}")
                        }
                        crate::messaging::Reply::Unknown(reason) => {
                            format!("Mute outcome unknown · {reason}; check the seat metadata")
                        }
                        _ => "Mute refused · unexpected operation reply".into(),
                    };
                    self.pending = None;
                    self.notice = Some(bbt_ui::modules::composer::Notice {
                        kind: "refused".into(),
                        text: reason,
                    });
                    return;
                }
            }
        }
        self.pending = Some((op, seat, muted, acknowledged));
        if acknowledged
            && model
                .ui
                .seats
                .get(&seat)
                .is_some_and(|row| row.muted == muted)
        {
            self.pending = None;
            self.notice = Some(bbt_ui::modules::composer::Notice {
                kind: "sent".into(),
                text: if muted { "Seat muted" } else { "Seat unmuted" }.into(),
            });
        }
    }
}

/// The host projects only data actually exposed by the backend and built-in registry.
pub fn records(
    model: Option<&crate::model::Model>,
    preferences: &Preferences,
) -> bbt_ui::modules::settings::Records {
    use bbt_ui::modules::settings::Harness;
    let mut out = model.map_or_else(Default::default, |m| crate::hosts::settings(&m.hosts));
    out.grimoire_sources
        .clone_from(&preferences.grimoire_sources);
    out.machine_controls = true;
    for (id, machine) in &preferences.machines {
        if !out.destination_ids.values().any(|observed| observed == id) {
            out.destination_ids
                .insert(format!("machine/{}", out.machines.len()), id.clone());
            out.machines.push((
                id.trim_start_matches("ssh:").into(),
                machine.connect.clone(),
                String::new(),
                machine.key.clone(),
                bbt_ui::modules::link::MachineState::Legacy(false),
            ));
        }
    }
    for (row, id) in &out.destination_ids {
        if let Some(index) = row
            .strip_prefix("machine/")
            .and_then(|i| i.parse::<usize>().ok())
        {
            let route = out.machines[index].1.clone();
            out.machine_defaults.insert(
                id.clone(),
                preferences.machines.get(id).cloned().unwrap_or_else(|| {
                    bbt_ui::modules::settings::Machine {
                        connect: route,
                        ..Default::default()
                    }
                }),
            );
        }
    }
    out.appearance = preferences.appearance.clone();
    out.notifications = preferences.notifications.clone();
    out.disabled_destinations = preferences.disabled_destinations.clone();
    registry::project(&mut out, model);
    if let Some(identity) = model.and_then(|m| m.identity.as_ref()) {
        out.account.key_state = format!("{:?}", identity.state);
        out.account.name = identity
            .reason
            .clone()
            .unwrap_or_else(|| out.account.key_state.clone());
    } else {
        out.account.key_state = "unavailable".into();
        out.account.name = "Identity status is not available".into();
    }
    for name in roles::names(&preferences.roles) {
        out.roles
            .push((name.clone(), roles::view(&name, &preferences.roles[&name])));
    }
    let catalog = preferences.role_catalog();
    for kind in roles::HARNESSES.into_iter().chain(
        preferences
            .harnesses
            .keys()
            .map(String::as_str)
            .filter(|kind| !roles::HARNESSES.contains(kind)),
    ) {
        let builtin = bbt_mux::adapters::HarnessRecord::builtin(kind).ok();
        let command = preferences.harnesses.get(kind).map_or_else(
            || {
                builtin
                    .as_ref()
                    .map_or_else(|| kind.into(), |h| h.command.join(" "))
            },
            |defaults| {
                let command = defaults.command.clone().unwrap_or_else(|| {
                    builtin
                        .as_ref()
                        .map_or(kind, |h| h.command[0].as_str())
                        .into()
                });
                crate::spawn_params::join(
                    &std::iter::once(command)
                        .chain(defaults.arguments.clone().unwrap_or_else(|| {
                            builtin
                                .as_ref()
                                .map_or_else(Vec::new, |h| h.command[1..].to_vec())
                        }))
                        .collect::<Vec<_>>(),
                )
            },
        );
        out.harness.push((
            kind.into(),
            Harness {
                role: catalog.harnesses[kind].default_role.clone(),
                available_roles: catalog.harnesses[kind].available_roles.clone(),
                eligible_roles: roles::eligible(kind, &preferences.roles),
                wake: match builtin.as_ref().map(|h| h.wake_method) {
                    Some(bbt_mux::adapters::WakeMethod::ClaudeSocket) => "socket",
                    Some(bbt_mux::adapters::WakeMethod::CodexRpc) => "app-server",
                    Some(bbt_mux::adapters::WakeMethod::Operator) => "operator",
                    _ => "pty",
                }
                .into(),
                hooks: builtin.as_ref().is_some_and(|h| h.hooks),
                command,
                tile: bbt_ui::modules::harness::tile(kind)
                    .unwrap_or("#111827")
                    .into(),
                icon: bbt_ui::modules::harness::icon(kind).into(),
                state_from: match builtin.as_ref().map(|h| h.state_source) {
                    Some(bbt_mux::adapters::StateSource::Reported) => "reported",
                    Some(bbt_mux::adapters::StateSource::Hooks) => "hooks",
                    _ => "output cadence",
                }
                .into(),
                custom: !roles::HARNESSES.contains(&kind),
            },
        ));
    }
    if let Some(model) = model {
        // A plugin login row is a bare terminal, never a harness.
        for seat in model
            .ui
            .seats
            .values()
            .filter(|seat| seat.harness.0 != bbt_mux::logic::PLUGIN_LOGIN_HARNESS)
        {
            if !out.harness.iter().any(|(id, _)| *id == seat.harness.0) {
                out.harness.push((
                    seat.harness.0.clone(),
                    Harness {
                        role: seat.role.as_ref().map_or(String::new(), |r| r.name.clone()),
                        command: "Not exposed by the runtime".into(),
                        state_from: "Current seat metadata".into(),
                        icon: seat.harness.0.clone(),
                        ..Default::default()
                    },
                ));
            }
        }
    }
    out.shortcuts = [
        ("Settings", "⌘,"),
        ("Launcher", "⌘T"),
        ("Graph", "⌘G"),
        ("Mute focused seat", "⌘M"),
        ("Back to panes", "Esc"),
    ]
    .map(|(a, b)| (a.into(), b.into()))
    .to_vec();
    out
}
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub revision: u64,
    pub preferences: Preferences,
    pub loaded: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Request {
    Load { revision: u64 },
    Save { revision: u64, patches: Vec<Patch> },
}
impl Request {
    fn revision(&self) -> u64 {
        match self {
            Self::Load { revision } | Self::Save { revision, .. } => *revision,
        }
    }
}

/// Revision ownership stays in the host; old IO completions cannot acknowledge newer edits.
#[derive(Debug, Clone, Default)]
pub struct State {
    pub preferences: Preferences,
    pub loaded: bool,
    pub error: Option<String>,
    pub revision: u64,
    pending: BTreeMap<String, (u64, Patch)>,
}
impl State {
    /// Do not post with defaults while the persisted policy is still loading.
    pub fn notification_policy(&self) -> crate::attention::Notifications {
        let values = &self.preferences.notifications;
        crate::attention::Notifications {
            enabled: self.loaded && values.enabled,
            only_when_not_frontmost: values.only_when_not_frontmost,
            disabled_harnesses: values.disabled_harnesses.clone(),
        }
    }
    pub fn edit(&mut self, patch: Patch) -> Result<Request, String> {
        if !self.loaded {
            return Err("Settings are not loaded; configuration was not changed".into());
        }
        self.preferences.apply(&patch)?;
        self.revision += 1;
        self.pending.insert(
            format!("{}:{}", key(&patch).0, key(&patch).1),
            (self.revision, patch),
        );
        self.error = None;
        Ok(Request::Save {
            revision: self.revision,
            patches: self.pending.values().map(|(_, p)| p.clone()).collect(),
        })
    }
    pub fn reload(&mut self) -> Request {
        self.revision += 1;
        Request::Load {
            revision: self.revision,
        }
    }
    pub fn accept(&mut self, snapshot: &Snapshot) -> bool {
        if snapshot.error.is_none() {
            self.pending
                .retain(|_, (revision, _)| *revision > snapshot.revision);
        }
        if snapshot.revision < self.revision {
            return false;
        }
        self.revision = snapshot.revision;
        self.error = snapshot.error.clone();
        if snapshot.error.is_none() {
            self.preferences = snapshot.preferences.clone();
            self.loaded = snapshot.loaded;
        }
        true
    }
    pub fn saved(&self) -> bool {
        self.loaded && self.pending.is_empty() && self.error.is_none()
    }
    pub fn refused(&mut self, error: impl Into<String>) {
        self.error = Some(error.into());
    }
    pub fn snapshot(&self) -> Arc<Snapshot> {
        Arc::new(Snapshot {
            revision: self.revision,
            preferences: self.preferences.clone(),
            loaded: self.loaded,
            error: self.error.clone(),
        })
    }
}
pub fn default_path() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(".config/bboxy/config.toml"))
        .ok_or_else(|| "HOME is unavailable for Settings".into())
}
fn key(patch: &Patch) -> (&str, &str) {
    match patch {
        Patch::SidebarLayout { .. } => ("sidebar", "layout"),
        Patch::HarnessLaunch { harness, .. } => ("harness-launch", harness),
        Patch::MachineLaunch { id, .. } => ("machines", id),
        Patch::HarnessRole { harness, .. } => ("harness-role", harness),
        Patch::HarnessAvailableRoles { harness, .. } => ("harness-roles", harness),
        Patch::RoleUpsert { name, .. } | Patch::RoleDelete(name) => ("roles", name),
        Patch::DestinationAvailable { id, .. } => ("destinations", id),
        Patch::GrimoireSources(_) => ("grimoire", "repositories"),
        Patch::Theme(_) => ("appearance", "theme"),
        Patch::Density(_) => ("appearance", "density"),
        Patch::TerminalFontSize(_) => ("appearance", "terminal_font_size"),
        Patch::Rim(_) => ("appearance", "rim"),
        Patch::Glow(_) => ("appearance", "glow"),
        Patch::Subtitle(_) => ("appearance", "subtitle"),
        Patch::NotificationsEnabled(_) => ("notifications", "enabled"),
        Patch::BackgroundOnly(_) => ("notifications", "only_when_not_frontmost"),
        Patch::DisabledHarnesses(_) => ("notifications", "disabled_harnesses"),
    }
}
fn value(patch: &Patch) -> Value {
    match patch {
        Patch::SidebarLayout { .. }
        | Patch::HarnessLaunch { .. }
        | Patch::MachineLaunch { .. }
        | Patch::HarnessRole { .. }
        | Patch::HarnessAvailableRoles { .. }
        | Patch::RoleUpsert { .. }
        | Patch::RoleDelete(_)
        | Patch::DestinationAvailable { .. } => {
            unreachable!("structured Settings tables handled before scalar patches")
        }
        Patch::Theme(v) | Patch::Density(v) => Value::from(v.clone()),
        Patch::Rim(v) | Patch::TerminalFontSize(v) => Value::from(*v as f64),
        Patch::Glow(v)
        | Patch::Subtitle(v)
        | Patch::NotificationsEnabled(v)
        | Patch::BackgroundOnly(v) => Value::from(*v),
        Patch::GrimoireSources(v) => Value::Array(v.iter().map(String::as_str).collect()),
        Patch::DisabledHarnesses(v) => Value::Array(v.iter().map(String::as_str).collect()),
    }
}
fn harness_array(
    old: &toml_edit::Array,
    selected: &std::collections::BTreeSet<String>,
) -> toml_edit::Array {
    let mut array = old.clone();
    let mut retained_comments = String::new();
    for index in (0..array.len()).rev() {
        if !array
            .get(index)
            .and_then(Value::as_str)
            .is_some_and(|id| selected.contains(id))
        {
            let removed = array.remove(index);
            for decor in [removed.decor().prefix(), removed.decor().suffix()]
                .into_iter()
                .flatten()
            {
                if let Some(text) = decor.as_str() {
                    for line in text.lines() {
                        if let Some(at) = line.find('#') {
                            retained_comments.push_str(&line[at..]);
                            retained_comments.push('\n');
                        }
                    }
                }
            }
        }
    }
    for id in selected {
        if !array.iter().any(|v| v.as_str() == Some(id)) {
            array.push(id.clone());
        }
    }
    if !retained_comments.is_empty() {
        let trailing = array.trailing().as_str().unwrap_or("");
        array.set_trailing(format!("\n{retained_comments}{trailing}"));
    }
    array
}
fn parse(doc: &DocumentMut) -> Result<Preferences, String> {
    let mut preferences = Preferences::default();
    if let Some(item) = doc
        .get("grimoire")
        .or_else(|| doc.get("workbooks"))
        .and_then(|section| section.get("repositories"))
    {
        let sources = item
            .as_array()
            .ok_or("Expected grimoire.repositories array")?
            .iter()
            .map(|s| s.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .ok_or("Expected grimoire repository strings")?;
        preferences.apply(&Patch::GrimoireSources(sources))?;
    }
    for section in ["appearance", "notifications", "sidebar", "grimoire"] {
        if doc
            .get(section)
            .is_some_and(|item| item.as_table_like().is_none())
        {
            return Err(format!("Settings [{section}] must be a table"));
        }
    }
    let read_number = |name: &str| -> Result<Option<f32>, String> {
        doc.get("sidebar")
            .and_then(|section| section.get(name))
            .map(|item| {
                item.as_float()
                    .or_else(|| item.as_integer().map(|v| v as f64))
                    .map(|v| v as f32)
                    .ok_or_else(|| format!("invalid Settings sidebar.{name}; file was not changed"))
            })
            .transpose()
    };
    preferences.apply(&Patch::SidebarLayout {
        conversation_fraction: read_number("conversation_fraction")?.unwrap_or(0.45),
        composer_body_height: read_number("composer_body_height")?,
        tasks_height: read_number("tasks_height")?,
    })?;
    for field in [
        "theme",
        "density",
        "terminal_font_size",
        "rim",
        "glow",
        "subtitle",
    ] {
        let Some(item) = doc.get("appearance").and_then(|s| s.get(field)) else {
            continue;
        };
        let invalid = || format!("invalid Settings appearance.{field}; file was not changed");
        let patch = match field {
            "theme" => Patch::Theme(item.as_str().ok_or_else(invalid)?.into()),
            "density" => Patch::Density(item.as_str().ok_or_else(invalid)?.into()),
            "terminal_font_size" => Patch::TerminalFontSize(
                item.as_float()
                    .or_else(|| item.as_integer().map(|v| v as f64))
                    .ok_or_else(invalid)? as f32,
            ),
            "rim" => Patch::Rim(
                item.as_float()
                    .or_else(|| item.as_integer().map(|v| v as f64))
                    .ok_or_else(invalid)? as f32,
            ),
            "glow" => Patch::Glow(item.as_bool().ok_or_else(invalid)?),
            _ => Patch::Subtitle(item.as_bool().ok_or_else(invalid)?),
        };
        preferences.apply(&patch)?;
    }
    for field in ["enabled", "only_when_not_frontmost", "disabled_harnesses"] {
        let Some(item) = doc.get("notifications").and_then(|s| s.get(field)) else {
            continue;
        };
        let invalid = || format!("invalid Settings notifications.{field}; file was not changed");
        let patch = match field {
            "enabled" => Patch::NotificationsEnabled(item.as_bool().ok_or_else(invalid)?),
            "only_when_not_frontmost" => Patch::BackgroundOnly(item.as_bool().ok_or_else(invalid)?),
            _ => Patch::DisabledHarnesses(
                item.as_array()
                    .ok_or_else(invalid)?
                    .iter()
                    .map(|v| v.as_str().map(str::to_owned).ok_or_else(invalid))
                    .collect::<Result<_, _>>()?,
            ),
        };
        preferences.apply(&patch)?;
    }
    roles::read(doc, &mut preferences)?;
    if let Some(harnesses) = doc.get("harnesses") {
        let harnesses = harnesses
            .as_table_like()
            .ok_or("Settings [harnesses] must be a table")?;
        for (kind, item) in harnesses.iter() {
            let table = item
                .as_table_like()
                .ok_or("Harness settings must be a table")?;
            let mut defaults = crate::spawn_params::HarnessDefaults::default();
            if let Some(role) = table.get("role") {
                let role = role.as_str().ok_or("Harness role must be text")?;
                defaults.role = Some(role.into());
            }
            if let Some(roles) = table.get("allowed_roles") {
                defaults.allowed_roles = Some(
                    roles
                        .as_array()
                        .ok_or("Harness allowed_roles must be an array")?
                        .iter()
                        .map(|role| {
                            role.as_str()
                                .map(str::to_owned)
                                .ok_or_else(|| "Harness available role must be text".to_owned())
                        })
                        .collect::<Result<_, _>>()?,
                );
            }
            if let Some(command) = table.get("command") {
                defaults.command = Some(
                    command
                        .as_str()
                        .ok_or("Harness command must be text")?
                        .into(),
                );
            }
            if let Some(arguments) = table.get("arguments") {
                defaults.arguments = Some(
                    arguments
                        .as_array()
                        .ok_or("Harness arguments must be an array")?
                        .iter()
                        .map(|v| {
                            v.as_str()
                                .map(str::to_owned)
                                .ok_or("Harness argument must be text".to_owned())
                        })
                        .collect::<Result<_, _>>()?,
                );
            }
            preferences.harnesses.insert(kind.into(), defaults);
        }
    }
    if let Some(machines) = doc.get("machines") {
        let machines = machines
            .as_table_like()
            .ok_or("Settings [machines] must be a table")?;
        for (id, table) in machines.iter() {
            let mut machine = bbt_ui::modules::settings::Machine::default();
            if let Some(params) = table.get("parameters").and_then(Item::as_table_like) {
                for (key, value) in params.iter() {
                    machine.parameters.insert(
                        key.into(),
                        value
                            .as_str()
                            .ok_or("Transport parameter must be text")?
                            .into(),
                    );
                }
            }
            for (key, _) in bbt_ui::modules::settings::machines::FIELDS {
                if let Some(value) = table.get(key) {
                    if key == "routes" {
                        machine.routes = value
                            .as_array()
                            .ok_or("Machine routes must be an array")?
                            .iter()
                            .map(|v| {
                                v.as_str()
                                    .map(str::to_owned)
                                    .ok_or("Machine route must be text")
                            })
                            .collect::<Result<_, _>>()?;
                    } else {
                        machine.set(
                            key,
                            value.as_str().ok_or("Machine field must be text")?.into(),
                        );
                    }
                }
            }
            if let Some(recent) = table.get("recent_directories") {
                machine.recent_directories = recent
                    .as_array()
                    .ok_or("Machine directories must be an array")?
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .map(str::to_owned)
                            .ok_or("Machine directory must be text")
                    })
                    .collect::<Result<_, _>>()?;
            }
            preferences.apply(&Patch::MachineLaunch {
                id: id.into(),
                machine,
            })?;
        }
    }
    destinations::read(doc, &mut preferences)?;
    preferences.role_catalog().validate()?;
    Ok(preferences)
}

#[derive(Clone)]
pub struct Store {
    path: PathBuf,
}
impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
    fn document(path: &Path) -> Result<DocumentMut, String> {
        bbt_rt::assert_not_ui_thread();
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(DocumentMut::new()),
            Err(e) => return Err(format!("Settings read failed: {e}")),
        };
        if !file.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err("Settings configuration must be a regular file".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_CONFIG + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Settings read failed: {e}"))?;
        if bytes.len() as u64 > MAX_CONFIG {
            return Err("Settings configuration exceeds 1 MiB".into());
        }
        let text = String::from_utf8(bytes).map_err(|_| "Settings configuration is not UTF-8")?;
        text.parse()
            .map_err(|_| "Settings configuration is invalid TOML; file was not changed".into())
    }
    pub fn load(&self) -> Result<Preferences, String> {
        parse(&Self::document(&self.path)?)
    }
    pub fn save(&self, patches: &[Patch]) -> Result<Preferences, String> {
        bbt_rt::assert_not_ui_thread();
        if patches.is_empty() || patches.len() > 16 {
            return Err("invalid Settings patch batch".into());
        }
        for patch in patches {
            patch.validate()?;
        }
        // Resolve an existing symlink so atomic replacement preserves the user's link.
        if fs::symlink_metadata(&self.path).is_ok_and(|meta| meta.file_type().is_symlink())
            && !self.path.exists()
        {
            return Err(
                "Settings configuration symlink target is unavailable; file was not changed".into(),
            );
        }
        let path = if self.path.exists() {
            self.path.canonicalize().map_err(|e| e.to_string())?
        } else {
            self.path.clone()
        };
        let parent = path.parent().ok_or("Settings path has no parent")?;
        fs::create_dir_all(parent).map_err(|e| format!("Settings save failed: {e}"))?;
        let lock = File::open(parent).map_err(|e| e.to_string())?;
        // SAFETY: flock borrows a live directory descriptor until this IO operation ends.
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let mut doc = Self::document(&path)?;
        parse(&doc)?;
        for patch in patches {
            if let Patch::SidebarLayout {
                conversation_fraction,
                composer_body_height,
                tasks_height,
            } = patch
            {
                roles::replace(
                    &mut doc["sidebar"]["conversation_fraction"],
                    Value::from(*conversation_fraction as f64),
                );
                if let Some(height) = composer_body_height {
                    roles::replace(
                        &mut doc["sidebar"]["composer_body_height"],
                        Value::from(*height as f64),
                    );
                } else if let Some(table) = doc.get_mut("sidebar").and_then(Item::as_table_like_mut)
                {
                    table.remove("composer_body_height");
                }
                if let Some(height) = tasks_height {
                    roles::replace(
                        &mut doc["sidebar"]["tasks_height"],
                        Value::from(*height as f64),
                    );
                } else if let Some(table) = doc.get_mut("sidebar").and_then(Item::as_table_like_mut)
                {
                    table.remove("tasks_height");
                }
                continue;
            }
            if let Patch::MachineLaunch { id, machine } = patch {
                let mut params = toml_edit::Table::new();
                for (key, value) in &machine.parameters {
                    params[key] = toml_edit::value(value.clone());
                }
                if !machine.parameters.is_empty() {
                    doc["machines"][id]["parameters"] = Item::Table(params);
                } else if let Some(table) = doc["machines"][id].as_table_like_mut() {
                    table.remove("parameters");
                }
                for (key, _) in bbt_ui::modules::settings::machines::FIELDS {
                    let value = if key == "routes" {
                        Value::Array(machine.routes.iter().map(String::as_str).collect())
                    } else {
                        Value::from(machine.value(key))
                    };
                    roles::replace(&mut doc["machines"][id][key], value);
                }
                roles::replace(
                    &mut doc["machines"][id]["recent_directories"],
                    Value::Array(
                        machine
                            .recent_directories
                            .iter()
                            .map(String::as_str)
                            .collect(),
                    ),
                );
                continue;
            }
            if roles::write(&mut doc, patch)? || destinations::write(&mut doc, patch)? {
                continue;
            }
            if let Patch::HarnessLaunch {
                harness,
                command,
                arguments,
            } = patch
            {
                roles::replace(
                    &mut doc["harnesses"][harness]["command"],
                    Value::from(command.clone()),
                );
                roles::replace(
                    &mut doc["harnesses"][harness]["arguments"],
                    Value::Array(
                        arguments
                            .iter()
                            .map(String::as_str)
                            .collect::<toml_edit::Array>(),
                    ),
                );
                continue;
            }
            let (section, key) = key(patch);
            let slot = &mut doc[section][key];
            let mut replacement = match (patch, slot.as_array()) {
                (Patch::DisabledHarnesses(selected), Some(old)) => {
                    Value::Array(harness_array(old, selected))
                }
                _ => value(patch),
            };
            if let Some(old) = slot.as_value() {
                *replacement.decor_mut() = old.decor().clone();
            }
            *slot = Item::Value(replacement);
        }
        let preferences = parse(&doc)?;
        let bytes = doc.to_string().into_bytes();
        if bytes.len() as u64 > MAX_CONFIG {
            return Err("Settings configuration would exceed 1 MiB".into());
        }
        let temporary = parent.join(format!(
            ".bboxy-settings-{}-{}.tmp",
            std::process::id(),
            TEMP_ID.fetch_add(1, Ordering::Relaxed)
        ));
        struct Temporary(PathBuf);
        impl Drop for Temporary {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)
            .map_err(|e| format!("Settings save failed: {e}"))?;
        let _temporary = Temporary(temporary.clone());
        if let Ok(meta) = fs::metadata(&path) {
            file.set_permissions(meta.permissions())
                .map_err(|e| e.to_string())?;
        }
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("Settings save failed: {e}"))?;
        fs::rename(&temporary, &path).map_err(|e| format!("Settings save failed: {e}"))?;
        lock.sync_all()
            .map_err(|e| format!("Settings saved; directory sync failed: {e}"))?;
        Ok(preferences)
    }
    /// `load`, after moving a `bboxy450-harness` command that still names a retired default
    /// bundle to `bundled`, the executable harness beside the running app. An upgrade from
    /// bboxy450-term kept launching the old bundle's harness. Custom commands are kept, and
    /// a second run finds nothing to change.
    pub fn load_migrated(&self, home: &str, bundled: Option<&str>) -> Result<Preferences, String> {
        const KIND: &str = "bboxy450-harness";
        let mut preferences = self.load()?;
        let (Some(bundled), Some(defaults)) = (bundled, preferences.harnesses.get(KIND)) else {
            return Ok(preferences);
        };
        if !defaults
            .command
            .as_deref()
            .is_some_and(|command| retired_harness(command, home, bundled))
        {
            return Ok(preferences);
        }
        let patch = Patch::HarnessLaunch {
            harness: KIND.into(),
            command: bundled.into(),
            arguments: defaults
                .arguments
                .clone()
                .unwrap_or_else(|| vec!["seat".into()]),
        };
        // The launch must not use the old bundle even when the file cannot be rewritten.
        preferences.apply(&patch)?;
        Ok(self.save(&[patch]).unwrap_or(preferences))
    }
}

/// True for the default harness path of a bundle the running app replaced: the
/// bboxy450-term bundle, or a Singularity bundle in the other install folder that is gone.
fn retired_harness(command: &str, home: &str, bundled: &str) -> bool {
    const HARNESS: &str = "Contents/MacOS/bboxy450-harness";
    let command = command
        .strip_prefix("~/")
        .map_or_else(|| command.to_owned(), |rest| format!("{home}/{rest}"));
    command != bundled
        && ["/Applications".to_owned(), format!("{home}/Applications")]
            .iter()
            .any(|folder| {
                command == format!("{folder}/bboxy450-term.app/{HARNESS}")
                    || (command == format!("{folder}/Singularity.app/{HARNESS}")
                        && !Path::new(&command).is_file())
            })
}

/// One coalesced request and one blocking file operation; terminal IO never awaits it.
pub struct Io {
    requests: watch::Sender<Option<Request>>,
    pub updates: watch::Receiver<Arc<Snapshot>>,
    task: tokio::task::JoinHandle<()>,
}
impl Io {
    pub fn start(
        path: PathBuf,
        handle: &tokio::runtime::Handle,
        notify: impl Fn(Arc<Snapshot>) + Send + 'static,
    ) -> Self {
        let (requests, mut pending) = watch::channel(None::<Request>);
        let (publish, updates) = watch::channel(Arc::new(Snapshot::default()));
        let task = handle.spawn(async move {
            let store = Store::new(path);
            let initial = store.clone();
            let result = tokio::task::spawn_blocking(move || {
                initial.load_migrated(
                    &std::env::var("HOME").unwrap_or_default(),
                    bbt_mux::adapters::bundled_harness().as_deref(),
                )
            })
                .await
                .unwrap_or_else(|e| Err(format!("Settings IO stopped: {e}")));
            let mut snapshot = match result {
                Ok(preferences) => Snapshot {
                    preferences,
                    loaded: true,
                    ..Default::default()
                },
                Err(error) => Snapshot {
                    error: Some(error),
                    ..Default::default()
                },
            };
            publish.send_replace(Arc::new(snapshot.clone()));
            notify(Arc::new(snapshot.clone()));
            while pending.changed().await.is_ok() {
                let Some(request) = pending.borrow_and_update().clone() else {
                    continue;
                };
                let store = store.clone();
                let revision = request.revision();
                let result = tokio::task::spawn_blocking(move || match request {
                    Request::Load { .. } => store.load(),
                    Request::Save { patches, .. } => store.save(&patches),
                })
                .await
                .unwrap_or_else(|e| Err(format!("Settings IO stopped: {e}")));
                snapshot.revision = revision;
                match result {
                    Ok(preferences) => {
                        snapshot.preferences = preferences;
                        snapshot.loaded = true;
                        snapshot.error = None;
                    }
                    Err(error) => snapshot.error = Some(error),
                }
                publish.send_replace(Arc::new(snapshot.clone()));
                notify(Arc::new(snapshot.clone()));
            }
        });
        Self {
            requests,
            updates,
            task,
        }
    }
    pub fn submit(&self, request: Request) -> Result<(), String> {
        self.requests
            .send(Some(request))
            .map_err(|_| "Settings IO is unavailable".into())
    }
}
impl Drop for Io {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // keeps: decision #315
    #[test]
    fn native_second_item_hold_keeps_unlock_available_after_an_allowed_access() {
        use bbt_proto::identity::{
            CustodyAcl, IdentityControl, IdentityRequest, PendingUnlock, UnlockOutcome,
        };
        let now = std::time::Instant::now();
        let mut control = CustodyControl::default();
        let Some(crate::cockpit::UiMsg::IdentityControl { id: first, .. }) =
            control.request(true, now)
        else {
            panic!("first act")
        };
        let response = IdentityControl {
            custody: Some("dev custody".into()),
            acl: CustodyAcl::Unknown,
            hold: Some("second native item still held".into()),
            clear_actions: vec![
                "ctl identity unlock".into(),
                "Settings › Identity › Unlock".into(),
            ],
            outcome: Some(UnlockOutcome::Allowed),
            reopen_failed: None,
            pending: vec![PendingUnlock {
                op: first,
                pending_digest: Some("a".repeat(64)),
                outcome: UnlockOutcome::Allowed,
                signature: "pending".into(),
                in_flight: false,
            }],
        };
        control.observe(
            &IdentityReply {
                revision: 1,
                op: first,
                result: Ok(response.clone()),
            },
            now,
        );
        assert!(control.view().enabled);
        assert_eq!(control.view().attempt.as_deref(), Some("granted"));
        let Some(crate::cockpit::UiMsg::IdentityControl {
            id: second,
            request,
        }) = control.request(true, now)
        else {
            panic!("second explicit act must stay available")
        };
        assert_ne!(first, second);
        assert_ne!(first, bbt_mux::Ulid::nil());
        assert_ne!(second, bbt_mux::Ulid::nil());
        assert_eq!(request, IdentityRequest::Unlock);
        let mut finished = response;
        finished.hold = None;
        finished.pending[0].op = second;
        finished.pending[0].signature = "device".into();
        control.observe(
            &IdentityReply {
                revision: 2,
                op: second,
                result: Ok(finished),
            },
            now,
        );
        assert_eq!(control.view().attempt.as_deref(), Some("returned"));
        assert!(!control.view().enabled);
    }
    // keeps: decision #315
    #[test]
    fn native_unknown_checks_the_same_id_and_never_replays_on_disconnect() {
        use bbt_proto::identity::{
            CustodyAcl, IdentityControl, IdentityRequest, PendingUnlock, UnlockOutcome,
        };
        let now = std::time::Instant::now();
        let mut control = CustodyControl::default();
        let Some(crate::cockpit::UiMsg::IdentityControl { id, request }) =
            control.request(true, now)
        else {
            panic!("explicit unlock missing")
        };
        assert_eq!(request, IdentityRequest::Unlock);
        assert!(control.request(true, now).is_none());
        assert!(
            control
                .next(now + std::time::Duration::from_millis(500), true)
                .is_none(),
            "no automatic retry before an admission receipt"
        );
        assert!(control.next(now, false).is_none());
        let Some(crate::cockpit::UiMsg::IdentityControl { id: retry, request }) =
            control.request(true, now)
        else {
            panic!("explicit check missing")
        };
        assert_eq!(id, retry);
        assert_eq!(
            request,
            IdentityRequest::Status,
            "checking an unknown result is never an unlock request"
        );
        let response = IdentityControl {
            custody: Some("fixture native".into()),
            acl: CustodyAcl::Unknown,
            hold: Some("interaction required".into()),
            clear_actions: vec![],
            outcome: Some(UnlockOutcome::Unknown),
            reopen_failed: None,
            pending: vec![PendingUnlock {
                op: id,
                pending_digest: Some("a".repeat(64)),
                outcome: UnlockOutcome::Unknown,
                signature: "pending".into(),
                in_flight: true,
            }],
        };
        control.observe(
            &IdentityReply {
                revision: 1,
                op: id,
                result: Ok(response.clone()),
            },
            now,
        );
        let Some(crate::cockpit::UiMsg::IdentityControl { id: poll, .. }) =
            control.next(now + std::time::Duration::from_millis(251), true)
        else {
            panic!("admitted result check missing")
        };
        assert_eq!(poll, id);
        let mut done = response;
        done.outcome = Some(UnlockOutcome::Cancelled);
        done.pending[0].in_flight = false;
        control.observe(
            &IdentityReply {
                revision: 2,
                op: id,
                result: Ok(done),
            },
            now,
        );
        assert!(control.wake_at().is_none());
        assert_eq!(control.view().attempt.as_deref(), Some("cancelled"));
        assert!(control.view().enabled);
    }
    // keeps: spec e2e-acceptance §1 G1/G2
    #[test]
    fn grimoire_sources_survive_restart_and_reject_inline_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let store = Store::new(path.clone());
        assert_eq!(
            store.load().unwrap().grimoire_sources,
            ["github://bboxy450/bboxy450-grimoire"]
        );
        let urls = vec![
            "github://team/private".to_owned(),
            "s3://bucket/books".into(),
            "/tmp/local books".into(),
            "https://example.org/index.json".into(),
        ];
        store.save(&[Patch::GrimoireSources(urls.clone())]).unwrap();
        assert!(
            store
                .save(&[Patch::GrimoireSources(vec![
                    "https://a:b@example.org".into()
                ])])
                .is_err()
        );
        assert_eq!(Store::new(path).load().unwrap().grimoire_sources, urls);
        store.save(&[Patch::GrimoireSources(vec![])]).unwrap();
        assert!(store.load().unwrap().grimoire_sources.is_empty());
    }

    #[test]
    fn patches_survive_restart_and_preserve_comments_and_unmanaged_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "# identity stays\n[identity]\nname = 'Boxy' # keep inline\n\n[appearance] # keep table\ntheme = 'auto' # keep theme note\ncustom = 7\n";
        fs::write(&path, original).unwrap();
        let store = Store::new(path.clone());
        store
            .save(&[
                Patch::Theme("light".into()),
                Patch::NotificationsEnabled(false),
            ])
            .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        for piece in [
            "# identity stays",
            "name = 'Boxy' # keep inline",
            "# keep table",
            "# keep theme note",
            "custom = 7",
        ] {
            assert!(text.contains(piece), "{piece}");
        }
        let prefs = Store::new(path).load().unwrap();
        assert_eq!(prefs.appearance.theme, "light");
        assert!(!prefs.notifications.enabled);
    }
    #[test]
    fn legacy_harness_path_moves_to_the_running_bundle_once_and_keeps_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let home = home.to_str().unwrap();
        let bundled = format!("{home}/Applications/Singularity.app/Contents/MacOS/bboxy450-harness");
        let path = dir.path().join("config.toml");
        for old in [
            "~/Applications/bboxy450-term.app/Contents/MacOS/bboxy450-harness".to_owned(),
            format!("{home}/Applications/bboxy450-term.app/Contents/MacOS/bboxy450-harness"),
            "/Applications/bboxy450-term.app/Contents/MacOS/bboxy450-harness".to_owned(),
            // A Singularity bundle that moved between install folders and is gone.
            "/Applications/Singularity.app/Contents/MacOS/bboxy450-harness".to_owned(),
        ] {
            if Path::new(&old).is_file() {
                continue;
            }
            let original = format!("# keep me\nharnesses = {{ codex = {{ command = \"codex\", arguments = [] }} , bboxy450-harness = {{ command = \"{old}\", arguments = [\"seat\", \"--x\"] }} }}\nappearance = {{ theme = \"auto\" }} # note\ncustom = 7\n");
            fs::write(&path, &original).unwrap();
            let store = Store::new(path.clone());
            let migrated = store.load_migrated(home, Some(&bundled)).unwrap();
            let harness = &migrated.harnesses["bboxy450-harness"];
            assert_eq!(harness.command.as_deref(), Some(bundled.as_str()), "{old}");
            assert_eq!(harness.arguments.as_deref().unwrap(), ["seat", "--x"]);
            assert_eq!(migrated.harnesses["codex"].command.as_deref(), Some("codex"));
            let text = fs::read_to_string(&path).unwrap();
            assert_eq!(text, original.replace(&old, &bundled), "only the command changed");
            assert_eq!(store.load_migrated(home, Some(&bundled)).unwrap(), migrated);
            assert_eq!(fs::read_to_string(&path).unwrap(), text, "second run is a no-op");
        }
    }
    #[test]
    fn legacy_harness_migration_leaves_custom_commands_and_unresolved_bundles_alone() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().to_str().unwrap();
        let bundled = format!("{home}/Applications/Singularity.app/Contents/MacOS/bboxy450-harness");
        let old = "~/Applications/bboxy450-term.app/Contents/MacOS/bboxy450-harness";
        let path = dir.path().join("config.toml");
        let store = Store::new(path.clone());
        for (command, bundle) in [
            ("/opt/mine/bboxy450-harness", Some(bundled.as_str())),
            ("bboxy450-harness", Some(bundled.as_str())),
            ("~/dev/bboxy450-term.app/Contents/MacOS/bboxy450-harness", Some(bundled.as_str())),
            (bundled.as_str(), Some(bundled.as_str())),
            // No executable harness beside the running app: nothing to move to.
            (old, None),
        ] {
            let original = format!("[harnesses.bboxy450-harness]\ncommand = \"{command}\" # mine\n");
            fs::write(&path, &original).unwrap();
            let loaded = store.load_migrated(home, bundle).unwrap();
            assert_eq!(loaded.harnesses["bboxy450-harness"].command.as_deref(), Some(command));
            assert_eq!(fs::read_to_string(&path).unwrap(), original, "{command}");
        }
        // No harness setting at all: the builtin default applies and no file is written.
        fs::remove_file(&path).unwrap();
        assert!(store.load_migrated(home, Some(&bundled)).unwrap().harnesses.is_empty());
        assert!(!path.exists());
    }
    #[test]
    fn terminal_font_preferences_keep_legacy_default_and_persist_only_the_requested_value() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let original = "# keep font defaults\n[appearance]\ntheme = 'light'\ndensity = 'compact'\ncustom = 42\n";
        fs::write(&path, original).unwrap();
        let store = Store::new(path.clone());
        let before = store.load().unwrap();
        assert_eq!(before.appearance.terminal_font_size, 13.);
        assert_eq!(
            serde_json::from_str::<Appearance>("{}")
                .unwrap()
                .terminal_font_size,
            13.
        );
        store.save(&[Patch::TerminalFontSize(17.)]).unwrap();
        let mut expected = before;
        expected.appearance.terminal_font_size = 17.;
        assert_eq!(Store::new(path.clone()).load().unwrap(), expected);
        let bytes = fs::read(&path).unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains("# keep font defaults") && text.contains("custom = 42"));
        for size in [0., 257., f32::NAN, f32::INFINITY] {
            assert!(store.save(&[Patch::TerminalFontSize(size)]).is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        for size in [1., 256.] {
            assert!(Patch::TerminalFontSize(size).validate().is_ok());
        }
    }
    #[test]
    fn sidebar_split_preferences_survive_reload_and_preserve_unmanaged_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "# keep layout note\n[sidebar]\ncustom = 42\n").unwrap();
        let store = Store::new(path.clone());
        let patch = Patch::SidebarLayout {
            conversation_fraction: 0.7,
            composer_body_height: Some(125.),
            tasks_height: Some(96.),
        };
        assert_eq!(
            store.load().unwrap().sidebar.tasks_height,
            None,
            "legacy config retains default"
        );
        let saved = store.save(&[patch]).unwrap();
        assert_eq!(saved.sidebar, store.load().unwrap().sidebar);
        assert_eq!(saved.sidebar.tasks_height, Some(96.));
        assert_eq!(saved.sidebar.composer_body_height, Some(125.));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# keep layout note") && text.contains("custom = 42"));
        store
            .save(&[Patch::SidebarLayout {
                conversation_fraction: 0.45,
                composer_body_height: None,
                tasks_height: None,
            }])
            .unwrap();
        assert_eq!(store.load().unwrap().sidebar, Default::default());
        let before = fs::read(&path).unwrap();
        assert!(
            store
                .save(&[Patch::SidebarLayout {
                    conversation_fraction: f32::NAN,
                    composer_body_height: None,
                    tasks_height: None
                }])
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    #[test]
    fn sidebar_tasks_height_preserves_comments_and_rejects_invalid_saved_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "# keep sidebar\n[sidebar]\ncustom = 42\ntasks_height = 96 # keep task choice\n",
        )
        .unwrap();
        let store = Store::new(path.clone());
        let patch = |height| Patch::SidebarLayout {
            conversation_fraction: 0.45,
            composer_body_height: None,
            tasks_height: Some(height),
        };
        store.save(&[patch(180.)]).unwrap();
        assert_eq!(
            Store::new(path.clone())
                .load()
                .unwrap()
                .sidebar
                .tasks_height,
            Some(180.)
        );
        let bytes = fs::read(&path).unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(
            text.contains("# keep sidebar")
                && text.contains("custom = 42")
                && text.contains("# keep task choice")
        );
        for height in [f32::NAN, f32::INFINITY, -1., 4097.] {
            assert!(store.save(&[patch(height)]).is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        for height in [0., 4096.] {
            assert!(patch(height).validate().is_ok());
        }
        let old_patch: Patch = serde_json::from_value(serde_json::json!({"SidebarLayout":{"conversation_fraction":0.45,"composer_body_height":null}})).unwrap();
        assert!(matches!(
            old_patch,
            Patch::SidebarLayout {
                tasks_height: None,
                ..
            }
        ));
    }
    // keeps: spec e2e-acceptance §1 G1/G2
    #[test]
    fn refused_save_keeps_original_bytes_and_read_does_not_create_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let store = Store::new(path.clone());
        assert_eq!(store.load().unwrap(), Preferences::default());
        assert!(!path.exists());
        fs::write(&path, "[appearance\n# broken").unwrap();
        assert!(store.save(&[Patch::Glow(false)]).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "[appearance\n# broken");
        // Use a valid document so this checks the invalid patch, rather than
        // failing for the already-covered malformed input file.
        fs::write(&path, "# valid before the refused patch\n").unwrap();
        assert!(store.save(&[Patch::Rim(f32::NAN)]).is_err());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "# valid before the refused patch\n"
        );
    }
    // keeps: spec e2e-acceptance §1 G1/G2
    #[test]
    fn stale_save_cannot_acknowledge_a_newer_edit() {
        let mut state = State::default();
        state.accept(&Snapshot {
            loaded: true,
            ..Default::default()
        });
        state.edit(Patch::Theme("light".into())).unwrap();
        state.edit(Patch::NotificationsEnabled(false)).unwrap();
        assert!(!state.accept(&Snapshot {
            revision: 1,
            loaded: true,
            ..Default::default()
        }));
        assert!(!state.saved());
        assert!(!state.preferences.notifications.enabled);
        let latest = state.preferences.clone();
        state.accept(&Snapshot {
            revision: 2,
            preferences: latest,
            loaded: true,
            error: None,
        });
        assert!(state.saved());
    }
    // keeps: spec e2e-acceptance §1 G1/G2
    #[test]
    fn atomic_patch_preserves_a_config_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("actual.toml");
        let link = dir.path().join("config.toml");
        fs::write(&target, "# actual\n[appearance]\nglow = true\n").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        Store::new(link.clone())
            .save(&[Patch::Glow(false)])
            .unwrap();
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(fs::read_to_string(target).unwrap().contains("# actual"));
        assert!(!Store::new(link).load().unwrap().appearance.glow);
    }
    // keeps: spec e2e-acceptance §1 G1/G2
    #[test]
    fn busy_configuration_refuses_without_waiting_or_altering_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "# retained\n").unwrap();
        let guard = File::open(dir.path()).unwrap();
        // SAFETY: the fixture keeps this descriptor alive through the competing save.
        assert_eq!(
            unsafe { libc::flock(guard.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
            0
        );
        assert!(
            Store::new(path.clone())
                .save(&[Patch::Glow(false)])
                .is_err()
        );
        assert_eq!(fs::read_to_string(path).unwrap(), "# retained\n");
    }
    // keeps: spec attention §3
    #[test]
    fn harness_array_patches_preserve_entry_comments_even_when_an_entry_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path,"# header\n[notifications]\ndisabled_harnesses = [\n  # codex rationale\n  'codex', # codex note\n  'pi', # pi note\n] # array note\n").unwrap();
        let selected = ["pi".into(), "zsh".into()].into_iter().collect();
        Store::new(path.clone())
            .save(&[Patch::DisabledHarnesses(selected)])
            .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        for comment in [
            "# header",
            "# codex rationale",
            "# codex note",
            "# pi note",
            "# array note",
        ] {
            assert!(text.contains(comment), "missing {comment}: {text}");
        }
        let loaded = Store::new(path).load().unwrap();
        assert_eq!(
            loaded.notifications.disabled_harnesses,
            ["pi".into(), "zsh".into()].into_iter().collect()
        );
    }
}
