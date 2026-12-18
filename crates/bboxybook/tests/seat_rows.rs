// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use bboxybook::{gallery, seat_rows};
use std::collections::BTreeSet;
// keeps: spec renderer.md §4.5
#[test]
fn seat_row_matrix_covers_lab_states_and_explicit_nested_row_fixtures() {
    let cases = seat_rows::cases();
    // 29 seat-row states, swell.html's rows and two nested fixtures, x 8.
    assert_eq!(cases.len(), 256);
    assert_eq!(
        cases
            .iter()
            .map(|c| c.relative())
            .collect::<BTreeSet<_>>()
            .len(),
        256
    );
    assert_eq!(seat_rows::STATES.len(), 29);
    assert!(
        cases
            .iter()
            .any(|c| c.relative() == "swell/rows-cozy-dark.png")
    );
    for state in [
        "digest-pending",
        "remote-links",
        "unread-more",
        "subagents-12",
        "muted-held",
        "authority-forked",
        "listeners",
        "task-states",
        "artifacts",
    ] {
        assert!(
            cases
                .iter()
                .any(|c| c.relative() == format!("seat-row/{state}-cozy-dark.png"))
        );
    }
    let legacy = seat_rows::legacy_cases();
    assert_eq!(legacy.len(), 72);
    assert!(
        legacy
            .iter()
            .all(|c| c.fixture.as_ref().unwrap()["reference"] == "baseline")
    );
    assert!(gallery::cases().iter().any(|c| c.component == "seat_row"));
}

// keeps: spec renderer.md §4.5
#[test]
fn child_dom_rectangles_and_css_metrics_are_diagnostics_only() {
    use serde_json::json;
    let mut case = seat_rows::cases().remove(0);
    case.fixture = Some(
        json!({"layer":"seat-row","backdrop":{"crop":{"x":17.,"y":25.}},"groups":[{"host":{"x":14.,"y":14.,"w":300.},"gap":4.,"row_height":24.,"rows":[{"kind":"seatRow","args":[{"key":"row1","name":"Nyx Copperwing","harness":"codex","state":"active","role":"executor","title":"parity"},{"shortcut":"⌘2"}],"rect":{"x":14.,"y":14.,"w":300.,"h":24.},"parts":[{"key":"name","rect":{"x":43.,"y":17.25,"w":100.,"h":17.5},"css":{"font":"600 12.5px system-ui"}}]}]}]}),
    );
    let original = format!("{:?}", seat_rows::layout_case(&case).unwrap());
    let f = case.fixture.as_mut().unwrap();
    f["groups"][0]["rows"][0]["rect"] = json!({"x":9999,"y":-777,"w":1,"h":5000});
    f["groups"][0]["rows"][0]["parts"][0]["rect"] = json!({"x":-999,"y":8888,"w":3000,"h":1});
    f["groups"][0]["rows"][0]["parts"][0]["css"]["font"] = json!("900 85px fantasy");
    assert_eq!(
        original,
        format!("{:?}", seat_rows::layout_case(&case).unwrap())
    );
}
