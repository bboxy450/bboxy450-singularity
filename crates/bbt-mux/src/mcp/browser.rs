// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use serde_json::{Value, json};

pub(crate) fn handles(tool: &str) -> bool {
    matches!(
        tool,
        "browser_open" | "browser_pane" | "browser_cdp" | "browser_screenshot" | "browser_close"
    )
}

pub(crate) fn catalogue() -> impl Iterator<Item = Value> {
    [
        ("browser_open", "Open a URL in your seat's Chromium tab without taking focus. Reuse the tab on later calls. Wait for the main document load and return the pane ID.",
            json!({"url":{"type":"string"},"pane":{"type":"string"}}), json!(["url"])),
        ("browser_pane", "Show your seat’s Chromium in the same window. First call opens a new tab by default without taking focus. Use split=right for side by side or split=bottom for below. Later calls navigate and reuse the pane without moving it. Returns the pane ID and owning seat ID. No new agent seat or window is created.",
            json!({"url":{"type":"string"},"split":{"type":"string","enum":["right","bottom"],"description":"First call only. Omit for a new tab, right for side by side with your seat, bottom for a pane below it."}}), json!(["url"])),
        ("browser_cdp", "Run a Chrome DevTools Protocol command without taking operator focus. Page.bringToFront uses page focus emulation. New targets stay in the background. Drain the bounded event buffer.",
            json!({"method":{"type":"string","minLength":1,"maxLength":128},"params":{"type":"object"},"timeout_ms":{"type":"integer","minimum":1,"maximum":8000},"pane":{"type":"string"}}), json!(["method"])),
        ("browser_screenshot", "Capture an open browser's viewport or full page as a PNG artifact in your workspace.",
            json!({"full_page":{"type":"boolean"},"pane":{"type":"string"}}), json!([])),
        ("browser_close", "Close your tab. Cookies and site data persist and are shared within this swarm.",
            json!({"pane":{"type":"string"}}), json!([])),
    ].into_iter().map(|(name, description, properties, required)| {
        json!({
            "name":name,"description":description,
            "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
            "outputSchema":{"type":"object","additionalProperties":true},
            "annotations":{"readOnlyHint":false,"destructiveHint":false,"idempotentHint":false,"openWorldHint":true}
        })
    })
}
