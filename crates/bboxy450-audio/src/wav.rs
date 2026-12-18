// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! WAV files: enough of the format to check a recording and to write one.
use crate::Error;
use std::io::Read;
use std::path::Path;

/// The speech form every backend here accepts.
pub const SPEECH_RATE: u32 = 16_000;
/// The longest recording accepted, in seconds.
pub const MAX_SECONDS: f64 = 600.;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Header {
    pub rate: u32,
    pub channels: u16,
    pub bits: u16,
    /// PCM (format tag 1), as opposed to float or a compressed form.
    pub pcm: bool,
    pub seconds: f64,
}

/// Read a WAV header: the `fmt ` chunk and the size of `data`.
pub fn read_header(path: &Path) -> Result<Header, Error> {
    let bad = |why: &str| Error::Audio(why.into());
    let mut file = std::fs::File::open(path).map_err(|e| Error::Audio(e.to_string()))?;
    // Recorders put other chunks before `data`; 64 KiB covers every header seen.
    let mut head = Vec::new();
    file.by_ref()
        .take(64 * 1024)
        .read_to_end(&mut head)
        .map_err(|e| Error::Audio(e.to_string()))?;
    if head.len() < 12 || &head[..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return Err(bad("not a WAV file"));
    }
    let u16_at = |at: usize| u16::from_le_bytes([head[at], head[at + 1]]);
    let u32_at =
        |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    let mut format = None;
    let mut at = 12;
    while at + 8 <= head.len() {
        let (id, size) = (&head[at..at + 4], u32_at(at + 4) as usize);
        let body = at + 8;
        match id {
            b"fmt " if body + 16 <= head.len() => {
                format = Some((
                    u16_at(body),
                    u16_at(body + 2),
                    u32_at(body + 4),
                    u16_at(body + 14),
                ));
            }
            b"data" => {
                let (tag, channels, rate, bits) = format.ok_or_else(|| bad("no fmt chunk"))?;
                let frame = u64::from(channels) * u64::from(bits / 8);
                if frame == 0 || rate == 0 {
                    return Err(bad("empty format"));
                }
                // A recorder that was cut short leaves the size it planned; trust the file.
                let on_disk = std::fs::metadata(path)
                    .map_or(0, |meta| meta.len())
                    .saturating_sub(body as u64);
                let bytes = (size as u64).min(on_disk);
                return Ok(Header {
                    rate,
                    channels,
                    bits,
                    pcm: tag == 1,
                    seconds: bytes as f64 / (frame * u64::from(rate)) as f64,
                });
            }
            _ => {}
        }
        at = body + size + (size & 1);
    }
    Err(bad("no data chunk"))
}

/// Check that `path` is speech audio (16 kHz, mono, 16-bit PCM, not empty, at most
/// ten minutes) and return its length in seconds.
pub fn speech(path: &Path) -> Result<f64, Error> {
    let header = read_header(path)?;
    if !(header.pcm && header.rate == SPEECH_RATE && header.channels == 1 && header.bits == 16) {
        return Err(Error::Audio(format!(
            "need 16 kHz mono 16-bit PCM, got {} Hz, {} channel(s), {} bits{}",
            header.rate,
            header.channels,
            header.bits,
            if header.pcm { "" } else { ", not PCM" }
        )));
    }
    if header.seconds <= 0. {
        return Err(Error::Audio("empty recording".into()));
    }
    if header.seconds > MAX_SECONDS {
        return Err(Error::Audio(format!(
            "recording is {:.0} s; the limit is {MAX_SECONDS:.0} s",
            header.seconds
        )));
    }
    Ok(header.seconds)
}

/// Write 16 kHz mono 16-bit samples as a WAV file.
pub fn write_speech(path: &Path, samples: &[i16]) -> std::io::Result<()> {
    let data = (samples.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + data as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&SPEECH_RATE.to_le_bytes());
    bytes.extend_from_slice(&(SPEECH_RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_written_recording_reads_back_with_its_length() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        write_speech(&path, &vec![7i16; 24_000]).unwrap();
        let header = read_header(&path).unwrap();
        assert_eq!(
            (header.rate, header.channels, header.bits, header.pcm),
            (16_000, 1, 16, true)
        );
        assert_eq!(speech(&path), Ok(1.5));
    }

    #[test]
    fn other_forms_and_broken_files_are_refused_with_the_reason() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wav");
        write_speech(&path, &[0i16; 160]).unwrap();
        let good = std::fs::read(&path).unwrap();

        // 44.1 kHz stereo, as a phone records by default.
        let mut music = good.clone();
        music[22..24].copy_from_slice(&2u16.to_le_bytes());
        music[24..28].copy_from_slice(&44_100u32.to_le_bytes());
        std::fs::write(&path, &music).unwrap();
        assert!(
            matches!(speech(&path), Err(Error::Audio(why)) if why.contains("44100 Hz, 2 channel"))
        );

        // A chunk before `data`, and a data size larger than the file: both are read.
        let mut listed = good[..36].to_vec();
        listed.extend_from_slice(b"LIST\x03\x00\x00\x00abc\x00");
        listed.extend_from_slice(b"data");
        listed.extend_from_slice(&u32::MAX.to_le_bytes());
        listed.extend_from_slice(&[0u8; 32_000]);
        std::fs::write(&path, &listed).unwrap();
        assert_eq!(speech(&path), Ok(1.0));

        std::fs::write(&path, &good[..44]).unwrap();
        assert_eq!(speech(&path), Err(Error::Audio("empty recording".into())));
        std::fs::write(&path, b"RIFFxxxxWAVE").unwrap();
        assert_eq!(
            read_header(&path),
            Err(Error::Audio("no data chunk".into()))
        );
        std::fs::write(&path, b"ID3 not audio").unwrap();
        assert_eq!(
            read_header(&path),
            Err(Error::Audio("not a WAV file".into()))
        );
        assert!(matches!(
            read_header(&dir.path().join("absent")),
            Err(Error::Audio(_))
        ));
    }
}
