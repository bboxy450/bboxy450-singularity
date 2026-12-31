// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#![expect(
    clippy::disallowed_methods,
    reason = "Standalone checker and private CLI fixtures perform synchronous filesystem and process I/O; no UI thread exists here."
)]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "bboxy450-den-cli-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn fixture(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(path)
}
fn cli(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bboxy450-den"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn checks_directory_recursively_and_ignores_other_extensions() {
    let temp = Temp::new();
    let nested = temp.0.join("nested");
    fs::create_dir(&nested).unwrap();
    fs::copy(fixture("sound/outbox.den"), nested.join("outbox.den")).unwrap();
    fs::write(temp.0.join("not-den.txt"), "this is not Den").unwrap();
    let result = cli(&["check".as_ref(), temp.0.as_os_str()]);
    assert_eq!(result.status.code(), Some(0), "{:?}", result);
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(
        stdout.starts_with("1 spec sound (") && stdout.ends_with(" transitions)\n"),
        "{stdout}"
    );
    assert!(result.stderr.is_empty());
}

#[test]
fn unsound_file_reports_path_line_column_and_exit_one() {
    let path = fixture("unsound/X101-missing-brace.den");
    let result = cli(&["check".as_ref(), path.as_os_str()]);
    assert_eq!(result.status.code(), Some(1));
    let output = String::from_utf8(result.stdout).unwrap();
    let diagnostic = output
        .strip_prefix(&format!("{}:", path.display()))
        .unwrap();
    let fields: Vec<_> = diagnostic.splitn(3, ':').collect();
    assert!(fields[0].parse::<u32>().unwrap() > 0);
    assert!(fields[1].split(' ').next().unwrap().parse::<u32>().unwrap() > 0);
    assert!(diagnostic.contains("X101"));
    assert!(diagnostic.contains("Repair:"));
}

#[test]
fn usage_and_io_errors_exit_two() {
    for args in [vec![], vec!["check".as_ref()], vec!["other".as_ref()]] {
        let result = cli(&args);
        assert_eq!(result.status.code(), Some(2));
        assert!(!result.stderr.is_empty());
    }
    let temp = Temp::new();
    let missing = temp.0.join("missing.den");
    let result = cli(&["check".as_ref(), missing.as_os_str()]);
    assert_eq!(result.status.code(), Some(2));
    assert!(
        String::from_utf8(result.stderr)
            .unwrap()
            .contains("missing.den")
    );
}

#[test]
fn json_is_one_stable_object_per_file_and_escapes_paths() {
    let temp = Temp::new();
    let path = temp.0.join("escaped\"\\\n.den");
    fs::copy(fixture("sound/outbox.den"), &path).unwrap();
    let args = ["check".as_ref(), "--json".as_ref(), temp.0.as_os_str()];
    let first = cli(&args);
    let second = cli(&args);
    assert_eq!(first.status.code(), Some(0), "{:?}", first);
    assert_eq!(first.stdout, second.stdout);
    let output = String::from_utf8(first.stdout).unwrap();
    assert_eq!(output.lines().count(), 1);
    assert!(output.starts_with("{\"path\":"));
    assert!(output.contains("escaped\\\"\\\\\\n.den\""));
    assert!(output.contains("\"report\":{\"records\":"));
    assert!(output.contains("\"diagnostics\":[]"));
    assert!(output.ends_with("}}\n"));
}

#[cfg(unix)]
#[test]
fn refuses_directory_symlink_cycles_without_hanging() {
    let temp = Temp::new();
    std::os::unix::fs::symlink(&temp.0, temp.0.join("cycle")).unwrap();
    let result = cli(&["check".as_ref(), temp.0.as_os_str()]);
    assert_eq!(result.status.code(), Some(2));
    assert!(
        String::from_utf8(result.stderr)
            .unwrap()
            .contains("symbolic links")
    );
}

#[test]
fn render_markdown_writes_a_lowering_beside_the_source_and_refuses_to_replace_a_hand_written_file()
{
    let temp = Temp::new();
    let den = temp.0.join("outbox.den");
    fs::copy(fixture("sound/outbox.den"), &den).unwrap();
    let md = temp.0.join("outbox.md");
    let first = cli(&["render".as_ref(), "--markdown".as_ref(), den.as_os_str()]);
    assert!(first.status.success(), "{first:?}");
    let written = fs::read_to_string(&md).unwrap();
    assert!(written.starts_with("---\ntype: spec\n"), "{written}");
    assert!(written.contains("\n```den\n"), "{written}");
    // Unchanged source: same bytes, reported as unchanged.
    let again = cli(&["render".as_ref(), "--markdown".as_ref(), den.as_os_str()]);
    assert!(again.status.success());
    assert!(String::from_utf8_lossy(&again.stdout).contains("unchanged"));
    assert_eq!(fs::read_to_string(&md).unwrap(), written);
    // A hand-written file is never replaced by accident.
    let hand = temp.0.join("hand.den");
    fs::copy(&den, &hand).unwrap();
    fs::write(temp.0.join("hand.md"), "# mine\n").unwrap();
    let refused = cli(&["render".as_ref(), "--markdown".as_ref(), hand.as_os_str()]);
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    assert_eq!(
        fs::read_to_string(temp.0.join("hand.md")).unwrap(),
        "# mine\n"
    );
    let forced = cli(&[
        "render".as_ref(),
        "--markdown".as_ref(),
        "--overwrite".as_ref(),
        hand.as_os_str(),
    ]);
    assert!(forced.status.success(), "{forced:?}");
    // --out mirrors the path; unsound input writes nothing and exits 1.
    let out = temp.0.join("mirror");
    let mirrored = cli(&[
        "render".as_ref(),
        "--markdown".as_ref(),
        "--out".as_ref(),
        out.as_os_str(),
        den.as_os_str(),
    ]);
    assert!(mirrored.status.success(), "{mirrored:?}");
    assert!(
        out.join(den.strip_prefix("/").unwrap())
            .with_extension("md")
            .is_file()
    );
    let unsound = cli(&[
        "render".as_ref(),
        "--markdown".as_ref(),
        fixture("unsound/X201-unknown-name.den").as_os_str(),
    ]);
    assert_eq!(unsound.status.code(), Some(1), "{unsound:?}");
    assert!(!fixture("unsound/X201-unknown-name.md").exists());
}

#[test]
fn replay_exits_one_and_names_the_trace_line_the_spec_refuses() {
    let temp = Temp::new();
    let allowed = temp.0.join("allowed.trace");
    let forbidden = temp.0.join("forbidden.trace");
    fs::write(
        &allowed,
        "Submit(Msg.A) ~> accepted\nSend(Msg.A) ~> accepted\n",
    )
    .unwrap();
    fs::write(
        &forbidden,
        "Submit(Msg.A) ~> accepted\nApplied(Msg.A) ~> accepted\n",
    )
    .unwrap();
    let spec = fixture("sound/outbox.den");
    let result = cli(&["replay".as_ref(), spec.as_os_str(), allowed.as_os_str()]);
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    assert!(result.stdout.is_empty());
    let result = cli(&[
        "replay".as_ref(),
        spec.as_os_str(),
        allowed.as_os_str(),
        forbidden.as_os_str(),
    ]);
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(
        text.starts_with(&format!("{}:2:1 X801", forbidden.display())),
        "{text}"
    );
    assert_eq!(
        cli(&["replay".as_ref(), spec.as_os_str()]).status.code(),
        Some(2)
    );
}

#[test]
fn lean_writes_three_files_per_theorem_spec_and_refuses_a_missing_proof() {
    let temp = Temp::new();
    let out = temp.0.join("out");
    let specs = temp.0.join("specs");
    fs::create_dir(&specs).unwrap();
    for name in ["outbox.den", "outbox.lean", "remote_delivery.den"] {
        fs::copy(fixture("sound").join(name), specs.join(name)).unwrap();
    }
    let export = |out: &Path| {
        cli(&[
            "lean".as_ref(),
            "--out".as_ref(),
            out.as_os_str(),
            specs.as_os_str(),
        ])
    };
    let result = export(&out);
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    // A spec with no theorem exports nothing.
    let mut written: Vec<_> = fs::read_dir(&out)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    written.sort();
    assert_eq!(
        written,
        [
            "DenOutbox.lean",
            "DenOutboxCheck.lean",
            "DenOutboxProof.lean",
            "lean.tsv"
        ]
    );
    assert_eq!(
        fs::read_to_string(out.join("lean.tsv")).unwrap(),
        "DenOutbox\tpass\tOUTBOX_001,OUTBOX_002\n"
    );
    assert_eq!(
        fs::read_to_string(out.join("DenOutboxProof.lean")).unwrap(),
        fs::read_to_string(fixture("sound/outbox.lean")).unwrap()
    );
    // The same module twice in one directory is a usage error, never a silent overwrite.
    assert_eq!(export(&out).status.code(), Some(2));
    fs::remove_file(specs.join("outbox.lean")).unwrap();
    let result = export(&temp.0.join("unproved"));
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    assert!(
        String::from_utf8(result.stdout)
            .unwrap()
            .contains("X905 theorems OUTBOX_001, OUTBOX_002 have no proof")
    );
}

#[test]
fn every_file_is_reported_when_some_are_unsound_or_unreadable() {
    let temp = Temp::new();
    fs::copy(fixture("unsound/X901-no-intent.den"), temp.0.join("a.den")).unwrap();
    fs::copy(fixture("sound/turnstile.den"), temp.0.join("b.den")).unwrap();
    fs::write(temp.0.join("c.den"), [0xff, 0xfe]).unwrap();
    fs::copy(
        fixture("unsound/X101-missing-brace.den"),
        temp.0.join("d.den"),
    )
    .unwrap();
    let missing = temp.0.join("missing.den");
    let result = cli(&["check".as_ref(), missing.as_os_str(), temp.0.as_os_str()]);
    let stdout = String::from_utf8(result.stdout).unwrap();
    let stderr = String::from_utf8(result.stderr).unwrap();
    // Unreadable input is an I/O failure (2), reported after every other file.
    assert_eq!(result.status.code(), Some(2), "{stdout}{stderr}");
    assert!(
        stdout.contains("a.den:") && stdout.contains(" X901 "),
        "{stdout}"
    );
    assert!(
        stdout.contains("d.den:") && stdout.contains(" X101 "),
        "{stdout}"
    );
    assert!(!stdout.contains("b.den:"), "{stdout}");
    assert!(stdout.ends_with("\n1 sound, 2 unsound\n"), "{stdout}");
    assert!(
        stderr.contains("missing.den: ") && stderr.contains("c.den: "),
        "{stderr}"
    );
    assert!(
        stderr.ends_with("2 path(s) could not be read\n"),
        "{stderr}"
    );

    fs::remove_file(temp.0.join("c.den")).unwrap();
    let result = cli(&["check".as_ref(), "--json".as_ref(), temp.0.as_os_str()]);
    assert_eq!(result.status.code(), Some(1));
    let stdout = String::from_utf8(result.stdout).unwrap();
    let lines: Vec<_> = stdout.lines().collect();
    assert_eq!(lines.len(), 3, "{stdout}");
    assert!(
        lines
            .iter()
            .all(|l| l.starts_with("{\"path\":") && l.contains("\"report\":{\"records\":"))
    );
    assert!(lines[1].contains("\"diagnostics\":[]"));
}

#[test]
fn a_clean_run_says_what_it_checked_and_an_empty_run_is_not_success() {
    let temp = Temp::new();
    let result = cli(&["check".as_ref(), temp.0.as_os_str()]);
    assert_eq!(result.status.code(), Some(2));
    assert!(result.stdout.is_empty());
    assert_eq!(
        String::from_utf8(result.stderr).unwrap(),
        "no .den files found\n"
    );

    let result = cli(&["check".as_ref(), fixture("sound").as_os_str()]);
    assert_eq!(result.status.code(), Some(0), "{result:?}");
    let stdout = String::from_utf8(result.stdout).unwrap();
    // Counts are the sum over the files, with thousands separators.
    let mut states = 0;
    let mut transitions = 0;
    let mut files = 0;
    for entry in fs::read_dir(fixture("sound")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|x| x == "den") {
            let report = bboxy450_den::check(&fs::read_to_string(path).unwrap());
            states += report.records[0].states;
            transitions += report.records[0].transitions;
            files += 1;
        }
    }
    let grouped = |n: usize| {
        let s = n.to_string();
        if s.len() > 3 {
            format!("{},{}", &s[..s.len() - 3], &s[s.len() - 3..])
        } else {
            s
        }
    };
    assert!(
        states < 1_000_000 && transitions < 1_000_000,
        "{states} {transitions}"
    );
    assert_eq!(
        stdout,
        format!(
            "{files} specs sound ({} states, {} transitions)\n",
            grouped(states),
            grouped(transitions)
        )
    );
    // Header records are counted as records, and --json prints objects only.
    let result = cli(&["check".as_ref(), fixture("records").as_os_str()]);
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        "11 records sound (0 states, 0 transitions)\n"
    );
    let result = cli(&[
        "check".as_ref(),
        "--json".as_ref(),
        fixture("sound/turnstile.den").as_os_str(),
    ]);
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert_eq!(stdout.lines().count(), 1);
    assert!(stdout.starts_with("{\"path\":"));
}

#[test]
fn evidence_reports_only_drifted_records_and_ends_with_the_score_line() {
    use std::ffi::OsStr;
    let temp = Temp::new();
    let root = &temp.0;
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("kb")).unwrap();
    fs::write(root.join("src/a.rs"), "alpha\nbeta\n").unwrap();
    fs::write(root.join("src/b.rs"), "gamma\n").unwrap();
    let run = |args: &[&str]| {
        let mut all: Vec<&OsStr> = vec![OsStr::new("evidence"), OsStr::new("--root"), root.as_os_str()];
        all.extend(args.iter().map(OsStr::new));
        let out = cli(&all);
        (out.status.code(), String::from_utf8(out.stdout).unwrap())
    };
    // --hash prints the locator to paste.
    let (code, a) = run(&["--hash", "src/a.rs#L1"]);
    assert_eq!(code, Some(0));
    let a = a.trim().to_owned();
    assert!(a.starts_with("src/a.rs#L1@") && a.len() == "src/a.rs#L1@".len() + 12, "{a}");
    let b = run(&["--hash", "src/b.rs"]).1.trim().to_owned();
    assert_eq!(run(&["--hash", "src/a.rs#L9"]).0, Some(2), "no such lines");
    let spec = |name: &str, lines: &str| {
        let lower = name.to_lowercase();
        fs::write(
            root.join(format!("kb/{lower}.den")),
            format!("module kb.{lower}\n\nspec {name} {{\n  intent \"x\"\n{lines}}}\n"),
        )
        .unwrap();
    };
    spec("Quiet", &format!("  evidence \"{a}\"\n  verified date\"2026-12-17\"\n"));
    spec("Moved", &format!("  evidence \"{b}\"\n  verified date\"2026-12-17\"\n"));
    let kb = root.join("kb");
    let kb = kb.to_str().unwrap();
    let (code, out) = run(&["--check", "--today", "2026-12-17", kb]);
    assert_eq!(code, Some(0), "{out}");
    assert_eq!(out.trim(), r#"{"metric":1.0000,"supported":2,"stale":0,"invented":0,"unverified":0}"#);

    fs::write(root.join("src/b.rs"), "delta\n").unwrap();
    let (code, out) = run(&["--check", "--today", "2026-12-17", kb]);
    assert_eq!(code, Some(1), "--check fails on drift");
    assert!(out.contains("moved.den:5: stale evidence src/b.rs"), "{out}");
    assert!(out.contains("moved.den: verified is stronger than its evidence"), "{out}");
    assert!(!out.contains("quiet.den"), "an unchanged record is not mentioned: {out}");
    assert_eq!(out.lines().last().unwrap(), r#"{"metric":0.5000,"supported":1,"stale":1,"invented":0,"unverified":0}"#);
    // Without --check it is a scorer: same lines, exit 0.
    assert_eq!(run(&["--today", "2026-12-17", kb]).0, Some(0));
    // stale_after in the past flags an otherwise sound record.
    spec("Old", &format!("  evidence \"{a}\"\n  stale_after date\"2026-01-01\"\n"));
    let (_, out) = run(&["--today", "2026-12-17", kb]);
    assert!(out.contains("old.den: stale_after 2026-01-01 has passed"), "{out}");
}

#[test]
fn next_replays_only_conforming_traces() {
    let tmp = Temp::new();
    let spec = tmp.0.join("slot.den");
    let trace = tmp.0.join("pick.trace");
    fs::write(&spec, include_str!("../../../docs/den/public/slots.den")).unwrap();
    let run = || cli(&["next".as_ref(), spec.as_ref(), trace.as_ref()]);
    fs::write(&trace, "Pick(1) ~> accepted\n").unwrap();
    let out = run();
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains(r#""call":"Pick(0)","case":"pick","outcome":"accepted""#));
    assert!(text.contains(r#""call":"Pick(1)","case":"same","outcome":"ignored""#));
    for invalid in [
        "Pick(0) ~> accepted",
        "Pick(2) ~> accepted",
        "expect slot == 1",
    ] {
        fs::write(&trace, invalid).unwrap();
        let out = run();
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn graph_reads_explicit_inputs_once_and_keeps_inference_as_data() {
    let root = r#"module recipes.Plan
recipe Plan {
  link "kb:unread"
  include den"kb:sub", infer"recent"
  include "sql:rows"
}"#;
    let mut reads = Vec::new();
    let mut choices = 0;
    let out = bboxy450_den::graph::compile(
        "root",
        |id| {
            reads.push(id.to_owned());
            Ok(match id {
                "root" => root,
                "kb:sub" => "module recipes.More\nrecipe More {\n include infer\"recent\"\n}",
                "sql:rows" => "include den\"never\"",
                _ => panic!("unexpected read {id}"),
            }
            .to_owned())
        },
        |question| {
            assert_eq!(question, "recent");
            choices += 1;
            Ok("sql:rows".into())
        },
    )
    .unwrap();
    assert_eq!(reads, ["root", "kb:sub", "sql:rows"]);
    assert_eq!(choices, 1);
    assert_eq!(out.matches("\"sha256\"").count(), 3);
    assert_eq!(out.matches("\"mode\":\"infer\"").count(), 2);
    assert!(out.contains("kb:unread"));
}

#[test]
fn graph_fails_closed_for_cycles_missing_inputs_and_bad_targets() {
    let tmp = Temp::new();
    let path = tmp.0.join("root.den");
    for (target, reason) in [
        ("den\"self\"", "cycle"),
        ("\"private\"", "unbound"),
        ("infer\"which\"", "selection required"),
        ("42", "X358"),
    ] {
        fs::write(
            &path,
            format!("module recipes.R\nrecipe R {{\n include {target}\n}}"),
        )
        .unwrap();
        let out = cli(&[
            "graph".as_ref(),
            path.as_ref(),
            "--bind".as_ref(),
            "self".as_ref(),
            path.as_ref(),
        ]);
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(reason),
            "{out:?}"
        );
    }
}

#[test]
fn manifestation_checks_edges_even_when_an_input_is_cached() {
    let plan = r#"module works.Piece
manifest Piece {
  intent "Make one"
  servitor "maker"
  ward "model"
  witness "Count it"
}"#;
    let compile = |input: &str| bboxy450_den::graph::compile("root", |id| {
        Ok(match id {
            "root" => input,
            "maker" => "module roles.Maker\nagent Maker {\n role \"maker\"\n}",
            "model" => include_str!("../../../docs/den/public/slots.den"),
            _ => panic!("unexpected read"),
        }.to_owned())
    }, |_| unreachable!());
    assert!(compile(plan).unwrap().contains(r#""mode":"ward""#));
    assert!(compile(&plan.replace("\"model\"", "\"maker\"")).unwrap_err().contains("requires machine"));
    assert!(compile(&plan.replace("\"maker\"", "\"model\"")).unwrap_err().contains("requires agent"));
    assert!(compile(&plan.replace("intent", "idea")).unwrap_err().contains("X354"));
}

fn atlas_data(html: &str) -> serde_json::Value {
    let (_, script) = html.split_once(r#"id="atlas">"#).unwrap();
    serde_json::from_str(script.split_once("</script>").unwrap().0).unwrap()
}

#[test]
fn distill_guide_builds_an_offline_atlas_and_rejects_dangling_links() {
    let temp = Temp::new();
    let guide = cli(&["distill".as_ref()]);
    assert!(guide.status.success());
    let guide = String::from_utf8(guide.stdout).unwrap();
    let page = temp.0.join("atlas.html");
    let render = || cli(&["distill".as_ref(), temp.0.as_os_str(), "--out".as_ref(), page.as_os_str()]);
    for name in ["System.den", "Mix.den"] {
        let marker = format!("\n{name}\n");
        let source = guide.split_once(&marker).unwrap().1.split("\n\n").next().unwrap();
        fs::write(temp.0.join(name), source.replace("Midnight radio", "</script><script>alert(1)</script>")).unwrap();
        if name == "System.den" {
            let missing = render();
            assert!(!missing.status.success());
            assert!(String::from_utf8_lossy(&missing.stderr).contains("System.den:4: missing Mix.den"));
            assert!(!page.exists());
        }
    }
    assert!(render().status.success());
    let html = fs::read_to_string(&page).unwrap();
    assert!(html.contains(r#"["System","Mix","link"]"#));
    assert!(html.contains("Show 04"));
    let data = atlas_data(&html);
    assert_eq!(data["parts"]["System"]["relations"], serde_json::json!([
        {"from":"System.den","line":4,"mode":"link","request":"Mix.den","to":"Mix.den"}
    ]));
    assert!(!html.contains("</script><script>"));
    assert!(html.contains(r"\u003c/script>"));
    assert!(!html.contains("id=\"pause\""));
    assert!(!html.contains("href=\"/ink.css\""));
    assert!(!render().status.success());
}

#[test]
fn distill_reports_only_unresolved_prose_without_guessing_edges() {
    let temp = Temp::new();
    for key in ["One", "Two"] {
        fs::write(temp.0.join(format!("{key}.den")), format!(
            r#"module recipes.{key}
recipe {key} {{
  title "Shared"
  body "Local"
}}"#)).unwrap();
    }
    fs::write(temp.0.join("Root.den"), r#"module recipes.Root
recipe Root {
  title "Start"
  include den"One.den"
  link "https://example.org/inert.den"
  custom "[[ignored]]"
  body """
    [[Shared]] [[One.den]] [[Two]]
    [[absent]] [[Start]]
  """
}"#).unwrap();
    let page = temp.0.join("atlas.html");
    let out = cli(&["distill".as_ref(), temp.0.as_os_str(), "--out".as_ref(), page.as_os_str()]);
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{err}");
    assert!(err.contains("Root.den:8: ambiguous") && err.contains("Root.den:9: missing"), "{err}");
    assert!(err.contains("1 missing, 1 ambiguous") && !err.contains("One.den") && !err.contains("absent"));
    let html = fs::read_to_string(page).unwrap();
    let data = atlas_data(&html);
    assert_eq!(data["edges"], serde_json::json!([["Root","One","include"]]));
    assert_eq!(data["parts"]["Root"]["relations"][0]["mode"], "den");
    assert_eq!(data["parts"].as_object().unwrap().len(), 3);
    assert!(html.contains("[[ignored]]"));
    assert_eq!(data["parts"]["Root"]["files"][0], "https://example.org/inert.den");
}
