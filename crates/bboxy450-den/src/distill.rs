// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

use bboxy450_den::Value;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    io::Write,
    path::Path,
};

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
    let mut titles: BTreeMap<String, BTreeSet<_>> = BTreeMap::new();
    let mut prose = vec![];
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
        let mut relations = vec![];
        for f in &record.fields {
            if f.name == "title" {
                titles.entry(f.value.text()).or_default().insert(name);
            }
            match f.name.as_str() {
                "title" | "intent" | "essence" => summary = f.value.text(),
                "body" => {
                    let start = f.line as usize;
                    let (text, block) = match &f.value {
                        Value::Text(text) => (text, false),
                        Value::Block(text) => (text, true),
                        _ => continue,
                    };
                    // Block parsing drops a blank opening line. Escaped newlines stay on one line.
                    let blank = block
                        && source
                            .lines()
                            .nth(start - 1)
                            .and_then(|s| s.split_once("\"\"\""))
                            .is_some_and(|(_, tail)| tail.trim().is_empty());
                    for (i, row) in text.lines().enumerate().filter(|(_, s)| s.contains("[[")) {
                        let line = if block {
                            start + usize::from(blank) + i
                        } else {
                            start
                        };
                        prose.push((name, line, row.to_owned()));
                    }
                }
                "link" | "include" => {
                    let items = match &f.value {
                        Value::List(items) => items.as_slice(),
                        value => std::slice::from_ref(value),
                    };
                    for item in items {
                        let request = item.text();
                        let mode = match (f.name.as_str(), item) {
                            ("include", Value::Tagged { tag, .. }) if tag == "den" => "den",
                            ("include", Value::Tagged { tag, .. }) if tag == "infer" => {
                                refs.push(request);
                                continue;
                            }
                            ("include", _) => "data",
                            _ => "link",
                        };
                        let Some(to) = request
                            .strip_suffix(".den")
                            .filter(|_| !request.contains("://"))
                        else {
                            refs.push(request);
                            continue;
                        };
                        if !sources.contains_key(&request) {
                            return Err(format!("{name}:{}: missing {request}", f.line));
                        }
                        edges.push(json!([key, to, f.name]));
                        deps.push(to.to_owned());
                        relations.push(json!({
                            "from": name, "line": f.line, "mode": mode,
                            "request": request, "to": request
                        }));
                    }
                }
                "evidence" | "attachment" => refs.push(f.value.text()),
                _ => (),
            }
        }
        parts.insert(
            key,
            json!({
                "summary":summary,"body":bboxy450_den::body(record),"files":refs,
                "deps":deps,"relations":relations,"laws":[]
            }),
        );
    }
    // Prose citations are author feedback only. Never turn them into graph edges.
    let (mut missing, mut ambiguous) = (0usize, 0usize);
    for (name, line, row) in prose {
        for token in row.split("[[").skip(1) {
            let Some((alias, _)) = token.split_once("]]") else {
                continue;
            };
            let alias = alias.trim();
            if alias.is_empty() || sources.contains_key(alias) || parts.contains_key(alias) {
                continue;
            }
            let reason = match titles.get(alias) {
                Some(ids) if ids.len() == 1 => continue,
                Some(_) => {
                    ambiguous += 1;
                    "ambiguous"
                }
                None => {
                    missing += 1;
                    "missing"
                }
            };
            if missing + ambiguous <= 10 {
                eprintln!("{name}:{line}: {reason} body reference");
            }
        }
    }
    if missing + ambiguous > 0 {
        eprintln!("Body references: {missing} missing, {ambiguous} ambiguous");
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
