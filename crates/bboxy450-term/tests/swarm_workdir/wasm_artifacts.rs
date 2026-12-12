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

/// Find a point well inside the cartridge's solid test frame, in window coordinates.
fn frame_point(path: &Path, color: [u8; 3]) -> Option<[u32; 2]> {
    let mut reader = png::Decoder::new(std::io::BufReader::new(fs::File::open(path).ok()?))
        .read_info()
        .ok()?;
    let mut bytes = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut bytes).ok()?;
    let channels = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        _ => return None,
    };
    for (y, row) in bytes[..info.buffer_size()]
        .chunks_exact(info.width as usize * channels)
        .enumerate()
    {
        let mut run = 0;
        for (x, pixel) in row.chunks_exact(channels).enumerate() {
            if pixel[..3]
                .iter()
                .zip(color)
                .all(|(p, c)| p.abs_diff(c) <= 3)
            {
                run += 1;
            } else {
                run = 0;
            }
            if run >= 32 {
                return Some([x as u32 - 16, y as u32 + 2]);
            }
        }
    }
    None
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
    // The native launcher resolves the harness beside its executable before PATH.
    if f.binary.is_none() {
        fs::copy(BIN, f.root.join("bin/bboxy450-singularity")).unwrap();
    }
    let harness = PathBuf::from(std::env::var_os("BBOXY_HARNESS_TEST_BIN").unwrap());
    let response = f.root.join("inline-game.sse");
    let quote = |path: &Path| format!("'{}'", path.to_str().unwrap().replace('\'', "'\\''"));
    let shim = f.root.join("bin/bboxy450-harness");
    fs::write(
        &shim,
        format!(
            "#!/bin/sh\nexec {} \"$@\" --scripted {} --yolo\n",
            quote(&harness),
            quote(&response)
        ),
    )
    .unwrap();
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o700)).unwrap();
    f.start();
    let layout = || f.ctl(&["ui", "layout"]);
    let initial_frame = layout();
    let swarm = initial_frame["swarm"].as_str().unwrap();
    f.ctl(&[
        "ui",
        "swarm-workdir",
        swarm,
        f.root.join("repository").to_str().unwrap(),
    ]);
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

    let document = "# Document feed witness\n\nOne UTF-8 message π.\n\nAnother paragraph 日本語.\n";
    fs::write(f.root.join("feed-source.txt"), document).unwrap();
    fs::write(f.root.join("wasm-start"), "").unwrap();
    let stored = receipt("wasm-ready.json");
    let live = stored["one"]["id"].as_str().unwrap();
    let pinned = format!("{live}:1");
    // Native input is debug-only. A supplied release app still exercises storage,
    // revision tracking, document pixels, pane rendering and export below.
    let scripted_input = if f.binary.is_none() {
        true
    } else {
        let probe = f
            .command()
            .args([
                "ctl",
                "ui",
                "input",
                r#"{"kind":"cancel_composition"}"#,
                "--run-dir",
            ])
            .arg(f.root.join("run"))
            .output()
            .unwrap();
        let result: Value = serde_json::from_slice(&probe.stdout).unwrap();
        if !probe.status.success() {
            assert!(
                result["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("test_account_required"),
                "{result}"
            );
        }
        probe.status.success()
    };
    if scripted_input {
        let play_inline = |host: &str| {
            let idle = format!("wasm-inline-{host}-idle");
            capture(&idle, &[RED]);
            let [x, y] = frame_point(&f.root.join(format!("{idle}.png")), RED).unwrap();
            f.ctl(&[
                "ui",
                "input",
                &json!({"kind":"click","x":x,"y":y}).to_string(),
            ]);
            for (event, color) in [("press", BLUE), ("release", RED)] {
                f.ctl(&[
                    "ui",
                    "input",
                    &json!({"kind":"key","event":event,"logical":"Enter",
                "unmodified":"Enter","physical":"Enter"})
                    .to_string(),
                ]);
                capture(&format!("wasm-inline-{host}-{event}"), &[color]);
            }
            let idle_path = f.root.join(format!("{idle}.png"));
            let (_, initial) = paint_counts(&idle_path, &[RED]).unwrap();
            let click_control = |label: &str| {
                let regions = layout()["regions"].as_object().unwrap().clone();
                let prefix = format!("artifact-{label}:");
                let rect = regions
                    .iter()
                    .find(|(name, _)| name.starts_with(&prefix))
                    .unwrap()
                    .1;
                let x = (rect[0].as_f64().unwrap() + rect[2].as_f64().unwrap() / 2.).round() as u32;
                let y = (rect[1].as_f64().unwrap() + rect[3].as_f64().unwrap() / 2.).round() as u32;
                f.ctl(&[
                    "ui",
                    "input",
                    &json!({"kind":"click","x":x,"y":y}).to_string(),
                ]);
            };
            click_control("Zoom");
            let zoomed = f.root.join(format!("wasm-{host}-zoom.png"));
            wait(|| {
                f.ctl(&["seat", "capture", "window", zoomed.to_str().unwrap()]);
                let (_, count) = paint_counts(&zoomed, &[RED])?;
                (count[0] > initial[0] * 2).then_some(())
            });
            save(&zoomed);
            click_control("Restore");
            wait(|| {
                let restored = f.root.join(format!("wasm-{host}-restore.png"));
                f.ctl(&["seat", "capture", "window", restored.to_str().unwrap()]);
                let (_, count) = paint_counts(&restored, &[RED])?;
                (count == initial).then(|| save(&restored))
            });
            assert!(
                layout()["artifacts"]
                    .as_object()
                    .is_none_or(|panes| panes.is_empty())
            );
        };
        let tag = format!(
            "[Play](artifact:{})",
            stored["interactive"]["id"].as_str().unwrap()
        );
        let delta = json!({"choices":[{"index":0,"delta":{"content":tag},"finish_reason":"stop"}]});
        fs::write(&response, format!("data: {delta}\n\ndata: [DONE]\n\n")).unwrap();

        let seat = f.spawn("bboxy450-harness", swarm, None);
        super::rich_detach::rich(&f, &seat, 1);
        super::rich_detach::submit(&f, "Play the inline cartridge.");
        play_inline("reply");

        let row = super::rich_detach::row(&f, &seat);
        let session = row["record"]["harness_session_id"].as_str().unwrap();
        let journal = f.root.join(format!("home/.bboxy450-harness/sessions/{session}.jsonl"));
        let user_blocks = || -> Option<Vec<Value>> {
            let journal = fs::read_to_string(&journal).ok()?;
            Some(journal.lines().filter_map(|line| {
                let event: Value = serde_json::from_str(line).ok()?;
                (event["event"]["body"]["kind"] == "user_message")
                    .then(|| event["event"]["body"]["blocks"].clone())
            }).collect())
        };
        wait(|| (user_blocks()?.len() == 1).then_some(()));
        f.ctl(&["ui", "open", "docs", "notes/feed.md"]);
        wait(|| {
            let frame = layout();
            (frame["document_observation"]["source"]["path"] == "notes/feed.md").then_some(())
        });
        assert!(f.ctl(&["ui", "key", "enter"])["document"].is_null());
        wait(|| {
            let messages = user_blocks()?;
            assert!(messages.len() <= 2, "document was split into several messages: {messages:?}");
            (messages.len() == 2).then(|| {
                assert_eq!(messages[1], json!([{"type":"text","text":document}]));
            })
        });
        println!("document feed: exact multiline UTF-8 in one native UserTurn");
        f.ctl(&["seat", "focus", &terminal]);
        f.ctl(&["ui", "open", "docs", "notes/play-inline.md"]);
        play_inline("document");
    }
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
    if !scripted_input {
        return;
    }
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
