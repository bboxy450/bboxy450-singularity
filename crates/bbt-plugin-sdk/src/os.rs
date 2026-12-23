// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! What a plugin asks of its operating system, the same on a native build and a WASM build.
//!
//! Three layers, kept apart: the runtime hosts a plugin (a native process, or
//! `plugins/wasm` running a `wasm32-wasip1` module); this module is the only place that
//! knows which one it is; plugin code calls these names and carries no `cfg(target…)`.
//!
//! On WASM the filesystem, clock and environment are WASI's. What WASI lacks is asked of
//! the runtime through one import, [`call`]: `process.run`, and [`sql`] on the plugin's own
//! database, which the runtime keeps.
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use crate::Ctx;

#[cfg(unix)]
pub use std::os::unix::ffi::OsStrExt;
#[cfg(unix)]
pub use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
#[cfg(target_family = "wasm")]
pub(crate) use wasm::settle;
#[cfg(target_family = "wasm")]
pub use wasm::{DirBuilderExt, MetadataExt, OpenOptionsExt, OsStrExt, call, sql, sql_batch};

/// Declare a program this plugin may start with [`run`]. A WASM build records it in the
/// module's `bboxy:run` section, and the runtime starts nothing else; a native plugin
/// process starts what it likes, so there it declares nothing.
#[macro_export]
macro_rules! may_run {
    ($path:expr) => {
        #[cfg(target_family = "wasm")]
        #[used]
        #[unsafe(link_section = "bboxy:run")]
        static MAY_RUN: [u8; $path.len() + 1] = {
            let (path, mut line, mut i) = ($path.as_bytes(), [b'\n'; $path.len() + 1], 0);
            while i < path.len() {
                line[i] = path[i];
                i += 1;
            }
            line
        };
    };
}

/// One child process: no shell, exactly this environment, output capped.
pub struct Run<'a> {
    pub program: &'a Path,
    pub args: &'a [&'a str],
    pub cwd: &'a Path,
    pub env: &'a [(String, String)],
    pub stdin: Option<&'a str>,
    /// Largest accepted stdout or stderr, in bytes.
    pub cap: u64,
}

/// A finished child: its exit code (none when a signal ended it) and its output, rewound.
pub struct Ran {
    pub code: Option<i32>,
    pub out: File,
    pub err: File,
}

/// Why a child did not finish. It has been killed.
#[derive(Debug)]
pub enum Stopped {
    Cancelled,
    Deadline,
    TooLarge,
    Io(io::Error),
}

impl From<io::Error> for Stopped {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// The directory for private temporary files.
pub fn temp_dir() -> PathBuf {
    #[cfg(target_family = "wasm")]
    return std::env::var_os("TMPDIR").map_or_else(|| "/tmp".into(), PathBuf::from);
    #[cfg(not(target_family = "wasm"))]
    std::env::temp_dir()
}

/// `Path::canonicalize`. WASI cannot resolve links, so there the path is made absolute
/// and its `.` and `..` folded; the runtime's sandbox bounds what a link can reach.
pub fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    #[cfg(target_family = "wasm")]
    {
        path.symlink_metadata()?;
        let mut whole = if path.is_absolute() {
            PathBuf::new()
        } else {
            std::env::current_dir()?
        };
        for part in path.components() {
            match part {
                std::path::Component::CurDir => (),
                std::path::Component::ParentDir => {
                    whole.pop();
                }
                part => whole.push(part),
            }
        }
        Ok(whole)
    }
    #[cfg(not(target_family = "wasm"))]
    path.canonicalize()
}

/// Run a child to its end, killing it on cancellation, the context's deadline or output
/// over the cap.
#[cfg(not(target_family = "wasm"))]
pub fn run(ctx: &Ctx, run: &Run) -> Result<Ran, Stopped> {
    use std::io::{Seek, SeekFrom, Write};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let mut input = anonymous()?;
    if let Some(text) = run.stdin {
        input.write_all(text.as_bytes())?;
    }
    input.seek(SeekFrom::Start(0))?;
    let (mut out, mut err) = (anonymous()?, anonymous()?);
    let mut child = Command::new(run.program)
        .args(run.args)
        .current_dir(run.cwd)
        .env_clear()
        .envs(run.env.iter().cloned())
        .stdin(Stdio::from(input))
        .stdout(Stdio::from(out.try_clone()?))
        .stderr(Stdio::from(err.try_clone()?))
        .spawn()?;
    let size = |f: &File| f.metadata().map(|m| m.len()).unwrap_or(0);
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        let stopped = if ctx.is_cancelled() {
            Some(Stopped::Cancelled)
        } else if ctx.remaining().is_zero() {
            Some(Stopped::Deadline)
        } else if size(&out).max(size(&err)) > run.cap {
            Some(Stopped::TooLarge)
        } else {
            None
        };
        if let Some(stopped) = stopped {
            let _ = child.kill();
            let _ = child.wait();
            return Err(stopped);
        }
        // Short polls first: most calls finish in tens of milliseconds.
        let pause = if started.elapsed() < Duration::from_millis(50) {
            1
        } else {
            5
        };
        std::thread::sleep(Duration::from_millis(pause).min(ctx.remaining()));
    };
    out.seek(SeekFrom::Start(0))?;
    err.seek(SeekFrom::Start(0))?;
    Ok(Ran {
        code: status.code(),
        out,
        err,
    })
}

/// An unlinked private temporary file.
#[cfg(not(target_family = "wasm"))]
fn anonymous() -> io::Result<File> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = temp_dir();
    loop {
        let path = dir.join(format!(
            ".bboxy-plugin-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
        {
            Ok(file) => {
                std::fs::remove_file(&path)?;
                return Ok(file);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

/// Run a child to its end: the runtime starts it, enforces the deadline and the cap, and
/// leaves its output in files this plugin named.
#[cfg(target_family = "wasm")]
pub fn run(ctx: &Ctx, run: &Run) -> Result<Ran, Stopped> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    ctx.check().map_err(|_| Stopped::Cancelled)?;
    let stem = temp_dir().join(format!(
        ".bboxy-plugin-{}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let named = |end: &str| PathBuf::from(format!("{}.{end}", stem.display()));
    let (input, out, err) = (named("in"), named("out"), named("err"));
    let ran = (|| {
        std::fs::write(&input, run.stdin.unwrap_or(""))?;
        let answer = call(
            "process.run",
            serde_json::json!({
                "program": run.program, "args": run.args, "cwd": run.cwd, "env": run.env,
                "stdin": input, "stdout": out, "stderr": err, "cap": run.cap,
                "timeout_ms": ctx.remaining().as_millis() as u64,
            }),
        )
        .map_err(io::Error::other)?;
        match answer["stopped"].as_str() {
            Some("deadline") => return Err(Stopped::Deadline),
            Some("too_large") => return Err(Stopped::TooLarge),
            Some(other) => return Err(Stopped::Io(io::Error::other(other.to_owned()))),
            None => (),
        }
        Ok(Ran {
            code: answer["code"].as_i64().map(|code| code as i32),
            out: File::open(&out)?,
            err: File::open(&err)?,
        })
    })();
    for path in [input, out, err] {
        let _ = std::fs::remove_file(path);
    }
    ran
}

/// Whether nothing will ever arrive on stdin: a terminal, a closed pipe or a device. The
/// host inspects a plugin that way and serves it over an open pipe.
#[cfg(not(target_family = "wasm"))]
pub fn stdin_is_terminal_or_closed() -> bool {
    // SAFETY: isatty, a zero-timeout poll and FIONREAD only inspect descriptor 0.
    unsafe {
        if libc::isatty(0) == 1 {
            return true;
        }
        let mut fd = libc::pollfd {
            fd: 0,
            events: libc::POLLIN,
            revents: 0,
        };
        if libc::poll(&mut fd, 1, 0) <= 0 {
            return false;
        }
        // macOS cannot poll devices such as /dev/null: nothing will arrive.
        if fd.revents & libc::POLLNVAL != 0 {
            return true;
        }
        if fd.revents & (libc::POLLIN | libc::POLLHUP) == 0 {
            return false;
        }
        // Readable with zero pending bytes is EOF: a closed pipe. Pending
        // bytes mean a client spoke first; nothing is consumed here. (recv
        // with MSG_PEEK fails with ENOTSOCK on the pipes hosts use.)
        let mut pending: libc::c_int = 0;
        if libc::ioctl(0, libc::FIONREAD, &raw mut pending) == 0 {
            return pending == 0;
        }
        fd.revents & libc::POLLHUP != 0 && fd.revents & libc::POLLIN == 0
    }
}

/// The Unix file extensions plugin code uses, over what WASI's stable surface has. A file
/// has no device, inode or change time there: identity is size and modification time.
/// `mode` and `custom_flags` are accepted and unused: the runtime's sandbox decides what a
/// path may reach.
#[cfg(target_family = "wasm")]
mod wasm {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::UNIX_EPOCH;

    pub trait MetadataExt {
        fn dev(&self) -> u64;
        fn ino(&self) -> u64;
        fn nlink(&self) -> u64;
        fn size(&self) -> u64;
        fn mtime(&self) -> i64;
        fn mtime_nsec(&self) -> i64;
        fn ctime(&self) -> i64;
        fn ctime_nsec(&self) -> i64;
    }

    impl MetadataExt for std::fs::Metadata {
        fn dev(&self) -> u64 {
            0
        }
        fn ino(&self) -> u64 {
            0
        }
        fn nlink(&self) -> u64 {
            1
        }
        fn size(&self) -> u64 {
            self.len()
        }
        fn mtime(&self) -> i64 {
            self.modified()
                .ok()
                .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs() as i64)
        }
        fn mtime_nsec(&self) -> i64 {
            self.modified()
                .ok()
                .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| i64::from(d.subsec_nanos()))
        }
        fn ctime(&self) -> i64 {
            self.mtime()
        }
        fn ctime_nsec(&self) -> i64 {
            self.mtime_nsec()
        }
    }

    pub trait OpenOptionsExt {
        fn mode(&mut self, mode: u32) -> &mut Self;
        fn custom_flags(&mut self, flags: i32) -> &mut Self;
    }

    impl OpenOptionsExt for std::fs::OpenOptions {
        fn mode(&mut self, _: u32) -> &mut Self {
            self
        }
        fn custom_flags(&mut self, _: i32) -> &mut Self {
            self
        }
    }

    pub trait DirBuilderExt {
        fn mode(&mut self, mode: u32) -> &mut Self;
    }

    impl DirBuilderExt for std::fs::DirBuilder {
        fn mode(&mut self, _: u32) -> &mut Self {
            self
        }
    }

    pub trait OsStrExt {
        fn as_bytes(&self) -> &[u8];
    }

    impl OsStrExt for std::ffi::OsStr {
        fn as_bytes(&self) -> &[u8] {
            self.as_encoded_bytes()
        }
    }

    const KEPT: &str = r#"{"call":"answer"}"#;

    /// Whether the event being served has touched the database.
    static WROTE: AtomicBool = AtomicBool::new(false);

    /// Run one statement on this plugin's own SQLite database, which the runtime keeps in
    /// the plugin's data directory: `{"columns", "rows", "changes", "last_insert_rowid"}`.
    /// Parameters are null, booleans, numbers and text. Everything one event writes commits
    /// together when its handler returns a result, and is undone when it returns a refusal,
    /// traps or overruns its deadline.
    pub fn sql(statement: &str, params: &[serde_json::Value]) -> Result<serde_json::Value, String> {
        WROTE.store(true, Ordering::Relaxed);
        call(
            "sql.exec",
            serde_json::json!({"sql": statement, "params": params}),
        )
    }

    /// Run several statements, such as a schema, in the same transaction as [`sql`].
    pub fn sql_batch(script: &str) -> Result<(), String> {
        WROTE.store(true, Ordering::Relaxed);
        call("sql.batch", serde_json::json!({"sql": script})).map(|_| ())
    }

    /// End the event's transaction: keep what it wrote, or undo it.
    pub(crate) fn settle(keep: bool) -> Result<(), String> {
        if !WROTE.swap(false, Ordering::Relaxed) {
            return Ok(());
        }
        let end = if keep { "sql.commit" } else { "sql.rollback" };
        call(end, serde_json::Value::Null).map(|_| ())
    }

    /// Ask the runtime for `method`. The answer is its result, or the reason it refused.
    pub fn call(method: &str, params: serde_json::Value) -> Result<serde_json::Value, String> {
        #[link(wasm_import_module = "bboxy")]
        unsafe extern "C" {
            fn call(request: *const u8, len: usize, answer: *mut u8, cap: usize) -> i32;
        }
        let request = serde_json::json!({"call": method, "params": params}).to_string();
        let mut answer = vec![0u8; 64 * 1024];
        // SAFETY: both buffers are live for the call and the lengths are theirs.
        let n = unsafe {
            call(
                request.as_ptr(),
                request.len(),
                answer.as_mut_ptr(),
                answer.len(),
            )
        };
        let n = if n < -1 {
            // The call happened and its answer needs more room: the runtime kept it.
            answer = vec![0u8; n.unsigned_abs() as usize];
            // SAFETY: as above.
            unsafe { call(KEPT.as_ptr(), KEPT.len(), answer.as_mut_ptr(), answer.len()) }
        } else {
            n
        };
        let n = usize::try_from(n).map_err(|_| format!("{method}: the runtime refused"))?;
        let answer: serde_json::Value =
            serde_json::from_slice(&answer[..n.min(answer.len())]).map_err(|e| e.to_string())?;
        match answer.get("error") {
            Some(error) => Err(error.as_str().unwrap_or("refused").to_owned()),
            None => Ok(answer["result"].clone()),
        }
    }
}
