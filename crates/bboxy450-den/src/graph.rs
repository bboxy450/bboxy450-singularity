// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Compile a closed snapshot. Only the caller knows how to read storage or infer a locator.
use crate::{Value, quote};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn target<'a>(
    record: &str,
    field: &str,
    value: &'a Value,
) -> Option<(&'static str, &'a str)> {
    let (kind, text) = match (field, value) {
        ("servitor", Value::Text(v)) if record == "manifest" => ("servitor", v),
        ("ward", Value::Text(v)) if record == "manifest" => ("ward", v),
        ("attachment", Value::Text(v))
            if v.split('/').all(|part| !matches!(part, "" | "." | ".."))
                && !v.contains(['\\', ':', '\0']) =>
        {
            ("attachment", v)
        }
        ("link", Value::Text(v)) => ("link", v),
        ("include", Value::Text(v)) => ("data", v),
        ("include", Value::Tagged { tag, value }) if tag == "den" => ("den", value),
        ("include", Value::Tagged { tag, value }) if tag == "infer" => ("infer", value),
        _ => return None,
    };
    (!text.trim().is_empty()).then_some((kind, text))
}

/// Resolve each input once per compilation. Only explicit Den edges parse source.
/// Inference chooses a locator, never grants permission to read one.
pub fn compile(
    root: &str,
    mut read: impl FnMut(&str) -> Result<String, String>,
    infer: impl FnMut(&str) -> Result<String, String>,
) -> Result<String, String> {
    compile_with(root, |id, _| read(id), infer)
}

/// Like compile, with the reader told whether to supply Den source or inert text.
pub fn compile_with(
    root: &str,
    read: impl FnMut(&str, bool) -> Result<String, String>,
    infer: impl FnMut(&str) -> Result<String, String>,
) -> Result<String, String> {
    compile_bundle(root, read, infer, |_| {
        Err("attachment reader required".into())
    })
}

/// Attachment names are relative to the bundle root. Hosts supply opaque bytes.
pub fn compile_bundle(
    root: &str,
    mut read: impl FnMut(&str, bool) -> Result<String, String>,
    mut infer: impl FnMut(&str) -> Result<String, String>,
    mut asset: impl FnMut(&str) -> Result<Vec<u8>, String>,
) -> Result<String, String> {
    let mut graph = Graph::default();
    graph.visit(root, true, &mut read, &mut infer, &mut asset)?;
    Ok(format!(
        r#"{{"root":{},"nodes":[{}],"edges":[{}]}}"#,
        quote(root),
        graph.nodes.join(","),
        graph.edges.join(",")
    ))
}

#[derive(Default)]
struct Graph {
    visiting: BTreeSet<String>,
    done: BTreeMap<String, &'static str>,
    selections: BTreeMap<String, String>,
    nodes: Vec<String>,
    edges: Vec<String>,
}

impl Graph {
    fn visit(
        &mut self,
        id: &str,
        den: bool,
        read: &mut dyn FnMut(&str, bool) -> Result<String, String>,
        infer: &mut dyn FnMut(&str) -> Result<String, String>,
        asset: &mut dyn FnMut(&str) -> Result<Vec<u8>, String>,
    ) -> Result<(), String> {
        if let Some(previous) = self.done.get(id) {
            return if *previous != "attachment" && (*previous != "data") == den {
                Ok(())
            } else {
                Err(format!("{id}: conflicting data and Den includes"))
            };
        }
        if self.visiting.len() >= 64 || self.done.len() + self.visiting.len() >= 1024 {
            return Err("graph exceeds 64 levels or 1024 inputs".into());
        }
        if !self.visiting.insert(id.to_owned()) {
            return Err(format!("include cycle at {id}"));
        }
        let text = read(id, den).map_err(|e| format!("{id}: {e}"))?;
        let digest = Sha256::digest(text.as_bytes());
        let kind;
        let mut payload;
        if !den {
            kind = "data";
            payload = format!(r#","text":{}"#, quote(&text));
        } else if crate::record::is_record(&text) {
            let diagnostic = |ds: Vec<crate::Diagnostic>| {
                format!("{id}:{}: {} {}", ds[0].line, ds[0].code, ds[0].message)
            };
            let record = crate::record::parse(&text).map_err(diagnostic)?.record;
            let steps = crate::record::validate(&record).map_err(diagnostic)?;
            kind = record.kind;
            // Adapted from bboxy450-den, https://github.com/bboxy450/bboxy450-den/blob/main/src/graph.rs
            let field = |name: &str| {
                record
                    .fields
                    .iter()
                    .find(|field| field.name == name)
                    .map(|field| field.value.text())
                    .filter(|text| !text.trim().is_empty())
            };
            let title = field("title");
            let title = title.as_deref().unwrap_or(&record.name);
            payload = format!(
                r#","name":{},"title":{},"purpose":{},"source":{}"#,
                quote(&record.name),
                quote(title),
                quote(field("intent").as_deref().unwrap_or(title)),
                quote(&text)
            );
            if kind == "grimoire" {
                let ports =
                    |items: &[&str]| items.iter().map(|s| quote(s)).collect::<Vec<_>>().join(",");
                let json = steps
                    .iter()
                    .map(|step| {
                        format!(
                            r#"{{"name":{},"run":{},"needs":[{}],"gives":[{}],"check":{}}}"#,
                            quote(step.name),
                            quote(step.run),
                            ports(&step.needs),
                            ports(&step.gives),
                            quote(step.check)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                payload.push_str(&format!(r#","steps":[{json}]"#));
            }
            for field in &record.fields {
                for item in field.value.items() {
                    let Some((mode, request)) = target(record.kind, &field.name, item) else {
                        continue;
                    };
                    let to = if mode == "infer" {
                        if !self.selections.contains_key(request) {
                            let selected =
                                infer(request).map_err(|e| format!("{id}:{}: {e}", field.line))?;
                            if selected.trim().is_empty() {
                                return Err(format!("empty selection for {request}"));
                            }
                            self.selections.insert(request.into(), selected);
                        }
                        self.selections[request].clone()
                    } else {
                        request.to_owned()
                    };
                    self.edges.push(format!(
                        r#"{{"from":{},"line":{},"mode":"{}","request":{},"to":{}}}"#,
                        quote(id),
                        field.line,
                        mode,
                        quote(request),
                        quote(&to)
                    ));
                    if mode == "attachment" {
                        if self.done.get(&to) == Some(&"attachment") {
                            continue;
                        }
                        if self.done.contains_key(&to) || self.visiting.contains(&to) {
                            return Err(format!("{to}: conflicting attachment and input"));
                        }
                        if self.done.len() + self.visiting.len() >= 1024 {
                            return Err("graph exceeds 1024 inputs".into());
                        }
                        let bytes =
                            asset(&to).map_err(|e| format!("{id}:{}: {to}: {e}", field.line))?;
                        self.nodes.push(format!(
                            r#"{{"id":{},"kind":"attachment","bytes":{},"sha256":"{:x}"}}"#,
                            quote(&to),
                            bytes.len(),
                            Sha256::digest(&bytes)
                        ));
                        self.done.insert(to, "attachment");
                    } else if mode != "link" {
                        self.visit(
                            &to,
                            matches!(mode, "den" | "servitor" | "ward"),
                            read,
                            infer,
                            asset,
                        )?;
                        let expected = match mode {
                            "servitor" => "agent",
                            "ward" => "machine",
                            _ => continue,
                        };
                        if self.done[&to] != expected {
                            return Err(format!(
                                "{id}:{}: {mode} requires {expected}, got {} at {to}",
                                field.line, self.done[&to]
                            ));
                        }
                    }
                }
            }
        } else {
            kind = "machine";
            let next = crate::next(&text, "").map_err(|r| format!("{id}: {}", r.to_text()))?;
            payload = format!(r#","next":{next}"#);
        }
        self.nodes.push(format!(
            r#"{{"id":{},"kind":"{}","sha256":"{:x}"{}}}"#,
            quote(id),
            kind,
            digest,
            payload
        ));
        self.visiting.remove(id);
        self.done.insert(id.to_owned(), kind);
        Ok(())
    }
}

// Adapted from bboxy450-den, https://github.com/bboxy450/bboxy450-den/blob/main/src/graph.rs
#[test]
fn record_purpose_survives_renames_without_following_links() {
    for (fields, title, purpose) in [
        (r#"title " " "#, "Repair", "Repair"),
        ("", "Repair", "Repair"),
        (r#"title "Fix pumps""#, "Fix pumps", "Fix pumps"),
        (r#"intent "Unknown""#, "Repair", "Unknown"),
        (
            "title \"Service\"\n intent \"Restore flow. Check seals.\"",
            "Service",
            "Restore flow. Check seals.",
        ),
    ] {
        let source = format!(
            "module recipes.Repair\nrecipe Repair {{\n {fields}\n link \"owner\"\n link \"tools\"\n}}\n"
        );
        for id in ["old.den", "moved/new.den"] {
            let graph = compile(
                id,
                |request| {
                    assert_eq!(request, id);
                    Ok(source.clone())
                },
                |_| unreachable!(),
            )
            .unwrap();
            let graph: serde_json::Value = serde_json::from_str(&graph).unwrap();
            let node = &graph["nodes"][0];
            assert_eq!(node["name"], "Repair");
            assert_eq!(node["title"], title);
            assert_eq!(node["purpose"], purpose);
            assert_eq!(node["id"], id);
            assert_eq!(node["source"], source);
            assert_eq!(node["sha256"], format!("{:x}", Sha256::digest(&source)));
            let edges = graph["edges"].as_array().unwrap();
            assert_eq!(edges.len(), 2);
            for (edge, target) in edges.iter().zip(["owner", "tools"]) {
                assert_eq!(edge["from"], id);
                assert_eq!(edge["mode"], "link");
                assert_eq!(edge["to"], target);
            }
        }
    }
}

#[test]
fn graph_keeps_matching_labels_distinct_and_data_inert() {
    let child = "module recipes.Pay\nrecipe Pay {\n title \"Refund\"\n intent \"Return funds\"\n}";
    let graph = compile(
        "root",
        |id| match id {
            "root" => Ok("module recipes.Review\nrecipe Review {\n title \"Refund\"\n include den\"pay\"\n include \"receipt\"\n}".into()),
            "pay" | "receipt" => Ok(child.into()),
            _ => unreachable!(),
        },
        |_| unreachable!(),
    )
    .unwrap();
    let graph: serde_json::Value = serde_json::from_str(&graph).unwrap();
    let nodes = &graph["nodes"];
    assert_eq!(nodes[0]["id"], "pay");
    assert_eq!(nodes[0]["title"], "Refund");
    assert_eq!(nodes[0]["purpose"], "Return funds");
    assert_eq!(nodes[1]["text"], child);
    assert!(nodes[1].get("purpose").is_none());
    assert_eq!(nodes[2]["id"], "root");
    assert_eq!(nodes[2]["title"], "Refund");
    assert_eq!(nodes[2]["purpose"], "Refund");
}

#[test]
fn creative_references_are_opaque_relative_and_required() {
    let compile = |name: &str| {
        compile_bundle(
            "root",
            |_, _| {
                Ok(format!(
                    "module recipes.Art\nrecipe Art {{\n title \"Light\"\n attachment \"{name}\"\n}}\n"
                ))
            },
            |_| unreachable!(),
            |id| {
                if id == "ref/a.png" {
                    Ok(vec![255, 0])
                } else {
                    Err("absent".into())
                }
            },
        )
    };
    let json = compile("ref/a.png").unwrap();
    assert!(
        json.contains(r#""bytes":2"#) && json.contains(&format!("{:x}", Sha256::digest([255, 0])))
    );
    assert!(compile("missing").unwrap_err().contains("absent"));
    for bad in ["../a", "/a", "x/../a", "C:/a"] {
        assert!(compile(bad).unwrap_err().contains("X358"));
    }
}
