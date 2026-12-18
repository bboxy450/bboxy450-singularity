// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Bounded filesystem hints and full-file hashing. No content enters an event.
use super::artifacts::Attribution;
use crate::{
    Ulid,
    store::{Result, invalid, now_ms},
};
use notify::{
    RecursiveMode, Watcher,
    event::{ModifyKind, RenameMode},
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, VecDeque},
    ffi::CString,
    fs::File,
    io::Read,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
};

pub(crate) const PENDING: usize = 4096;
pub(crate) const HASH_JOBS: usize = 4;
pub(crate) const MAX_FILE: u64 = 64 * 1024 * 1024;

#[derive(Clone)]
struct Root {
    path: PathBuf,
    prefix: String,
    dir: Option<Arc<File>>,
}
#[derive(Clone)]
struct Binding {
    generation: u64,
    root: usize,
    cwd: PathBuf,
    alias: PathBuf,
    root_alias: Option<PathBuf>,
}
#[derive(Clone)]
struct Signal {
    root: usize,
    path: PathBuf,
    previous: Option<PathBuf>,
    kind: String,
    source: String,
    reported: Option<(Ulid, u64)>,
    at: u64,
}
#[derive(Default)]
struct Inbox {
    queue: VecDeque<Signal>,
    // Absolute deque positions stay valid when the front moves. Wrapping
    // subtraction recovers an offset even across the machine counter boundary.
    head: usize,
    modified: BTreeMap<(usize, PathBuf), usize>,
    paths: BTreeMap<(usize, PathBuf), usize>,
    lost: u64,
}
impl Inbox {
    fn push(&mut self, signal: Signal) {
        let key = (signal.root, signal.path.clone());
        if signal.kind == "modified"
            && let Some(position) = self.modified.get(&key)
        {
            let old = &mut self.queue[position.wrapping_sub(self.head)];
            // Preserve a reported source when a later generic FS hint coalesces.
            if signal.reported.is_some() || old.reported.is_none() {
                *old = signal;
            }
            return;
        }
        if self.queue.len() >= PENDING {
            self.lost = self.lost.saturating_add(1);
        } else {
            if signal.kind == "modified" {
                self.modified
                    .insert(key.clone(), self.head.wrapping_add(self.queue.len()));
            }
            *self.paths.entry(key).or_default() += 1;
            self.queue.push_back(signal);
        }
    }
    fn pop_front(&mut self) -> Option<Signal> {
        let signal = self.queue.pop_front()?;
        self.head = self.head.wrapping_add(1);
        let key = (signal.root, signal.path.clone());
        if signal.kind == "modified" {
            self.modified.remove(&key);
        }
        let count = self.paths.get_mut(&key).expect("queued path index");
        *count -= 1;
        if *count == 0 {
            self.paths.remove(&key);
        }
        Some(signal)
    }
    fn contains(&self, root: usize, path: &Path) -> bool {
        self.paths.contains_key(&(root, path.to_owned()))
    }
}
#[derive(Debug)]
pub(crate) struct Hashed {
    pub commit: Option<String>,
    pub reference: String,
    pub previous_ref: Option<String>,
    pub kind: String,
    pub source: String,
    pub attribution: Attribution,
    pub digest: Option<String>,
    pub bytes: Option<u64>,
    pub reason: Option<String>,
    pub at: u64,
}

enum Finished {
    File(Hashed),
    Git(
        usize,
        std::result::Result<Option<super::git::Snapshot>, String>,
        u64,
    ),
}

pub(crate) struct Detector {
    commits_only: bool,
    primary: PathBuf,
    roots: Vec<Root>,
    bindings: BTreeMap<Ulid, Binding>,
    watchers: Vec<notify::RecommendedWatcher>,
    inbox: Arc<Mutex<Inbox>>,
    jobs: tokio::task::JoinSet<Finished>,
    git_state: BTreeMap<usize, super::git::Snapshot>,
    git_at: std::time::Instant,
    git_cursor: usize,
    git_failed: std::collections::BTreeSet<usize>,
    git_job: Option<tokio::task::Id>,
    in_flight: BTreeMap<String, tokio::task::Id>,
    handle: tokio::runtime::Handle,
    gaps: VecDeque<String>,
}
// Adapted from bboxy450-term, local signed commit 4a3528fb (previously unlanded).
// Source: crates/bbt-mux/src/provenance/detector.rs; same canonical project above.
// Host namespace used by index/migration.rs, not a general dot-prefix rule.
// Keep this exact staging grammar attached to reuse:
// https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
fn host_import_stage(name: &str) -> bool {
    let Some((digest, operation)) = name
        .strip_prefix(".bboxy-import-")
        .and_then(|suffix| suffix.split_once('-'))
    else {
        return false;
    };
    digest.len() == 12
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        && operation
            .parse::<Ulid>()
            .is_ok_and(|id| id.to_string() == operation)
}
fn ignored(relative: &Path) -> bool {
    if relative.file_name().is_some_and(|name| {
        name.to_str()
            .is_some_and(|name| name.starts_with('.') && name.ends_with(".tmp"))
    }) {
        return true;
    }
    let mut in_bboxy = false;
    relative
        .components()
        .filter_map(|c| match c {
            Component::Normal(p) => p.to_str(),
            _ => None,
        })
        .any(|p| {
            let generated = in_bboxy && matches!(p, "log" | "artifacts");
            in_bboxy = p == ".bboxy";
            generated
                || host_import_stage(p)
                || matches!(
                    p,
                    ".git"
                    | "target"
                    | "node_modules"
                    // Generated build output and tool caches: rebuilt, not authored.
                    | "dist"
                    | ".svelte-kit"
                    | ".next"
                    | ".nuxt"
                    | ".turbo"
                    | ".vite"
                    | ".parcel-cache"
                    | "__pycache__"
                    | ".pytest_cache"
                    | ".mypy_cache"
                    | ".ruff_cache"
                    | ".venv"
                    | ".gradle"
                    | "DerivedData"
                    | ".gnupg"
                    | ".ssh"
                    | ".icq"
                    | ".claude"
                    | ".codex"
                    | ".cache"
                )
        })
}
// Normalize and reject irrelevant paths before taking the logic owner's queue
// lock. Git/object and build-output bursts must not block detector polling.
fn record_fs_event(
    inbox: &Mutex<Inbox>,
    root: &Path,
    id: usize,
    result: notify::Result<notify::Event>,
) {
    let (signals, lost) = fs_hints(root, id, result);
    if signals.is_empty() && lost == 0 {
        return;
    }
    let mut inbox = inbox.lock().unwrap_or_else(|e| e.into_inner());
    inbox.lost = inbox.lost.saturating_add(lost);
    for signal in signals {
        inbox.push(signal);
    }
}

fn fs_hints(root: &Path, id: usize, result: notify::Result<notify::Event>) -> (Vec<Signal>, u64) {
    let Ok(event) = result else {
        return (vec![], 1);
    };
    let mut lost = u64::from(event.need_rescan());
    let kind = match event.kind {
        notify::EventKind::Create(notify::event::CreateKind::Folder)
        | notify::EventKind::Remove(notify::event::RemoveKind::Folder) => return (vec![], lost),
        notify::EventKind::Create(_) => "created",
        notify::EventKind::Remove(_) => "deleted",
        notify::EventKind::Modify(ModifyKind::Name(RenameMode::From)) => "deleted",
        notify::EventKind::Modify(ModifyKind::Name(RenameMode::To)) => "created",
        notify::EventKind::Modify(ModifyKind::Name(RenameMode::Both)) if event.paths.len() == 2 => {
            "renamed"
        }
        notify::EventKind::Modify(_) => "modified",
        _ => return (vec![], lost),
    };
    let mut signals = Vec::new();
    if kind == "renamed" {
        let from = relative(root, &event.paths[0]);
        let to = relative(root, &event.paths[1]);
        let change = match (from, to) {
            (Some(previous), Some(path)) => Some((path, Some(previous), "renamed")),
            (Some(path), None) => Some((path, None, "deleted")),
            (None, Some(path)) => Some((path, None, "created")),
            (None, None) => None,
        };
        if let Some((path, previous, kind)) = change {
            signals.push(Signal {
                root: id,
                path,
                previous,
                kind: kind.into(),
                source: "filesystem".into(),
                reported: None,
                at: now_ms(),
            });
        }
    } else {
        for path in event
            .paths
            .into_iter()
            .filter_map(|path| relative(root, &path))
        {
            if signals.len() == 128 {
                lost = lost.saturating_add(1);
                continue;
            }
            signals.push(Signal {
                root: id,
                path,
                previous: None,
                kind: kind.into(),
                source: "filesystem".into(),
                reported: None,
                at: now_ms(),
            });
        }
    }
    (signals, lost)
}

fn relative(root: &Path, path: &Path) -> Option<PathBuf> {
    let relative = path.strip_prefix(root).ok()?;
    if relative.as_os_str().is_empty()
        || relative.as_os_str().len() > 4096
        || relative.to_str().is_none()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        || ignored(relative)
    {
        return None;
    }
    Some(relative.to_owned())
}
fn locate(root: &Root, path: &Path) -> Option<String> {
    let path = path.to_str()?;
    Some(format!("{}{path}", root.prefix))
}
fn open_regular(root: &Root, path: &Path) -> Result<File> {
    let parts: Vec<_> = path
        .components()
        .map(|p| match p {
            Component::Normal(p) => Ok(p),
            _ => Err(invalid("non-normal artifact path")),
        })
        .collect::<Result<_>>()?;
    let (name, parents) = parts
        .split_last()
        .ok_or_else(|| invalid("empty artifact path"))?;
    let mut directory = root
        .dir
        .as_ref()
        .ok_or_else(|| invalid("artifact file hashing is disabled"))?
        .try_clone()?;
    for component in parents {
        let component = CString::new(component.as_bytes())?;
        // SAFETY: owned directory FD and NUL-terminated single path component.
        let fd = unsafe {
            libc::openat(
                directory.as_raw_fd(),
                component.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: openat returned a new owned FD.
        directory = unsafe { File::from_raw_fd(fd) };
    }
    let name = CString::new(name.as_bytes())?;
    // SAFETY: final component cannot traverse a symlink; nonblocking avoids FIFOs.
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    // SAFETY: openat returned a new owned FD.
    let file = unsafe { File::from_raw_fd(fd) };
    if !file.metadata()?.is_file() {
        return Err(invalid("artifact is not a regular file"));
    }
    Ok(file)
}
fn fingerprint(meta: &std::fs::Metadata) -> (u64, u64, u64, i64, i64) {
    (
        meta.dev(),
        meta.ino(),
        meta.len(),
        meta.mtime(),
        meta.mtime_nsec(),
    )
}
fn hash(root: Root, signal: Signal, attribution: Attribution) -> Hashed {
    let mut result = Hashed {
        commit: None,
        reference: locate(&root, &signal.path).unwrap(),
        previous_ref: signal.previous.as_ref().and_then(|p| locate(&root, p)),
        kind: signal.kind,
        source: signal.source,
        attribution,
        digest: None,
        bytes: None,
        reason: None,
        at: signal.at,
    };
    if result.kind == "deleted" {
        return result;
    }
    let read = (|| -> Result<Option<(String, u64)>> {
        let file = open_regular(&root, &signal.path)?;
        let before = file.metadata()?;
        if before.len() > MAX_FILE {
            result.bytes = Some(before.len());
            return Ok(None);
        }
        let mut hash = Sha256::new();
        let mut bytes = 0;
        let mut reader = &file;
        let mut buffer = [0; 65536];
        loop {
            let n = reader.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            bytes += n as u64;
            if bytes > MAX_FILE {
                return Ok(None);
            }
            hash.update(&buffer[..n]);
        }
        if fingerprint(&before) != fingerprint(&file.metadata()?) {
            return Err(invalid("artifact changed while hashing"));
        }
        Ok(Some((format!("sha256:{:x}", hash.finalize()), bytes)))
    })();
    match read {
        Ok(Some((digest, bytes))) => {
            result.digest = Some(digest);
            result.bytes = Some(bytes);
        }
        Ok(None) => result.reason = Some("artifact-digest-size-bound".into()),
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
        {
            result.kind = "deleted".into();
        }
        Err(_) => result.reason = Some("artifact-path-unavailable-or-changed".into()),
    }
    result
}

fn bounded_gap(queue: &mut VecDeque<String>, reason: String) {
    if queue.len() < 16 && !queue.contains(&reason) {
        queue.push_back(reason);
    }
}

impl Detector {
    #[cfg(test)]
    pub fn new(repository: &Path, handle: tokio::runtime::Handle) -> Result<Self> {
        Self::with_mode(repository, handle, false)
    }
    pub fn committed(repository: &Path, handle: tokio::runtime::Handle) -> Result<Self> {
        Self::with_mode(repository, handle, true)
    }
    fn with_mode(
        repository: &Path,
        handle: tokio::runtime::Handle,
        commits_only: bool,
    ) -> Result<Self> {
        let primary = repository.canonicalize()?;
        let mut detector = Self {
            commits_only,
            primary: primary.clone(),
            roots: vec![],
            bindings: BTreeMap::new(),
            watchers: vec![],
            inbox: Arc::new(Mutex::new(Inbox::default())),
            jobs: tokio::task::JoinSet::new(),
            git_state: BTreeMap::new(),
            git_at: std::time::Instant::now(),
            git_cursor: 0,
            git_failed: std::collections::BTreeSet::new(),
            git_job: None,
            in_flight: BTreeMap::new(),
            handle,
            gaps: VecDeque::new(),
        };
        if detector.add_root(&primary).is_err() {
            bounded_gap(&mut detector.gaps, "artifact-watch-root-unavailable".into());
        }
        Ok(detector)
    }
    fn add_root(&mut self, path: &Path) -> Result<usize> {
        if let Some(id) = self.roots.iter().position(|root| root.path == path) {
            return Ok(id);
        }
        if self.roots.len() >= 128 {
            return Err(invalid("artifact watch root budget exceeded"));
        }
        if path == Path::new("/")
            || std::env::var_os("HOME")
                .is_some_and(|home| Path::new(&home).canonicalize().ok().as_deref() == Some(path))
        {
            return Err(invalid("home-wide artifact watch is unavailable"));
        }
        use std::os::unix::fs::OpenOptionsExt;
        // Git-only observation has no file-hashing custody. Holding an open
        // directory here would keep every registered worktree in use forever.
        let directory = if self.commits_only {
            None
        } else {
            Some(Arc::new(
                std::fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
                    .open(path)?,
            ))
        };
        let id = self.roots.len();
        let prefix = if path == self.primary {
            String::new()
        } else {
            format!(
                "worktree:{:x}/",
                Sha256::digest(path.as_os_str().as_bytes())
            )
        };
        let root = Root {
            path: path.to_owned(),
            prefix,
            dir: directory,
        };
        if !self.commits_only {
            let inbox = self.inbox.clone();
            let observed = root.path.clone();
            let mut watcher = notify::recommended_watcher(move |result| {
                record_fs_event(&inbox, &observed, id, result);
            })?;
            watcher.watch(path, RecursiveMode::Recursive)?;
            self.watchers.push(watcher);
        }
        self.roots.push(root);
        Ok(id)
    }
    pub fn register(&mut self, seat: Ulid, generation: u64, cwd: &Path, local: bool) -> Result<()> {
        if !local {
            return Ok(());
        }
        if ignored(cwd) {
            return Err(invalid("artifact cwd is excluded"));
        }
        let alias = if cwd.is_absolute() {
            cwd.to_owned()
        } else {
            std::env::current_dir()?.join(cwd)
        };
        let cwd = cwd.canonicalize()?;
        let path = if cwd.starts_with(&self.primary) {
            self.primary.clone()
        } else {
            cwd.ancestors()
                .take(32)
                .find(|path| {
                    path.join(".git")
                        .symlink_metadata()
                        .is_ok_and(|m| !m.file_type().is_symlink() && (m.is_file() || m.is_dir()))
                })
                .ok_or_else(|| invalid("artifact cwd is not a registered repository/worktree"))?
                .to_owned()
        };
        let root = self.add_root(&path)?;
        let depth = cwd.strip_prefix(&path)?.components().count();
        let root_alias = alias
            .ancestors()
            .nth(depth)
            .filter(|candidate| candidate.canonicalize().ok().as_deref() == Some(path.as_path()))
            .map(Path::to_owned);
        self.bindings.insert(
            seat,
            Binding {
                generation,
                root,
                cwd,
                alias,
                root_alias,
            },
        );
        Ok(())
    }
    pub fn normalize(&self, seat: Ulid, generation: u64, reference: &str) -> Option<String> {
        if reference.contains("://") || reference.starts_with("git:") {
            return None;
        }
        let binding = self
            .bindings
            .get(&seat)
            .filter(|b| b.generation == generation)?;
        let root = &self.roots[binding.root];
        if !root.prefix.is_empty()
            && let Some(path) = reference.strip_prefix(&root.prefix)
        {
            return relative(&root.path, &root.path.join(path)).and_then(|p| locate(root, &p));
        }
        if reference.split('/').next().is_some_and(|p| p.contains(':')) {
            return None;
        }
        let path = Path::new(reference);
        let absolute = if path.is_absolute() {
            if let Some(relative) = binding
                .root_alias
                .as_ref()
                .and_then(|alias| path.strip_prefix(alias).ok())
            {
                root.path.join(relative)
            } else if let Ok(relative) = path.strip_prefix(&binding.alias) {
                binding.cwd.join(relative)
            } else {
                path.to_owned()
            }
        } else {
            binding.cwd.join(path)
        };
        relative(&root.path, &absolute).and_then(|p| locate(root, &p))
    }
    pub fn owns(&self, seat: Ulid, generation: u64, reference: &str) -> bool {
        let Some(binding) = self
            .bindings
            .get(&seat)
            .filter(|b| b.generation == generation)
        else {
            return false;
        };
        let root = &self.roots[binding.root];
        if root.prefix.is_empty() && reference.starts_with("worktree:") {
            return false;
        }
        let Some(path) = reference.strip_prefix(&root.prefix) else {
            return false;
        };
        if path.split('/').next().is_some_and(|p| p.contains(':')) {
            return false;
        }
        relative(&root.path, &root.path.join(path)).is_some()
    }
    #[cfg(test)]
    pub fn hook(&mut self, seat: Ulid, generation: u64, event: &crate::adapters::hook::ShimEvent) {
        if self.commits_only {
            return;
        }
        if !matches!(event.event.as_str(), "PostToolUse" | "post_tool_use")
            || !matches!(
                event.raw["tool_name"].as_str(),
                Some("Write" | "Edit" | "MultiEdit" | "write_file" | "edit_file")
            )
        {
            return;
        }
        let Some(path) = event.raw["tool_input"]["file_path"]
            .as_str()
            .or_else(|| event.raw["tool_input"]["path"].as_str())
        else {
            return;
        };
        let Some(binding) = self
            .bindings
            .get(&seat)
            .filter(|b| b.generation == generation)
        else {
            return;
        };
        let root = &self.roots[binding.root];
        let path = Path::new(path);
        let absolute = if path.is_absolute() {
            if let Some(relative) = binding
                .root_alias
                .as_ref()
                .and_then(|alias| path.strip_prefix(alias).ok())
            {
                root.path.join(relative)
            } else if let Ok(relative) = path.strip_prefix(&binding.alias) {
                binding.cwd.join(relative)
            } else {
                path.to_owned()
            }
        } else {
            binding.cwd.join(path)
        };
        let Some(path) = relative(&root.path, &absolute) else {
            bounded_gap(
                &mut self.gaps,
                "artifact-hook-path-outside-root-or-excluded".into(),
            );
            return;
        };
        self.inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Signal {
                root: binding.root,
                path,
                previous: None,
                kind: "modified".into(),
                source: "harness/tool".into(),
                reported: Some((seat, generation)),
                at: now_ms(),
            });
    }
    pub fn reconcile_known(&mut self, references: impl IntoIterator<Item = String>) {
        if self.commits_only {
            return;
        }
        let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
        let mut clipped = false;
        for reference in references {
            if inbox.queue.len() >= PENDING {
                clipped = true;
                break;
            }
            if reference.contains("://") || reference.starts_with("git:") {
                continue;
            }
            let root = self
                .roots
                .iter()
                .enumerate()
                .filter(|(_, root)| {
                    (!root.prefix.is_empty() && reference.starts_with(&root.prefix))
                        || (root.prefix.is_empty() && !reference.starts_with("worktree:"))
                })
                .max_by_key(|(_, root)| root.prefix.len());
            if let Some((id, root)) = root {
                let path = PathBuf::from(reference.strip_prefix(&root.prefix).unwrap());
                if path
                    .components()
                    .any(|c| !matches!(c, Component::Normal(_)))
                    || ignored(&path)
                {
                    continue;
                }
                if inbox.contains(id, &path) {
                    continue;
                }
                let kind = if root.path.join(&path).symlink_metadata().is_ok() {
                    "modified"
                } else {
                    "deleted"
                };
                inbox.push(Signal {
                    root: id,
                    path,
                    previous: None,
                    kind: kind.into(),
                    source: "filesystem/reconcile".into(),
                    reported: None,
                    at: now_ms(),
                });
            }
        }
        drop(inbox);
        if clipped {
            bounded_gap(
                &mut self.gaps,
                "artifact-reconcile-capacity: additional known paths remain unverified".into(),
            );
        }
    }
    /// Four IO jobs total, one Git snapshot at a time. A completed Git snapshot
    /// yields at most 128 changes plus an explicit gap; files add at most four.
    pub fn poll(&mut self, active: &[(Ulid, u64, u64)]) -> (Vec<Hashed>, Vec<String>) {
        let mut completed = Vec::new();
        while let Some(job) = self.jobs.try_join_next_with_id() {
            let id = match &job {
                Ok((id, _)) => *id,
                Err(error) => error.id(),
            };
            self.in_flight.retain(|_, task| *task != id);
            if self.git_job == Some(id) {
                self.git_job = None;
            }
            match job {
                Ok((_, Finished::File(mut row))) => {
                    // Also fence hashes already admitted before an exclusion check.
                    if ignored(Path::new(&row.reference)) {
                        continue;
                    }
                    if row
                        .previous_ref
                        .as_deref()
                        .is_some_and(|path| ignored(Path::new(path)))
                    {
                        row.previous_ref = None;
                        if row.kind == "renamed" {
                            row.kind = "created".into();
                        }
                    }
                    completed.push(row);
                }
                Ok((_, Finished::Git(root, result, at))) => match result {
                    Ok(Some(snapshot)) => {
                        self.git_failed.remove(&root);
                        if snapshot.clipped
                            && self
                                .git_state
                                .get(&root)
                                .is_none_or(|old| !old.clipped || old.refs != snapshot.refs)
                        {
                            bounded_gap(
                                &mut self.gaps,
                                "git-ref-scan-bound: retained first128 refs".into(),
                            );
                        }
                        let previous = self.git_state.insert(root, snapshot.clone());
                        if let Some(old) = previous
                            .or_else(|| self.commits_only.then(super::git::Snapshot::default))
                        {
                            let prefix = self.roots[root].prefix.clone();
                            let mut attribution = Attribution::inferred(vec![]);
                            if let Some(seat) = snapshot.trailer {
                                attribution.candidates.push(seat);
                                attribution.reason = Some("git-trailer-unverified".into());
                            }
                            if snapshot.head != old.head
                                && let Some(commit) = snapshot.head.clone()
                            {
                                completed.push(Hashed {
                                    commit: Some(commit.clone()),
                                    reference: format!("git:{prefix}commit/{commit}"),
                                    previous_ref: None,
                                    kind: "committed".into(),
                                    source: "git/commit".into(),
                                    attribution: attribution.clone(),
                                    digest: snapshot.digest.clone(),
                                    bytes: None,
                                    reason: Some(
                                        "observed HEAD change; commit authorship unverified".into(),
                                    ),
                                    at,
                                });
                            }
                            for name in snapshot
                                .refs
                                .keys()
                                .chain(old.refs.keys())
                                .collect::<std::collections::BTreeSet<_>>()
                            {
                                if snapshot.refs.get(name) == old.refs.get(name) {
                                    continue;
                                }
                                let target = snapshot.refs.get(name);
                                completed.push(Hashed {
                                    commit: target.cloned(),
                                    reference: format!("git:{prefix}{name}"),
                                    previous_ref: None,
                                    kind: if target.is_none() {
                                        "deleted"
                                    } else if old.refs.contains_key(name) {
                                        "modified"
                                    } else {
                                        "created"
                                    }
                                    .into(),
                                    source: "git/ref".into(),
                                    attribution: attribution.clone(),
                                    digest: target.map(|value| {
                                        format!("sha256:{:x}", Sha256::digest(value.as_bytes()))
                                    }),
                                    bytes: None,
                                    reason: Some("git-ref-value; authorship unverified".into()),
                                    at,
                                });
                                if completed.len() >= 128 {
                                    bounded_gap(&mut self.gaps, "git-ref-change-bound".into());
                                    break;
                                }
                            }
                        }
                    }
                    Ok(None) => {}
                    Err(_) => {
                        if self.git_failed.insert(root) {
                            bounded_gap(&mut self.gaps, "git-observation-unavailable".into());
                        }
                    }
                },
                Err(_) => bounded_gap(&mut self.gaps, "artifact-hash-job-lost".into()),
            }
        }
        if self.jobs.len() < HASH_JOBS
            && self.git_job.is_none()
            && !self.roots.is_empty()
            && self.git_at.elapsed() >= std::time::Duration::from_secs(15)
        {
            let root = self.git_cursor % self.roots.len();
            self.git_cursor = self.git_cursor.wrapping_add(1);
            self.git_at = std::time::Instant::now();
            if self.roots[root]
                .path
                .join(".git")
                .symlink_metadata()
                .is_ok()
            {
                let path = self.roots[root].path.clone();
                let commits_only = self.commits_only;
                let task = self.jobs.spawn_blocking_on(
                    move || {
                        Finished::Git(
                            root,
                            if commits_only {
                                super::git::Snapshot::head_only(&path)
                            } else {
                                super::git::Snapshot::load(&path)
                            },
                            now_ms(),
                        )
                    },
                    &self.handle,
                );
                self.git_job = Some(task.id());
            }
        }
        let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
        if inbox.lost != 0 {
            bounded_gap(
                &mut self.gaps,
                format!(
                    "artifact-watch-overflow: {} hints; reconciliation required",
                    inbox.lost
                ),
            );
            inbox.lost = 0;
        }
        let mut budget = inbox.queue.len().min(64);
        while self.jobs.len() < HASH_JOBS && budget > 0 {
            budget -= 1;
            let Some(signal) = inbox.pop_front() else {
                break;
            };
            if ignored(&signal.path) {
                continue;
            }
            let root = self.roots[signal.root].clone();
            let reference = locate(&root, &signal.path).unwrap();
            let previous = signal
                .previous
                .as_ref()
                .and_then(|path| locate(&root, path));
            if self.in_flight.contains_key(&reference)
                || previous
                    .as_ref()
                    .is_some_and(|reference| self.in_flight.contains_key(reference))
            {
                inbox.push(signal);
                continue;
            }

            let attribution = if let Some((seat, generation)) = signal.reported {
                Attribution::reported(seat, generation)
            } else {
                Attribution::inferred(
                    active
                        .iter()
                        .filter(|(seat, generation, at)| {
                            signal.at.abs_diff(*at) <= 2000
                                && self.bindings.get(seat).is_some_and(|binding| {
                                    binding.generation == *generation && binding.root == signal.root
                                })
                        })
                        .map(|(seat, generation, _)| (*seat, *generation))
                        .collect(),
                )
            };
            let job = self.jobs.spawn_blocking_on(
                move || Finished::File(hash(root, signal, attribution)),
                &self.handle,
            );
            self.in_flight.insert(reference, job.id());
            if let Some(previous) = previous {
                self.in_flight.insert(previous, job.id());
            }
        }
        let gaps = self.gaps.drain(..self.gaps.len().min(16)).collect();
        (completed, gaps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn import_staging_is_excluded_from_hooks_reconciliation_and_admitted_hashes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let mut detector = Detector::new(&root, tokio::runtime::Handle::current()).unwrap();
        let stage = format!(
            ".bboxy-import-c025b21f11d2-{}/imports/raw/source.source",
            Ulid::new()
        );
        let seat = Ulid::new();
        detector.register(seat, 1, &root, true).unwrap();
        assert!(detector.normalize(seat, 1, &stage).is_none());
        assert!(!detector.owns(seat, 1, &stage));
        detector.reconcile_known([stage.clone()]);
        let event = crate::adapters::hook::prepare(
            serde_json::json!({
                "hook_event_name":"PostToolUse", "tool_name":"Write",
                "tool_input":{"file_path":root.join(&stage)}
            }),
            "fixture",
        )
        .unwrap();
        detector.hook(seat, 1, &event);
        assert!(detector.inbox.lock().unwrap().queue.is_empty());
        detector.inbox.lock().unwrap().push(Signal {
            root: 0,
            path: stage.clone().into(),
            previous: None,
            kind: "created".into(),
            source: "filesystem".into(),
            reported: None,
            at: now_ms(),
        });
        assert!(detector.poll(&[]).0.is_empty());
        assert!(
            detector.jobs.is_empty(),
            "reserved queued path reached hashing"
        );
        let (sent, ready) = tokio::sync::oneshot::channel();
        detector.jobs.spawn(async move {
            sent.send(()).unwrap();
            Finished::File(Hashed {
                commit: None,
                reference: stage,
                previous_ref: None,
                kind: "created".into(),
                source: "filesystem".into(),
                attribution: Attribution::inferred(vec![]),
                digest: None,
                bytes: None,
                reason: None,
                at: now_ms(),
            })
        });
        ready.await.unwrap();
        tokio::task::yield_now().await;
        assert!(
            detector.poll(&[]).0.is_empty(),
            "reserved admitted hash escaped"
        );
        assert!(
            detector.jobs.is_empty(),
            "admitted hash was not consumed by the check"
        );
        for name in [
            ".bboxy-import-notes",
            ".bboxy-import-C025B21F11D2-01M64FDAXVG0N8AN7DX3MNZT3H",
            ".bboxy-import-c025b21f11d2-01M64FDAXVG0N8AN7DX3MNZT3H.md",
        ] {
            assert!(!ignored(Path::new(name)), "ordinary name hidden: {name}");
        }
        for name in [
            "clients/app/dist/assets/index-Bx1.js",
            "web/.svelte-kit/output/a.js",
            "tools/__pycache__/m.pyc",
        ] {
            assert!(ignored(Path::new(name)), "build output observed: {name}");
        }
        assert!(!ignored(Path::new("src/distance.rs")));
    }
    // keeps: regression unchanged_clipped_git_refs_produce_no_activity_for_ten_seconds
    // Completed scans, rather than elapsed silence, prove unchanged snapshots are quiet.
    #[tokio::test]
    async fn unchanged_clipped_snapshots_stay_quiet_until_a_retained_ref_changes() {
        async fn complete(
            detector: &mut Detector,
            snapshot: super::super::git::Snapshot,
            at: u64,
        ) -> (Vec<Hashed>, Vec<String>) {
            let (done, finished) = tokio::sync::oneshot::channel();
            let task = detector.jobs.spawn(async move {
                done.send(()).unwrap();
                Finished::Git(0, Ok(Some(snapshot)), at)
            });
            detector.git_job = Some(task.id());
            // This current-thread task has no suspension after send: its result
            // is ready when the receiver resumes, with no scheduler-speed race.
            finished.await.unwrap();
            detector.poll(&[])
        }
        let root = tempfile::tempdir().unwrap();
        let mut detector = Detector::new(root.path(), tokio::runtime::Handle::current()).unwrap();
        let mut snapshot = super::super::git::Snapshot {
            head: Some("a".repeat(40)),
            digest: Some("sha256:original".into()),
            trailer: None,
            refs: (0..128)
                .map(|n| (format!("refs/tags/bound-{n:03}"), "a".repeat(40)))
                .collect(),
            clipped: true,
        };
        let (rows, gaps) = complete(&mut detector, snapshot.clone(), 0).await;
        assert!(rows.is_empty());
        assert_eq!(gaps, ["git-ref-scan-bound: retained first128 refs"]);
        for second in 1..=10 {
            let (rows, gaps) = complete(&mut detector, snapshot.clone(), second * 1000).await;
            assert!(
                rows.is_empty(),
                "unchanged scan emitted activity at {second}"
            );
            assert!(
                gaps.is_empty(),
                "unchanged scan repeated its gap at {second}"
            );
        }
        snapshot
            .refs
            .insert("refs/tags/bound-000".into(), "b".repeat(40));
        let (rows, gaps) = complete(&mut detector, snapshot, 11000).await;
        assert_eq!(gaps, ["git-ref-scan-bound: retained first128 refs"]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].reference, "git:refs/tags/bound-000");
        assert_eq!(rows[0].source, "git/ref");
        assert_eq!(rows[0].kind, "modified");
        assert_eq!(
            rows[0].commit.as_deref(),
            Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        );
        assert_eq!(rows[0].at, 11000);
    }

    fn signal(path: String) -> Signal {
        Signal {
            root: 0,
            path: path.into(),
            previous: None,
            kind: "modified".into(),
            source: "filesystem".into(),
            reported: None,
            at: 1,
        }
    }
    #[test]
    fn hint_overflow_is_bounded_and_reported_hint_survives_coalescing() {
        let mut inbox = Inbox::default();
        let seat = Ulid::new();
        let mut reported = signal("reported".into());
        reported.reported = Some((seat, 7));
        reported.source = "harness/tool".into();
        inbox.push(reported);
        inbox.push(signal("reported".into()));
        assert_eq!(inbox.queue[0].reported, Some((seat, 7)));
        for n in 0..PENDING + 10 {
            inbox.push(signal(format!("file-{n}")));
        }
        assert_eq!(inbox.queue.len(), PENDING);
        assert_eq!(inbox.lost, 11);
        assert_eq!(
            Attribution::inferred(vec![(seat, 7), (Ulid::new(), 1)]).seat,
            None
        );
    }

    #[test]
    fn twenty_commit_checkout_burst_coalesces_without_losing_reported_hints() {
        let started = std::time::Instant::now();
        let mut inbox = Inbox::default();
        let seat = Ulid::new();
        for n in 0..PENDING {
            let mut row = signal(format!("src/checkout-{n:04}.rs"));
            row.reported = Some((seat, 7));
            row.source = "harness/tool".into();
            inbox.push(row);
        }
        for _ in 0..20 {
            for n in 0..PENDING {
                inbox.push(signal(format!("src/checkout-{n:04}.rs")));
            }
        }
        assert_eq!(inbox.queue.len(), PENDING);
        assert_eq!(inbox.lost, 0);
        assert!(
            inbox
                .queue
                .iter()
                .all(|row| row.reported == Some((seat, 7)))
        );
        eprintln!(
            "watcher_checkout_burst paths={PENDING} commits=20 hints={} elapsed_us={}",
            PENDING * 21,
            started.elapsed().as_micros()
        );
    }

    #[test]
    fn indexed_hints_preserve_fifo_roots_kinds_and_wrapping_positions() {
        let mut inbox = Inbox {
            head: usize::MAX - 1,
            ..Inbox::default()
        };
        inbox.push(signal("a".into()));
        let mut created = signal("a".into());
        created.kind = "created".into();
        inbox.push(created);
        let mut other_root = signal("a".into());
        other_root.root = 1;
        inbox.push(other_root);
        inbox.push(signal("b".into()));
        assert_eq!(inbox.queue.len(), 4);
        assert_eq!(inbox.pop_front().unwrap().path, Path::new("a"));
        inbox.push(signal("a".into()));
        let mut update = signal("b".into());
        update.at = 99;
        inbox.push(update);
        assert_eq!(inbox.queue.len(), 4);
        let first = inbox.pop_front().unwrap();
        assert_eq!(first.kind, "created");
        assert!(inbox.contains(0, Path::new("a")));
        assert_eq!(inbox.pop_front().unwrap().root, 1);
        let b = inbox.pop_front().unwrap();
        assert_eq!(b.path, Path::new("b"));
        assert_eq!(b.at, 99);
        assert_eq!(inbox.pop_front().unwrap().path, Path::new("a"));
        assert!(inbox.modified.is_empty());
        assert!(inbox.paths.is_empty());
        assert!(inbox.pop_front().is_none());
    }

    #[test]
    fn ignored_git_burst_never_takes_the_inbox_lock_or_spends_its_capacity() {
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let guard = inbox.lock().unwrap();
        let producer = inbox.clone();
        let (sent, received) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let root = Path::new("/private/fixture");
            let mut event = notify::Event::new(notify::EventKind::Modify(ModifyKind::Any));
            event.paths = (0..PENDING)
                .map(|n| root.join(format!(".git/objects/{n}")))
                .collect();
            record_fs_event(&producer, root, 0, Ok(event));
            sent.send(()).unwrap();
        });
        let result = received.recv_timeout(std::time::Duration::from_secs(2));
        drop(guard);
        thread.join().unwrap();
        assert!(
            result.is_ok(),
            "ignored filesystem hints waited for the owner lock"
        );
        let inbox = inbox.lock().unwrap();
        assert!(inbox.queue.is_empty());
        assert_eq!(inbox.lost, 0);
    }

    #[test]
    fn event_batch_limits_only_relevant_paths_and_preserves_rename_boundaries() {
        let root = Path::new("/private/fixture");
        let mut event = notify::Event::new(notify::EventKind::Modify(ModifyKind::Any));
        event.paths = (0..256)
            .map(|n| root.join(format!("target/{n}")))
            .chain((0..130).map(|n| root.join(format!("src/{n}.rs"))))
            .collect();
        let (rows, lost) = fs_hints(root, 0, Ok(event));
        assert_eq!(rows.len(), 128);
        assert_eq!(lost, 2);
        for (from, to, kind) in [
            ("src/a", "src/b", "renamed"),
            ("src/a", ".git/a", "deleted"),
            ("target/a", "src/b", "created"),
        ] {
            let event = notify::Event::new(notify::EventKind::Modify(ModifyKind::Name(
                RenameMode::Both,
            )))
            .add_path(root.join(from))
            .add_path(root.join(to));
            let (rows, lost) = fs_hints(root, 0, Ok(event));
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].kind, kind);
            assert_eq!(rows[0].previous.is_some(), kind == "renamed");
            assert_eq!(lost, 0);
        }
    }
    // keeps: spec provenance
    #[test]
    fn root_fd_refuses_symlink_parents_and_preserves_full_digest_semantics() {
        let temp = tempfile::tempdir().unwrap();
        let root = Root {
            path: temp.path().to_owned(),
            prefix: String::new(),
            dir: Some(Arc::new(File::open(temp.path()).unwrap())),
        };
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret"), b"private").unwrap();
        std::os::unix::fs::symlink(outside.path(), temp.path().join("link")).unwrap();
        assert!(open_regular(&root, Path::new("link/secret")).is_err());
        assert!(relative(&root.path, &root.path.join("../escape")).is_none());
        assert!(relative(&root.path, &root.path.join(".gnupg/key")).is_none());
        std::fs::write(temp.path().join("output"), b"complete").unwrap();
        let row = hash(root, signal("output".into()), Attribution::inferred(vec![]));
        assert_eq!(
            row.digest,
            Some(format!("sha256:{:x}", Sha256::digest(b"complete")))
        );
        assert_eq!(row.bytes, Some(8));
        assert!(row.reason.is_none());
    }
}

#[cfg(test)]
mod rescan_tests {
    use super::*;
    #[test]
    fn saturated_rescan_reports_incomplete_without_refilling_overflow() {
        let temp = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let mut detector = Detector::new(temp.path(), runtime.handle().clone()).unwrap();
        detector.reconcile_known((0..PENDING + 1).map(|n| format!("missing-{n}")));
        let inbox = detector.inbox.lock().unwrap();
        assert_eq!(inbox.queue.len(), PENDING);
        assert_eq!(inbox.lost, 0);
        drop(inbox);
        assert!(
            detector
                .gaps
                .iter()
                .any(|reason| reason.starts_with("artifact-reconcile-capacity"))
        );
        detector.reconcile_known((0..PENDING).map(|n| format!("missing-{n}")));
        assert_eq!(detector.inbox.lock().unwrap().lost, 0);
    }
}

#[cfg(test)]
#[path = "detector/commit_boundary_tests.rs"]
mod commit_boundary_tests;
