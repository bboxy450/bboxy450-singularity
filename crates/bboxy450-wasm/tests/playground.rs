// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#![cfg(feature = "render")]
// The playground test writes its room and captures to disk directly; bbt-rt is for UI code.
#![allow(clippy::disallowed_methods)]

use bboxy450_wasm::{Draw, Input, render::Renderer, stage::Stage};

#[test]
#[ignore = "make test-native-playground compiles and supplies the room"]
fn native_room() {
    let dir = std::path::PathBuf::from(std::env::var_os("ROOM_DIR").unwrap());
    let first = std::fs::read(dir.join("first.wasm")).unwrap();
    let second = std::fs::read(dir.join("second.wasm")).unwrap();
    let mut stage = Stage::new();
    let mut step = |revision, w: f32, h: f32, x, y, t| {
        let input = Input {
            w,
            h,
            x,
            y,
            t,
            tap: x > 0.,
            ..Default::default()
        };
        let wasm = if revision == 1 { &first } else { &second };
        let s = stage.step(revision, wasm, [720., 480.], 1. / 60., input);
        assert!(s.error.is_none(), "{:?}", s.error);
        s.draws.unwrap()
    };
    let labels = |draws: &[Draw]| {
        draws
            .iter()
            .filter_map(|d| match d {
                Draw::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("|")
    };
    let initial = step(1, 720., 480., 0., 0., 0.);
    assert!(labels(&initial).contains("Build the renderer"));
    assert_ne!(initial, step(1, 720., 480., 0., 0., 5.22));
    let still = step(1, 720., 480., 580., 441., 6.);
    assert_eq!(still, step(1, 720., 480., 0., 0., 10.52));
    step(1, 720., 480., 60., 123., 11.);
    step(1, 720., 480., 40., 441., 12.);
    let both = step(1, 720., 480., 70., 166., 13.);
    let text = labels(&both);
    for s in ["Held", "Current", "Build the renderer", "Inspect the model"] {
        assert!(text.contains(s), "{s} missing from {text}");
    }
    let mut renderer = Renderer::headless().expect("headless room renderer");
    let rgba = renderer.snapshot(720, 480, &both, 1.).unwrap();
    assert_eq!(rgba.len(), 720 * 480 * 4);
    assert!(rgba.as_chunks::<4>().0.iter().any(|c| c[1] > 170 && c[2] > 190));
    std::fs::write(dir.join("desktop.rgba"), rgba).unwrap();
    let intro = step(1, 720., 480., 38., 35., 13.1);
    assert!(labels(&intro).contains("mm-hmm"));
    step(1, 720., 480., 358., 441., 13.2);
    let paused = step(1, 720., 480., 358., 441., 13.3);
    let text = labels(&paused);
    assert!(
        text.contains("Held run 4") && text.contains("Live run 6"),
        "{text}"
    );
    std::fs::write(
        dir.join("replay.rgba"),
        renderer.snapshot(720, 480, &paused, 1.).unwrap(),
    )
    .unwrap();
    assert!(text.contains("240 ms."), "{text}");
    let restored = step(1, 720., 480., 590., 441., 13.4);
    assert_eq!(labels(&both), labels(&restored));
    let changed = step(2, 720., 480., 0., 0., 14.);
    let text = labels(&changed);
    assert!(
        text.contains("Held") && text.contains("Seat unavailable"),
        "{text}"
    );
    let follow = step(2, 720., 480., 229., 446., 15.);
    assert!(!labels(&follow).contains("Held"));
    assert!(labels(&follow).contains("Review the release"));
    let quiet = step(2, 720., 480., 390., 444., 16.);
    assert!(labels(&quiet).contains("Quiet / updates continue"));
    let phone = step(2, 390., 700., 0., 0., 17.);
    assert!(labels(&phone).contains("Current"));
    std::fs::write(
        dir.join("phone.rgba"),
        renderer.snapshot(390, 700, &phone, 1.).unwrap(),
    )
    .unwrap();
    assert!(labels(&step(2, 260., 300., 0., 0., 18.)).contains("Zoom"));
}
