// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Lowering one sound record to one Markdown record, the projection a
//! Markdown-only store such as GitKB keeps (`specs/spec-language.md`, "Lowering
//! to Markdown"). Den is the source; the Markdown says so in `generated_from:`
//! and carries the whole source in a fenced `den` block, so a reader can
//! recover it and tell an edited projection from a faithful one.
use std::fmt::Write;

use sha2::{Digest, Sha256};

use crate::ast::*;
use crate::{Report, Summary};

/// One lowered record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    /// The Markdown record: YAML header, generated sections, the Den source.
    pub markdown: String,
    /// Dotted module path of the source.
    pub module: String,
    /// SHA-256 of the exact source bytes, hex.
    pub source_sha256: String,
}

/// Hex SHA-256 of the source bytes.
pub fn source_sha256(source: &str) -> String {
    let digest = Sha256::digest(source.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Lower a sound record; an unsound one returns its report and nothing is
/// written. Deterministic: the same source gives the same bytes.
pub fn render(source: &str) -> Result<Rendered, Report> {
    render_with(source, true)
}

/// [`render`], with the Mermaid views left out when `mermaid` is false.
pub fn render_with(source: &str, mermaid: bool) -> Result<Rendered, Report> {
    render_inner(source, mermaid, None)
}
/// [`render_with`], with imports resolved as in [`crate::check_with`].
pub fn render_resolved(
    source: &str,
    mermaid: bool,
    resolver: &crate::Resolver,
) -> Result<Rendered, Report> {
    render_inner(source, mermaid, Some(resolver))
}
fn render_inner(
    source: &str,
    mermaid: bool,
    resolver: Option<&crate::Resolver>,
) -> Result<Rendered, Report> {
    let report = crate::check_inner(source, resolver);
    if !report.is_sound() {
        return Err(report);
    }
    if crate::record::is_record(source) {
        let record = crate::load(source).expect("sound").remove(0);
        let module = record.module.join(".");
        let source_sha256 = source_sha256(source);
        return Ok(Rendered {
            markdown: record_markdown(&record, &module, &source_sha256, source),
            module,
            source_sha256,
        });
    }
    let spec = crate::parser::parse_with(source, resolver).map_err(|diagnostics| Report {
        records: Vec::new(),
        diagnostics,
    })?;
    let summary = report.records.first();
    let module = spec
        .module
        .iter()
        .map(|n| n.text.as_str())
        .collect::<Vec<_>>()
        .join(".");
    let source_sha256 = source_sha256(source);
    let markdown = markdown(&spec, summary, &module, &source_sha256, source, mermaid);
    Ok(Rendered {
        markdown,
        module,
        source_sha256,
    })
}

/// The Den source and declared hash embedded in a lowered record, if it is
/// one: `(source, declared_sha256)`. The caller compares the hash with
/// [`source_sha256`] of the recovered source; a mismatch is an edited projection.
pub fn embedded(markdown: &str) -> Option<(String, String)> {
    let mut lines = markdown.lines();
    if lines.next() != Some("---") {
        return None;
    }
    let mut sha = None;
    for line in lines.by_ref() {
        if line == "---" {
            break;
        }
        if let Some(value) = line.trim().strip_prefix("source_sha256:") {
            sha = Some(value.trim().to_owned());
        }
    }
    let sha = sha?;
    let (before, fence) = markdown.trim_end().rsplit_once('\n')?;
    if fence.len() < 3 || !fence.bytes().all(|b| b == b'`') {
        return None;
    }
    let (_, source) = before.rsplit_once(&format!("\n{fence}den\n"))?;
    // The newline before the closing fence may belong to the Markdown.
    let mut exact = format!("{source}\n");
    if source_sha256(&exact) != sha && source_sha256(source) == sha {
        exact.pop();
    }
    Some((exact, sha))
}

fn append_source(out: &mut String, source: &str) {
    let longest = source
        .split(['\r', '\n'])
        .map(|line| line.trim_start().bytes().take_while(|&b| b == b'`').count())
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(3.max(longest + 1));
    let _ = writeln!(out, "## Source\n\n{fence}den");
    out.push_str(source);
    if !source.ends_with('\n') {
        out.push('\n');
    }
    let _ = writeln!(out, "{fence}");
}

/// The record's title: the intent's first sentence (a list shows one line).
fn title_of(intent: &str) -> &str {
    let intent = intent.trim();
    intent.find(". ").map_or(intent, |end| &intent[..=end])
}

fn markdown(
    spec: &Spec,
    summary: Option<&Summary>,
    module: &str,
    sha: &str,
    source: &str,
    mermaid: bool,
) -> String {
    let mut out = String::new();
    let intent = spec.intent.trim();
    let _ = writeln!(out, "---");
    let _ = writeln!(out, "type: spec");
    let _ = writeln!(out, "title: {}", yaml(title_of(intent)));
    let _ = writeln!(out, "generated_from:");
    let _ = writeln!(out, "  module: {module}");
    let _ = writeln!(out, "  source_sha256: {sha}");
    if let Some(s) = summary {
        let _ = writeln!(out, "den_states: {}", s.states);
        let _ = writeln!(out, "den_transitions: {}", s.transitions);
    }
    let _ = writeln!(out, "---");
    let _ = writeln!(out, "# {}\n", spec.name.text);
    let _ = writeln!(out, "{intent}\n");
    let _ = writeln!(
        out,
        "Lowered from `{module}` ({}); the Den source at the end of this record is the original.\n",
        spec.name.text
    );

    if !spec.enums.is_empty() {
        let _ = writeln!(out, "## Domains\n");
        for e in &spec.enums {
            let members = e
                .members
                .iter()
                .map(|m| format!("`{}`", m.text))
                .collect::<Vec<_>>()
                .join(", ");
            let from = e
                .from
                .as_ref()
                .map_or(String::new(), |module| format!(" (from `{module}`)"));
            let _ = writeln!(out, "- `{}`: {members}{from}", e.name.text);
        }
        let _ = writeln!(out);
    }

    if !spec.defines.is_empty() {
        let _ = writeln!(out, "## Definitions\n");
        let _ = writeln!(
            out,
            "Each name stands for its expression wherever it is used.\n"
        );
        for d in &spec.defines {
            let _ = writeln!(out, "- `{}` = `{}`", d.name.text, expr(&d.expr));
        }
        let _ = writeln!(out);
    }
    for t in &spec.tables {
        let _ = writeln!(out, "## Table {}\n", t.name.text);
        let _ = writeln!(out, "| {} | {} |", t.key.text, ty(&t.value.kind));
        let _ = writeln!(out, "|---|---|");
        for (member, value) in &t.entries {
            let _ = writeln!(out, "| `{}` | `{}` |", member.text, expr(value));
        }
        let _ = writeln!(out);
    }
    let _ = writeln!(out, "## State\n");
    let _ = writeln!(out, "| Field | Type | Initial |");
    let _ = writeln!(out, "|---|---|---|");
    for f in &spec.fields {
        let _ = writeln!(
            out,
            "| `{}` | `{}` | `{}` |",
            f.name.text,
            ty(&f.ty.kind),
            expr(&f.initial)
        );
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "## Events\n");
    for s in &spec.events {
        let _ = writeln!(out, "- `{}`", signature(s));
    }
    let _ = writeln!(out);
    if !spec.effects.is_empty() {
        let _ = writeln!(out, "## Effects\n");
        for s in &spec.effects {
            let _ = writeln!(out, "- `{}`", signature(s));
        }
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "## Handlers\n");
    for h in &spec.handlers {
        let bindings = if h.bindings.is_empty() {
            String::new()
        } else {
            format!(
                "({})",
                h.bindings
                    .iter()
                    .map(|b| b.text.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let _ = writeln!(out, "### on {}{bindings}\n", h.event.text);
        let _ = writeln!(out, "| Case | When | Outcome |");
        let _ = writeln!(out, "|---|---|---|");
        for c in &h.cases {
            let when = match &c.guard {
                Some(g) => format!("`{}`", expr(g)),
                None => "otherwise".to_owned(),
            };
            let effect = match &c.outcome {
                Outcome::Accept => {
                    let steps = c.stmts.iter().map(stmt).collect::<Vec<_>>();
                    if steps.is_empty() {
                        "accepted".to_owned()
                    } else {
                        format!("accepted: `{}`", steps.join("; "))
                    }
                }
                Outcome::Reject(n) => format!("rejected `{}`", n.text),
                Outcome::Ignore(n) => format!("ignored `{}`", n.text),
            };
            let fair = match c.fair {
                Some((Fairness::Weak, _)) => " (fair weak)",
                Some((Fairness::Strong, _)) => " (fair strong)",
                None => "",
            };
            let _ = writeln!(out, "| `{}`{fair} | {when} | {effect} |", c.name.text);
        }
        let _ = writeln!(out);
    }

    if !spec.invariants.is_empty() {
        let _ = writeln!(out, "## Invariants\n");
        for i in &spec.invariants {
            let _ = writeln!(
                out,
                "- **{}**{}: {}. `{}`",
                i.name.text,
                if i.theorem { " (theorem)" } else { "" },
                i.text.trim(),
                expr(&i.expr)
            );
        }
        let _ = writeln!(out);
    }
    if !spec.properties.is_empty() {
        let _ = writeln!(out, "## Progress\n");
        for p in &spec.properties {
            let binders: String = p
                .binders
                .iter()
                .map(|(b, d)| format!("forall {}: {}. ", b.text, d.text))
                .collect();
            let _ = writeln!(
                out,
                "- **{}**: {}. `{binders}{} leads to {}`",
                p.name.text,
                p.text.trim(),
                expr(&p.request),
                expr(&p.response)
            );
        }
        let _ = writeln!(out);
    }
    if !spec.assumptions.is_empty() {
        let _ = writeln!(out, "## Assumptions\n");
        for a in &spec.assumptions {
            let _ = writeln!(out, "- **{}**: {}.", a.name.text, a.text.trim());
        }
        let _ = writeln!(out);
    }

    if !spec.opens.is_empty() {
        let _ = writeln!(out, "## Open questions\n");
        for o in &spec.opens {
            let _ = writeln!(out, "- **{}**: {}", o.name.text, o.text.trim());
        }
        let _ = writeln!(out);
    }
    if !spec.sources.is_empty() {
        let _ = writeln!(out, "## Provenance\n");
        for source in &spec.sources {
            let target: Vec<_> = source.target.iter().map(|n| n.text.as_str()).collect();
            let _ = writeln!(
                out,
                "- `{}` from {}",
                target.join("."),
                source.locator.trim()
            );
        }
        let _ = writeln!(out);
    }
    if !spec.scenarios.is_empty() {
        let _ = writeln!(out, "## Scenarios\n");
        for (n, s) in spec.scenarios.iter().enumerate() {
            let _ = writeln!(out, "### {}. {}\n", n + 1, s.name.trim());
            for (i, step) in s.steps.iter().enumerate() {
                let line = match step {
                    ScenarioStep::Call {
                        call,
                        outcome,
                        effects,
                    } => {
                        let outcome = match outcome {
                            Outcome::Accept => "accepted".to_owned(),
                            Outcome::Reject(n) => format!("rejected {}", n.text),
                            Outcome::Ignore(n) => format!("ignored {}", n.text),
                        };
                        let emits = if effects.is_empty() {
                            String::new()
                        } else {
                            format!(
                                " emits {}",
                                effects.iter().map(call_text).collect::<Vec<_>>().join(", ")
                            )
                        };
                        format!("`{} ~> {outcome}{emits}`", call_text(call))
                    }
                    ScenarioStep::Expect(e) => format!("`expect {}`", expr(e)),
                };
                let _ = writeln!(out, "{}. {line}", i + 1);
            }
            let _ = writeln!(out);
        }
    }

    let chart = summary
        .filter(|_| mermaid)
        .map(|summary| statechart(spec, summary.states));
    if chart.is_some() || (mermaid && !spec.scenarios.is_empty()) {
        let _ = writeln!(out, "## Views\n");
    }
    if let Some(chart) = chart {
        out.push_str(&chart);
    }
    if mermaid && !spec.scenarios.is_empty() {
        for (n, s) in spec.scenarios.iter().enumerate() {
            let name = s.name.trim();
            if name.len() > PREVIEW_LINE || name.contains(['\r', '\n', '`']) {
                let _ = writeln!(out, "Scenario {}: {OMITTED}", n + 1);
                continue;
            }
            let _ = writeln!(out, "Scenario {}: {name}\n", n + 1);
            let mut diagram = String::from("flowchart TD\n    s0([\"start\"])\n");
            for (i, step) in s.steps.iter().enumerate() {
                let label = match step {
                    ScenarioStep::Call { call, outcome, .. } => {
                        let outcome = match outcome {
                            Outcome::Accept => "accepted".to_owned(),
                            Outcome::Reject(n) => format!("rejected {}", n.text),
                            Outcome::Ignore(n) => format!("ignored {}", n.text),
                        };
                        format!("{} ~> {outcome}", call_text(call))
                    }
                    ScenarioStep::Expect(e) => format!("expect {}", expr(e)),
                };
                let _ = writeln!(
                    diagram,
                    "    s{} --> s{}[\"{}\"]",
                    i,
                    i + 1,
                    mermaid_label(&label)
                );
                if diagram.len() > PREVIEW_BYTES {
                    break;
                }
            }
            out.push_str(&preview(&diagram));
        }
    }

    append_source(&mut out, source);
    out
}

/// A header record: the host's header from `metadata`, the prose from `body`,
/// and the Den source. Fields with no flat header form are named under
/// `not_lowered:`; the source block is where they are read.
fn record_markdown(record: &crate::Record, module: &str, sha: &str, source: &str) -> String {
    let mut out = String::from("---\n");
    let metadata = crate::metadata(record);
    let mut header: Vec<(String, String)> = metadata
        .iter()
        .map(|(key, value)| {
            let value = if key == "type" {
                value.clone()
            } else {
                yaml(value)
            };
            (key.clone(), value)
        })
        .collect();
    // The host's `managed` block overrides the author's field of the same name,
    // as the host reads it. A `json"..."` value is JSON, which is YAML flow syntax.
    // `other` (keys with no Den name) and `body_tail` have no flat header form.
    for field in &record.managed {
        let (name, value) = match &field.value {
            crate::Value::Tagged { tag, value } if tag == "json" => {
                (field.name.as_str(), value.clone())
            }
            crate::Value::Integer(number) => (field.name.as_str(), number.to_string()),
            value if field.name == "status" => ("status", yaml(&value.text().to_ascii_lowercase())),
            value if field.name == "delegator" => ("delegated_by", yaml(&value.text())),
            value => (field.name.as_str(), yaml(&value.text())),
        };
        if matches!(name, "other" | "body_tail") {
            continue;
        }
        match header.iter_mut().find(|(key, _)| key == name) {
            Some(entry) => entry.1 = value,
            None => header.push((name.to_owned(), value)),
        }
    }
    for (key, value) in &header {
        let _ = writeln!(out, "{key}: {value}");
    }
    let _ = writeln!(out, "generated_from:");
    let _ = writeln!(out, "  module: {module}");
    let _ = writeln!(out, "  source_sha256: {sha}");
    let not_lowered = crate::record::not_lowered(record);
    if !not_lowered.is_empty() {
        let _ = writeln!(out, "not_lowered: {}", not_lowered.join(", "));
    }
    let _ = writeln!(out, "---");
    let _ = writeln!(out, "# {}\n", metadata[1].1);
    let body = crate::body(record);
    if !body.is_empty() {
        let _ = writeln!(out, "{body}\n");
    }
    let _ = writeln!(
        out,
        "Lowered from `{module}` ({}); the Den source at the end of this record is the original.\n",
        record.name
    );
    append_source(&mut out, source);
    out
}

/// The most reachable states a statechart draws; past it the record says
/// how many there are instead of an unreadable picture.
const STATECHART_STATES: usize = 16;

/// The statechart section of a lowered spec: the picture, or the count when it
/// is too large to read.
fn statechart(spec: &Spec, states: usize) -> String {
    if states > STATECHART_STATES {
        return format!(
            "State machine: {states} reachable states, more than the {STATECHART_STATES} a statechart draws.\n\n"
        );
    }
    let chart = crate::checker::chart(spec, STATECHART_STATES).expect("sound spec");
    let mermaid = chart.mermaid.expect("within the drawing limit");
    format!(
        "State machine: every reachable state.\n\n{}",
        preview(&mermaid)
    )
}

// Generated flowcharts put one node or edge per line.
const PREVIEW_LINE: usize = 160;
const PREVIEW_BYTES: usize = 4096;
const OMITTED: &str =
    "Diagram omitted. The preview is too large or contains unsafe text. See Source.\n\n";

fn preview(diagram: &str) -> String {
    if diagram.len() > PREVIEW_BYTES
        || diagram.lines().any(|line| line.len() > PREVIEW_LINE)
        || diagram.contains(['\r', '`'])
    {
        return OMITTED.to_owned();
    }
    format!("```mermaid\n{diagram}```\n\n")
}

/// A Mermaid node label: quotes and newlines cannot appear inside one.
pub(crate) fn mermaid_label(text: &str) -> String {
    text.replace('"', "#quot;").replace('\n', " ")
}

/// Single-quoted YAML scalar: safe for any text, no type guessing.
fn yaml(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''").replace('\n', " "))
}

fn ty(kind: &Ty) -> String {
    match kind {
        Ty::Bool => "Bool".into(),
        Ty::Int(lo, hi) => format!("Int[{lo}..{hi}]"),
        Ty::Named(n) => n.clone(),
        Ty::Set(n) => format!("Set[{n}]"),
    }
}

fn signature(s: &Signature) -> String {
    if s.params.is_empty() {
        return s.name.text.clone();
    }
    let params = s
        .params
        .iter()
        .map(|p| format!("{}: {}", p.name.text, ty(&p.ty.kind)))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{}({params})", s.name.text)
}

fn call_text(c: &Call) -> String {
    if c.args.is_empty() {
        return c.name.text.clone();
    }
    format!(
        "{}({})",
        c.name.text,
        c.args.iter().map(expr).collect::<Vec<_>>().join(", ")
    )
}

fn stmt(s: &Stmt) -> String {
    match &s.kind {
        StmtKind::Assign(name, op, e) => format!("{} {op} {}", name.text, expr(e)),
        StmtKind::Emit(c) => format!("emit {}", call_text(c)),
    }
}

/// Den source text for an expression; compound operands are parenthesized,
/// so the text re-parses to the same tree.
pub(crate) fn expr(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Int(i) => i.to_string(),
        ExprKind::Name(n) => n.clone(),
        ExprKind::Member(a, b) => format!("{a}.{b}"),
        ExprKind::Call(name, args) => format!(
            "{name}({})",
            args.iter().map(expr).collect::<Vec<_>>().join(", ")
        ),
        ExprKind::Not(x) => format!("!{}", atom(x)),
        ExprKind::Binary(op, l, r) => format!("{} {op} {}", atom(l), atom(r)),
        ExprKind::If(c, t, o) => format!("if {} then {} else {}", expr(c), expr(t), expr(o)),
        ExprKind::Quant {
            all,
            binding,
            domain,
            body,
        } => format!(
            "{} {}: {}. {}",
            if *all { "forall" } else { "exists" },
            binding.text,
            domain.text,
            expr(body)
        ),
    }
}

fn atom(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Binary(..) | ExprKind::If(..) | ExprKind::Quant { .. } => {
            format!("({})", expr(e))
        }
        _ => expr(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOGGLE: &str = "module specs.Toggle\n\nspec Toggle {\n  intent \"Two flags toggle together.\"\n  state {\n    x: Bool = false\n    y: Bool = false\n  }\n  event Toggle\n  on Toggle {\n    case toggle if true => { x = !x; y = !y }\n  }\n  invariant TOGGLE_001 \"the flags agree\" = x == y\n  scenario \"toggle both flags\" {\n    Toggle ~> accepted\n    expect x && y\n  }\n}\n";

    #[test]
    fn a_sound_spec_lowers_deterministically_with_its_source_and_hash() {
        let first = render(TOGGLE).unwrap();
        let second = render(TOGGLE).unwrap();
        assert_eq!(first, second);
        assert_eq!(first.module, "specs.Toggle");
        assert_eq!(first.source_sha256.len(), 64);
        let md = &first.markdown;
        assert!(md.starts_with("---\ntype: spec\ntitle: 'Two flags toggle together.'\ngenerated_from:\n  module: specs.Toggle\n  source_sha256: "), "{md}");
        assert!(md.contains("## Views\n\nState machine: every reachable state.\n\n```mermaid\nflowchart TD\n    q0([\"x = false, y = false\"])\n    q1[\"x = true, y = true\"]\n    q0 -->|\"Toggle takes toggle\"| q1\n    q1 -->|\"Toggle takes toggle\"| q0\n```\n\nScenario 1: toggle both flags\n\n```mermaid\nflowchart TD\n    s0([\"start\"])\n    s0 --> s1[\"Toggle ~> accepted\"]\n    s1 --> s2[\"expect x && y\"]\n```"), "{md}");
        assert!(
            !render_with(TOGGLE, false)
                .unwrap()
                .markdown
                .contains("## Views")
        );
        assert_eq!(title_of("One. Two sentences."), "One.");
        assert_eq!(title_of("No period"), "No period");
        for needle in [
            "| `x` | `Bool` | `false` |",
            "### on Toggle",
            "| `toggle` | `true` | accepted: `x = !x; y = !y` |",
            "- **TOGGLE_001**: the flags agree. `x == y`",
            "1. `Toggle ~> accepted`",
            "2. `expect x && y`",
            "```den\nmodule specs.Toggle",
        ] {
            assert!(md.contains(needle), "missing {needle:?} in\n{md}");
        }
        let (source, declared) = embedded(md).unwrap();
        assert_eq!(source, TOGGLE);
        assert_eq!(declared, source_sha256(&source));
    }

    #[test]
    fn render_bounds_diagrams_without_losing_unicode_or_checks() {
        let source = TOGGLE.replace("Toggle", &"T".repeat(512));
        let md = render(&source).unwrap().markdown;
        assert!(!md.contains("```mermaid"));
        assert_eq!(md.matches("Diagram omitted").count(), 2);
        assert!(md.contains("den_states: 2"));

        let source = TOGGLE.replace("toggle both flags", &"界".repeat(2048));
        let md = render(&source).unwrap().markdown;
        assert!(md.contains("Scenario 1: Diagram omitted"));
        assert_eq!(embedded(&md).unwrap().0, source);
        let plain = render_with(&source, false).unwrap().markdown;
        assert!(!plain.contains("## Views"));
        assert!(!plain.contains("Diagram omitted"));
    }

    #[test]
    fn render_skips_only_the_excessive_view() {
        let source = TOGGLE.replace("expect x && y", &"expect x && y\n".repeat(180));
        let md = render(&source).unwrap().markdown;
        assert_eq!(md.matches("```mermaid").count(), 1);
        assert!(md.contains("q0 -->"));
        assert!(md.contains("Diagram omitted"));
        assert!(!md.contains("s0 -->"));
        assert_eq!(preview("a\r```\n"), OMITTED);
        assert_eq!(preview(&"界".repeat(54)), OMITTED);
        assert_ne!(preview(&"a".repeat(PREVIEW_LINE)), OMITTED);
    }

    #[test]
    fn render_fences_outlast_nested_den_blocks() {
        let source = TOGGLE.replace(
            "Two flags toggle together.",
            "\"\"Flags.\n```den\ninner\n````\n\"\"",
        );
        let source = source.trim_end();
        let md = render_with(source, false).unwrap().markdown;
        assert!(md.ends_with(&format!("\n`````den\n{source}\n`````\n")));
        assert_eq!(embedded(&md).unwrap().0, source);
    }

    #[test]
    fn an_edited_projection_no_longer_matches_its_declared_hash() {
        let rendered = render(TOGGLE).unwrap();
        let edited = rendered.markdown.replace("x = !x", "x = x");
        let (source, declared) = embedded(&edited).unwrap();
        assert_ne!(declared, source_sha256(&source));
        assert!(embedded("# plain markdown\n").is_none());
    }

    #[test]
    fn an_unsound_spec_renders_nothing_and_returns_its_diagnostics() {
        let report = render("module a.B\nspec B { intent \"x\" state { } event E }\n").unwrap_err();
        assert!(!report.is_sound());
    }

    #[test]
    fn expressions_print_in_den_syntax_with_parentheses_only_where_needed() {
        let spec = crate::parser::parse(
            "module a.B\nspec B {\n  intent \"x\"\n  enum D { P, Q }\n  state { n: Int[0..3] = 0; d: D = D.P }\n  event E(k: Int[0..3])\n  on E(k) {\n    case go if (n + k) <= 3 && !(d == D.Q) => { n += k; d = if n == 3 then D.Q else D.P }\n    case no otherwise => reject Full\n  }\n  invariant I_001 \"bounded\" = forall m: D. (d == m) ==> true\n}\n",
        )
        .unwrap_or_else(|d| panic!("{d:?}"));
        let case = &spec.handlers[0].cases[0];
        assert_eq!(
            expr(case.guard.as_ref().unwrap()),
            "((n + k) <= 3) && !(d == D.Q)"
        );
        assert_eq!(stmt(&case.stmts[1]), "d = if n == 3 then D.Q else D.P");
        assert_eq!(
            expr(&spec.invariants[0].expr),
            "forall m: D. (d == m) ==> true"
        );
    }
}
