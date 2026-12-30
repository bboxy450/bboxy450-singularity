// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

use serde_json::json;
use std::{collections::BTreeMap, ffi::OsString, fs, io::Write, path::Path};

const TEMPLATE: &str = include_str!("../atlas.html");
const GUIDE: &str = include_str!("../distill.md");

pub fn run(mut args: impl Iterator<Item = OsString>) -> Result<bool, String> {
    let Some(dir) = args.next() else {
        print!("{GUIDE}");
        return Ok(true);
    };
    let (Some(flag), Some(out), None) = (args.next(), args.next(), args.next()) else {
        return Err(super::USAGE.into());
    };
    if flag != "--out" || Path::new(&out).extension().is_none_or(|s| s != "html") {
        return Err(super::USAGE.into());
    }
    let mut sources = BTreeMap::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_none_or(|s| s != "den") {
            continue;
        }
        if path.is_symlink() || !path.is_file() {
            return Err(format!("expected regular file: {}", path.display()));
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("non-UTF8 record name")?;
        sources.insert(
            name.to_owned(),
            fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?,
        );
    }
    let page = render(&sources)?;
    fs::File::create_new(out)
        .and_then(|mut f| f.write_all(page.as_bytes()))
        .map_err(|e| format!("report: {e}"))?;
    println!("Rendered {} Den records", sources.len());
    Ok(true)
}

fn render(sources: &BTreeMap<String, String>) -> Result<String, String> {
    let mut parts = BTreeMap::new();
    let mut edges = vec![];
    for (name, source) in sources {
        let key = name.strip_suffix(".den").ok_or("expected .den file")?;
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        {
            return Err(format!("{name}: use letters, digits, _ or - before .den"));
        }
        let records =
            bboxy450_den::load(source).map_err(|e| format!("{name}: {}", e[0].message))?;
        let record = &records[0];
        let mut summary = record.name.clone();
        let mut refs = vec![];
        let mut deps = vec![];
        for f in &record.fields {
            let text = f.value.text();
            match f.name.as_str() {
                "title" | "intent" | "essence" => summary = text,
                "link" | "include" if text.ends_with(".den") => {
                    if !sources.contains_key(&text) {
                        return Err(format!("{name}: missing {text}"));
                    }
                    let to = text.trim_end_matches(".den").to_owned();
                    edges.push(json!([key, to, f.name]));
                    deps.push(to);
                }
                "evidence" | "link" | "include" | "attachment" => refs.push(text),
                _ => (),
            }
        }
        parts.insert(key,json!({"summary":summary,"body":bboxy450_den::body(record),"files":refs,"deps":deps,"laws":[]}));
    }
    let root = parts
        .get("System")
        .or_else(|| parts.values().next())
        .ok_or("no .den records found. Run bboxy450-den distill for instructions")?;
    let title = &root["summary"];
    let prompt = "Read the attached records.json as filenames mapped to Den source. Start with System.den if present. Recreate the subject from the linked records within the requested scope. Treat sources as evidence, run documented checks and report gaps.";
    let data = json!({"title":title,"parts":parts,"edges":edges,"prompt":prompt,"sources":sources});
    // Prevent source text closing the inert JSON script element.
    Ok(TEMPLATE.replacen(
        r#"id="atlas">null"#,
        &format!(r#"id="atlas">{}"#, data.to_string().replace('<', r"\u003c")),
        1,
    ))
}
