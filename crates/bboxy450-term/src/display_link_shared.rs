// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
pub struct Tick {
    pub drawable: Option<Drawable>,
}

/// The display-link source allocated by App; ticks are not data invalidations.
pub const TICK_SOURCE: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Rendering work demanded by one coalesced UI wake.
pub enum WakeAction {
    Ignore,
    Drain,
    Tick,
    Invalidate,
}

/// Decide whether a coalesced wake needs a new display-link request.
pub fn wake_action(sources: &[usize], active: bool) -> WakeAction {
    if sources
        .iter()
        .any(|source| !matches!(*source, 0 | 1 | TICK_SOURCE))
    {
        WakeAction::Invalidate
    } else if sources.contains(&TICK_SOURCE) && active {
        WakeAction::Tick
    } else if sources.iter().any(|source| matches!(*source, 0 | 1)) {
        WakeAction::Drain
    } else {
        WakeAction::Ignore
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Fifo,
    Metal,
    Cv,
}
impl Mode {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "fifo" => Ok(Self::Fifo),
            "metal" => Ok(Self::Metal),
            "cv" => Ok(Self::Cv),
            _ => Err("--pacing must be fifo, metal or cv".into()),
        }
    }
}
