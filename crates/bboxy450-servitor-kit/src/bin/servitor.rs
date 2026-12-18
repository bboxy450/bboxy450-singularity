// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! `servitor new NAME [KIT] [DIR]`, `servitor build DIR`, `servitor check FILE.wasm`, `servitor kits`.
#![allow(clippy::disallowed_methods, reason = "a command-line tool, not UI")]

use bboxy450_servitor_kit::{KITS, build, check, new};
use std::path::Path;

fn run(args: &[String]) -> Result<(), String> {
    let arg = |n: usize| args.get(n).map(String::as_str);
    match (arg(0), arg(1)) {
        (Some("kits"), _) => KITS.iter().for_each(|k| println!("{:8} {}", k.name, k.about)),
        (Some("new"), Some(name)) => {
            let dir = arg(3).unwrap_or(name);
            for file in new(Path::new(dir), name, arg(2).unwrap_or("game"))? {
                println!("{}", file.display());
            }
            println!("next: servitor build {dir}");
        }
        (Some("build"), Some(dir)) => {
            let wasm = build(Path::new(dir), None)?;
            let bytes = std::fs::read(&wasm).map_err(|e| format!("{}: {e}", wasm.display()))?;
            println!("{}", wasm.display());
            println!("{:#?}", check(&bytes)?);
        }
        (Some("check"), Some(file)) => {
            let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
            println!("{:#?}", check(&bytes)?);
        }
        _ => {
            return Err(
                "usage: servitor kits | new NAME [KIT] [DIR] | build DIR | check FILE.wasm".into(),
            );
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("servitor: {e}");
        std::process::exit(1);
    }
}
