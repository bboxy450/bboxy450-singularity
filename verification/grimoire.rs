// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
// License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
//! One dependency on Build.port. Editing invalidates its receipt atomically.
//! Verified carries the revision captured when the successful check started.
macro_rules! grimoire {
    ($name:ident, $matches:expr) => {
        bbt_yarn::protocol! {
            pub mod $name {
                domain Revision { FirstA, B, SecondA }
                state {
                    current: Revision = Revision::FirstA;
                    ready: Option<Revision> = None;
                }
                events { Edit; Verified(version: Revision); }
                effects {}
                on Edit {
                    case change when current == Revision::FirstA => {
                        set current = Revision::B;
                        set ready = None;
                    }
                    case revert when current == Revision::B => {
                        set current = Revision::SecondA;
                        set ready = None;
                    }
                    case limit when current == Revision::SecondA => {
                        preserve current, ready;
                        ignore Bound;
                    }
                }
                on Verified(version) {
                    case accept when $matches => {
                        preserve current;
                        set ready = Some(version);
                    }
                    case stale when !($matches) => {
                        preserve current, ready;
                        ignore Stale;
                    }
                }
                #[invariant(id = "GRIMOIRE-001", theorem)]
                fn handoff_current() { ready.is_none() || ready == Some(current) }
            }
        }
    };
}

grimoire!(Grimoire, version == current);
// Matching the old A by content lets its delayed receipt satisfy the new A.
grimoire!(
    BrokenGrimoire,
    version == current || (version == Revision::FirstA && current == Revision::SecondA)
);
