// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use std::time::Instant;

use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextField {
    pub value: String,
    pub selection: std::ops::Range<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shadow {
    pub id: ShadowId,
    pub name: String,
    pub harness: HarnessId,
    pub role: Option<Role>,
    pub activity: Activity,
    pub grade: Grade,
    pub owner: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresenceKind {
    Presence,
    Audit,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamItem {
    Message {
        id: MessageId,
        from: String,
        role: Option<Role>,
        foreign: bool,
        text: String,
        time: String,
        unread: bool,
        reply_to: Option<MessageId>,
    },
    Presence {
        kind: PresenceKind,
        text: String,
        time: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct UndoRecord {
    pub tab: TabId,
    pub tab_index: usize,
    pub tab_name: String,
    pub shortcut: Option<u8>,
    pub expanded: bool,
    pub parent: Option<Parent>,
    pub process_generation: u64,
}
#[derive(Debug, Clone, PartialEq)]
pub struct ClosedStrip {
    pub seat: SeatId,
    pub until: Instant,
    pub undo: UndoRecord,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Swarm {
    pub id: SwarmId,
    /// Default launch directory; running seats keep their own cwd.
    pub workdir: Option<String>,
    pub launch_environment: Option<Vec<(String, String)>>,
    pub recent_directories: Vec<String>,
    pub name: String,
    pub color: SeatColor,
    pub tabs: Vec<Tab>,
    pub closed: Vec<ClosedStrip>,
    pub shadows: Vec<Shadow>,
    pub stream: Vec<StreamItem>,
    pub renaming: Option<TextField>,
}
impl Swarm {
    pub fn new(id: SwarmId, name: impl Into<String>, tabs: Vec<Tab>) -> Self {
        Self {
            id,
            workdir: None,
            launch_environment: None,
            recent_directories: vec![],
            name: name.into(),
            tabs,
            color: SeatColor::Derived,
            closed: Vec::new(),
            shadows: Vec::new(),
            stream: Vec::new(),
            renaming: None,
        }
    }
}
