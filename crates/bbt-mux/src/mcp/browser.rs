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
        ("browser_open", "Open a URL in your seat's offscreen Chromium, starting it if needed. Wait for the main document load.",
            json!({"url":{"type":"string"},"pane":{"type":"string"}}), json!(["url"])),
        ("browser_pane", "Open a native pane for your seat’s Chromium and navigate to the URL. The returned pane and seat show the browser used by the other browser tools.",
            json!({"url":{"type":"string"},"split":{"enum":["right","bottom"]}}), json!(["url"])),
        ("browser_cdp", "Run a Chrome DevTools Protocol command in your open browser and drain its bounded event buffer.",
            json!({"method":{"type":"string","minLength":1,"maxLength":128},"params":{"type":"object"},"timeout_ms":{"type":"integer","minimum":1,"maximum":8000},"pane":{"type":"string"}}), json!(["method"])),
        ("browser_screenshot", "Capture an open browser's viewport or full page as a PNG artifact in your workspace.",
            json!({"full_page":{"type":"boolean"},"pane":{"type":"string"}}), json!([])),
        ("browser_close", "Close your offscreen Chromium and remove its private profile.",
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
