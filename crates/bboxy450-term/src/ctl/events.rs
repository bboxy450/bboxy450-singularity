// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Browse retained pages with the CLI's own stream cursor. Never attach or ACK.
use super::*;
use super::{Client, PAGE, TIMEOUT, TIMEOUT_PREFIX, Ulid, Value, json};
use std::{
    io::Write,
    time::{Duration, Instant},
};

pub(super) struct Progress {
    stream: String,
    after: u64,
}
impl Progress {
    pub(super) fn new(stream: String, after: u64) -> Self {
        Self { stream, after }
    }
    pub(super) fn error(&self, line: &mut Value) {
        line["stream"] = json!(self.stream);
        line["seq"] = json!(self.after);
        line["next_since"] = json!(self.after);
        let hint = line["error"]["hint"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        line["error"]["hint"] = json!(format!(
            "{hint}; events streams lists readable names; resume the selected stream at --since {}",
            self.after
        ));
    }
}

pub(super) fn tail(
    client: &mut Client,
    op: Ulid,
    progress: &mut Progress,
    subject: Option<&str>,
    until_match: bool,
    timeout: Duration,
    out: &mut dyn Write,
) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    budget(client, deadline, op)?;
    let streams = client
        .event_streams()
        .map_err(|e| read_error(e, deadline, op))?;
    if !streams.contains(&progress.stream) {
        return Err("unknown retained stream; events streams lists readable names".into());
    }
    let mut count = 0u64;
    loop {
        budget(client, deadline, op)?;
        let start = progress.after;
        let wait = until_match.then(|| {
            deadline.saturating_duration_since(Instant::now())
                .as_millis().clamp(1, 10_000) as u64
        });
        let (page, next, through) = client
            .events_page_wait(&progress.stream, start, PAGE, wait)
            .map_err(|e| read_error(e, deadline, op))?;
        if through < start || next.is_some_and(|n| n != through || n <= start) {
            return Err("invalid retained event page cursor".into());
        }
        for event in page {
            if event.seq <= progress.after || event.seq > through {
                return Err("invalid retained event sequence".into());
            }
            if subject.is_none_or(|pattern| bbt_mux::bus::matches(pattern, &event.subject)) {
                writeln!(
                    out,
                    "{}",
                    json!({"ok":true,"op":op,"stream":progress.stream,
                    "seq":event.seq,"event":event})
                )
                .map_err(|e| e.to_string())?;
                count += 1;
                if until_match {
                    progress.after = event.seq;
                    break;
                }
            }
            progress.after = event.seq;
        }
        // A filtered final page still advances past every scanned row.
        if !until_match || count == 0 {
            progress.after = through;
        }
        out.flush().map_err(|e| e.to_string())?;
        if (until_match && count > 0) || (!until_match && next.is_none()) {
            writeln!(
                out,
                "{}",
                json!({"ok":true,"op":op,"stream":progress.stream,
                "seq":progress.after,"next_since":progress.after,"done":true,
                "data":{"stream":progress.stream,"next_since":progress.after,"events":count}})
            )
            .map_err(|e| e.to_string())?;
            return out.flush().map_err(|e| e.to_string());
        }
    }
}

fn exhausted(op: Ulid) -> String {
    format!("{TIMEOUT_PREFIX}{op}\nevents tail reached its read budget; resume from next_since")
}
fn read_error(error: String, deadline: Instant, op: Ulid) -> String {
    if Instant::now() >= deadline {
        exhausted(op)
    } else {
        error
    }
}
fn budget(client: &Client, deadline: Instant, op: Ulid) -> Result<(), String> {
    let remaining = deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| exhausted(op))?
        .min(TIMEOUT);
    client
        .reader
        .get_ref()
        .set_read_timeout(Some(remaining))
        .map_err(|e| e.to_string())?;
    client
        .writer
        .set_write_timeout(Some(remaining))
        .map_err(|e| e.to_string())
}

/// This noun's rows of [`super::VERBS`], in parse order.
pub(super) const VERBS: &[super::Verb] = &[
    ("events", "streams", "EventsStreams"),
    ("events", "tail", "EventsRead"),
];

/// This noun's `Command` variants, spliced into the flat enum by `commands` in `ctl.rs`.
macro_rules! events_commands {
    ($cb:ident, $rest:tt [$($acc:tt)*] $($head:tt)*) => {
        $cb!(@next $rest [$($acc)* "events": [
            EventsStreams,
            EventsTail {
                stream: String,
                since: u64,
                subject: Option<String>,
                until_match: bool,
                timeout: Duration,
            },
        ]] $($head)*);
    };
}
pub(super) use events_commands;

/// `ctl events …` and its pre-grammar aliases, parsed into this noun's commands; `None`
/// when the words are not this noun's.
pub(super) fn parse(words: &[&str], cx: &super::ParseCx) -> Result<Option<Command>, String> {
    let flags = cx.flags;
    let flag = |name: &str| flags.get(name).cloned();
    Ok(Some(match *words {
        ["events", "streams"] => Command::EventsStreams,
        ["events", "tail"] => {
            let stream = flag("stream").filter(|s| !s.is_empty() && s.len() <= 128)
            .ok_or_else(|| format!("{USAGE_PREFIX}events tail requires --stream NAME (events streams lists names)"))?;
            let since = flag("since")
                .map(|s| {
                    s.parse::<u64>()
                        .map_err(|_| format!("{USAGE_PREFIX}--since requires a stream sequence"))
                })
                .transpose()?
                .unwrap_or(0);
            let subject = flag("subject");
            if subject
                .as_ref()
                .is_some_and(|s| s.is_empty() || s.len() > 256)
            {
                return Err(format!(
                    "{USAGE_PREFIX}--subject requires a nonempty subject glob up to 256 bytes"
                ));
            }
            let timeout = flag("timeout")
                .map(|s| {
                    s.parse::<u64>()
                        .ok()
                        .filter(|ms| (1..=3_600_000).contains(ms))
                        .ok_or_else(|| format!("{USAGE_PREFIX}--timeout: 1 to 3600000 ms"))
                })
                .transpose()?
                .unwrap_or(30_000);
            let until_match = match flag("until").as_deref() {
                None => false,
                Some("match") if subject.as_deref().is_some_and(|s| bbt_mux::bus::validate_subject(s, true).is_ok()) => true,
                _ => return Err(format!("{USAGE_PREFIX}--until match requires a valid --subject glob")),
            };
            Command::EventsTail {
                until_match,
                stream,
                since,
                subject,
                timeout: Duration::from_millis(timeout),
            }
        }
        _ => return Ok(None),
    }))
}

/// This noun's noun-verb commands, run on the admitted connection; prints the one reply.
pub(super) fn run_verb(cx: super::VerbCx<'_>, command: Command) -> Result<(), String> {
    let super::VerbCx {
        mut client,
        tail,
        mut out,
        noun,
        verb,
        id,
        human,
        ..
    } = cx;
    let data = match command {
        Command::EventsStreams => json!({"streams":client.event_streams()?}),
        Command::EventsTail {
            subject, until_match, timeout, ..
        } => {
            return events::tail(
                &mut client,
                id,
                tail.as_mut().expect("tail progress"),
                subject.as_deref(),
                until_match,
                timeout,
                &mut out,
            );
        }
        command => super::flat_reply(&mut client, command, verb)?,
    };
    super::print_reply(out, noun, verb, id, data, human)
}

/// One parse sample per verb of this noun's table (the verb gate in ctl.rs's tests).
#[cfg(test)]
pub(super) const PARSE_SAMPLES: &[&str] = &["events streams", "events tail --stream account"];
