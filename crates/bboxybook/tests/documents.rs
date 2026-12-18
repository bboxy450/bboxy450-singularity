// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#![allow(
    clippy::disallowed_methods,
    reason = "test/fixture IO, not the UI thread"
)]
use bboxybook::{documents, parity::CasePolicy};
use serde_json::json;
// keeps: spec document-viewer.md §Build order 1
#[test]
#[ignore = "night: real Git/filesystem document corpus; default coverage uses in-memory sources"]
fn every_tracked_bboxy_markdown_lays_out_in_both_themes_without_unclipped_overflow() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let files = documents::repository::inputs(&root).unwrap();
    assert!(files.contains(&std::path::PathBuf::from(".bboxy/vision.md")));
    assert!(files.contains(&std::path::PathBuf::from(".bboxy/specs/architecture.md")));
    assert!(files.iter().any(|p| p.starts_with(".bboxy/tasks")));
    assert!(files.contains(&std::path::PathBuf::from(".bboxy/specs/delivery/outbox.den")));
    let reports = documents::repository::check(&root).unwrap();
    assert_eq!(reports.len(), files.len() * 2);
    assert!(reports.iter().all(|r| {
        r["overflows"] == 0
            && r["height"]
                .as_f64()
                .is_some_and(|h| h.is_finite() && h >= 0.)
    }));
}
// keeps: spec document-viewer.md §Markdown
#[test]
fn document_matrix_covers_all_types_and_both_modal_presentations_and_source() {
    let cases = documents::cases();
    assert_eq!(cases.len(), (documents::STATES.len() + 1) * 8);
    assert!(documents::STATES.contains(&"link · resolved"));
    assert!(documents::STATES.contains(&"link · missing"));
    assert!(documents::STATES.contains(&"provenance details"));
    assert!(documents::STATES.contains(&"provenance details expanded"));
    assert!(documents::legacy_cases().is_empty());
    assert_eq!(
        cases.iter().filter(|c| c.slug == "as-modal-source").count(),
        8
    );
    assert!(cases.iter().all(|c| {
        let p = CasePolicy::for_case(c).unwrap();
        p.text
            && !p.historical
            && p.changed_pixel_budget == 0.02
            && p.geometry_tolerance_px == Some(0.5)
    }));
}
// keeps: spec document-viewer.md §Markdown
#[test]
fn native_document_layout_consumes_public_records_not_css_or_child_geometry() {
    let mut case = documents::cases().remove(0);
    case.fixture = Some(
        json!({"layer":"documents","backdrop":{"crop":{"x":10,"y":20}},"frames":[{"view":{"document":{"type":"note","title":"Host record","path":"README.md","body":"A simple static paragraph."}},"host":{"x":4,"y":5,"w":1218,"h":0},"parts":[{"key":"view","rect":{"x":99999,"y":99999,"w":1,"h":1},"css":{"font":"900px fantasy"}}],"probes":[{"margin":"10000px"}]}]}),
    );
    let before = format!("{:?}", documents::layout_case(&case).unwrap());
    case.fixture.as_mut().unwrap()["frames"][0]["parts"] = json!([]);
    case.fixture.as_mut().unwrap()["frames"][0]["probes"] = json!([]);
    assert_eq!(
        before,
        format!("{:?}", documents::layout_case(&case).unwrap())
    );
    case.fixture.as_mut().unwrap()["frames"][0]["view"]["document"]["title"] =
        json!("Changed by the host");
    assert_ne!(
        before,
        format!("{:?}", documents::layout_case(&case).unwrap())
    );
}

// keeps: spec document-viewer.md §Mermaid, built ourselves
#[test]
fn document_mermaid_uses_the_real_engine_and_only_source_scroll_state_from_old_records() {
    let source = "flowchart LR\n A[alpha] --> B[beta]";
    let mut case = documents::cases().remove(0);
    case.fixture = Some(
        json!({"layer":"documents","backdrop":{"crop":{"x":0,"y":0}},"frames":[{"view":{"document":{"type":"note","title":"Native engine","path":"note.md","body":format!("```mermaid\n{source}\n```\n")},"diagrams":[{"source":source,"graph":{"type":"flow","nodes":[{"id":"fake","label":"not the source"}],"edges":[]}}]},"host":{"x":0,"y":0,"w":1218,"h":0},"parts":[]}]}),
    );
    let before = format!("{:?}", documents::layout_case(&case).unwrap());
    case.fixture.as_mut().unwrap()["frames"][0]["view"]["diagrams"][0]["graph"] =
        json!({"type":"flow","nodes":[]});
    assert_eq!(
        before,
        format!("{:?}", documents::layout_case(&case).unwrap())
    );
    case.fixture.as_mut().unwrap()["frames"][0]["view"]["diagrams"][0]["show_source"] = json!(true);
    assert_ne!(
        before,
        format!("{:?}", documents::layout_case(&case).unwrap())
    );
}

#[test]
fn partial_gallery_catalogue_distinguishes_unknown_slugs_from_missing_numbers() {
    let mut case = documents::cases().remove(0);
    case.fixture = Some(
        json!({"layer":"documents","backdrop":{"crop":{"x":0,"y":0}},"frames":[{
            "view":{"document":{"type":"note","title":"Partial catalogue","path":"note.md","body":"[[unlisted|friendly slug]] and [[#999]] and [[#7]]."}},
            "record_index":[{"n":7,"type":"note","title":"present","path":".bboxy/notes/present.md","slug":"present"}],
            "host":{"x":0,"y":0,"w":1218,"h":0},"parts":[]
        }]}),
    );
    fn labels(layout: &bbt_ui::components::Layout, text: &mut String) {
        if let bbt_ui::components::LayoutKind::Text { runs, .. } = &layout.kind {
            for run in runs {
                text.push_str(&run.text);
            }
        }
        for child in &layout.children {
            labels(child, text);
        }
    }
    let mut text = String::new();
    for layout in documents::layout_case(&case).unwrap() {
        labels(&layout, &mut text);
    }
    assert!(text.contains("friendly slug"));
    assert!(
        !text.contains("friendly slug · no record"),
        "a partial index is not an authoritative missing probe"
    );
    assert!(text.contains("#999 · no record"));
    assert!(text.contains("#7"));
}
