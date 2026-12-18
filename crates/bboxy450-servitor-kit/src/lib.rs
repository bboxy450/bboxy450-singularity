// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Start, build and check a servitor.
//!
//! Three verbs, each a plain function:
//!
//! - [`new`] writes a small crate you own from a template ([`KITS`]). It never overwrites.
//! - [`build`] compiles it to a `.wasm` cartridge.
//! - [`check`] refuses a cartridge a host could not run, naming the reason, then plays it.
//!
//! A new crate carries its own copy of `bboxy450-servitor` (one file), so it builds with no
//! network and everything it depends on can be read and changed in place.
#![allow(
    clippy::disallowed_methods,
    reason = "a build tool run by a person or a tool call, never on a UI thread"
)]

#[cfg(feature = "check")]
use bboxy450_servitor::IMPORTS;
#[cfg(feature = "check")]
use bboxy450_wasm::{Cart, Input, Limits, custom_section, meta};
use std::path::{Path, PathBuf};
use std::{fs, process::Command};

/// A template: a complete small servitor to start from.
pub struct Kit {
    pub name: &'static str,
    pub about: &'static str,
    source: &'static str,
}

pub const KITS: &[Kit] = &[
    Kit {
        name: "game",
        about: "a game: steer with arrows, WASD or a held pointer to collect coins in 3D",
        source: include_str!("../kits/game.rs"),
    },
    Kit {
        name: "screen",
        about: "a phone screen: title bar, a tappable list and a button, laid out from the size",
        source: include_str!("../kits/screen.rs"),
    },
    Kit {
        name: "sim",
        about: "a simulation: fixed steps, so the same inputs give the same world bytes",
        source: include_str!("../kits/sim.rs"),
    },
    Kit {
        name: "cad",
        about: "a CAD part: the design is a few numbers, sent out on a port",
        source: include_str!("../kits/cad.rs"),
    },
    Kit {
        name: "worker",
        about: "a worker with no picture: takes jobs on one port, answers on another",
        source: include_str!("../kits/worker.rs"),
    },
];

const GUEST: &str = include_str!("../../bboxy450-servitor/src/lib.rs");
const GUEST_LICENSE: &str = include_str!("../LICENSE");
const TARGET: &str = "wasm32-unknown-unknown";

/// The files of a new servitor crate, as paths under its directory and their text.
pub fn files(name: &str, kit: &str) -> Result<Vec<(&'static str, String)>, String> {
    let named = name.len() <= 40
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !named {
        return Err(format!(
            "name {name:?}: use a lowercase letter, then lowercase letters, digits or '-', at most 40"
        ));
    }
    let Some(kit) = KITS.iter().find(|k| k.name == kit) else {
        let known: Vec<_> = KITS.iter().map(|k| k.name).collect();
        return Err(format!("no kit {kit:?}; the kits are {}", known.join(", ")));
    };
    let manifest = format!(
        "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
         [lib]\ncrate-type = [\"cdylib\"]\n\n\
         [dependencies]\n# The whole guest side, one file, copied here so you can read and change it.\n\
         bboxy450-servitor = {{ path = \"bboxy450-servitor\" }}\n\n\
         [profile.release]\nopt-level = \"s\"\nlto = true\npanic = \"abort\"\n\n\
         # Its own workspace: builds the same inside any other project.\n[workspace]\n"
    );
    let guest_manifest = "[package]\nname = \"bboxy450-servitor\"\nversion = \"0.2.0\"\nedition = \"2024\"\n\
         license-file = \"LICENSE\"\n\
         description = \"The guest side of a bboxy WASM cartridge. Copied from https://github.com/bboxy450/bboxy450-singularity/tree/main/crates/bboxy450-servitor\"\n";
    Ok(vec![
        ("Cargo.toml", manifest),
        ("src/lib.rs", kit.source.replace("NAME", name)),
        ("bboxy450-servitor/Cargo.toml", guest_manifest.to_string()),
        ("bboxy450-servitor/src/lib.rs", GUEST.to_string()),
        ("bboxy450-servitor/LICENSE", GUEST_LICENSE.to_string()),
    ])
}

/// How to compile a servitor crate, run in its directory.
pub const BUILD: &str = "cargo build --release --target wasm32-unknown-unknown";

/// Write a new servitor crate at `dir`, which must not exist yet. Returns the files written.
pub fn new(dir: &Path, name: &str, kit: &str) -> Result<Vec<PathBuf>, String> {
    let files = files(name, kit)?;
    // create_dir fails when anything is already there: nothing is ever overwritten.
    fs::create_dir(dir).map_err(|e| format!("{}: {e}; choose a new directory", dir.display()))?;
    let mut written = vec![];
    for (path, text) in files {
        let path = dir.join(path);
        let parent = path.parent().expect("a file under dir");
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        written.push(path);
    }
    Ok(written)
}

/// Compile the servitor crate at `dir` and return its `.wasm`. Build output goes to
/// `target_dir`, or `dir/target`.
pub fn build(dir: &Path, target_dir: Option<&Path>) -> Result<PathBuf, String> {
    let manifest = dir.join("Cargo.toml");
    let manifest = manifest.canonicalize().map_err(|e| format!("{}: {e}", manifest.display()))?;
    let target = target_dir.map_or_else(|| dir.join("target"), Path::to_path_buf);
    let out = Command::new("cargo")
        .args(["build", "--lib", "--release", "--message-format=json-render-diagnostics"])
        .args(["--target", TARGET, "--manifest-path"])
        .arg(&manifest)
        .arg("--target-dir")
        .arg(&target)
        // The caller's build settings are for its own project, not for this cartridge.
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .output()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let hint = if err.contains("target may not be installed") || err.contains("can't find crate for `core`") {
            format!("\nthe {TARGET} target is missing: rustup target add {TARGET}")
        } else {
            String::new()
        };
        return Err(format!("build failed:\n{}{hint}", err.trim_end()));
    }
    // A prior .wasm may still exist after a crate-type or target name change.
    let mut files = Vec::new();
    for line in out.stdout.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
        let row: serde_json::Value = serde_json::from_slice(line).map_err(|e| e.to_string())?;
        if row["reason"] == "compiler-artifact"
            && row["manifest_path"].as_str().map(Path::new) == Some(manifest.as_path())
            && row["target"]["crate_types"].as_array().is_some_and(|types| types.iter().any(|t| t == "cdylib"))
        {
            files.extend(row["filenames"].as_array().into_iter().flatten()
                .filter_map(|s| s.as_str()).filter(|s| s.ends_with(".wasm")).map(PathBuf::from));
        }
    }
    let [wasm]: [PathBuf; 1] = files.try_into().map_err(|_| "expected one cdylib WASM output")?;
    if !wasm.is_file() {
        return Err(format!("{} was not produced", wasm.display()));
    }
    Ok(wasm)
}

#[cfg(feature = "check")]
/// What [`check`] found in a cartridge that passed.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    pub title: Option<String>,
    pub size: Option<(f32, f32)>,
    /// What it says it is for (`job` in its `bboxy` section).
    pub job: Option<String>,
    /// Ports it asks for. A host grants them or not; it must run either way.
    pub ports: Vec<String>,
    /// The `bboxy` imports it uses.
    pub imports: Vec<String>,
    /// Bytes of world the host can hold; `None` when it exports no state block.
    pub world: Option<usize>,
    /// Things drawn in the last of the frames played.
    pub draws: usize,
    pub bytes: usize,
}

#[cfg(feature = "check")]
/// How many frames [`check`] plays.
pub const FRAMES: usize = 60;

#[cfg(feature = "check")]
/// Check a cartridge: every import is one the host provides with that exact type, it exports
/// `frame` and its memory, its state block is whole, and it starts and plays [`FRAMES`] frames
/// with every port it asks for granted. The error names what to fix.
pub fn check(wasm: &[u8]) -> Result<Checked, String> {
    let shape = shape(wasm).ok_or("not a WASM module this tool can read")?;
    let mut imports = vec![];
    for (module, name, sig) in &shape.imports {
        let known = IMPORTS.iter().find(|i| module == "bboxy" && i.name == name);
        let Some(known) = known else {
            let names: Vec<_> = IMPORTS.iter().map(|i| i.name).collect();
            return Err(format!(
                "import {module}.{name} is not provided by any host; a servitor may import only bboxy.{{{}}}",
                names.join(", ")
            ));
        };
        let want = format!("({}) -> ({})", known.params, known.result);
        match sig {
            Some(sig) if *sig == want => {}
            Some(sig) => {
                return Err(format!(
                    "import bboxy.{name} has type {sig}; the host provides {want} (i is i32, f is f32)"
                ));
            }
            None => return Err(format!("import bboxy.{name} must be a function")),
        }
        imports.push(name.clone());
    }
    let exports = |name: &str, kind: u8| shape.exports.iter().any(|(n, k)| n == name && *k == kind);
    if !exports("frame", 0) {
        return Err("no exported function `frame(dt: f32)`: the host has nothing to run".into());
    }
    if !exports("memory", 2) {
        return Err("no exported `memory`: the host cannot read text or the state block".into());
    }
    if exports("state", 0) != exports("state_size", 0) {
        return Err("export both `state` and `state_size`, or neither (use the state! macro)".into());
    }
    let about = meta(wasm);
    let grants: Vec<&str> = about.ports.iter().map(String::as_str).collect();
    let mut cart = Cart::new(wasm, &grants, Limits::default()).map_err(|e| e.to_string())?;
    cart.init().map_err(|e| format!("init {e}"))?;
    let world = cart.state().map(|s| s.len());
    if exports("state", 0) && world.is_none() {
        return Err("the state block is empty or lies outside the cartridge's memory".into());
    }
    let (w, h) = (about.w.unwrap_or(640.), about.h.unwrap_or(400.));
    let mut draws = 0;
    for n in 0..FRAMES {
        let input = Input { t: n as f64 / 60., w, h, ..Input::default() };
        draws = cart
            .frame(1. / 60., &input)
            .map_err(|e| format!("frame {n} {e}"))?
            .len();
    }
    Ok(Checked {
        job: text_field(wasm, "job"),
        title: about.title,
        size: about.w.zip(about.h),
        ports: about.ports,
        imports,
        world,
        draws,
        bytes: wasm.len(),
    })
}

#[cfg(feature = "check")]
/// A string field of the flat JSON in the `bboxy` section.
fn text_field(wasm: &[u8], key: &str) -> Option<String> {
    let json: serde_json::Value = serde_json::from_slice(custom_section(wasm, "bboxy")?).ok()?;
    json.get(key)?.as_str().map(str::to_owned)
}

#[cfg(feature = "check")]
/// The imports (with function types spelled like [`bboxy450_servitor::Import`]) and exports.
struct Shape {
    imports: Vec<(String, String, Option<String>)>,
    exports: Vec<(String, u8)>,
}

#[cfg(feature = "check")]
/// Read the type, import and export sections. `None` for anything malformed.
fn shape(wasm: &[u8]) -> Option<Shape> {
    struct Bytes<'a>(&'a [u8], usize);
    impl Bytes<'_> {
        fn byte(&mut self) -> Option<u8> {
            let b = *self.0.get(self.1)?;
            self.1 += 1;
            Some(b)
        }
        fn number(&mut self) -> Option<usize> {
            let (mut n, mut shift) = (0usize, 0);
            loop {
                let b = self.byte()?;
                n |= ((b & 0x7f) as usize) << shift;
                if b & 0x80 == 0 {
                    return Some(n);
                }
                shift += 7;
                if shift > 35 {
                    return None;
                }
            }
        }
        fn name(&mut self) -> Option<String> {
            let n = self.number()?;
            let s = self.0.get(self.1..self.1.checked_add(n)?)?;
            self.1 += n;
            String::from_utf8(s.to_vec()).ok()
        }
        fn values(&mut self) -> Option<String> {
            (0..self.number()?)
                .map(|_| {
                    Some(match self.byte()? {
                        0x7f => 'i',
                        0x7d => 'f',
                        0x7e => 'I',
                        0x7c => 'F',
                        _ => '?',
                    })
                })
                .collect()
        }
    }
    if wasm.get(..8)? != b"\0asm\x01\0\0\0" {
        return None;
    }
    let (mut types, mut shape) = (vec![], Shape { imports: vec![], exports: vec![] });
    let mut at = 8;
    while at < wasm.len() {
        let mut b = Bytes(wasm, at);
        let id = b.byte()?;
        let len = b.number()?;
        let end = b.1.checked_add(len).filter(|e| *e <= wasm.len())?;
        let mut b = Bytes(&wasm[..end], b.1);
        match id {
            1 => {
                for _ in 0..b.number()? {
                    if b.byte()? != 0x60 {
                        return None;
                    }
                    let (params, results) = (b.values()?, b.values()?);
                    types.push(format!("({params}) -> ({results})"));
                }
            }
            2 => {
                for _ in 0..b.number()? {
                    let (module, name) = (b.name()?, b.name()?);
                    let sig = match b.byte()? {
                        0 => Some(types.get(b.number()?)?.clone()),
                        // A table, memory or global import: skipped past by refusing it by name.
                        _ => None,
                    };
                    let function = sig.is_some();
                    shape.imports.push((module, name, sig));
                    if !function {
                        return Some(shape);
                    }
                }
            }
            7 => {
                for _ in 0..b.number()? {
                    let name = b.name()?;
                    let kind = b.byte()?;
                    b.number()?;
                    shape.exports.push((name, kind));
                }
            }
            _ => {}
        }
        at = end;
    }
    Some(shape)
}
