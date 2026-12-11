// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

//! Unattended native app witness for WASM artifact storage, images and export.
use super::rich_detach::wait;
use super::*;
use serde_json::json;

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];

fn paint_counts(path: &Path, colors: &[[u8; 3]]) -> Option<([u32; 2], Vec<usize>)> {
    let file = fs::File::open(path).ok()?;
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    let channels = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        _ => return None,
    };
    let mut counts = vec![0; colors.len()];
    for pixel in pixels[..info.buffer_size()].chunks_exact(channels) {
        for (count, color) in counts.iter_mut().zip(colors) {
            if pixel[..3]
                .iter()
                .zip(color)
                .all(|(actual, expected)| actual.abs_diff(*expected) <= 3)
            {
                *count += 1;
            }
        }
    }
    Some(([info.width, info.height], counts))
}

#[test]
#[ignore = "real offscreen App and GPU; make test-wasm-artifacts"]
fn wasm_artifacts_paint_documents_canvases_and_exports() {
    let mut f = Fixture::with_directory(
        tempfile::Builder::new()
            .prefix("wasm-app-")
            .tempdir_in("/tmp")
            .unwrap(),
    );
    f.binary = std::env::var_os("BBOXY_WASM_TEST_BIN").map(PathBuf::from);
    let shim = f.root.join("bin/claude");
    fs::write(&shim, include_str!("wasm_artifacts.py")).unwrap();
    fs::set_permissions(shim, fs::Permissions::from_mode(0o700)).unwrap();
    fs::create_dir_all(f.root.join("repository/.bboxy/notes")).unwrap();
    f.start();
    let layout = || f.ctl(&["ui", "layout"]);
    let initial_frame = layout();
    let swarm = initial_frame["swarm"].as_str().unwrap();
    let terminal = f.spawn("claude", swarm, Some(&f.root.join("repository")));
    let evidence = std::env::var_os("BBOXY_WASM_TEST_EVIDENCE").map(PathBuf::from);
    if let Some(dir) = &evidence {
        fs::create_dir_all(dir).unwrap();
    }
    let save = |path: &Path| {
        if let Some(dir) = &evidence {
            fs::copy(path, dir.join(path.file_name().unwrap())).unwrap();
        }
    };
    let receipt = |name: &str| -> Value {
        let path = f.root.join(name);
        wait(|| {
            if let Ok(err) = fs::read_to_string(f.root.join("wasm-error.json")) {
                panic!("native MCP fixture failed: {err}\n{}", f.log());
            }
            let bytes = fs::read(&path).ok()?;
            let value = serde_json::from_slice(&bytes).ok()?;
            save(&path);
            Some(value)
        })
    };
    let capture = |name: &str, colors: &[[u8; 3]]| {
        let path = f.root.join(format!("{name}.png"));
        wait(|| {
            f.ctl(&["seat", "capture", "window", path.to_str().unwrap()]);
            let (size, counts) = paint_counts(&path, colors)?;
            if !counts.iter().all(|count| *count > 250) {
                return None;
            }
            save(&path);
            println!("{name}: {size:?} with {counts:?} matching pixels");
            Some(())
        });
    };
    let canvas = |verb: &str, arguments: &Value| {
        f.ctl(&["canvas", verb, &arguments.to_string(), "--swarm", swarm])
    };

    fs::write(f.root.join("wasm-start"), "").unwrap();
    let stored = receipt("wasm-ready.json");
    let live = stored["one"]["id"].as_str().unwrap();
    let pinned = format!("{live}:1");
    f.ctl(&["ui", "open", "docs", "notes/wasm-stills.md"]);
    capture("wasm-document-original", &[RED]);

    let opened = f.ctl(&["ui", "open", "artifact", live, "right"]);
    let pane = opened["focused"].as_str().expect("live split").to_owned();
    let tab = opened["tab"].clone();
    assert_eq!(opened["artifacts"][&pane]["revision"], 1);
    let terminal_rect = &opened["panes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["seat"].as_str() == Some(terminal.as_str()))
        .expect("terminal remains visible in the split")["rect"];
    let artifact_rect = &opened["artifacts"][&pane]["rect"];
    let terminal_right = terminal_rect[0].as_f64().unwrap() + terminal_rect[2].as_f64().unwrap();
    assert!(artifact_rect[0].as_f64().unwrap() >= terminal_right - 1.0);
    capture("wasm-live-split-original", &[RED]);

    let pinned_opened = f.ctl(&["ui", "open", "artifact", &pinned, "down"]);
    let pinned_pane = pinned_opened["focused"]
        .as_str()
        .expect("pinned split")
        .to_owned();
    assert_ne!(pinned_pane, pane);
    assert_eq!(pinned_opened["tab"], tab);
    assert_eq!(pinned_opened["artifacts"][&pinned_pane]["pinned"], true);
    assert_eq!(pinned_opened["artifacts"][&pinned_pane]["revision"], 1);
    let live_rect = pinned_opened["artifacts"][&pane]["rect"].clone();

    fs::write(f.root.join("wasm-update"), "").unwrap();
    let updated = receipt("wasm-updated.json");
    assert_eq!(updated["id"], live);
    assert_eq!(updated["revision"], 2);
    wait(|| {
        let shown = layout();
        (shown["tab"] == tab
            && shown["focused"] == pinned_pane
            && shown["artifacts"][&pane]["revision"] == 2
            && shown["artifacts"][&pinned_pane]["revision"] == 1
            && shown["artifacts"][&pane]["rect"] == live_rect)
            .then_some(())
    });
    capture("wasm-live-and-pinned-splits", &[RED, BLUE]);

    let opened_tab = f.ctl(&["ui", "open", "artifact", live, "tab"]);
    assert_ne!(opened_tab["tab"], tab);
    let open_tab_pane = opened_tab["focused"].as_str().expect("artifact tab");
    assert_eq!(opened_tab["artifacts"][open_tab_pane]["revision"], 2);
    capture("wasm-artifact-tab", &[BLUE]);

    f.ctl(&["ui", "open", "docs", "notes/wasm-stills.md"]);
    capture("wasm-document-live-and-pinned", &[RED, BLUE]);
    f.ctl(&["ui", "open", "docs", &format!("artifact:{pinned}")]);
    capture("wasm-artifact-preview", &[RED]);

    f.ctl(&["ui", "open", "docs", "notes/wasm-failures.md"]);
    // Both builds must paint healthy siblings after the three failed images.
    capture("wasm-document-failures", &[RED, BLUE]);
    // Exact document text is a private debug-only observation. The installed
    // release keeps that diagnostic closed even in a headless test account.
    if f.binary.is_none() || !layout()["document_observation"].is_null() {
        wait(|| {
            let frame = layout();
            let observed = &frame["document_observation"];
            let texts = observed["texts"].as_array()?;
            let fallback = texts
                .iter()
                .filter_map(|span| span["text"].as_str())
                .collect::<Vec<_>>()
                .join(" ");
            (observed["source"]["path"] == "notes/wasm-failures.md"
                && observed["frame_seq"] == frame["frame_seq"]
                && fallback.matches("[image:").count() == 3
                && stored["failed"]
                    .as_array()?
                    .iter()
                    .all(|artifact| fallback.contains(artifact["id"].as_str().unwrap())))
            .then_some(())
        });
    }
    f.ctl(&["ui", "key", "esc"]);

    let drawing = canvas("open", &json!({"title":"Private WASM images"}));
    let id = &drawing["id"];
    let placement = |key: &str, target: &str, x: u32, y: u32| {
        json!({"op":"add","element":{"id":key,"tags":[],"kind":null,
            "content":{"type":"image","bounds":{"origin":[x,y],"size":[180,90]},
            "artifact":target}}})
    };
    let failures = stored["failed"].as_array().unwrap();
    let mut placements = vec![
        placement("live", live, 0, 0),
        placement("pin", &pinned, 200, 0),
    ];
    for (index, failure) in failures.iter().enumerate() {
        placements.push(placement(
            ["trap", "loop", "oversized"][index],
            failure["id"].as_str().unwrap(),
            u32::try_from(index).unwrap() * 200,
            125,
        ));
    }
    canvas("draw", &json!({"id":id,"ops":placements}));
    capture("wasm-canvas-live-and-pinned", &[RED, BLUE]);

    fs::write(f.root.join("wasm-export.tmp"), json!({"id":id}).to_string()).unwrap();
    fs::rename(
        f.root.join("wasm-export.tmp"),
        f.root.join("wasm-export.json"),
    )
    .unwrap();
    let exported = receipt("wasm-exported.json");
    let png = f.root.join("wasm-export.png");
    let ([width, height], counts) = paint_counts(&png, &[RED, BLUE]).expect("canvas PNG");
    assert_eq!(exported["width"], width);
    assert_eq!(exported["height"], height);
    assert!(
        counts.iter().all(|count| *count > 250),
        "PNG colors: {counts:?}"
    );
    save(&png);
    println!("canvas_read PNG: {width}x{height} with {counts:?} matching pixels");

    let before = f.ctl(&["ui", "open", "artifact", live, "tab"]);
    let active = before["focused"].as_str().unwrap();
    let address = &before["artifacts"][active];
    assert_eq!(address["revision"], 2);
    capture("wasm-before-return", &[BLUE]);
    for (checkpoint, valid) in [("return", true), ("trap", false)] {
        fs::write(f.root.join(format!("wasm-register-{checkpoint}")), "").unwrap();
        let registered = receipt(&format!("wasm-registered-{checkpoint}.json"));
        if valid {
            assert_eq!(registered["digest"], stored["one"]["digest"]);
        }
        wait(|| {
            let shown = layout();
            let artifact = &shown["artifacts"][active];
            (shown["tab"] == before["tab"]
                && shown["focused"] == active
                && artifact["rect"] == address["rect"]
                && artifact["revision"] == 3
                && if valid {
                    artifact["error"].is_null()
                } else {
                    artifact["error"].as_str().is_some_and(|s| !s.is_empty())
                })
            .then_some(())
        });
        capture(&format!("wasm-after-{checkpoint}"), &[RED]);
    }

    let interactive = stored["interactive"]["id"].as_str().unwrap();
    let opened = f.ctl(&["ui", "open", "artifact", interactive, "tab"]);
    assert_eq!(
        opened["artifacts"][opened["focused"].as_str().unwrap()]["revision"],
        1
    );
    capture("wasm-native-idle", &[RED]);
    for (event, label, color) in [
        ("press", "wasm-native-key-press", BLUE),
        ("release", "wasm-native-key-release", RED),
    ] {
        let key = json!({
            "kind": "key", "event": event, "logical": "Enter",
            "unmodified": "Enter", "physical": "Enter"
        });
        f.ctl(&["ui", "input", &key.to_string()]);
        capture(label, &[color]);
    }
}
