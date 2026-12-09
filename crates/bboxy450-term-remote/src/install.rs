// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! `bboxy450-term-remote install`, and what `attach` runs by itself when the
//! remote answers with no banner: put bboxy450-term-remote and
//! bboxy450-harness for the remote OS and CPU (`uname -sm`) in its
//! ~/.local/bin. A remote like this machine gets this build; any other gets
//! the payload built for it (`make build-remote-linux`), carried beside this
//! executable in `remote/<OS>-<CPU>/` (the app bundle: `Resources/remote/`). Approach adapted from herdr-core's
//! `hc machine add --install` (Apache-2.0,
//! https://github.com/herdrdev/herdr-core, machines.rs): probe uname, stream
//! into a temp file, check the size, then mv into place.
use crate::client::Transport;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

const NAMES: [&str; 2] = ["bboxy450-term-remote", "bboxy450-harness"];

fn output(mut c: std::process::Command) -> io::Result<String> {
    let out = c.stdin(Stdio::null()).stderr(Stdio::inherit()).output()?;
    if !out.status.success() {
        return Err(io::Error::other(format!(
            "remote command failed: {}",
            out.status
        )));
    }
    // A login banner may precede the answer; the answer is the last line.
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_owned())
}

/// The files for a remote whose `uname -sm` is `there`, as (path, remote name).
/// `harness` replaces this build's own harness on a remote like this machine.
pub fn payload(
    here: &str,
    there: &str,
    harness: Option<&Path>,
) -> io::Result<Vec<(PathBuf, &'static str)>> {
    let me = std::env::current_exe()?;
    let beside = me.parent().unwrap_or(Path::new(".")).to_owned();
    // Beside a built binary, or in the app bundle's Resources.
    let root = std::env::var_os("BBOXY450_REMOTE_PAYLOADS").map_or_else(
        || {
            let bundled = beside.join("../Resources/remote");
            if bundled.is_dir() {
                bundled
            } else {
                beside.join("remote")
            }
        },
        PathBuf::from,
    );
    payload_from(me, &root, here, there, harness)
}

fn payload_from(
    me: PathBuf,
    root: &Path,
    here: &str,
    there: &str,
    harness: Option<&Path>,
) -> io::Result<Vec<(PathBuf, &'static str)>> {
    let beside = me.parent().unwrap_or(Path::new(".")).to_owned();
    if here == there {
        let harness = harness.map_or_else(|| beside.join(NAMES[1]), Path::to_owned);
        let mut files = vec![(me, NAMES[0])];
        if harness.is_file() {
            files.push((harness, NAMES[1]));
        }
        return Ok(files);
    }
    let dir = root.join(there.replace(' ', "-"));
    let files: Vec<_> = NAMES.iter().map(|n| (dir.join(n), *n)).collect();
    if let Some((missing, _)) = files.iter().find(|(p, _)| !p.is_file()) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!(
                "remote is {there}, this build is {here}, and no payload for it is at {}: run `make build-remote-linux`",
                missing.display()
            ),
        ));
    }
    Ok(files)
}

/// Probe the remote and install its payload; returns the remote uname.
pub fn bootstrap(transport: &Transport, harness: Option<&Path>) -> io::Result<String> {
    let mut local = std::process::Command::new("uname");
    local.arg("-sm");
    let here = output(local)?;
    if let Transport::Fly { app, .. } = transport {
        crate::fly::up(app)?;
    }
    let there = output(transport.shell("uname -sm"))?;
    let files = payload(&here, &there, harness)?;
    install(transport, &files)?;
    Ok(there)
}

/// Copy each (local path, remote name) pair into the remote ~/.local/bin.
pub fn install(transport: &Transport, files: &[(PathBuf, &str)]) -> io::Result<()> {
    for (path, name) in files {
        let bytes = std::fs::read(path)?;
        let line = format!(
            "set -e; d=\"$HOME/.local/bin\"; mkdir -p \"$d\"; t=\"$d/.{name}.tmp\"; head -c {n} > \"$t\"; \
             test \"$(wc -c < \"$t\" | tr -d ' ')\" -eq {n}; chmod 755 \"$t\"; mv -f \"$t\" \"$d/{name}\"",
            n = bytes.len()
        );
        let mut c = transport.shell(&line);
        let mut child = c
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()?;
        child.stdin.take().expect("piped").write_all(&bytes)?;
        let status = child.wait()?;
        if !status.success() {
            return Err(io::Error::other(format!("copying {name} failed: {status}")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_os_takes_its_payload_directory_and_a_missing_one_is_named() {
        let root = std::env::temp_dir().join(format!("bbpayload-{}", std::process::id()));
        let dir = root.join("Linux-x86_64");
        std::fs::create_dir_all(&dir).unwrap();
        let me = root.join("bin/bboxy450-term-remote");
        let from = |there: &str| payload_from(me.clone(), &root, "Darwin arm64", there, None);
        std::fs::write(dir.join(NAMES[0]), b"link").unwrap();
        let refused = from("Linux x86_64").unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::Unsupported);
        assert!(
            refused
                .to_string()
                .contains("Linux-x86_64/bboxy450-harness")
                && refused.to_string().contains("make build-remote-linux"),
            "{refused}"
        );
        std::fs::write(dir.join(NAMES[1]), b"harness").unwrap();
        assert_eq!(
            from("Linux x86_64").unwrap(),
            vec![
                (dir.join(NAMES[0]), NAMES[0]),
                (dir.join(NAMES[1]), NAMES[1])
            ]
        );
        // A remote like this machine gets this build, never a payload directory.
        assert_eq!(from("Darwin arm64").unwrap(), vec![(me.clone(), NAMES[0])]);
        assert!(from("Linux aarch64").is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
