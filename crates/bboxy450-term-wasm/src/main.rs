// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The WASM plugin runtime: hosts one contract plugin built for `wasm32-wasip1` as native
//! machine code. See README.md.
//!
//! ```text
//! bboxy450-term-wasm compile FILE.wasm DIR
//! bboxy450-term-wasm run [--native DIR] [--dir PATH]... FILE.wasm [ARGS]
//! ```
#![allow(clippy::disallowed_methods)] // A plugin process: no UI thread.

use bboxy450_term_wasm::{self as wasi, Sandbox};
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let done = match args.next().as_deref() {
        Some("compile") => match (args.next(), args.next()) {
            (Some(file), Some(dir)) => std::fs::read(&file)
                .map_err(|e| format!("{file}: {e}"))
                .and_then(|wasm| wasi::compile(&wasm, dir.as_ref()))
                .map(|native| {
                    println!("{}", native.display());
                    0
                }),
            _ => Err("usage: compile FILE.wasm DIR".into()),
        },
        Some("run") => {
            let mut sandbox = Sandbox::default();
            let mut file = None;
            while let Some(word) = args.next() {
                match word.as_str() {
                    "--native" => sandbox.native = args.next().map(PathBuf::from),
                    "--dir" => sandbox.dirs.extend(args.next().map(PathBuf::from)),
                    _ => {
                        file = Some(word);
                        break;
                    }
                }
            }
            // With no arguments the plugin is told what the host wants, as a native plugin
            // sees for itself: its shape when nothing will arrive on stdin, serving otherwise.
            let mut asked: Vec<String> = args.collect();
            if asked.is_empty() {
                asked.push(
                    if bbt_plugin_sdk::os::stdin_is_terminal_or_closed() {
                        "--shape"
                    } else {
                        "--serve"
                    }
                    .into(),
                );
            }
            match file {
                Some(file) => std::fs::read(&file)
                    .map_err(|e| e.to_string())
                    .and_then(|wasm| wasi::run(&wasm, &asked, &sandbox))
                    .map_err(|fault| format!("{file}: {fault}")),
                None => Err("usage: run [--native DIR] [--dir PATH]... FILE.wasm [ARGS]".into()),
            }
        }
        _ => Err("usage: compile FILE.wasm DIR | run [--native DIR] [--dir PATH]... FILE.wasm [ARGS]".into()),
    };
    std::process::exit(done.unwrap_or_else(|fault| {
        eprintln!("{fault}");
        70
    }));
}
