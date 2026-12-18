// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#![allow(
    clippy::disallowed_methods,
    reason = "headless storybook tool, not the app UI thread"
)]
use bboxybook::{Result, gallery, parity};
use std::{fs, path::PathBuf};
fn value(args: &[String], key: &str) -> Option<String> {
    args.iter()
        .position(|s| s == key)
        .and_then(|i| args.get(i + 1))
        .cloned()
}
fn main() {
    if let Err(error) = run() {
        eprintln!("bboxy450-book: {error}");
        std::process::exit(1);
    }
}
fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("gallery");
    if command == "toolkit" {
        let out = PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/toolkit".into()),
        );
        parity::replay_images(&out, &bboxybook::toolkit::cases())?;
        return Ok(());
    }
    if command == "documents" {
        let out = PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/documents".into()),
        );
        if args.iter().any(|a| a == "--repository") {
            let root = value(&args, "--root")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
            if let Some(paths) = value(&args, "--preview") {
                let paths: Vec<String> = paths.split(',').map(str::to_owned).collect();
                return bboxybook::documents::repository::preview(&root, &out, &paths, [1100, 900]);
            }
            if args.iter().any(|a| a == "--single-renderer") {
                return bboxybook::documents::repository::render_single_renderer(&root, &out);
            }
            return bboxybook::documents::repository::render(&root, &out);
        }
        if args.iter().any(|a| a == "--geometry-only") {
            let cases: Vec<gallery::Case> = serde_json::from_str(&fs::read_to_string(
                value(&args, "--manifest").ok_or("--manifest required")?,
            )?)?;
            fs::create_dir_all(&out)?;
            fs::write(
                out.join("layouts.json"),
                serde_json::to_vec_pretty(&bboxybook::documents::snapshots(&cases)?)?,
            )?;
            return Ok(());
        }
        return bboxybook::documents::render(&out);
    }
    if command == "settings" {
        let out = PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/settings".into()),
        );
        if args.iter().any(|a| a == "--geometry-only") {
            let cases: Vec<gallery::Case> = serde_json::from_str(&fs::read_to_string(
                value(&args, "--manifest").ok_or("--manifest required")?,
            )?)?;
            fs::create_dir_all(&out)?;
            fs::write(
                out.join("layouts.json"),
                serde_json::to_vec_pretty(&bboxybook::settings::snapshots(&cases)?)?,
            )?;
            return Ok(());
        }
        return bboxybook::settings::render(&out);
    }
    if command == "graphs" {
        let out = PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/graphs".into()),
        );
        if args.iter().any(|a| a == "--geometry-only") {
            let path = value(&args, "--manifest").ok_or("--geometry-only requires --manifest")?;
            let cases: Vec<gallery::Case> = serde_json::from_str(&fs::read_to_string(path)?)?;
            fs::create_dir_all(&out)?;
            fs::write(
                out.join("layouts.json"),
                serde_json::to_vec_pretty(&bboxybook::graphs::snapshots(&cases)?)?,
            )?;
            return Ok(());
        }
        return bboxybook::graphs::render(&out);
    }
    if command == "paths" {
        return bboxybook::paths::render(&PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/paths".into()),
        ));
    }
    if command == "streams" {
        return bboxybook::streams::render(&PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/streams".into()),
        ));
    }
    if command == "launchers" {
        let out = PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/launchers".into()),
        );
        if args.iter().any(|a| a == "--geometry-only") {
            let path = value(&args, "--manifest")
                .ok_or("--geometry-only requires a captured --manifest")?;
            let cases: Vec<gallery::Case> = serde_json::from_str(&fs::read_to_string(path)?)?;
            fs::create_dir_all(&out)?;
            fs::write(
                out.join("layouts.json"),
                serde_json::to_vec_pretty(&bboxybook::launchers::snapshots(&cases)?)?,
            )?;
            println!(
                "Launcher geometry only; no pixels rendered: {}",
                out.display()
            );
            return Ok(());
        }
        return bboxybook::launchers::render(&out);
    }
    if command == "title-bars" {
        return bboxybook::title_bars::render(&PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/title-bars".into()),
        ));
    }
    if command == "panes" {
        return bboxybook::panes::render(&PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/panes".into()),
        ));
    }
    if command == "swarms" {
        return bboxybook::swarms::render(&PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/swarms".into()),
        ));
    }
    if command == "tabs" {
        return bboxybook::tabs::render(&PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/tabs".into()),
        ));
    }
    if command == "seat-rows" {
        return bboxybook::seat_rows::render(&PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/seat-rows".into()),
        ));
    }
    if command == "overlays" {
        if args.iter().any(|s| s == "--native-only") {
            return bboxybook::overlays::render_native_gallery(&PathBuf::from(
                value(&args, "--out").unwrap_or_else(|| "target/bboxybook/overlays/gallery".into()),
            ));
        }
        return bboxybook::overlays::render(&PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/overlays".into()),
        ));
    }
    if command == "widgets" {
        return bboxybook::widgets::render(&PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/widgets".into()),
        ));
    }
    if command == "components" {
        return bboxybook::components::render(&PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/components".into()),
        ));
    }
    if command == "atoms" {
        return bboxybook::atoms::render(&PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/atoms".into()),
        ));
    }
    if command == "materials" {
        return bboxybook::materials::render(&PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/materials".into()),
        ));
    }
    if command == "styles" {
        return bboxybook::styles::render(&PathBuf::from(
            value(&args, "--out").unwrap_or_else(|| "target/bboxybook/style".into()),
        ));
    }
    if command == "manifest" {
        let cases = if args.iter().any(|arg| arg == "--legacy") {
            gallery::cases()
        } else {
            match std::env::var("BBOXYBOOK_GALLERY").ok().as_deref() {
                Some("providers") => provider_cases(),
                Some("startup") => bboxybook::startup::cases(),
                Some("toolkit") => bboxybook::toolkit::cases(),
                Some("close") => bboxybook::close::cases(),
                Some("paths") => bboxybook::paths::cases(),
                Some("graphs") => bboxybook::graphs::cases(),
                Some("settings") => bboxybook::settings::cases(),
                Some("perf") => bboxybook::perf::cases(),
                Some("documents") => bboxybook::documents::cases(),
                Some("masks") => bboxybook::components::mask_cases(),
                Some("flow") => bboxybook::components::cases(),
                Some("streams") => {
                    let mut cases = bboxybook::streams::cases();
                    cases.extend(bboxybook::streams::legacy_cases());
                    cases
                }
                None => gallery::parity_cases(),
                Some(_) => return Err("unknown BBOXYBOOK_GALLERY".into()),
            }
        };
        println!("{}", serde_json::to_string_pretty(&cases)?);
        return Ok(());
    }
    if command == "gallery" {
        return bboxybook::window::run(args.iter().any(|a| a == "--smoke"));
    }
    let mut cases = if let Some(path) = value(&args, "--manifest") {
        serde_json::from_str(&fs::read_to_string(path)?)?
    } else {
        gallery::cases()
    };
    if let Some(component) = value(&args, "--component") {
        cases.retain(|c| c.component == component);
    }
    if let Some(limit) = value(&args, "--limit") {
        cases.truncate(limit.parse()?);
    }
    if command == "replay-images" {
        let out = PathBuf::from(value(&args, "--out").ok_or("replay-images requires --out")?);
        let count = parity::replay_images(&out, &cases)?;
        fs::write(
            out.join("image-replay.json"),
            serde_json::to_vec_pretty(
                &serde_json::json!({"scope":"image-only renderer regression; not a parity acceptance run","cases":count,"geometry_replayed":false}),
            )?,
        )?;
        println!("replayed {count} images; geometry not requested");
        return Ok(());
    }
    match command{
        "render"=>{
            let explicit=value(&args,"--out");
            let out=PathBuf::from(explicit.clone().unwrap_or_else(||"target/bboxybook".into()));
            let report=out.join("parity");
            if explicit.is_none() {
                let shared=PathBuf::from("target/parity");
                if shared.join("cases.json").exists() {
                    let reference:Vec<gallery::Case>=serde_json::from_str(&fs::read_to_string(shared.join("cases.json"))?)?;
                    for case in &mut cases {if let Some(r)=reference.iter().find(|r|r.relative()==case.relative()){case.width=r.width;case.height=r.height;case.fixture=r.fixture.clone();}}
                    println!("Using existing target/parity web captures; scripts/parity.sh refreshes them.");
                    parity::render(&out,&cases)?;parity::compare_paths(&report,&cases,"../../parity/web","..")?;
                    if shared.join("capture.json").exists(){fs::copy(shared.join("capture.json"),report.join("capture.json"))?;}
                } else {
                    fs::create_dir_all(&report)?;
                    fs::write(report.join("requested.json"),serde_json::to_vec_pretty(&cases)?)?;
                    let status=std::process::Command::new("node").arg("crates/bboxybook/capture.mjs").arg(&report).arg(report.join("requested.json")).status()?;
                    if !status.success(){return Err("web capture failed; inspect capture.json".into());}
                    cases=serde_json::from_str(&fs::read_to_string(report.join("cases.json"))?)?;
                    parity::render(&out,&cases)?;parity::compare_paths(&report,&cases,"web","..")?;
                }
            } else { parity::render(&out,&cases)?; }
        },
        "compare"=>{
            let strict=args.iter().any(|arg|arg=="--strict-geometry");
            let legacy=args.iter().any(|arg|arg=="--legacy");
            if strict && legacy { return Err("--legacy and --strict-geometry are mutually exclusive".into()); }
            let out=PathBuf::from(value(&args,"--out").unwrap_or_else(||"target/parity".into()));
            let web=value(&args,"--web-root").unwrap_or_else(||"web".into());
            let native=value(&args,"--native-root").unwrap_or_else(||"native".into());
            if legacy { parity::compare_historical_paths(&out,&cases,&web,&native)?; }
            else { parity::compare_paths_with_gate(&out,&cases,&web,&native,strict)?; }
        },
        "sidebar"|"showcase"=>{let component=if command=="showcase"{format!("showcase-{}",value(&args,"--scene").unwrap_or_else(||"3".into()))}else{"sidebar".into()};cases.retain(|c|c.component==component);parity::render(&PathBuf::from("target/bboxybook"),&cases)?;},
        _=>return Err("usage: bboxy450-book [gallery | paths | streams | launchers | title-bars | panes | swarms | tabs | seat-rows | components | widgets | overlays | atoms | materials | styles | manifest | replay-images --manifest JSON --out DIR | render --all [--out DIR] [--manifest JSON] [--component ID] | compare --out DIR]".into()),
    }
    Ok(())
}

fn provider_cases() -> Vec<gallery::Case> {
    let mut cases: Vec<_> = bboxybook::launchers::cases()
        .into_iter()
        .filter(|case| matches!(case.state.as_str(), "SSH ▸ machines" | "Cloud ▸ regions"))
        .collect();
    cases.extend(bboxybook::settings::cases());
    cases.extend(
        bboxybook::seat_rows::cases()
            .into_iter()
            .filter(|case| case.state == "remote links"),
    );
    cases
}
