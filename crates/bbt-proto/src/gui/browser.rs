// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Browser pane metadata and the window-to-host control vocabulary.
use serde::{Deserialize, Serialize};
use ulid::Ulid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserPane {
    pub id: Ulid,
    pub seat: Ulid,
    pub generation: u64,
    pub swarm: Ulid,
    pub url: String,
    pub reveal: Ulid,
    pub split: Option<crate::seat_state::Side>,
    /// Changes after a crash. A frame or control from the old host is stale.
    pub host: Option<Ulid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BrowserWindow {
    Open {
        seat: Ulid,
        generation: u64,
        url: String,
    },
    Close {
        pane: Ulid,
    },
    Send {
        pane: Ulid,
        host: Ulid,
        input: BrowserInput,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BrowserInput {
    /// A new ticket replaces the previous subscriber.
    View {
        stream: (String, Ulid),
        width: u32,
        height: u32,
        scale: f32,
    },
    /// Detaching an old window must not clear its successor's subscription.
    Hide {
        ticket: Ulid,
    },
    Move {
        x: i32,
        y: i32,
        modifiers: u32,
        leave: bool,
    },
    Click {
        x: i32,
        y: i32,
        modifiers: u32,
        button: u8,
        down: bool,
        count: u8,
    },
    Wheel {
        x: i32,
        y: i32,
        modifiers: u32,
        dx: i32,
        dy: i32,
    },
    Focus {
        focused: bool,
    },
    Key {
        down: bool,
        modifiers: u32,
        native: u32,
        character: u16,
        unmodified: u16,
    },
    Text {
        text: String,
    },
    Navigate {
        url: String,
    },
    Back,
    Forward,
    Reload,
    Copy,
    Paste,
}

impl BrowserInput {
    pub fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::View {
                stream: (name, _),
                width,
                height,
                scale,
            } if !name.starts_with("bboxy.browser.")
                || name.len() != 40
                || !name[14..]
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
                || !(1.0..=4.0).contains(scale)
                || *width == 0
                || *height == 0
                || (*width as f64 * f64::from(*scale)).ceil()
                    * (*height as f64 * f64::from(*scale)).ceil()
                    > 8_000_000.0
                || f64::from((*width).max(*height)) * f64::from(*scale) > 4096.0 =>
            {
                Err("invalid browser viewport")
            }
            Self::Click { button, count, .. } if *button > 2 || !(1..=3).contains(count) => {
                Err("invalid browser mouse button")
            }
            Self::Text { text } if text.len() > 32 * 1024 => Err("browser text exceeds 32 KiB"),
            Self::Navigate { url } => browser_url(url),
            _ => Ok(()),
        }
    }
}

pub fn browser_url(url: &str) -> Result<(), &'static str> {
    if url.len() <= 32 * 1024
        && (url == "about:blank"
            || ["https://", "http://", "data:"]
                .iter()
                .any(|prefix| url.starts_with(prefix)))
    {
        Ok(())
    } else {
        Err("url must be HTTP(S), data:, or about:blank and at most 32 KiB")
    }
}

macro_rules! browser_actions {
    ($cb:ident, $rest:tt [$($acc:tt)*] $($head:tt)*) => {
        $cb!(@next $rest [$($acc)* BrowserWindow { id: Ulid, request: BrowserWindow },] $($head)*);
    };
}
pub(super) use browser_actions;

macro_rules! browser_replies {
    ($cb:ident, $rest:tt [$($acc:tt)*] $($head:tt)*) => {
        $cb!(@next $rest [$($acc)*
            BrowserPanes(Vec<BrowserPane>),
            BrowserWindow { op: Ulid, error: Option<String> },
        ] $($head)*);
    };
}
pub(super) use browser_replies;
