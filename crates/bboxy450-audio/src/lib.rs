// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Sound for the bboxy450 suite: the one home for code that listens or speaks.
//!
//! Today it turns speech into text on this machine. [`Transcriber`] is the trait a
//! speech-to-text backend implements, and [`WhisperCpp`] is the first backend: the
//! `whisper-cli` process of whisper.cpp. Speech generation and streaming for
//! real-time conversation are further traits beside it, added when a caller exists.

#![expect(
    clippy::disallowed_methods,
    reason = "a blocking library: each call reads one file and waits on one bounded process; callers run it off their event loop"
)]

pub mod wav;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What was said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcript {
    pub text: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The file is not speech audio a backend here accepts; the text says why.
    Audio(String),
    /// The backend could not be started or reported a failure.
    Backend(String),
    /// The backend ran far longer than the audio and was stopped.
    TimedOut,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Audio(why) => write!(f, "audio not accepted: {why}"),
            Self::Backend(why) => write!(f, "speech backend failed: {why}"),
            Self::TimedOut => write!(f, "speech backend took too long and was stopped"),
        }
    }
}

impl std::error::Error for Error {}

/// A speech-to-text backend. `wav` is 16 kHz mono 16-bit PCM (see [`wav::speech`]).
pub trait Transcriber {
    fn transcribe(&self, wav: &Path) -> Result<Transcript, Error>;
}

/// whisper.cpp, run as its `whisper-cli` process on one recording at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhisperCpp {
    pub binary: PathBuf,
    pub model: PathBuf,
    /// A language code such as `en`, or `auto` to detect it from the audio.
    pub language: String,
}

/// Models from most to least accurate; the first one present is used.
const MODELS: [&str; 6] = [
    "large-v3-turbo",
    "large-v3",
    "medium",
    "small",
    "base",
    "tiny",
];

impl WhisperCpp {
    /// The `whisper-cli` the app bundles beside its own executable, else one on
    /// PATH or from Homebrew, and the best model in `model_dir`; `None` when
    /// either is missing.
    pub fn find(model_dir: &Path) -> Option<Self> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let bundled = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.to_path_buf()));
        let binary = bundled
            .into_iter()
            .chain(std::env::split_paths(&path))
            .chain(["/opt/homebrew/bin".into(), "/usr/local/bin".into()])
            .map(|dir| dir.join("whisper-cli"))
            .find(|candidate| candidate.is_file())?;
        Some(Self {
            binary,
            model: Self::model(model_dir)?,
            language: "auto".into(),
        })
    }

    /// The most accurate `ggml-*.bin` in `dir`.
    pub fn model(dir: &Path) -> Option<PathBuf> {
        let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
            .ok()?
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("ggml-") && name.ends_with(".bin"))
            })
            .collect();
        found.sort();
        let rank = |path: &PathBuf| {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            let stem = &name["ggml-".len()..name.len() - ".bin".len()];
            MODELS
                .iter()
                .position(|model| stem == *model)
                .or_else(|| MODELS.iter().position(|model| stem.starts_with(model)))
                .unwrap_or(MODELS.len())
        };
        found.into_iter().min_by_key(rank)
    }
}

/// Lines whisper.cpp prints for silence or noise, not speech.
fn spoken(line: &str) -> bool {
    let line = line.trim();
    !(line.is_empty()
        || (line.starts_with('[') && line.ends_with(']'))
        || (line.starts_with('(') && line.ends_with(')')))
}

/// One line of text from the backend's output.
fn clean(output: &str) -> String {
    output
        .lines()
        .filter(|line| spoken(line))
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

impl Transcriber for WhisperCpp {
    fn transcribe(&self, wav: &Path) -> Result<Transcript, Error> {
        let seconds = wav::speech(wav)?;
        // Generous for a cold model load, bounded for a wedged process.
        let limit = Duration::from_secs_f64(60. + seconds * 10.);
        let mut child = std::process::Command::new(&self.binary)
            .arg("-m")
            .arg(&self.model)
            .arg("-f")
            .arg(wav)
            .args(["-l", &self.language, "-nt", "-np"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|error| Error::Backend(format!("{}: {error}", self.binary.display())))?;
        // Read both pipes on their own threads so a chatty backend never blocks.
        let read = |mut pipe: Box<dyn std::io::Read + Send>| {
            std::thread::spawn(move || {
                let mut text = String::new();
                let _ = std::io::Read::read_to_string(&mut pipe, &mut text);
                text
            })
        };
        let stdout = read(Box::new(child.stdout.take().expect("piped stdout")));
        let stderr = read(Box::new(child.stderr.take().expect("piped stderr")));
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() >= limit => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(Error::TimedOut);
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(error) => return Err(Error::Backend(error.to_string())),
            }
        };
        let (out, err) = (
            stdout.join().unwrap_or_default(),
            stderr.join().unwrap_or_default(),
        );
        if !status.success() {
            let why = err.lines().last().unwrap_or("no message").trim().to_owned();
            return Err(Error::Backend(format!("{status}: {why}")));
        }
        Ok(Transcript { text: clean(&out) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in `whisper-cli`: a shell script with the same arguments.
    fn backend(dir: &Path, script: &str) -> WhisperCpp {
        let binary = dir.join("whisper-cli");
        std::fs::write(&binary, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        WhisperCpp {
            binary,
            model: dir.join("ggml-base.bin"),
            language: "auto".into(),
        }
    }

    #[test]
    fn output_becomes_one_line_without_noise_markers() {
        assert_eq!(
            clean("\n  Hello there,\n [BLANK_AUDIO]\n (wind blowing)\n  land   it. \n"),
            "Hello there, land it."
        );
        assert_eq!(clean("[BLANK_AUDIO]\n"), "");
    }

    #[test]
    fn the_most_accurate_model_present_is_chosen() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(WhisperCpp::model(dir.path()), None);
        for name in [
            "ggml-base.en.bin",
            "ggml-small.bin",
            "notes.txt",
            "ggml-odd.bin",
        ] {
            std::fs::write(dir.path().join(name), b"").unwrap();
        }
        assert_eq!(
            WhisperCpp::model(dir.path()),
            Some(dir.path().join("ggml-small.bin"))
        );
        std::fs::write(dir.path().join("ggml-large-v3-turbo.bin"), b"").unwrap();
        std::fs::write(dir.path().join("ggml-large-v3.bin"), b"").unwrap();
        assert_eq!(
            WhisperCpp::model(dir.path()),
            Some(dir.path().join("ggml-large-v3-turbo.bin"))
        );
    }

    #[test]
    fn a_recording_goes_through_the_process_and_comes_back_as_text() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("note.wav");
        wav::write_speech(&wav, &vec![0i16; 16_000]).unwrap();
        // The script proves the arguments it was given, then answers like whisper.cpp.
        let whisper = backend(
            dir.path(),
            r#"[ "$1" = -m ] && [ "$3" = -f ] && [ -f "$4" ] && [ "$5 $6 $7 $8" = "-l auto -nt -np" ] || exit 9
echo " ship the"; echo "[BLANK_AUDIO]"; echo " phone build" ; echo "loading model" >&2"#,
        );
        assert_eq!(
            whisper.transcribe(&wav),
            Ok(Transcript {
                text: "ship the phone build".into()
            })
        );
    }

    #[test]
    fn failures_are_named_and_bad_audio_never_reaches_the_backend() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("note.wav");
        wav::write_speech(&wav, &[0i16; 1600]).unwrap();
        let failing = backend(dir.path(), "echo 'model not found' >&2; exit 3");
        assert!(matches!(
            failing.transcribe(&wav),
            Err(Error::Backend(why)) if why.contains("model not found")
        ));
        let missing = WhisperCpp {
            binary: dir.path().join("absent"),
            ..failing.clone()
        };
        assert!(matches!(missing.transcribe(&wav), Err(Error::Backend(_))));

        let marker = dir.path().join("ran");
        let touching = backend(dir.path(), &format!("touch {}", marker.display()));
        std::fs::write(dir.path().join("not.wav"), b"hello").unwrap();
        assert!(matches!(
            touching.transcribe(&dir.path().join("not.wav")),
            Err(Error::Audio(_))
        ));
        assert!(!marker.exists(), "bad audio starts no process");
    }
}
