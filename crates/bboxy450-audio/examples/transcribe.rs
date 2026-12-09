// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! `transcribe <models dir> <speech.wav>`: print what was said.
use bboxy450_audio::{Transcriber, WhisperCpp};
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, models, wav] = args.as_slice() else {
        eprintln!("usage: transcribe <models dir> <speech.wav>");
        std::process::exit(2);
    };
    let Some(whisper) = WhisperCpp::find(Path::new(models)) else {
        eprintln!("whisper-cli or a ggml-*.bin model was not found");
        std::process::exit(1);
    };
    match whisper.transcribe(Path::new(wav)) {
        Ok(said) => println!("{}", said.text),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
