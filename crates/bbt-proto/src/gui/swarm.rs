// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Authoritative swarm metadata through the admitted operator GUI/ctl door.
/// Independently versions the Swarm* verbs, without changing window layout data.
/// 2: `SwarmArchive`, and `SwarmList` returning archived records. A window that sent
/// the new verb to a version-1 backend had its frame refused and reconnected in a loop
/// (2026-11-30), so the handshake must see the difference.
pub const SWARM_METADATA_VERSION: u16 = 2;
/// Scoped workspace calls require a root-aware control owner.
pub const SWARM_WORKSPACE_VERSION: u16 = 2;

/// Operator-selected swarm context; root identity and paths remain host-owned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwarmScope {
    pub swarm: ulid::Ulid,
    pub revision: u64,
}

macro_rules! swarm_actions {
    ($cb:ident, $rest:tt [$($acc:tt)*] $($head:tt)*) => {
        $cb!(@next $rest [$($acc)*
            SwarmList { id: Ulid },
            SwarmGet { id: Ulid, swarm: Ulid },
            SwarmRename { id: Ulid, swarm: Ulid, name: String },
            /// A canonical existing directory; None restores the startup fallback.
            SwarmWorkdir { id: Ulid, swarm: Ulid, path: Option<String> },
            /// Delete from the operator's view: hides an empty swarm and keeps its
            /// metadata and task history. Refused while it has open or undoable seats.
            SwarmArchive { id: Ulid, swarm: Ulid },
        ] $($head)*);
    };
}
pub(super) use swarm_actions;

macro_rules! swarm_replies {
    ($cb:ident, $rest:tt [$($acc:tt)*] $($head:tt)*) => {
        $cb!(@next $rest [$($acc)*
            Swarms { op: Ulid, records: Vec<crate::registry::SwarmRecord> },
            Swarm { op: Ulid, record: Option<crate::registry::SwarmRecord> },
        ] $($head)*);
    };
}
pub(super) use swarm_replies;
