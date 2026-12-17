// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Evidence a record cites, checked against the source it names.
//!
//! A record states where its facts come from, one `evidence` line each:
//!
//! ```text
//! evidence "crates/bbt-mux/src/phone_door.rs#L392-L407@3fa1c09be2d4"
//! verified date"2026-12-17"
//! stale_after date"2027-06-01"
//! ```
//!
//! The locator is a repository path, an optional `#L<first>-L<last>` line range and
//! `@` the first twelve hex digits of the SHA-256 of those lines as the author saw
//! them (`bboxy450-den evidence --hash LOCATOR` prints it). Checking needs no model:
//! hash the lines again and compare. Each line ends in exactly one [`State`], so the
//! records whose sources moved are found without reading the others.
//!
//! Inspired by: OpenWiki's Grounded Claims and LEDGER evaluation,
//! https://github.com/langchain-ai/openwiki (MIT). No code was copied.
#![allow(
    clippy::disallowed_methods,
    reason = "Standalone checker: synchronous file reads, no UI thread exists here."
)]
use crate::record::{Record, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

/// One `evidence` locator: `path`, `path#L3`, `path#L3-L9`, each optionally `@hash`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    pub path: String,
    /// One-based, inclusive.
    pub lines: Option<(usize, usize)>,
    /// The digest the author recorded; `None` is evidence nobody has checked.
    pub hash: Option<String>,
}

impl Evidence {
    /// `None` for text that is not a locator: an empty, absolute or `..` path, or a
    /// line range that is not `L<first>` or `L<first>-L<last>` with first ≤ last.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (rest, hash) = match text.rsplit_once('@') {
            Some((rest, hash)) if !hash.is_empty() && hash.bytes().all(|b| b.is_ascii_hexdigit()) => {
                (rest, Some(hash.to_ascii_lowercase()))
            }
            Some(_) => return None,
            None => (text, None),
        };
        let (path, lines) = match rest.split_once("#L") {
            Some((path, range)) => {
                let (first, last) = range.split_once("-L").unwrap_or((range, range));
                let (first, last) = (first.parse().ok()?, last.parse().ok()?);
                if first == 0 || last < first {
                    return None;
                }
                (path, Some((first, last)))
            }
            None => (rest, None),
        };
        let sound = !path.is_empty()
            && !path.starts_with('/')
            && !path.contains(char::is_whitespace)
            && path.split('/').all(|part| !part.is_empty() && part != "..");
        sound.then(|| Self {
            path: path.to_owned(),
            lines,
            hash,
        })
    }

    /// The locator without its hash.
    pub fn locator(&self) -> String {
        match self.lines {
            None => self.path.clone(),
            Some((first, last)) if first == last => format!("{}#L{first}", self.path),
            Some((first, last)) => format!("{}#L{first}-L{last}", self.path),
        }
    }

    /// Twelve hex digits of the SHA-256 of the cited lines under `root` now, joined
    /// with `\n` (so line endings do not count). `None` when the file cannot be read
    /// as text or is shorter than the range.
    pub fn digest(&self, root: &Path) -> Option<String> {
        let text = std::fs::read_to_string(root.join(&self.path)).ok()?;
        let lines: Vec<&str> = text.lines().collect();
        let (first, last) = self.lines.unwrap_or((1, lines.len().max(1)));
        let cited = lines.get(first - 1..last.min(lines.len().max(1)).max(first))?;
        if self.lines.is_some_and(|(_, last)| last > lines.len()) {
            return None;
        }
        let digest = Sha256::digest(cited.join("\n").as_bytes());
        Some(digest[..6].iter().map(|byte| format!("{byte:02x}")).collect())
    }
}

/// What the source says about one evidence line now. Exactly one holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The cited lines hash to what the author recorded.
    Supported,
    /// The source was there and has changed, moved or been removed.
    Stale,
    /// A hash is recorded for a path this repository never had.
    Invented,
    /// No hash was recorded: nobody has checked this line.
    Unverified,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::Stale => "stale",
            Self::Invented => "invented",
            Self::Unverified => "unverified",
        }
    }
}

/// The state of `evidence` under `root`. `existed` answers whether a path that is
/// missing now was ever in the repository (the CLI asks Git): it separates a stale
/// line from an invented one.
pub fn state(evidence: &Evidence, root: &Path, existed: &dyn Fn(&str) -> bool) -> State {
    let Some(hash) = &evidence.hash else {
        return State::Unverified;
    };
    if evidence.digest(root).as_ref() == Some(hash) {
        State::Supported
    } else if root.join(&evidence.path).is_file() || existed(&evidence.path) {
        State::Stale
    } else {
        State::Invented
    }
}

/// One `evidence` line of a record, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    pub evidence: Evidence,
    /// One-based line of the field in the record.
    pub line: u32,
    pub state: State,
}

/// A record's evidence, its `verified` and `stale_after` dates, all as written.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Audit {
    pub claims: Vec<Claim>,
    /// Lines of `evidence` fields that are not locators.
    pub malformed: Vec<u32>,
    pub verified: Option<String>,
    pub stale_after: Option<String>,
}

fn plain(value: &Value) -> String {
    match value {
        Value::Text(text) | Value::Block(text) | Value::Raw(text) => text.trim().to_owned(),
        Value::Tagged { value, .. } => value.trim().to_owned(),
        other => other.text(),
    }
}

/// Check every `evidence` line of `record` against the files under `root`.
pub fn audit(record: &Record, root: &Path, existed: &dyn Fn(&str) -> bool) -> Audit {
    let mut audit = Audit::default();
    for field in &record.fields {
        match field.name.as_str() {
            "evidence" => match Evidence::parse(&plain(&field.value)) {
                Some(evidence) => audit.claims.push(Claim {
                    state: state(&evidence, root, existed),
                    evidence,
                    line: field.line,
                }),
                None => audit.malformed.push(field.line),
            },
            "verified" => audit.verified = Some(plain(&field.value)),
            "stale_after" => audit.stale_after = Some(plain(&field.value)),
            _ => {}
        }
    }
    audit
}

impl Audit {
    fn supported(&self) -> usize {
        self.claims.iter().filter(|claim| claim.state == State::Supported).count()
    }
    /// `stale_after` is a `YYYY-MM-DD` date before `today`.
    pub fn expired(&self, today: &str) -> bool {
        self.stale_after.as_deref().is_some_and(|date| date < today)
    }
    /// The record needs a look: a source changed or vanished, a line is not a
    /// locator, or its `stale_after` date has passed. Unverified lines are a
    /// worklist, not drift.
    pub fn drifted(&self, today: &str) -> bool {
        self.expired(today)
            || !self.malformed.is_empty()
            || self.claims.iter().any(|claim| matches!(claim.state, State::Stale | State::Invented))
    }
    /// `verified` is written but not earned: it needs at least one evidence line
    /// and every line supported. The label is then stronger than its evidence.
    pub fn overclaims(&self) -> bool {
        self.verified.is_some() && (self.claims.is_empty() || self.supported() != self.claims.len())
    }
    /// Verified, earned, and not past `stale_after`.
    pub fn current(&self, today: &str) -> bool {
        self.verified.is_some() && !self.overclaims() && !self.drifted(today)
    }
}

/// Evidence lines by state over any number of records: one denominator, four rates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Score {
    pub supported: usize,
    pub stale: usize,
    pub invented: usize,
    pub unverified: usize,
}

impl Score {
    pub fn add(&mut self, audit: &Audit) {
        for claim in &audit.claims {
            *match claim.state {
                State::Supported => &mut self.supported,
                State::Stale => &mut self.stale,
                State::Invented => &mut self.invented,
                State::Unverified => &mut self.unverified,
            } += 1;
        }
    }
    pub fn total(&self) -> usize {
        self.supported + self.stale + self.invented + self.unverified
    }
    /// The supported rate, 0 to 1; 0 with no evidence at all.
    pub fn metric(&self) -> f64 {
        match self.total() {
            0 => 0.0,
            total => self.supported as f64 / total as f64,
        }
    }
    /// One JSON line: the `{"metric": number}` a locked scorer ends with
    /// (`loop.run`), and the four counts behind it.
    pub fn json(&self) -> String {
        format!(
            "{{\"metric\":{:.4},\"supported\":{},\"stale\":{},\"invented\":{},\"unverified\":{}}}",
            self.metric(),
            self.supported,
            self.stale,
            self.invented,
            self.unverified
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(files: &[(&str, &str)]) -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "bboxy450-den-evidence-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }
    fn record(fields: &str) -> Record {
        let source = format!("module specs.door\n\nspec Door {{\n  intent \"x\"\n{fields}}}\n");
        crate::load(&source).unwrap().remove(0)
    }
    const NEVER: &dyn Fn(&str) -> bool = &|_| false;

    #[test]
    fn locators_parse_and_print_and_nonsense_is_refused() {
        let full = Evidence::parse("src/a.rs#L2-L3@00AAbbccddee").unwrap();
        assert_eq!((full.path.as_str(), full.lines), ("src/a.rs", Some((2, 3))));
        assert_eq!(full.hash.as_deref(), Some("00aabbccddee"));
        assert_eq!(full.locator(), "src/a.rs#L2-L3");
        assert_eq!(Evidence::parse("src/a.rs#L7").unwrap().locator(), "src/a.rs#L7");
        assert_eq!(Evidence::parse("src/a.rs").unwrap().hash, None);
        for bad in ["", "/etc/passwd", "../a.rs", "a.rs#L0", "a.rs#L5-L2", "a.rs#Lx", "a.rs@zz", "a b.rs", "a.rs@"] {
            assert_eq!(Evidence::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn each_evidence_line_ends_in_exactly_one_state() {
        let dir = root(&[("src/a.rs", "one\ntwo\nthree\n")]);
        let cited = Evidence::parse("src/a.rs#L2-L3").unwrap();
        let hash = cited.digest(&dir).unwrap();
        assert_eq!(hash.len(), 12);
        let with = |text: &str| Evidence::parse(text).unwrap();
        let stamped = with(&format!("src/a.rs#L2-L3@{hash}"));
        assert_eq!(state(&stamped, &dir, NEVER), State::Supported);
        assert_eq!(state(&cited, &dir, NEVER), State::Unverified);
        // Lines above the range may change freely; the cited lines may not.
        std::fs::write(dir.join("src/a.rs"), "ONE\ntwo\nthree\n").unwrap();
        assert_eq!(state(&stamped, &dir, NEVER), State::Supported);
        std::fs::write(dir.join("src/a.rs"), "one\ntwo\nthr33\n").unwrap();
        assert_eq!(state(&stamped, &dir, NEVER), State::Stale);
        // A line inserted above moves the range: the same words, another place.
        std::fs::write(dir.join("src/a.rs"), "zero\none\ntwo\nthree\n").unwrap();
        assert_eq!(state(&stamped, &dir, NEVER), State::Stale);
        // A range past the end of the file is stale, not a panic.
        assert_eq!(state(&with(&format!("src/a.rs#L9-L12@{hash}")), &dir, NEVER), State::Stale);
        // A missing path is stale when the repository once had it, invented when not.
        let gone = with(&format!("src/gone.rs#L1@{hash}"));
        assert_eq!(state(&gone, &dir, &|path| path == "src/gone.rs"), State::Stale);
        assert_eq!(state(&gone, &dir, NEVER), State::Invented);
        // Line endings do not count.
        std::fs::write(dir.join("src/a.rs"), "one\r\ntwo\r\nthree\r\n").unwrap();
        assert_eq!(state(&stamped, &dir, NEVER), State::Supported);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn evidence_drift_names_only_the_records_whose_sources_moved() {
        let dir = root(&[("src/a.rs", "alpha\nbeta\n"), ("src/b.rs", "gamma\n")]);
        let hash = |text: &str| Evidence::parse(text).unwrap().digest(&dir).unwrap();
        let (a, b) = (hash("src/a.rs#L1"), hash("src/b.rs"));
        let quiet = record(&format!(
            "  evidence \"src/a.rs#L1@{a}\"\n  evidence \"src/b.rs@{b}\"\n  verified date\"2026-12-17\"\n  stale_after date\"2027-01-01\"\n"
        ));
        let today = "2026-12-17";
        let before = audit(&quiet, &dir, NEVER);
        assert_eq!(before.claims.len(), 2, "evidence may repeat");
        assert!(before.current(today) && !before.drifted(today) && !before.overclaims());

        // One source changes: that record drifts and its verified stamp is no longer earned.
        std::fs::write(dir.join("src/b.rs"), "delta\n").unwrap();
        let after = audit(&quiet, &dir, NEVER);
        assert_eq!(after.claims[0].state, State::Supported);
        assert_eq!(after.claims[1].state, State::Stale);
        assert!(after.drifted(today) && after.overclaims() && !after.current(today));
        // A record citing only the untouched file stays quiet: nobody is woken for it.
        let other = record(&format!("  evidence \"src/a.rs#L1@{a}\"\n"));
        assert!(!audit(&other, &dir, NEVER).drifted(today));

        // Past stale_after the record is not current even with every source unchanged.
        std::fs::write(dir.join("src/b.rs"), "gamma\n").unwrap();
        let fresh = audit(&quiet, &dir, NEVER);
        assert!(fresh.current("2027-01-01") && !fresh.current("2027-01-02"));
        assert!(fresh.drifted("2027-01-02"));

        // Verified needs evidence: none, or an unchecked line, is an overclaim.
        assert!(audit(&record("  verified date\"2026-12-17\"\n"), &dir, NEVER).overclaims());
        let unchecked = audit(&record("  evidence \"src/a.rs#L1\"\n  verified date\"2026-12-17\"\n"), &dir, NEVER);
        assert!(unchecked.overclaims() && !unchecked.drifted(today), "unverified is a worklist, not drift");
        // A line that is not a locator is reported, never dropped.
        assert_eq!(audit(&record("  evidence \"see the code\"\n"), &dir, NEVER).malformed.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_evidence_score_is_four_counts_over_one_denominator() {
        let dir = root(&[("a.rs", "x\n")]);
        let a = Evidence::parse("a.rs").unwrap().digest(&dir).unwrap();
        let rec = record(&format!(
            "  evidence \"a.rs@{a}\"\n  evidence \"a.rs#L1@000000000000\"\n  evidence \"never.rs@{a}\"\n  evidence \"a.rs#L1\"\n"
        ));
        let mut score = Score::default();
        assert_eq!(score.metric(), 0.0, "no evidence scores zero");
        score.add(&audit(&rec, &dir, NEVER));
        assert_eq!(score, Score { supported: 1, stale: 1, invented: 1, unverified: 1 });
        assert_eq!(score.total(), 4);
        assert_eq!(score.json(), r#"{"metric":0.2500,"supported":1,"stale":1,"invented":1,"unverified":1}"#);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
