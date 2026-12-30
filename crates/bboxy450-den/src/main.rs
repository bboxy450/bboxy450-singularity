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
use std::ffi::OsStr;
use std::fmt::Write;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn collect(path: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{}: symbolic links are not supported", path.display()),
        ));
    }
    if metadata.is_dir() {
        let mut children = fs::read_dir(path)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<io::Result<Vec<_>>>()?;
        children.sort();
        for child in children {
            if child.is_dir() || child.extension() == Some(OsStr::new("den")) {
                collect(&child, files)?;
            }
        }
    } else if metadata.is_file() {
        files.push(path.to_owned());
    } else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{}: expected a file or directory", path.display()),
        ));
    }
    Ok(())
}

fn json_string(value: &str) -> String {
    let mut result = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => result.push_str("\\\""),
            '\\' => result.push_str("\\\\"),
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            c if c < ' ' => write!(result, "\\u{:04x}", c as u32).unwrap(),
            c => result.push(c),
        }
    }
    result.push('"');
    result
}

const USAGE: &str = "usage: bboxy450-den init [--skill]\n       bboxy450-den mcp\n       bboxy450-den distill [SUBJECT_DIR --out REPORT.html]\n       bboxy450-den check [--json] [--root DIR] PATH...\n       bboxy450-den render --markdown [--out DIR] [--overwrite] [--no-mermaid] PATH...\n       bboxy450-den lean --out DIR [--expect-fail] PATH...\n       bboxy450-den replay SPEC TRACE...\n       bboxy450-den next SPEC [TRACE]\n       bboxy450-den graph ROOT [--bind LOCATOR FILE]... [--choose QUESTION LOCATOR]...\n       bboxy450-den evidence [--check] [--root DIR] [--today YYYY-MM-DD] [--hash LOCATOR]... [PATH...]";

/// `replay SPEC TRACE...`: each trace file is a recorded run in scenario-step
/// syntax; exit 1 when the spec does not allow one of them.
fn replay(mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<bool, String> {
    let read = |path: &Path| {
        fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
    };
    let spec = PathBuf::from(args.next().ok_or(USAGE)?);
    let source = read(&spec)?;
    let traces: Vec<_> = args.map(PathBuf::from).collect();
    if traces.is_empty() {
        return Err(USAGE.into());
    }
    let mut conforms = true;
    for trace in traces {
        let report = bboxy450_den::replay(&source, &read(&trace)?);
        conforms &= report.is_sound();
        for line in report.to_text().lines() {
            println!("{}:{line}", trace.display());
        }
    }
    Ok(conforms)
}

/// `lean --out DIR`: for each sound spec that declares a `theorem`, write
/// `MODULE.lean` and `MODULECheck.lean`, copy the proof beside the spec
/// (`outbox.den` -> `outbox.lean`) to `MODULEProof.lean`, and append the row
/// `scripts/lean.py --check DIR` reads. Nothing here runs Lean.
fn lean(args: impl Iterator<Item = std::ffi::OsString>) -> Result<bool, String> {
    let mut expected = "pass";
    let mut out: Option<PathBuf> = None;
    let mut paths = Vec::new();
    let mut options = true;
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        if options && arg == OsStr::new("--") {
            options = false;
        } else if options && arg == OsStr::new("--expect-fail") {
            expected = "fail";
        } else if options && arg == OsStr::new("--out") {
            out = Some(PathBuf::from(args.next().ok_or("--out needs a directory")?));
        } else if options && arg.to_string_lossy().starts_with('-') {
            return Err(format!("unknown option: {}", arg.to_string_lossy()));
        } else {
            paths.push(PathBuf::from(arg));
        }
    }
    let (Some(out), false) = (out, paths.is_empty()) else {
        return Err(USAGE.into());
    };
    let mut files = Vec::new();
    for path in &paths {
        collect(path, &mut files).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    files.sort();
    files.dedup();
    let mut sound = true;
    for path in files {
        if path.extension() != Some(OsStr::new("den")) {
            continue;
        }
        let source =
            fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let resolver = bboxy450_den::file_resolver(&path, None);
        let lean = match bboxy450_den::lean_with(&source, &resolver) {
            Ok(Some(lean)) => lean,
            Ok(None) => continue,
            Err(report) => {
                sound = false;
                for line in report.to_text().lines() {
                    println!("{}:{line}", path.display());
                }
                continue;
            }
        };
        let proof = path.with_extension("lean");
        let Ok(proof_text) = fs::read_to_string(&proof) else {
            sound = false;
            println!(
                "{}:1:1 X905 theorems {} have no proof. Repair: write {} proving each ID_proved : ID_statement in namespace {}",
                path.display(),
                lean.theorems().join(", "),
                proof.display(),
                lean.module
            );
            continue;
        };
        lean.export(&out, &proof_text, expected)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        println!("{} -> {}", path.display(), out.join(&lean.module).display());
    }
    Ok(sound)
}

/// `render --markdown`: one `.md` beside each sound `.den` (or under `--out DIR`,
/// mirroring the input path). A file that is not a previous lowering is kept
/// unless `--overwrite`. Unsound input writes nothing and prints diagnostics.
fn render(args: impl Iterator<Item = std::ffi::OsString>) -> Result<bool, String> {
    let mut markdown = false;
    let mut overwrite = false;
    let mut mermaid = true;
    let mut out: Option<PathBuf> = None;
    let mut paths = Vec::new();
    let mut options = true;
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        if options && arg == OsStr::new("--") {
            options = false;
        } else if options && arg == OsStr::new("--markdown") {
            markdown = true;
        } else if options && arg == OsStr::new("--overwrite") {
            overwrite = true;
        } else if options && arg == OsStr::new("--no-mermaid") {
            mermaid = false;
        } else if options && arg == OsStr::new("--out") {
            out = Some(PathBuf::from(args.next().ok_or("--out needs a directory")?));
        } else if options && arg.to_string_lossy().starts_with('-') {
            return Err(format!("unknown option: {}", arg.to_string_lossy()));
        } else {
            paths.push(PathBuf::from(arg));
        }
    }
    if !markdown || paths.is_empty() {
        return Err(USAGE.into());
    }
    let mut files = Vec::new();
    for path in &paths {
        collect(path, &mut files).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    files.sort();
    files.dedup();
    let mut sound = true;
    for path in files {
        let source =
            fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let target = match &out {
            Some(dir) => {
                // Mirror the path under DIR: relative to the current directory
                // when inside it, else from the filesystem root.
                let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
                let relative = path
                    .strip_prefix(&cwd)
                    .or_else(|_| path.strip_prefix("/"))
                    .or_else(|_| path.strip_prefix("./"))
                    .unwrap_or(&path);
                dir.join(relative)
            }
            None => path.clone(),
        }
        .with_extension("md");
        let resolver = bboxy450_den::file_resolver(&path, None);
        match bboxy450_den::render::render_resolved(&source, mermaid, &resolver) {
            Err(report) => {
                sound = false;
                for line in report.to_text().lines() {
                    println!("{}:{line}", path.display());
                }
            }
            Ok(rendered) => {
                if let Ok(existing) = fs::read_to_string(&target) {
                    let lowering = bboxy450_den::render::embedded(&existing).is_some();
                    if !lowering && !overwrite {
                        return Err(format!(
                            "{}: exists and is not a lowering; pass --overwrite to replace it",
                            target.display()
                        ));
                    }
                    if existing == rendered.markdown {
                        println!("{} unchanged", target.display());
                        continue;
                    }
                }
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|error| format!("{}: {error}", parent.display()))?;
                }
                fs::write(&target, &rendered.markdown)
                    .map_err(|error| format!("{}: {error}", target.display()))?;
                println!(
                    "{} <- {} {}",
                    target.display(),
                    rendered.module,
                    &rendered.source_sha256[..12]
                );
            }
        }
    }
    Ok(sound)
}

/// Today's date in UTC as `YYYY-MM-DD` (days-to-civil, Howard Hinnant's algorithm).
fn today() -> String {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// `evidence`: check the `evidence` lines of every record under the paths against
/// the files under `--root` (default: the current directory). Prints one line for
/// each thing that needs a look and nothing for records whose sources are unchanged,
/// then one JSON line with the four-state score: the last stdout line a locked
/// `loop.run` scorer reads. `--check` exits 1 when anything needed a look.
/// `--hash LOCATOR` prints the locator with the hash of its lines now, to paste.
fn evidence(mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<bool, String> {
    use bboxy450_den::evidence::{Evidence, Score, State, audit};
    let (mut check, mut root, mut day) = (false, PathBuf::from("."), today());
    let (mut hashes, mut paths) = (Vec::new(), Vec::new());
    while let Some(arg) = args.next() {
        let mut value = |what: &str| {
            args.next()
                .map(|v| v.to_string_lossy().into_owned())
                .ok_or(format!("{what} needs a value"))
        };
        match arg.to_string_lossy().as_ref() {
            "--check" => check = true,
            "--root" => root = PathBuf::from(value("--root")?),
            "--today" => day = value("--today")?,
            "--hash" => hashes.push(value("--hash")?),
            option if option.starts_with('-') => return Err(format!("unknown option: {option}")),
            path => paths.push(PathBuf::from(path)),
        }
    }
    if !hashes.is_empty() {
        for text in hashes {
            let evidence = Evidence::parse(&text).ok_or(format!("{text}: not an evidence locator"))?;
            let digest = evidence
                .digest(&root)
                .ok_or(format!("{}: no such lines under {}", evidence.locator(), root.display()))?;
            println!("{}@{digest}", evidence.locator());
        }
        return Ok(true);
    }
    if paths.is_empty() {
        return Err(USAGE.into());
    }
    let mut files = Vec::new();
    for path in &paths {
        collect(path, &mut files).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    files.sort();
    files.dedup();
    // A path missing now is stale if Git ever had it, invented if not.
    let existed = |path: &str| {
        std::process::Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["log", "-1", "--format=%H", "--", path])
            .output()
            .is_ok_and(|out| out.status.success() && !out.stdout.is_empty())
    };
    let (mut score, mut flagged) = (Score::default(), 0usize);
    for file in files {
        // A machine spec or an unsound record has no header fields to audit: `check` reports those.
        let Ok(records) = fs::read_to_string(&file).map_err(drop).and_then(|s| bboxy450_den::load(&s).map_err(drop)) else {
            continue;
        };
        for record in &records {
            let audit = audit(record, &root, &existed);
            score.add(&audit);
            let name = file.display();
            for line in &audit.malformed {
                println!("{name}:{line}: evidence is not a locator (path#L1-L9@hash)");
            }
            for claim in &audit.claims {
                if matches!(claim.state, State::Stale | State::Invented) {
                    println!(
                        "{name}:{}: {} evidence {} (recorded {}, now {})",
                        claim.line,
                        claim.state.name(),
                        claim.evidence.locator(),
                        claim.evidence.hash.as_deref().unwrap_or("-"),
                        claim.evidence.digest(&root).as_deref().unwrap_or("gone"),
                    );
                }
            }
            if audit.expired(&day) {
                println!("{name}: stale_after {} has passed", audit.stale_after.as_deref().unwrap_or(""));
            }
            if audit.overclaims() {
                println!("{name}: verified is stronger than its evidence: it needs every evidence line supported, and at least one");
            }
            flagged += usize::from(audit.drifted(&day) || audit.overclaims());
        }
    }
    println!("{}", score.json());
    Ok(!(check && flagged > 0))
}

fn graph(mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<bool, String> {
    use std::collections::BTreeMap;
    let root = args
        .next()
        .and_then(|v| v.into_string().ok())
        .ok_or(USAGE)?;
    let mut files = BTreeMap::from([(root.clone(), root.clone())]);
    let mut choices = BTreeMap::new();
    while let Some(option) = args.next() {
        let key = args
            .next()
            .and_then(|v| v.into_string().ok())
            .ok_or(USAGE)?;
        let value = args
            .next()
            .and_then(|v| v.into_string().ok())
            .ok_or(USAGE)?;
        let table = match option.to_str() {
            Some("--bind") => &mut files,
            Some("--choose") => &mut choices,
            _ => return Err(USAGE.into()),
        };
        if table.insert(key.clone(), value).is_some() {
            return Err(format!("duplicate binding for {key}"));
        }
    }
    match bboxy450_den::graph::compile_bundle(
        &root,
        |id, _| {
            fs::read_to_string(files.get(id).ok_or("unbound input")?).map_err(|e| e.to_string())
        },
        |q| {
            choices
                .get(q)
                .cloned()
                .ok_or_else(|| format!("selection required for {q}"))
        },
        |name| {
            use std::io::Read;
            let base = fs::canonicalize(&root).map_err(|e| e.to_string())?;
            let dir = base.parent().ok_or("missing bundle root")?;
            let path = dir.join(name).canonicalize().map_err(|e| e.to_string())?;
            if !path.starts_with(dir) || !path.is_file() {
                return Err("expected file within bundle".into());
            }
            let mut bytes = Vec::new();
            const LIMIT: u64 = 32 << 20;
            fs::File::open(path)
                .map_err(|e| e.to_string())?
                .take(LIMIT + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            if bytes.len() as u64 > LIMIT {
                return Err("attachment exceeds 32 MiB".into());
            }
            Ok(bytes)
        },
    ) {
        Ok(json) => {
            println!("{json}");
            Ok(true)
        }
        Err(error) => {
            eprintln!("{error}");
            Ok(false)
        }
    }
}

mod distill;
mod standalone;

fn run() -> Result<bool, String> {
    let mut args = std::env::args_os().skip(1);
    match args.next() {
        Some(verb) if verb == OsStr::new("init") => {
            let global = match args.next() {
                None => false,
                Some(flag) if flag == "--skill" && args.next().is_none() => true,
                _ => return Err(USAGE.into()),
            };
            return standalone::init(global).map(|()| true).map_err(|e| e.to_string());
        }
        Some(verb) if verb == OsStr::new("mcp") && args.next().is_none() => {
            return standalone::serve().map(|()| true).map_err(|e| e.to_string());
        }
        Some(verb) if verb == OsStr::new("--version") => {
            println!("bboxy450-den {}", env!("CARGO_PKG_VERSION"));
            return Ok(true);
        }
        Some(verb) if verb == OsStr::new("--help") => {
            println!("{USAGE}");
            return Ok(true);
        }
        Some(verb) if verb == OsStr::new("distill") => return distill::run(args),
        Some(verb) if verb == OsStr::new("graph") => return graph(args),
        Some(verb) if verb == OsStr::new("next") => {
            let spec = fs::read_to_string(args.next().ok_or(USAGE)?).map_err(|e| e.to_string())?;
            let trace = args
                .next()
                .map(fs::read_to_string)
                .transpose()
                .map_err(|e| e.to_string())?
                .unwrap_or_default();
            if args.next().is_some() {
                return Err(USAGE.into());
            }
            return match bboxy450_den::next(&spec, &trace) {
                Ok(json) => {
                    println!("{json}");
                    Ok(true)
                }
                Err(report) => {
                    eprintln!("{}", report.to_text());
                    Ok(false)
                }
            };
        }
        Some(verb) if verb == OsStr::new("check") => {}
        Some(verb) if verb == OsStr::new("render") => return render(args),
        Some(verb) if verb == OsStr::new("lean") => return lean(args),
        Some(verb) if verb == OsStr::new("replay") => return replay(args),
        Some(verb) if verb == OsStr::new("evidence") => return evidence(args),
        _ => return Err(USAGE.into()),
    }
    let mut json = false;
    let mut root: Option<PathBuf> = None;
    let mut paths = Vec::new();
    let mut options = true;
    while let Some(arg) = args.next() {
        if options && arg == OsStr::new("--") {
            options = false;
        } else if options && arg == OsStr::new("--json") {
            json = true;
        } else if options && arg == OsStr::new("--root") {
            root = Some(PathBuf::from(
                args.next().ok_or("--root needs a directory")?,
            ));
        } else if options && arg.to_string_lossy().starts_with('-') {
            return Err(format!("unknown option: {}", arg.to_string_lossy()));
        } else {
            paths.push(PathBuf::from(arg));
        }
    }
    if paths.is_empty() {
        return Err(USAGE.into());
    }
    // Every path is checked and reported: one unreadable or unsound file
    // never hides the others.
    let mut unreadable = 0;
    let mut files = Vec::new();
    for path in paths {
        if let Err(error) = collect(&path, &mut files) {
            eprintln!("{}: {error}", path.display());
            unreadable += 1;
        }
    }
    files.sort();
    files.dedup();
    if files.is_empty() && unreadable == 0 {
        return Err("no .den files found".into());
    }
    let (mut sound, mut unsound, mut states, mut transitions) = (0usize, 0usize, 0, 0);
    let mut noun = "spec";
    for path in files {
        let source = match fs::read_to_string(&path) {
            Ok(source) => source,
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                unreadable += 1;
                continue;
            }
        };
        let resolver = bboxy450_den::file_resolver(&path, root.as_deref());
        let report = bboxy450_den::check_with(&source, &resolver);
        if report.is_sound() {
            sound += 1;
        } else {
            unsound += 1;
        }
        for record in &report.records {
            states += record.states;
            transitions += record.transitions;
            if record.kind != "spec" {
                noun = "record";
            }
        }
        if json {
            println!(
                "{{\"path\":{},\"report\":{}}}",
                json_string(&path.to_string_lossy()),
                report.to_json()
            );
        } else {
            for line in report.to_text().lines() {
                println!("{}:{line}", path.display());
            }
        }
    }
    // One line says what was checked, so a clean run is not mistaken for no run.
    if !json && unsound > 0 {
        println!("{sound} sound, {unsound} unsound");
    } else if !json {
        println!(
            "{sound} {noun}{} sound ({} states, {} transitions)",
            if sound == 1 { "" } else { "s" },
            grouped(states),
            grouped(transitions)
        );
    }
    if unreadable > 0 {
        return Err(format!("{unreadable} path(s) could not be read"));
    }
    Ok(unsound == 0)
}

/// `1234567` as `1,234,567`.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}
