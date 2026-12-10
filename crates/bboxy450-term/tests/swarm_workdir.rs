// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#![allow(
    clippy::disallowed_methods,
    reason = "private unattended app/PTY fixture"
)]
use serde_json::Value;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
const BIN: &str = env!("CARGO_BIN_EXE_bboxy450-singularity");

struct Fixture {
    directory: tempfile::TempDir,
    root: PathBuf,
    binary: Option<PathBuf>,
    app: Option<Child>,
}
impl Fixture {
    fn new() -> Self {
        Self::with_directory(tempfile::tempdir().unwrap())
    }
    fn with_directory(directory: tempfile::TempDir) -> Self {
        let root = directory.path().canonicalize().unwrap();
        for name in [
            "home",
            "bin",
            "repository",
            "project with spaces",
            "override",
            "other swarm",
        ] {
            fs::create_dir(root.join(name)).unwrap();
        }
        fs::write(
            root.join("home/.zprofile"),
            format!(
                "export PATH='{}:/usr/bin:/bin'\nexport LAUNCH_VALUE=from-profile\n",
                root.join("bin").display()
            ),
        )
        .unwrap();
        fs::write(root.join("home/.zshrc"), "PROMPT='%# '\n").unwrap();
        fs::write(
            root.join("bin/claude"),
            "#!/bin/sh\nprintf '\\nCWD:%s\\n' \"$PWD\"\nexec /bin/cat\n",
        )
        .unwrap();
        fs::set_permissions(root.join("bin/claude"), fs::Permissions::from_mode(0o700)).unwrap();
        Self {
            directory,
            root,
            binary: None,
            app: None,
        }
    }
    fn command(&self) -> Command {
        // A fixture may copy the current app beside its private native launcher.
        // This exercises bundled-binary resolution without changing the shared target.
        let private = self.root.join("bin/bboxy450-singularity");
        let mut command = Command::new(self.binary.clone().unwrap_or_else(|| {
            if private.is_file() {
                private
            } else {
                PathBuf::from(BIN)
            }
        }));
        self.environment(&mut command);
        command
    }
    fn environment(&self, command: &mut Command) {
        let uv = std::env::var_os("BBOXY_PREPARED_GUI_BUNDLE").map(|_| {
            let path = std::env::var_os("PATH").unwrap_or_default();
            std::env::split_paths(&path)
                .map(|dir| dir.join("uv"))
                .filter_map(|candidate| candidate.canonicalize().ok())
                .find(|candidate| {
                    candidate.metadata().is_ok_and(|entry| {
                        entry.is_file() && entry.permissions().mode() & 0o111 != 0
                    })
                })
                .expect("uv must be on the host PATH for the private GUI handoff installer")
        });
        command
            .env_clear()
            .env("HOME", self.root.join("home"))
            .env("ZDOTDIR", self.root.join("home"))
            .env("CODEX_HOME", self.root.join("home/.codex"))
            .env("CLAUDE_CONFIG_DIR", self.root.join("home/.claude"))
            .env("PATH", "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin")
            .env("TERM", "xterm-256color")
            .env("LANG", "en_US.UTF-8")
            .current_dir(&self.root)
            .stdin(Stdio::null());
        if let Some(uv) = uv {
            command.env("BBOXY_UV", uv);
        }
    }
    fn ctl(&self, args: &[&str]) -> Value {
        let output = self
            .command()
            .arg("ctl")
            .args(args)
            .arg("--run-dir")
            .arg(self.root.join("run"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {} {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
            self.log()
        );
        let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(reply["ok"], true, "{reply}");
        reply["data"].clone()
    }
    fn log(&self) -> String {
        fs::read_to_string(self.root.join("app.log")).unwrap_or_default()
    }
    fn start(&mut self) {
        let log = fs::File::create(self.root.join("app.log")).unwrap();
        let mut command = self.command();
        if let Some(theme) = std::env::var_os("BBOXY_UI_OVERLAY_THEME") {
            command.arg("--theme").arg(theme);
        }
        self.app = Some(
            command
                .args(["--headless", "--ctl", "--unattended", "--test-account"])
                .arg(self.root.join("account"))
                .arg("--run-dir")
                .arg(self.root.join("run"))
                .arg("--repository")
                .arg(self.root.join("repository"))
                .stdout(log.try_clone().unwrap())
                .stderr(log)
                .process_group(0)
                .spawn()
                .unwrap(),
        );
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            assert!(
                self.app.as_mut().unwrap().try_wait().unwrap().is_none(),
                "{}",
                self.log()
            );
            if self.root.join("run/gui.endpoint").exists() {
                let output = self
                    .command()
                    .args(["ctl", "app", "status", "--run-dir"])
                    .arg(self.root.join("run"))
                    .output()
                    .unwrap();
                if output.status.success() {
                    let status: Value = serde_json::from_slice(&output.stdout).unwrap();
                    if status["data"]["gui_ready"] == true
                        && status["data"]["backend_ready"] == true
                    {
                        break;
                    }
                }
            }
            assert!(Instant::now() < until, "{}", self.log());
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn spawn(&self, kind: &str, swarm: &str, folder: Option<&Path>) -> String {
        let mut args = vec!["seat", "spawn", kind, "--place", "tab", "--swarm", swarm];
        let path = folder.map(|path| path.to_str().unwrap());
        if let Some(path) = path {
            args.extend(["--cwd", path]);
        }
        self.ctl(&args)["seat"].as_str().unwrap().into()
    }
    fn expect_cwd(&self, seat: &str, folder: &Path) {
        let text = format!("(?m)^CWD:{}$", regex::escape(folder.to_str().unwrap()));
        self.ctl(&["seat", "wait", seat, "--text", &text, "--timeout", "10000"]);
    }
    fn owners(&self) -> Vec<u64> {
        ["supervisor", "logic"]
            .map(|name| {
                let value: Value = serde_json::from_slice(
                    &fs::read(self.root.join(format!("run/{name}.owner.json"))).unwrap(),
                )
                .unwrap();
                value["process"]["pid"].as_u64().unwrap()
            })
            .into()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let old = std::mem::replace(&mut self.directory, tempfile::tempdir().unwrap());
            eprintln!("failed private fixture retained: {}", old.keep().display());
        }
        let _keep_alive = &self.directory;
        let owners = crate::processes::backend_owners(&self.root.join("run"));
        let _ = self
            .command()
            .args(["ctl", "app", "stop", "--run-dir"])
            .arg(self.root.join("run"))
            .output();
        if let Some(child) = self.app.take() {
            crate::processes::retire_app_group(child);
        }
        crate::processes::retire_backends(owners);
    }
}

#[test]
#[ignore = "night: real app/PTY/window-journal boundary; make test-swarm runs it"]
fn swarm_workdir_is_inherited_overridden_and_retained_without_restarting_seats() {
    let mut fixture = Fixture::new();
    fixture.start();
    // An empty swarm exposes the folder control before its first harness.
    let layout = fixture.ctl(&["ui", "layout"]);
    let encoded = serde_json::to_string(&layout).unwrap();
    let swarm = regex::Regex::new(r"swarm-folder/([0-9A-Z]{26})/choose")
        .unwrap()
        .captures(&encoded)
        .expect("empty swarm has a real folder button")[1]
        .to_owned();
    let project = fixture.root.join("project with spaces");
    let set = fixture.ctl(&["ui", "swarm-workdir", &swarm, project.to_str().unwrap()]);
    assert_eq!(set["swarm_workdirs"][&swarm], project.to_str().unwrap());
    let first = fixture.spawn("claude", &swarm, None);
    fixture.expect_cwd(&first, &project);
    let before = fixture.ctl(&["seat", "ls"]);
    let old = before
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["record"]["id"] == first)
        .unwrap()
        .clone();
    let other = fixture.root.join("other swarm");
    fixture.ctl(&["ui", "swarm-workdir", &swarm, other.to_str().unwrap()]);
    let second = fixture.spawn("claude", &swarm, None);
    fixture.expect_cwd(&second, &other);
    let override_path = fixture.root.join("override");
    let explicit = fixture.spawn("claude", &swarm, Some(&override_path));
    fixture.expect_cwd(&explicit, &override_path);
    let after = fixture.ctl(&["seat", "ls"]);
    let retained = after
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["record"]["id"] == first)
        .unwrap();
    assert_eq!(old["state"]["process"], retained["state"]["process"]);
    assert_eq!(
        old["record"]["generation"],
        retained["record"]["generation"]
    );
    let new_space = fixture.ctl(&[
        "seat",
        "spawn",
        "claude",
        "--place",
        "space",
        "--cwd",
        override_path.to_str().unwrap(),
    ]);
    let other_swarm = new_space["swarm"].as_str().unwrap();
    assert_ne!(other_swarm, swarm);
    fixture.ctl(&[
        "ui",
        "swarm-workdir",
        other_swarm,
        override_path.to_str().unwrap(),
    ]);
    let isolated = fixture.spawn("claude", other_swarm, None);
    fixture.expect_cwd(&isolated, &override_path);
    let still_original = fixture.spawn("claude", &swarm, None);
    fixture.expect_cwd(&still_original, &other);
    // Wait for the actual durable window-state write before an abrupt UI loss.
    std::thread::sleep(Duration::from_millis(500));
    let owners = fixture.owners();
    let mut ui = fixture.app.take().unwrap();
    ui.kill().unwrap();
    ui.wait().unwrap();
    fixture.start();
    assert_eq!(fixture.owners(), owners);
    let restored = fixture.ctl(&["ui", "layout"]);
    assert_eq!(restored["swarm_workdirs"][&swarm], other.to_str().unwrap());
    assert_eq!(
        restored["swarm_workdirs"][other_swarm],
        override_path.to_str().unwrap()
    );
    if let Some(directory) = std::env::var_os("BBOXY_SWARM_EVIDENCE") {
        fs::create_dir_all(&directory).unwrap();
        let capture = PathBuf::from(directory).join("swarm-workdir.png");
        fixture.ctl(&["seat", "capture", "window", capture.to_str().unwrap()]);
    }
    let third = fixture.spawn("claude", &swarm, None);
    fixture.expect_cwd(&third, &other);
    fixture.ctl(&["ui", "swarm-workdir", &swarm, "default"]);
    let default = fixture.spawn("claude", &swarm, None);
    fixture.expect_cwd(&default, &fixture.root.join("repository"));
    fixture.ctl(&["app", "stop"]);
    assert!(fixture.app.as_mut().unwrap().wait().unwrap().success());
}

#[test]
#[ignore = "night: private ctl-driven launcher/PTY/restart boundary; make test-spawn runs it"]
fn spawn_parameters_ctl_flow_runs_the_architect_and_remembers_at_each_home() {
    let mut fixture = Fixture::new();
    let script = r#"#!/bin/sh
printf '%s\000' "$0" "$@" > "$HOME/$BBOXY_SEAT_ID.argv"
printf '%s\000' "$PWD" "${LAUNCH_VALUE-}" > "$HOME/$BBOXY_SEAT_ID.context"
printf '\nCWD:%s\n' "$PWD"
exec /bin/cat
"#;
    for name in ["claude", "custom-claude"] {
        fs::write(fixture.root.join("bin").join(name), script).unwrap();
        fs::set_permissions(
            fixture.root.join("bin").join(name),
            fs::Permissions::from_mode(0o700),
        )
        .unwrap();
    }
    fixture.start();
    let initial = fixture.ctl(&["ui", "layout"]);
    let encoded = serde_json::to_string(&initial).unwrap();
    let swarm = regex::Regex::new(r"swarm-folder/([0-9A-Z]{26})/choose")
        .unwrap()
        .captures(&encoded)
        .unwrap()[1]
        .to_owned();
    let folder = fixture.root.join("project with spaces");
    fixture.ctl(&["ui", "swarm-workdir", &swarm, folder.to_str().unwrap()]);
    let first = fixture.spawn("zsh", &swarm, None);
    fixture.ctl(&["ui", "focus", &first]);
    fixture.ctl(&["ui", "key", "cmd-d"]);
    fixture.ctl(&["ui", "key", "c", "l", "a", "u", "d", "e"]);
    let level = fixture.ctl(&["ui", "key", "right"]);
    assert_eq!(level["launcher_params"]["fields"][0]["value"], "oracle");
    assert_eq!(
        level["launcher_params"]["fields"][1]["value"],
        folder.to_str().unwrap()
    );
    let edited = fixture.ctl(&["ui", "key", "right", "down", "enter"]);
    assert_eq!(edited["launcher_params"]["fields"][0]["value"], "architect");
    let shown = edited["launcher_params"]["runs"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(rendered_runs(&edited).as_deref(), Some(shown.as_str()));
    fixture.ctl(&["ui", "key", "enter"]);
    let architect = wait_harness(&fixture, "claude", 1);
    fixture.ctl(&[
        "seat",
        "wait",
        &architect,
        "--text",
        "CWD:",
        "--timeout",
        "10000",
    ]);
    assert_eq!(
        read_nul(fixture.root.join(format!("home/{architect}.context")))[0],
        folder.to_str().unwrap()
    );
    let seats = fixture.ctl(&["seat", "ls"]);
    let seat = seats
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["record"]["id"] == architect)
        .unwrap();
    assert_eq!(seat["record"]["role"]["name"], "architect");
    assert_eq!(seat["record"]["swarm"], swarm);
    let argv = read_nul(fixture.root.join(format!("home/{architect}.argv")));
    assert!(
        argv.iter().any(|v| v.contains("ROLE: ARCHITECT")),
        "{argv:?}"
    );
    // The executable and user argv shown by Runs are the exact prefix supplied
    // to the harness adapter; runtime MCP/hook arguments follow that prefix.
    let command = Path::new(&argv[0]).file_name().unwrap().to_str().unwrap();
    let actual = bboxy450_term::spawn_params::Resolved {
        via: None,
        machine: None,
        role: Some("architect".into()),
        cwd: folder.to_string_lossy().into(),
        command: command.into(),
        args: vec![],
        env: vec![],
    };
    assert_eq!(shown, actual.runs());
    // Same parameter level edits command/arguments/env inline, Directory as a
    // typed value list. Enter accepts an edit; the next Enter launches.
    fixture.ctl(&[
        "ui",
        "key",
        "cmd-shift-d",
        "c",
        "l",
        "a",
        "u",
        "d",
        "e",
        "right",
    ]);
    set_parameter(&fixture, 2, "custom-claude");
    set_parameter(&fixture, 3, "--literal 'two words' '$HOME' ''");
    set_parameter(&fixture, 4, "LAUNCH_VALUE='two words'");
    fixture.ctl(&["ui", "key", "up", "up", "up", "right"]); // Environment -> Directory
    type_keys(&fixture, fixture.root.join("override").to_str().unwrap());
    fixture.ctl(&["ui", "key", "enter"]);
    let custom = fixture.ctl(&["ui", "layout"]);
    let runs = custom["launcher_params"]["runs"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(rendered_runs(&custom).as_deref(), Some(runs.as_str()));
    if let Some(directory) = std::env::var_os("BBOXY_SWARM_EVIDENCE") {
        fs::create_dir_all(&directory).unwrap();
        let capture = PathBuf::from(directory).join("spawn-parameters.png");
        fixture.ctl(&["seat", "capture", "window", capture.to_str().unwrap()]);
    }
    fixture.ctl(&["ui", "key", "enter"]);
    let second = wait_harness(&fixture, "claude", 2);
    fixture.ctl(&[
        "seat",
        "wait",
        &second,
        "--text",
        "CWD:",
        "--timeout",
        "10000",
    ]);
    let argv = read_nul(fixture.root.join(format!("home/{second}.argv")));
    assert_eq!(Path::new(&argv[0]).file_name().unwrap(), "custom-claude");
    assert_eq!(&argv[1..5], ["--literal", "two words", "$HOME", ""]);
    let context = read_nul(fixture.root.join(format!("home/{second}.context")));
    assert_eq!(
        context,
        [
            fixture.root.join("override").to_string_lossy().to_string(),
            "two words".into()
        ]
    );
    let actual = bboxy450_term::spawn_params::Resolved {
        via: None,
        machine: None,
        role: None,
        cwd: context[0].clone(),
        command: "custom-claude".into(),
        args: argv[1..5].to_vec(),
        env: vec![("LAUNCH_VALUE".into(), context[1].clone())],
    };
    assert_eq!(runs, actual.runs());
    // A successful launch, and only that launch, updates the shared homes.
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let text = fs::read_to_string(fixture.root.join("account/config.toml")).unwrap_or_default();
        let layout = fixture.ctl(&["ui", "layout"]);
        if text.contains("custom-claude")
            && layout["swarm_workdirs"][&swarm] == fixture.root.join("override").to_str().unwrap()
        {
            break;
        }
        assert!(Instant::now() < until, "choices were not persisted");
        std::thread::sleep(Duration::from_millis(20));
    }
    // The ctl layout reply fences the latest durable window state. Kill only
    // this fixture's UI; the exact backend owners survive the abrupt loss.
    let owners = fixture.owners();
    let mut old = fixture.app.take().unwrap();
    old.kill().unwrap();
    old.wait().unwrap();
    fixture.start();
    assert_eq!(fixture.owners(), owners);
    fixture.ctl(&["ui", "focus", &second]);
    let next = fixture.ctl(&["ui", "key", "cmd-d", "c", "l", "a", "u", "d", "e", "right"]);
    let fields = next["launcher_params"]["fields"].as_array().unwrap();
    assert_eq!(
        fields[0]["value"], "oracle",
        "Role is a setting, not the last launch"
    );
    assert_eq!(
        fields[1]["value"],
        fixture.root.join("override").to_str().unwrap()
    );
    assert_eq!(fields[2]["value"], "custom-claude");
    assert_eq!(fields[3]["value"], "--literal 'two words' '$HOME' ''");
    assert_eq!(fields[4]["value"], "'LAUNCH_VALUE=two words'");
    assert!(fields[1..].iter().all(|f| f["source"] == "last choice"));
    fixture.ctl(&["ui", "key", "esc", "esc"]);
    // The common Enter path uses these same defaults without opening the form.
    fixture.ctl(&["ui", "key", "cmd-t", "c", "l", "a", "u", "d", "e", "enter"]);
    let third = wait_harness(&fixture, "claude", 3);
    fixture.ctl(&[
        "seat",
        "wait",
        &third,
        "--text",
        "CWD:",
        "--timeout",
        "10000",
    ]);
    assert_eq!(
        read_nul(fixture.root.join(format!("home/{third}.context"))),
        context
    );
    let argv = read_nul(fixture.root.join(format!("home/{third}.argv")));
    assert_eq!(&argv[1..5], ["--literal", "two words", "$HOME", ""]);
    assert!(argv.iter().any(|v| v.contains("ROLE: ORACLE")));
}
fn read_nul(path: PathBuf) -> Vec<String> {
    let mut fields: Vec<_> = fs::read(path)
        .unwrap()
        .split(|b| *b == 0)
        .map(|b| String::from_utf8(b.to_vec()).unwrap())
        .collect();
    assert_eq!(fields.pop().as_deref(), Some(""));
    fields
}
fn wait_harness(fixture: &Fixture, kind: &str, count: usize) -> String {
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        let seats = fixture.ctl(&["seat", "ls"]);
        let rows: Vec<_> = seats
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["record"]["harness_kind"] == kind)
            .collect();
        if rows.len() == count {
            return rows.last().unwrap()["record"]["id"]
                .as_str()
                .unwrap()
                .into();
        }
        assert!(
            Instant::now() < until,
            "spawn missing: {seats}\n{}",
            fixture.log()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
fn type_keys(fixture: &Fixture, text: &str) {
    // Bounded ctl chrome keys, never PTY input or OS key injection.
    let chars: Vec<_> = text.chars().map(|c| c.to_string()).collect();
    for chunk in chars.chunks(32) {
        let mut args = vec!["ui", "key"];
        args.extend(chunk.iter().map(String::as_str));
        fixture.ctl(&args);
    }
}
fn set_parameter(fixture: &Fixture, index: usize, text: &str) {
    // Return to a known row using a unique typed label, then edit its selected value.
    fixture.ctl(&["ui", "key", "cmd-a"]);
    let label = ["Role", "Directory", "Command", "Arguments", "Environment"][index];
    type_keys(fixture, label);
    fixture.ctl(&["ui", "key", "right"]);
    type_keys(fixture, text);
    fixture.ctl(&["ui", "key", "enter"]);
}

fn rendered_runs(layout: &Value) -> Option<String> {
    fn text(node: &Value) -> String {
        node["text"].as_str().map(str::to_owned).unwrap_or_else(|| {
            node["children"]
                .as_array()
                .into_iter()
                .flatten()
                .map(text)
                .collect()
        })
    }
    fn find(node: &Value) -> Option<String> {
        if node["kind"]
            .as_str()
            .is_some_and(|kind| kind.ends_with("picker/div/cmdrow/cmdline"))
        {
            return Some(text(node));
        }
        node["children"].as_array()?.iter().find_map(find)
    }
    layout["tree"].as_array()?.iter().find_map(find)
}

fn click_region(fixture: &Fixture, key: &str) -> Value {
    let layout = fixture.ctl(&["ui", "layout"]);
    let r = layout["regions"][key]
        .as_array()
        .unwrap_or_else(|| panic!("missing {key}: {layout}"));
    let x = (r[0].as_f64().unwrap() + r[2].as_f64().unwrap() / 2.)
        .round()
        .to_string();
    let y = (r[1].as_f64().unwrap() + r[3].as_f64().unwrap() / 2.)
        .round()
        .to_string();
    fixture.ctl(&["ui", "click", &x, &y])
}

fn goto_swarm(fixture: &Fixture, swarm: &str) -> Value {
    fixture.ctl(&["ui", "key", "cmd-t"]);
    type_keys(fixture, &format!("goto swarm:{swarm}"));
    let frame = fixture.ctl(&["ui", "key", "enter"]);
    assert_eq!(frame["swarm"], swarm, "{frame}");
    assert_eq!(frame["launcher_open"], false);
    frame
}

// keeps: ux-prototype Settings — sidebar chat never reduces Settings height.
#[test]
#[ignore = "private ctl Settings resize/capture boundary; make test-settings-window"]
fn settings_uses_full_window_height_after_resizes() {
    fn named<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
        if node["kind"].as_str().is_some_and(|kind| {
            kind == format!("named:{key}") || kind.ends_with(&format!("/{key}"))
        }) {
            return Some(node);
        }
        node["children"]
            .as_array()?
            .iter()
            .find_map(|child| named(child, key))
    }
    let mut fixture = Fixture::new();
    fixture.start();
    fixture.ctl(&["ui", "key", "cmd-t"]);
    type_keys(&fixture, "settings roles");
    fixture.ctl(&["ui", "key", "enter"]);
    for (label, size) in [("short", "130x35"), ("tall", "180x64"), ("large", "220x90")] {
        let frame = fixture.ctl(&["app", "resize", size]);
        assert_eq!(frame["page"], "settings");
        let height = frame["size"][1].as_f64().unwrap();
        let settings = frame["tree"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|node| named(node, "settings"))
            .expect("retained Settings page");
        for key in ["side", "main"] {
            let rect = named(settings, key).unwrap()["rect"]
                .as_array()
                .unwrap()
                .clone();
            let bottom = rect[1].as_f64().unwrap() + rect[3].as_f64().unwrap();
            assert!(
                (bottom - height).abs() < 0.5,
                "{label} Settings {key} stops at {bottom}, window bottom {height}"
            );
        }
        if let Some(root) = std::env::var_os("BBOXY_SETTINGS_WINDOW_EVIDENCE") {
            let root = PathBuf::from(root);
            fs::create_dir_all(&root).unwrap();
            fixture.ctl(&[
                "seat",
                "capture",
                "window",
                root.join(format!("{label}.png")).to_str().unwrap(),
            ]);
            fs::write(
                root.join(format!("{label}.json")),
                serde_json::to_vec_pretty(&frame).unwrap(),
            )
            .unwrap();
        }
        println!("{label}: Settings navigation and scroll viewport reach window bottom {height}");
    }
    let frame = fixture.ctl(&["ui", "layout"]);
    let add = frame["regions"]["role/new"]
        .as_array()
        .expect("new role control visible in tall Settings");
    assert!(
        add[1].as_f64().unwrap() + add[3].as_f64().unwrap() <= frame["size"][1].as_f64().unwrap()
    );
    click_region(&fixture, "role/new");
    assert!(fixture.ctl(&["ui", "layout"])["regions"]["role/draft/name"].is_array());
    click_region(&fixture, "role/draft/cancel");
    fixture.ctl(&["ui", "key", "esc"]);
    assert!(fixture.ctl(&["ui", "layout"])["page"].is_null());
}

// Adapted from bboxy450-term tests/recovery.rs, codex_service_fixture: private readiness socket.
// https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#[test]
#[ignore = "private service subprocess for the settings launch fixture"]
fn settings_codex_service_fixture() {
    let socket = PathBuf::from(std::env::var_os("BBOXY_SETTINGS_CODEX_SOCKET").unwrap());
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            use tokio::signal::unix::{SignalKind, signal};
            let mut hangup = signal(SignalKind::hangup()).unwrap();
            let mut terminate = signal(SignalKind::terminate()).unwrap();
            let listener = tokio::net::UnixListener::bind(&socket).unwrap();
            loop {
                tokio::select! {
                    _ = hangup.recv() => break,
                    _ = terminate.recv() => break,
                    stream = listener.accept() => drop(stream.unwrap()),
                }
            }
            drop(listener);
            fs::remove_file(socket).unwrap();
        });
}

// keeps: native/ctl complete clicks retain Settings pickers across live publications.
#[test]
#[ignore = "private ctl complete-click/PTY boundary; make test-settings-role-picker"]
fn settings_harness_default_role_survives_complete_clicks_and_model_publication() {
    let mut fixture = Fixture::new();
    fixture.start();
    let frame = fixture.ctl(&["app", "resize", "180x120"]);
    let swarm = frame["swarm"].as_str().unwrap().to_owned();
    let existing = fixture.spawn("claude", &swarm, None);
    fixture.expect_cwd(&existing, &fixture.root.join("repository"));
    fixture.ctl(&["ui", "key", "cmd-t"]);
    type_keys(&fixture, "settings harnesses");
    fixture.ctl(&["ui", "key", "enter"]);

    // ctl Click follows the native down/up handlers, including Settings EndDrag.
    let opened = click_region(&fixture, "harness/claude/role");
    assert!(
        opened["regions"]["settings/choice/1"].is_array(),
        "{opened}"
    );
    fixture.ctl(&["seat", "type", &existing, "PICKER-PUBLICATION\n"]);
    fixture.ctl(&[
        "seat",
        "wait",
        &existing,
        "--text",
        "PICKER-PUBLICATION",
        "--timeout",
        "10000",
    ]);
    let published = fixture.ctl(&["ui", "layout"]);
    assert!(
        published["regions"]["settings/choice/1"].is_array(),
        "a live screen publication must retain the open picker: {published}"
    );
    // Built-in role order is oracle, architect, creativity, executor, shell.
    click_region(&fixture, "settings/choice/1");
    let config = fixture.root.join("account/config.toml");
    let read = || {
        fs::read_to_string(&config)
            .unwrap()
            .parse::<toml_edit::DocumentMut>()
            .unwrap()
    };
    assert_eq!(
        read()["harnesses"]["claude"]["role"].as_str(),
        Some("architect")
    );
    assert!(
        fixture.ctl(&["ui", "layout"])["regions"]["settings/choice/1"].is_null(),
        "choosing a role closes the picker"
    );
    fixture.ctl(&["ui", "key", "esc"]);
    fixture.ctl(&["ui", "key", "cmd-t"]);
    type_keys(&fixture, "claude");
    fixture.ctl(&["ui", "key", "enter"]);
    let seats = fixture.ctl(&["seat", "ls"]);
    let launched = seats
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["record"]["role"]["name"] == "architect")
        .unwrap_or_else(|| panic!("saved default did not reach a new launch: {seats}"));
    let seat = launched["record"]["id"].as_str().unwrap();
    assert_ne!(seat, existing);
    fixture.expect_cwd(seat, &fixture.root.join("repository"));
    assert_eq!(
        read()["harnesses"]["claude"]["role"].as_str(),
        Some("architect")
    );
    fixture.ctl(&["app", "stop"]);
}

// keeps: ux-prototype Settings — saved account roles drive actual harness launches.
#[test]
#[ignore = "private ctl app/PTY boundary; make test-settings-roles-e2e"]
fn settings_roles_and_harness_policies_persist_and_reach_native_launches() {
    fn text(node: &Value) -> String {
        node["text"].as_str().map(str::to_owned).unwrap_or_else(|| {
            node["children"]
                .as_array()
                .into_iter()
                .flatten()
                .map(text)
                .collect()
        })
    }
    fn named<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
        if node["kind"].as_str().is_some_and(|kind| {
            kind == format!("named:{key}") || kind.ends_with(&format!("/{key}"))
        }) {
            return Some(node);
        }
        node["children"]
            .as_array()?
            .iter()
            .find_map(|child| named(child, key))
    }
    fn choose(fixture: &Fixture, value: &str) {
        let frame = fixture.ctl(&["ui", "layout"]);
        let key = frame["regions"]
            .as_object()
            .unwrap()
            .keys()
            .filter(|key| key.starts_with("settings/choice/"))
            .find(|key| {
                frame["tree"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find_map(|node| named(node, key))
                    .is_some_and(|node| text(node).trim() == value)
            })
            .unwrap_or_else(|| panic!("no choice {value}: {frame}"));
        click_region(fixture, key);
    }
    fn settings(fixture: &Fixture, section: &str) -> Value {
        fixture.ctl(&["ui", "key", "cmd-t"]);
        type_keys(fixture, &format!("settings {section}"));
        fixture.ctl(&["ui", "key", "enter"])
    }
    fn capture(fixture: &Fixture, name: &str) {
        if let Some(root) = std::env::var_os("BBOXY_SETTINGS_EVIDENCE") {
            let root = PathBuf::from(root);
            fs::create_dir_all(&root).unwrap();
            fixture.ctl(&[
                "seat",
                "capture",
                "window",
                root.join(format!("{name}.png")).to_str().unwrap(),
            ]);
            fs::write(
                root.join(format!("{name}.json")),
                serde_json::to_vec_pretty(&fixture.ctl(&["ui", "layout"])).unwrap(),
            )
            .unwrap();
        }
    }
    let mut fixture = Fixture::new();
    let args_file = fixture.root.join("claude-argv");
    fs::write(fixture.root.join("bin/claude"),format!("#!/bin/sh\nprintf '%s\\0' \"$@\" > '{}'\nprintf '\\nCWD:%s\\n' \"$PWD\"\nexec /bin/cat\n",args_file.display())).unwrap();
    let codex = fixture.root.join("bin/codex");
    let initialize = serde_json::json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"settings-codex-fixture","version":"1"}}});
    let orient = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"orient","arguments":{}}});
    fs::write(&codex, format!(
        "#!/bin/sh\nif [ \"$1\" = app-server ]; then\n  BBOXY_SETTINGS_CODEX_SOCKET=\"${{3#unix://}}\" exec '{}' --ignored --exact swarm_workdir::settings_codex_service_fixture --nocapture\nfi\nprintf '%s\\0' \"$@\" > '{}'\nprintf '%s\\n' '{}' '{}' | '{}' mcp > \"$HOME/$BBOXY_SEAT_ID.orient\"\nprintf '\\nCWD:%s\\n' \"$PWD\"\nexec /bin/cat\n",
        std::env::current_exe().unwrap().display(), fixture.root.join("codex-argv").display(), initialize, orient, BIN,
    )).unwrap();
    fs::set_permissions(&codex, fs::Permissions::from_mode(0o700)).unwrap();
    fixture.start();
    let frame = fixture.ctl(&["app", "resize", "180x120"]);
    let swarm = frame["swarm"].as_str().unwrap().to_owned();
    settings(&fixture, "roles");
    click_region(&fixture, "role/new");
    type_keys(&fixture, "Reviewer");
    click_region(&fixture, "role/draft/prompt");
    type_keys(&fixture, "Review code; cite evidence.");
    click_region(&fixture, "role/draft/class");
    choose(&fixture, "oracle");
    capture(&fixture, "role-draft");
    click_region(&fixture, "role/draft/add");
    let config = fixture.root.join("account/config.toml");
    let read = || {
        fs::read_to_string(&config)
            .unwrap()
            .parse::<toml_edit::DocumentMut>()
            .unwrap()
    };
    assert_eq!(
        read()["roles"]["Reviewer"]["prompt"].as_str(),
        Some("Review code; cite evidence.")
    );
    capture(&fixture, "roles-saved");
    settings(&fixture, "harnesses");
    for kind in ["claude", "codex", "pi", "omp", "zsh"] {
        assert!(
            fixture.ctl(&["ui", "layout"])["regions"][format!("harness/{kind}/role")].is_array(),
            "missing {kind} tile"
        );
    }
    for kind in ["claude", "codex"] {
        click_region(&fixture, &format!("harness/{kind}/role"));
        choose(&fixture, "Reviewer");
    }
    click_region(&fixture, "harness/claude/available/creativity");
    assert_eq!(
        read()["harnesses"]["claude"]["role"].as_str(),
        Some("Reviewer")
    );
    assert_eq!(
        read()["harnesses"]["codex"]["role"].as_str(),
        Some("Reviewer")
    );
    capture(&fixture, "harness-policies");
    // Availability and default are independent operator choices on Codex too.
    click_region(&fixture, "harness/codex/available/oracle");
    click_region(&fixture, "harness/codex/available/oracle");
    click_region(&fixture, "harness/codex/role");
    choose(&fixture, "oracle");
    assert_eq!(
        read()["harnesses"]["codex"]["role"].as_str(),
        Some("oracle")
    );
    capture(&fixture, "codex-oracle-policy");
    fixture.ctl(&["ui", "key", "esc"]);
    fixture.ctl(&["ui", "key", "cmd-t"]);
    type_keys(&fixture, "claude");
    fixture.ctl(&["ui", "key", "right"]);
    let params = fixture.ctl(&["ui", "layout"]);
    assert_eq!(params["launcher_params"]["fields"][0]["value"], "Reviewer");
    let choosing = fixture.ctl(&["ui", "key", "right"]);
    assert_eq!(choosing["launcher_params"]["choosing"], "Role");
    let visible: String = choosing["tree"]
        .as_array()
        .unwrap()
        .iter()
        .map(text)
        .collect();
    assert!(visible.contains("Reviewer"));
    assert!(!visible.contains("Creativity"));
    fixture.ctl(&["ui", "key", "left"]);
    fixture.ctl(&["ui", "key", "enter"]);
    let seats = fixture.ctl(&["seat", "ls"]);
    let row = seats
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["record"]["role"]["name"] == "Reviewer")
        .unwrap();
    assert_eq!(row["record"]["role"]["class"], "oracle");
    let seat = row["record"]["id"].as_str().unwrap().to_owned();
    fixture.expect_cwd(&seat, &fixture.root.join("repository"));
    let argv = fs::read(&args_file).unwrap();
    let argv: Vec<_> = argv
        .split(|byte| *byte == 0)
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect();
    let prompt = &argv[argv
        .iter()
        .position(|arg| arg == "--append-system-prompt")
        .unwrap()
        + 1];
    assert!(prompt.contains("Review code; cite evidence."));
    assert!(prompt.to_lowercase().contains("orient"));
    assert!(prompt.contains(row["record"]["name"].as_str().unwrap()));
    let codex_seat = fixture.spawn("codex", &swarm, None);
    fixture.expect_cwd(&codex_seat, &fixture.root.join("repository"));
    let admission =
        fs::read_to_string(fixture.root.join(format!("home/{codex_seat}.orient"))).unwrap();
    let admission: Value = admission
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|reply| reply["id"] == 1)
        .unwrap()["result"]["structuredContent"]
        .clone();
    assert_eq!(admission["actor"]["role"]["name"], "oracle");
    assert_eq!(admission["actor"]["role"]["class"], "oracle");
    assert!(
        admission["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["name"] == "task_delegate")
    );
    let argv = fs::read(fixture.root.join("codex-argv")).unwrap();
    assert!(String::from_utf8_lossy(&argv).contains("Supervise the swarm."));
    let before_process = row["state"]["process"].clone();
    let before_owners = fixture.owners();
    for (section, prefix, name) in [
        ("machines", "destination/ssh:", "ssh-availability"),
        ("cloud", "destination/cloud:", "cloud-availability"),
    ] {
        let frame = settings(&fixture, section);
        let key = frame["regions"]
            .as_object()
            .unwrap()
            .keys()
            .find(|key| key.starts_with(prefix))
            .unwrap()
            .clone();
        click_region(&fixture, &key);
        let id = key
            .strip_prefix("destination/")
            .unwrap()
            .strip_suffix("/available")
            .unwrap();
        assert_eq!(
            read()["destinations"][id]["available"].as_bool(),
            Some(false)
        );
        capture(&fixture, name);
    }
    fixture.ctl(&["ui", "key", "esc"]);
    fixture.ctl(&["ui", "key", "cmd-t"]);
    type_keys(&fixture, "ssh");
    assert!(!fixture.ctl(&["ui", "layout"])["regions"]["launcher:item:ssh"].is_array());
    fixture.ctl(&["ui", "key", "esc"]);
    let saved = fs::read(&config).unwrap();
    let mut old = fixture.app.take().unwrap();
    old.kill().unwrap();
    old.wait().unwrap();
    fixture.start();
    assert_eq!(fixture.owners(), before_owners);
    assert_eq!(fs::read(&config).unwrap(), saved);
    fixture.ctl(&["ui", "key", "cmd-t"]);
    type_keys(&fixture, "cloud");
    assert!(!fixture.ctl(&["ui", "layout"])["regions"]["launcher:item:cloud"].is_array());
    fixture.ctl(&["ui", "key", "esc"]);
    let seats = fixture.ctl(&["seat", "ls"]);
    let row = seats
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["record"]["id"] == seat)
        .unwrap();
    assert_eq!(row["state"]["process"], before_process);
    assert_eq!(row["record"]["role"]["name"], "Reviewer");
    settings(&fixture, "roles");
    capture(&fixture, "roles-restored");
    assert_eq!(fixture.ctl(&["ui", "layout"])["swarm"], swarm);
}

// keeps: ux-prototype §3.1 and ux-flow open/shut — expansion never changes focus.
#[test]
#[ignore = "private ctl sidebar accordion/PTY/restart boundary; make test-sidebar-accordions"]
fn sidebar_accordions_toggle_without_focus_changes_and_survive_ui_restart() {
    fn stage(frame: &Value) -> Value {
        let panes: Vec<_> = frame["panes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pane| {
                serde_json::json!({
                    "seat": pane["seat"], "rect": pane["rect"],
                    "cols": pane["cols"], "rows": pane["rows"],
                    "focused": pane["focused"]
                })
            })
            .collect();
        serde_json::json!({
            "swarm": frame["swarm"], "tab": frame["tab"],
            "focused": frame["focused"], "page": frame["page"],
            "size": frame["size"], "panes": panes
        })
    }
    fn named<'a>(frame: &'a Value, kind: &str) -> Option<&'a Value> {
        fn find<'a>(node: &'a Value, kind: &str) -> Option<&'a Value> {
            if node["kind"].as_str() == Some(kind) {
                return Some(node);
            }
            node["children"]
                .as_array()?
                .iter()
                .find_map(|child| find(child, kind))
        }
        frame["tree"]
            .as_array()?
            .iter()
            .find_map(|node| find(node, kind))
    }
    fn card_path(frame: &Value, header: &str) -> String {
        fn find(node: &Value, rect: &Value) -> Option<String> {
            if let Some(kind) = node["kind"].as_str()
                && kind.starts_with("named:swarm")
                && kind.ends_with("/head")
                && node["rect"] == *rect
            {
                return Some(kind.trim_end_matches("/head").into());
            }
            node["children"]
                .as_array()?
                .iter()
                .find_map(|child| find(child, rect))
        }
        let rect = &frame["regions"][header];
        assert!(rect.is_array(), "missing header {header}: {frame}");
        frame["tree"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|node| find(node, rect))
            .unwrap_or_else(|| panic!("header {header} is not fully visible: {frame}"))
    }
    fn process(fixture: &Fixture, seat: &str) -> Value {
        let rows = fixture.ctl(&["seat", "ls"]);
        let row = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["record"]["id"] == seat)
            .unwrap();
        assert_eq!(row["state"]["process"]["kind"], "running", "{row}");
        assert!(row["state"]["process"]["pid"].as_u64().unwrap() > 0);
        serde_json::json!({
            "process": row["state"]["process"],
            "generation": row["record"]["generation"],
            "process_generation": row["state"]["generation"]
        })
    }
    fn capture(fixture: &Fixture, name: &str, frame: &Value) {
        if let Some(directory) = std::env::var_os("BBOXY_ACCORDION_EVIDENCE") {
            fs::create_dir_all(&directory).unwrap();
            let path = PathBuf::from(directory).join(name);
            fixture.ctl(&[
                "seat",
                "capture",
                "window",
                path.with_extension("png").to_str().unwrap(),
            ]);
            fs::write(
                path.with_extension("json"),
                serde_json::to_vec_pretty(frame).unwrap(),
            )
            .unwrap();
        }
    }
    fn body(frame: &Value, path: &str, open: bool) {
        assert_eq!(named(frame, &format!("{path}/body")).is_some(), open);
        assert_eq!(named(frame, &format!("{path}/head/roll")).is_some(), !open);
    }
    fn controls(frame: &Value, swarm: &str, seat: &str, open: bool) {
        for key in [
            format!("seat:{seat}"),
            format!("new-seat:{swarm}"),
            format!("swarm-folder/{swarm}/choose"),
            format!("swarm-folder/{swarm}/default"),
        ] {
            assert_eq!(frame["regions"][&key].is_array(), open, "{key}: {frame}");
        }
    }

    let mut fixture = Fixture::new();
    fixture.start();
    // Keep all four cards visible: missing controls then mean folded bodies,
    // rather than controls merely falling outside the scroll viewport.
    let initial = fixture.ctl(&["app", "resize", "180x80"]);
    let swarm = initial["swarm"].as_str().unwrap().to_owned();
    let folder = fixture.root.join("project with spaces");
    fixture.ctl(&["ui", "swarm-workdir", &swarm, folder.to_str().unwrap()]);
    let seat = fixture.spawn("claude", &swarm, None);
    fixture.expect_cwd(&seat, &folder);
    fixture.ctl(&["ui", "focus", &seat]);
    let other = click_region(&fixture, "new-swarm")["swarm"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(other, swarm);
    goto_swarm(&fixture, &swarm);
    fixture.ctl(&["ui", "sidebar-scroll", "1000"]);
    let until = Instant::now() + Duration::from_secs(10);
    let initial = loop {
        let frame = fixture.ctl(&["ui", "layout"]);
        if frame["sidebar_open"]["providers/Hosts"] == true
            && frame["sidebar_open"]["providers/Cloud"] == true
        {
            break frame;
        }
        assert!(Instant::now() < until, "fake host cards absent: {frame}");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(initial["focused"], seat);
    assert_eq!(initial["panes"].as_array().unwrap().len(), 1);
    let before_stage = stage(&initial);
    let owners = fixture.owners();
    let before_process = process(&fixture, &seat);
    let swarm_key = format!("swarm:{swarm}");
    let other_key = format!("swarm:{other}");
    let targets = [
        (swarm_key.as_str(), format!("toggle-swarm:{swarm}")),
        ("providers/Hosts", "toggle-section:providers/Hosts".into()),
        ("providers/Cloud", "toggle-section:providers/Cloud".into()),
    ];
    let paths: Vec<_> = targets
        .iter()
        .map(|(_, header)| card_path(&initial, header))
        .collect();
    let other_path = card_path(&initial, &format!("toggle-swarm:{other}"));
    let mut expected = initial["sidebar_open"].clone();
    assert_eq!(expected[&swarm_key], true);
    assert_eq!(expected[&other_key], true);
    controls(&initial, &swarm, &seat, true);
    capture(&fixture, "accordions-open", &initial);

    for ((key, header), path) in targets.iter().zip(&paths) {
        body(&initial, path, true);
        let closed = click_region(&fixture, header);
        expected[*key] = Value::Bool(false);
        assert_eq!(closed["sidebar_open"], expected, "only {key} closes");
        assert_eq!(stage(&closed), before_stage, "header clicks only fold");
        body(&closed, path, false);
        body(&closed, &other_path, true);
        controls(&closed, &swarm, &seat, *key != swarm_key);
        let opened = click_region(&fixture, header);
        expected[*key] = Value::Bool(true);
        assert_eq!(opened["sidebar_open"], expected, "only {key} reopens");
        assert_eq!(stage(&opened), before_stage);
        body(&opened, path, true);
        controls(&opened, &swarm, &seat, true);
    }
    for (key, header) in &targets {
        let closed = click_region(&fixture, header);
        expected[*key] = Value::Bool(false);
        assert_eq!(closed["sidebar_open"], expected);
        assert_eq!(stage(&closed), before_stage);
    }
    let closed = fixture.ctl(&["ui", "layout"]);
    for path in &paths {
        body(&closed, path, false);
    }
    controls(&closed, &swarm, &seat, false);
    body(&closed, &other_path, true);
    capture(&fixture, "accordions-closed", &closed);
    goto_swarm(&fixture, &other);
    let refocused = fixture.ctl(&["ui", "focus", &seat]);
    assert_eq!(
        refocused["sidebar_open"], expected,
        "focus never opens a card"
    );
    assert_eq!(stage(&refocused), before_stage);
    controls(&refocused, &swarm, &seat, false);
    assert_eq!(fixture.owners(), owners);
    assert_eq!(process(&fixture, &seat), before_process);

    // ctl completion fences the durable state. Kill only this fixture's UI;
    // the supervisor, logic and original harness must survive unchanged.
    let mut old = fixture.app.take().unwrap();
    old.kill().unwrap();
    old.wait().unwrap();
    fixture.start();
    assert_eq!(fixture.owners(), owners);
    assert_eq!(process(&fixture, &seat), before_process);
    let restored = fixture.ctl(&["ui", "layout"]);
    assert_eq!(restored["sidebar_open"], expected);
    assert_eq!(stage(&restored), before_stage);
    for path in &paths {
        body(&restored, path, false);
    }
    body(&restored, &other_path, true);
    controls(&restored, &swarm, &seat, false);
    capture(&fixture, "accordions-restored", &restored);
    let refocused = fixture.ctl(&["ui", "focus", &seat]);
    assert_eq!(refocused["sidebar_open"], expected);
    assert_eq!(stage(&refocused), before_stage);
    fixture.ctl(&["app", "stop"]);
    assert!(fixture.app.as_mut().unwrap().wait().unwrap().success());
}

#[test]
#[ignore = "night: private ctl sidebar-drag/PTY/restart fixture; make test-sidebar-resize"]
fn sidebar_drag_reflows_and_persists_without_restarting_harnesses() {
    fn rect(node: &Value) -> [f64; 4] {
        let rect = node["rect"].as_array().unwrap();
        std::array::from_fn(|i| rect[i].as_f64().unwrap())
    }
    fn named<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
        if node["kind"].as_str() == Some(key) {
            return Some(node);
        }
        node["children"]
            .as_array()?
            .iter()
            .find_map(|child| named(child, key))
    }
    fn named_rect(frame: &Value, key: &str) -> [f64; 4] {
        rect(
            frame["tree"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|node| named(node, key))
                .unwrap_or_else(|| panic!("missing solved node {key}")),
        )
    }
    fn handle(frame: &Value) -> [f64; 4] {
        let region = frame["regions"]["sidebar-resize"]
            .as_array()
            .expect("sidebar exposes its retained resize handle");
        let region = std::array::from_fn(|i| region[i].as_f64().unwrap());
        assert_eq!(region[2], 8.);
        region
    }
    fn edge(frame: &Value) -> f64 {
        let h = handle(frame);
        h[0] + h[2] / 2.
    }
    fn drag(fixture: &Fixture, width: f64) -> Value {
        let frame = fixture.ctl(&["ui", "layout"]);
        let h = handle(&frame);
        // Grip two pixels left of the edge. The result must not jump by two.
        let from = h[0] + 2.;
        let to = width + from - edge(&frame);
        let y = (h[1] + h[3] / 2.).round().to_string();
        fixture.ctl(&[
            "ui",
            "drag",
            &from.round().to_string(),
            &y,
            &to.round().to_string(),
            &y,
        ])
    }
    fn process(fixture: &Fixture, seat: &str) -> (Value, Value) {
        let rows = fixture.ctl(&["seat", "ls"]);
        let row = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["record"]["id"] == seat)
            .unwrap();
        (
            row["state"]["process"].clone(),
            row["record"]["generation"].clone(),
        )
    }
    fn aligned(frame: &Value, seat: &str, inset: f64) {
        let width = edge(frame);
        let dock = named_rect(frame, "named:conversation");
        assert_eq!(dock[0], 0.);
        assert_eq!(dock[2], width, "dock follows the sidebar edge");
        for key in [
            "named:composer/send",
            "named:composer/priority",
            "named:composer/kpick",
        ] {
            let control = named_rect(frame, key);
            assert!(
                control[0] >= 0. && control[0] + control[2] <= width,
                "{key} must fit inside the sidebar"
            );
        }
        let h = handle(frame);
        assert!(h[1] <= dock[1] && h[1] + h[3] >= dock[1] + dock[3]);
        let pane = frame["panes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pane| pane["seat"] == seat)
            .unwrap();
        let pane = rect(pane);
        assert_eq!(pane[0], width + inset, "stage follows the same edge");
        assert!(pane[2] > 0. && pane[0] + pane[2] <= frame["size"][0].as_f64().unwrap());
        assert_eq!(frame["focused"], seat, "drag does not move focus");
    }
    fn capture(fixture: &Fixture, name: &str) {
        if let Some(directory) = std::env::var_os("BBOXY_SIDEBAR_EVIDENCE") {
            fs::create_dir_all(&directory).unwrap();
            let path = PathBuf::from(directory).join(name);
            fixture.ctl(&["seat", "capture", "window", path.to_str().unwrap()]);
        }
    }

    let mut fixture = Fixture::new();
    fixture.start();
    let initial = fixture.ctl(&["ui", "layout"]);
    let swarm = initial["swarm"].as_str().unwrap().to_owned();
    let seat = fixture.spawn("claude", &swarm, None);
    fixture.expect_cwd(&seat, &fixture.root.join("repository"));
    let initial = fixture.ctl(&["ui", "focus", &seat]);
    let before = process(&fixture, &seat);
    let pane = initial["panes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|pane| pane["seat"] == seat)
        .unwrap();
    let inset = rect(pane)[0] - edge(&initial);
    for (requested, expected, name) in [
        (420., 420., "sidebar-420.png"),
        (20., 160., "sidebar-160.png"),
        (900., 520., "sidebar-520.png"),
    ] {
        let frame = drag(&fixture, requested);
        assert_eq!(edge(&frame), expected);
        aligned(&frame, &seat, inset);
        capture(&fixture, name);
    }

    // Unsupported drags must not fall through to the ordinary settings click.
    let before_refusal = fixture.ctl(&["ui", "layout"]);
    let gear = before_refusal["regions"]["settings"].as_array().unwrap();
    let x = (gear[0].as_f64().unwrap() + gear[2].as_f64().unwrap() / 2.)
        .round()
        .to_string();
    let y = (gear[1].as_f64().unwrap() + gear[3].as_f64().unwrap() / 2.)
        .round()
        .to_string();
    let refused = fixture
        .command()
        .args(["ctl", "ui", "drag", &x, &y, "700", &y, "--run-dir"])
        .arg(fixture.root.join("run"))
        .output()
        .unwrap();
    assert!(!refused.status.success(), "off-handle drag must be refused");
    let reply: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(reply["ok"], false);
    let unchanged = fixture.ctl(&["ui", "layout"]);
    assert_eq!(edge(&unchanged), 520.);
    assert_eq!(unchanged["page"], before_refusal["page"]);
    assert_eq!(unchanged["focused"], before_refusal["focused"]);

    let settings = click_region(&fixture, "settings");
    assert_eq!(settings["page"], "settings");
    let page = settings["tree"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| named(node, "named:local/close").is_some())
        .unwrap();
    assert_eq!(rect(page)[0], 520.);
    assert_eq!(rect(page)[2], settings["size"][0].as_f64().unwrap() - 520.);
    assert_eq!(named_rect(&settings, "named:conversation")[2], 520.);
    capture(&fixture, "sidebar-settings-520.png");
    click_region(&fixture, &format!("seat:{seat}"));
    let narrow = fixture.ctl(&["app", "resize", "2x24"]);
    assert_eq!(narrow["size"][0], 320.);
    assert_eq!(edge(&narrow), 160.);
    aligned(&narrow, &seat, inset);
    let resized = fixture.ctl(&["app", "resize", "120x40"]);
    assert_eq!(edge(&resized), 520.);
    aligned(&resized, &seat, inset);
    fixture.ctl(&["app", "resize", "180x60"]);
    let final_width = drag(&fixture, 420.);
    assert_eq!(edge(&final_width), 420.);
    aligned(&final_width, &seat, inset);
    assert_eq!(process(&fixture, &seat), before);
    std::thread::sleep(Duration::from_millis(500));
    let owners = fixture.owners();
    let mut old = fixture.app.take().unwrap();
    old.kill().unwrap();
    old.wait().unwrap();
    fixture.start();
    assert_eq!(fixture.owners(), owners);
    assert_eq!(process(&fixture, &seat), before);
    let restored = fixture.ctl(&["ui", "layout"]);
    assert_eq!(edge(&restored), 420., "the chosen width survives UI loss");
    aligned(&restored, &seat, inset);
    capture(&fixture, "sidebar-restored.png");
    fixture.ctl(&["app", "stop"]);
    assert!(fixture.app.as_mut().unwrap().wait().unwrap().success());
}

#[test]
#[ignore = "night: private ctl new-swarm/cwd/PTY/restart fixture; make test-new-swarm"]
fn new_swarm_cwd_controls_stay_visible_and_launch_in_the_saved_folder() {
    let mut fixture = Fixture::new();
    fixture.start();
    let initial = fixture.ctl(&["ui", "layout"]);
    let original = initial["swarm"].as_str().unwrap();
    let original_folder = fixture.root.join("override");
    fixture.ctl(&[
        "ui",
        "swarm-workdir",
        original,
        original_folder.to_str().unwrap(),
    ]);
    let mut swarm = String::new();
    for _ in 0..8 {
        fixture.ctl(&["ui", "sidebar-scroll", "-1000"]);
        let created = click_region(&fixture, "new-swarm");
        let next = created["swarm"].as_str().unwrap().to_owned();
        assert_ne!(next, swarm, "each click creates a new swarm");
        swarm = next;
        assert_ne!(swarm, original);
        assert!(created["focused"].is_null());
        let key = format!("swarm-folder/{swarm}/choose");
        assert!(
            created["regions"][&key].as_array().is_some(),
            "new swarm cwd must be visible"
        );
    }
    let folder = fixture.root.join("project with spaces");
    let selected = fixture.ctl(&["ui", "swarm-workdir", &swarm, folder.to_str().unwrap()]);
    assert_eq!(selected["swarm_workdirs"][&swarm], folder.to_str().unwrap());
    assert_eq!(
        selected["swarm_workdirs"][original],
        original_folder.to_str().unwrap()
    );
    let reset = click_region(&fixture, &format!("swarm-folder/{swarm}/default"));
    assert!(reset["swarm_workdirs"][&swarm].is_null());
    assert_eq!(
        reset["swarm_workdirs"][original],
        original_folder.to_str().unwrap()
    );
    fixture.ctl(&["ui", "swarm-workdir", &swarm, folder.to_str().unwrap()]);
    let seat = fixture.spawn("claude", &swarm, None);
    fixture.expect_cwd(&seat, &folder);
    std::thread::sleep(Duration::from_millis(500));
    let owners = fixture.owners();
    let mut old = fixture.app.take().unwrap();
    old.kill().unwrap();
    old.wait().unwrap();
    fixture.start();
    assert_eq!(fixture.owners(), owners);
    assert_eq!(
        fixture.ctl(&["ui", "layout"])["swarm_workdirs"][&swarm],
        folder.to_str().unwrap()
    );
    let next = fixture.spawn("claude", &swarm, None);
    fixture.expect_cwd(&next, &folder);
    fixture.ctl(&["app", "stop"]);
    assert!(fixture.app.as_mut().unwrap().wait().unwrap().success());
}

#[test]
#[ignore = "private largest saved font, retained large grid and fresh-seat fixture; make test-terminal-font"]
fn terminal_font_largest_saved_size_resizes_large_retained_grid_and_new_seat() {
    fn ready(fixture: &Fixture, seat: &str) -> [f64; 2] {
        fixture.ctl(&["ui", "focus", seat]);
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let frame = fixture.ctl(&["ui", "layout"]);
            let pane = frame["panes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|pane| pane["seat"] == seat)
                .unwrap();
            let screen = fixture.ctl(&["seat", "screen", seat]);
            if let Some(pixels) = pane["rendered"]["pixel_size"].as_array()
                && pane["cols"] == screen["cols"]
                && pane["rows"].as_u64().unwrap() == screen["rows"].as_array().unwrap().len() as u64
            {
                return [
                    pixels[0].as_f64().unwrap() / pane["cols"].as_f64().unwrap(),
                    pixels[1].as_f64().unwrap() / pane["rows"].as_f64().unwrap(),
                ];
            }
            assert!(
                Instant::now() < until,
                "largest font did not complete geometry negotiation: {frame}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let mut fixture = Fixture::new();
    fixture.start();
    let swarm = fixture.ctl(&["ui", "layout"])["swarm"]
        .as_str()
        .unwrap()
        .to_owned();
    let first = fixture.spawn("claude", &swarm, None);
    fixture.expect_cwd(&first, &fixture.root.join("repository"));
    let owners = fixture.owners();
    let before = fixture.ctl(&["seat", "ls"]);
    let mut ui = fixture.app.take().unwrap();
    ui.kill().unwrap();
    ui.wait().unwrap();
    fixture.ctl(&["seat", "resize", &first, "512x256"]);
    bboxy450_term::settings::Store::new(fixture.root.join("account/config.toml"))
        .save(&[bbt_ui::modules::settings::controller::Patch::TerminalFontSize(256.)])
        .unwrap();
    fixture.start();
    let retained = ready(&fixture, &first);
    let second = fixture.spawn("claude", &swarm, None);
    let fresh = ready(&fixture, &second);
    assert_eq!(retained, fresh);
    assert!(
        retained[0] > 100. && retained[1] > 200.,
        "largest font was not actually applied: {retained:?}"
    );
    assert_eq!(
        fixture.owners(),
        owners,
        "font negotiation must not replace backend owners"
    );
    let after = fixture.ctl(&["seat", "ls"]);
    let row = |rows: &Value| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|row| row["record"]["id"] == first)
            .unwrap()
            .clone()
    };
    assert_eq!(
        row(&before)["record"]["generation"],
        row(&after)["record"]["generation"]
    );
    assert_eq!(
        row(&before)["state"]["process"],
        row(&after)["state"]["process"]
    );
    println!(
        "saved font256 negotiates retained512x256 and fresh80x24 grids; supervisor/logic/harness identity retained"
    );
}

// Origin: bboxy450-term global terminal font / unchanged chrome and PTY regression.
// Credit: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#[test]
#[ignore = "private ctl font, split PTY geometry and retained-session fixture; make test-terminal-font"]
fn terminal_font_shortcuts_resize_all_seats_and_survive_ui_restart() {
    fn pane<'a>(frame: &'a Value, seat: &str) -> &'a Value {
        frame["panes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pane| pane["seat"] == seat)
            .unwrap()
    }
    fn ready(fixture: &Fixture, mut frame: Value) -> Value {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if frame["panes"].as_array().unwrap().iter().all(|pane| {
                if !pane["rendered"]["pixel_size"].is_array()
                    || pane["rendered"]["lines"].as_array().map(Vec::len)
                        != pane["rows"].as_u64().map(|rows| rows as usize)
                {
                    return false;
                }
                let screen = fixture.ctl(&["seat", "screen", pane["seat"].as_str().unwrap()]);
                pane["cols"] == screen["cols"]
                    && pane["rows"].as_u64().unwrap()
                        == screen["rows"].as_array().unwrap().len() as u64
            }) {
                return frame;
            }
            assert!(
                Instant::now() < until,
                "font fixture awaits actual drawn grid and coherent PTY: {}",
                frame["panes"]
            );
            std::thread::sleep(Duration::from_millis(20));
            frame = fixture.ctl(&["ui", "layout"]);
        }
    }
    fn cell(frame: &Value, seat: &str) -> [f64; 2] {
        let pane = pane(frame, seat);
        let pixels = pane["rendered"]["pixel_size"]
            .as_array()
            .expect("produced terminal pixels");
        [
            pixels[0].as_f64().unwrap() / pane["cols"].as_f64().unwrap(),
            pixels[1].as_f64().unwrap() / pane["rows"].as_f64().unwrap(),
        ]
    }
    fn coherent(fixture: &Fixture, frame: &Value) {
        for pane in frame["panes"].as_array().unwrap() {
            let seat = pane["seat"].as_str().unwrap();
            let screen = fixture.ctl(&["seat", "screen", seat]);
            assert_eq!(
                screen["cols"], pane["cols"],
                "{seat}: PTY columns disagree with font geometry"
            );
            assert_eq!(
                screen["rows"].as_array().unwrap().len() as u64,
                pane["rows"].as_u64().unwrap(),
                "{seat}: PTY rows disagree with font geometry"
            );
        }
    }
    fn capture(fixture: &Fixture, name: &str, frame: &Value) {
        if let Some(directory) = std::env::var_os("BBOXY_FONT_EVIDENCE") {
            fs::create_dir_all(&directory).unwrap();
            let path = PathBuf::from(directory).join(name);
            fixture.ctl(&[
                "seat",
                "capture",
                "window",
                path.with_extension("png").to_str().unwrap(),
            ]);
            fs::write(
                path.with_extension("json"),
                serde_json::to_vec_pretty(frame).unwrap(),
            )
            .unwrap();
        }
    }
    let mut fixture = Fixture::new();
    fixture.start();
    let swarm = fixture.ctl(&["ui", "layout"])["swarm"]
        .as_str()
        .unwrap()
        .to_owned();
    let first = fixture.spawn("claude", &swarm, None);
    fixture.expect_cwd(&first, &fixture.root.join("repository"));
    fixture.ctl(&["ui", "focus", &first]);
    fixture.ctl(&["ui", "key", "cmd-d"]);
    type_keys(&fixture, "claude");
    fixture.ctl(&["ui", "key", "enter"]);
    let second = wait_harness(&fixture, "claude", 2);
    let other = fixture.ctl(&["seat", "spawn", "claude", "--place", "space"]);
    let third = other["seat"].as_str().unwrap().to_owned();
    fixture.expect_cwd(&third, &fixture.root.join("repository"));
    let other_before = ready(&fixture, fixture.ctl(&["ui", "focus", &third]));
    let before = ready(&fixture, fixture.ctl(&["ui", "focus", &first]));
    assert_eq!(before["panes"].as_array().unwrap().len(), 2);
    let identities = fixture.ctl(&["seat", "ls"]);
    let owners = fixture.owners();
    capture(&fixture, "font-13", &before);
    let larger = ready(
        &fixture,
        fixture.ctl(&["ui", "key", "cmd-equal", "cmd-shift-equal"]),
    );
    assert_eq!(larger["size"], before["size"]);
    assert_eq!(
        larger["regions"], before["regions"],
        "font sizing must preserve chrome geometry"
    );
    for seat in [&first, &second] {
        assert_eq!(pane(&larger, seat)["rect"], pane(&before, seat)["rect"]);
        assert!(cell(&larger, seat)[0] > cell(&before, seat)[0]);
        assert!(cell(&larger, seat)[1] > cell(&before, seat)[1]);
    }
    coherent(&fixture, &larger);
    capture(&fixture, "font-15", &larger);
    let other_after = ready(&fixture, fixture.ctl(&["ui", "focus", &third]));
    assert!(cell(&other_after, &third)[0] > cell(&other_before, &third)[0]);
    assert_eq!(
        cell(&other_after, &third),
        cell(&larger, &first),
        "inactive swarm uses the same global font"
    );
    coherent(&fixture, &other_after);
    // A chrome page owns typing, but the terminal size chord remains global.
    fixture.ctl(&["ui", "key", "cmd-comma"]);
    fixture.ctl(&["ui", "key", "cmd-plus"]);
    fixture.ctl(&["ui", "key", "esc"]);
    fixture.ctl(&["ui", "focus", &first]);
    let settled = ready(&fixture, fixture.ctl(&["ui", "key", "cmd-minus"]));
    for seat in [&first, &second] {
        assert_eq!(cell(&settled, seat), cell(&larger, seat));
    }
    coherent(&fixture, &settled);
    let config = fixture.root.join("account/config.toml");
    let saved = fs::read_to_string(&config).unwrap();
    let document: toml_edit::DocumentMut = saved.parse().unwrap();
    assert_eq!(
        document["appearance"]["terminal_font_size"].as_float(),
        Some(15.)
    );
    let mut ui = fixture.app.take().unwrap();
    ui.kill().unwrap();
    ui.wait().unwrap();
    fixture.start();
    assert_eq!(fixture.owners(), owners);
    assert_eq!(fs::read_to_string(&config).unwrap(), saved);
    let restored = ready(&fixture, fixture.ctl(&["ui", "focus", &first]));
    for seat in [&first, &second] {
        assert_eq!(cell(&restored, seat), cell(&larger, seat));
    }
    coherent(&fixture, &restored);
    // A same-release older logic owner advertises version 1. Attaching the new UI
    // must refresh logic before accepting these chords, retaining supervisor/PTYS.
    let mut ui = fixture.app.take().unwrap();
    ui.kill().unwrap();
    ui.wait().unwrap();
    let owner_path = fixture.root.join("run/logic.owner.json");
    let mut owner: Value = serde_json::from_slice(&fs::read(&owner_path).unwrap()).unwrap();
    owner["ready"]["ui_control_version"] =
        serde_json::json!(bbt_proto::gui::UI_CONTROL_VERSION - 1);
    fs::write(&owner_path, serde_json::to_vec(&owner).unwrap()).unwrap();
    fixture.start();
    let upgraded = fixture.owners();
    assert_eq!(
        upgraded[0], owners[0],
        "font-control upgrade retains supervisor"
    );
    assert_ne!(upgraded[1], owners[1], "old UI-control logic must refresh");
    fixture.ctl(&["ui", "focus", &first]);
    let smaller = ready(
        &fixture,
        fixture.ctl(&["ui", "key", "cmd-minus", "cmd-minus"]),
    );
    for seat in [&first, &second] {
        assert_eq!(cell(&smaller, seat), cell(&before, seat));
        assert_eq!(pane(&smaller, seat)["cols"], pane(&before, seat)["cols"]);
        assert_eq!(pane(&smaller, seat)["rows"], pane(&before, seat)["rows"]);
    }
    coherent(&fixture, &smaller);
    let after = fixture.ctl(&["seat", "ls"]);
    for seat in [&first, &second, &third] {
        let identity = |rows: &Value| {
            let row = rows
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["record"]["id"] == *seat)
                .unwrap();
            (
                row["record"]["generation"].clone(),
                row["state"]["process"].clone(),
            )
        };
        assert_eq!(
            identity(&after),
            identity(&identities),
            "font changes must retain the PTY process"
        );
    }
    println!(
        "global font13 ->15 across two split seats and inactive swarm; chrome unchanged, PTY geometry coherent, restart15 and logic-only v1upgrade ->13, all3 process identities retained"
    );
}

#[test]
#[ignore = "private ctl close shortcut, split geometry and retained PTY fixture; make test-close-shortcut"]
fn command_w_closes_only_the_focused_seat_and_undo_keeps_the_same_process() {
    let mut fixture = Fixture::new();
    fixture.start();
    let initial = fixture.ctl(&["ui", "key", "cmd-w"]);
    let swarm = initial["swarm"].as_str().unwrap().to_owned();
    let first = fixture.spawn("claude", &swarm, None);
    fixture.ctl(&["ui", "key", "cmd-d"]);
    type_keys(&fixture, "claude");
    fixture.ctl(&["ui", "key", "enter"]);
    let second = wait_harness(&fixture, "claude", 2);
    let focused = fixture.ctl(&["ui", "focus", &first]);
    assert_eq!(focused["panes"].as_array().unwrap().len(), 2);
    let owners = fixture.owners();
    let before = fixture.ctl(&["seat", "ls"]);
    let closed = fixture.ctl(&["ui", "key", "cmd-w"]);
    assert_eq!(closed["focused"], second);
    assert_eq!(closed["panes"].as_array().unwrap().len(), 1);
    assert_eq!(closed["panes"][0]["seat"], second);
    let status = fixture.ctl(&["app", "status"]);
    assert_eq!(status["close"]["grace"][0]["seat"], first);
    assert_eq!(status["close"]["grace"][0]["undo"], true);
    let restored = fixture.ctl(&["ui", "key", "cmd-z"]);
    assert_eq!(restored["focused"], first);
    let geometry = |layout: &Value| {
        layout["panes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pane| {
                (
                    pane["seat"].clone(),
                    pane["rect"].clone(),
                    pane["cols"].clone(),
                    pane["rows"].clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        geometry(&restored),
        geometry(&focused),
        "undo restores the same split and cell bounds"
    );
    let after = fixture.ctl(&["seat", "ls"]);
    for seat in [&first, &second] {
        let identity = |rows: &Value| {
            let row = rows
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["record"]["id"] == *seat)
                .unwrap();
            (
                row["record"]["generation"].clone(),
                row["state"]["process"].clone(),
            )
        };
        assert_eq!(identity(&before), identity(&after));
    }
    fixture.ctl(&["ui", "key", "cmd-comma"]);
    assert_eq!(fixture.ctl(&["ui", "layout"])["page"], "settings");
    let page_closed = fixture.ctl(&["ui", "key", "cmd-w"]);
    assert!(page_closed["page"].is_null());
    assert_eq!(page_closed["panes"].as_array().unwrap().len(), 2);
    assert_eq!(fixture.owners(), owners);
    assert!(fixture.app.as_mut().unwrap().try_wait().unwrap().is_none());
    fixture.ctl(&["app", "stop"]);
    assert!(fixture.app.as_mut().unwrap().wait().unwrap().success());
}

#[test]
#[ignore = "private ctl mute buttons, shortcut, retained policy and operator input; make test-seat-mute"]
fn seat_mute_buttons_and_shortcut_keep_operator_control_and_survive_ui_restart() {
    fn assert_chat_notice(fixture: &Fixture, text: &str) {
        fn chat(node: &Value) -> Option<&Value> {
            if node["kind"] == "named:conversation/chat-section" {
                return Some(node);
            }
            node["children"].as_array()?.iter().find_map(chat)
        }
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let frame = fixture.ctl(&["ui", "layout"]);
            let visible = frame["tree"].as_array().unwrap().iter().find_map(chat);
            if visible.is_some_and(|node| node.to_string().contains(text)) {
                return;
            }
            assert!(
                Instant::now() < until,
                "missing chat notice {text:?}: {frame}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let mut fixture = Fixture::new();
    fixture.start();
    let swarm = fixture.ctl(&["ui", "layout"])["swarm"]
        .as_str()
        .unwrap()
        .to_owned();
    let first = fixture.spawn("claude", &swarm, None);
    let second = fixture.spawn("claude", &swarm, None);
    fixture.ctl(&["ui", "focus", &first]);
    let before = fixture.ctl(&["seat", "ls"]);
    let name = |seat: &str| {
        before
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["record"]["id"] == seat)
            .unwrap()["record"]["name"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let first_muted = format!("{} muted", name(&first));
    let first_unmuted = format!("{} unmuted", name(&first));
    let second_muted = format!("{} muted", name(&second));
    let second_unmuted = format!("{} unmuted", name(&second));
    let owners = fixture.owners();
    let muted = |fixture: &Fixture, seat: &str| {
        fixture
            .ctl(&["seat", "ls"])
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["record"]["id"] == seat)
            .unwrap()["record"]["muted"]
            .as_bool()
            .unwrap()
    };
    let background = click_region(&fixture, &format!("seat-mute:{second}"));
    assert_eq!(
        background["focused"], first,
        "muting another row never moves focus"
    );
    assert!(muted(&fixture, &second));
    assert_chat_notice(&fixture, &second_muted);
    assert!(!muted(&fixture, &first));
    click_region(&fixture, &format!("pane-mute:{first}"));
    assert!(muted(&fixture, &first));
    assert_chat_notice(&fixture, &first_muted);
    capture_navigation(&fixture, "seat-mute-controls");
    if let Some(directory) = std::env::var_os("BBOXY_SWARM_EVIDENCE") {
        fs::write(
            PathBuf::from(directory).join("seat-mute-errors.json"),
            serde_json::to_vec_pretty(&fixture.ctl(&["debug", "errors"])).unwrap(),
        )
        .unwrap();
    }
    fixture.ctl(&["seat", "type", &first, "MUTED-OPERATOR-CONTROL\n"]);
    fixture.ctl(&[
        "seat",
        "wait",
        &first,
        "--text",
        "MUTED-OPERATOR-CONTROL",
        "--timeout",
        "10000",
    ]);
    fixture.ctl(&["ui", "key", "cmd-m"]);
    assert!(!muted(&fixture, &first));
    assert!(muted(&fixture, &second));
    assert_chat_notice(&fixture, &first_unmuted);
    capture_navigation(&fixture, "seat-unmute-chat-text");
    let mut old = fixture.app.take().unwrap();
    old.kill().unwrap();
    old.wait().unwrap();
    fixture.start();
    assert_eq!(fixture.owners(), owners);
    assert!(!muted(&fixture, &first));
    assert!(muted(&fixture, &second));
    assert_chat_notice(&fixture, &first_muted);
    assert_chat_notice(&fixture, &first_unmuted);
    assert_chat_notice(&fixture, &second_muted);
    click_region(&fixture, &format!("seat-mute:{second}"));
    assert!(!muted(&fixture, &second));
    assert_chat_notice(&fixture, &second_unmuted);
    capture_navigation(&fixture, "seat-mute-chat-restored");
    let after = fixture.ctl(&["seat", "ls"]);
    for seat in [&first, &second] {
        let identity = |rows: &Value| {
            let row = rows
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["record"]["id"] == *seat)
                .unwrap();
            (
                row["record"]["generation"].clone(),
                row["state"]["process"].clone(),
            )
        };
        assert_eq!(identity(&before), identity(&after));
    }
    fixture.ctl(&["app", "stop"]);
    assert!(fixture.app.as_mut().unwrap().wait().unwrap().success());
}

#[test]
#[ignore = "private ctl pointer/keyboard/PTY fixture; make test-navigation"]
fn native_navigation_clicks_splits_goto_and_directory_validation() {
    let mut fixture = Fixture::new();
    fixture.start();
    let initial = fixture.ctl(&["ui", "layout"]);
    let swarm = initial["swarm"].as_str().unwrap().to_owned();
    let first = fixture.spawn("claude", &swarm, None);
    let second = fixture.spawn("zsh", &swarm, None);
    assert_eq!(
        click_region(&fixture, &format!("seat:{first}"))["focused"],
        first
    );
    assert_eq!(
        click_region(&fixture, &format!("seat:{second}"))["focused"],
        second
    );
    fixture.ctl(&["ui", "key", "cmd-d"]);
    capture_navigation(&fixture, "split-right");
    type_keys(&fixture, "claude");
    fixture.ctl(&["ui", "key", "enter"]);
    let right = wait_harness(&fixture, "claude", 2);
    let layout = fixture.ctl(&["ui", "layout"]);
    assert_eq!(layout["panes"].as_array().unwrap().len(), 2, "{layout}");
    let panes = layout["panes"].as_array().unwrap();
    assert_eq!(panes[0]["rect"][1], panes[1]["rect"][1]);
    fixture.ctl(&["ui", "key", "cmd-shift-d"]);
    capture_navigation(&fixture, "split-down");
    type_keys(&fixture, "claude");
    fixture.ctl(&["ui", "key", "enter"]);
    let below = wait_harness(&fixture, "claude", 3);
    let layout = fixture.ctl(&["ui", "layout"]);
    assert_eq!(layout["panes"].as_array().unwrap().len(), 3, "{layout}");
    let split_tab = layout["tab"].as_str().unwrap().to_owned();
    assert_eq!(
        click_region(&fixture, &format!("pane:{below}"))["focused"],
        below
    );
    assert_eq!(
        click_region(&fixture, &format!("mini:{second}"))["focused"],
        second
    );
    assert_eq!(
        click_region(&fixture, &format!("seat:{first}"))["focused"],
        first
    );
    assert_eq!(
        click_region(&fixture, &format!("tab:{split_tab}"))["tab"],
        split_tab
    );
    let seats = fixture.ctl(&["seat", "ls"]);
    let name = seats
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["record"]["id"] == right)
        .unwrap()["record"]["name"]
        .as_str()
        .unwrap();
    fixture.ctl(&["ui", "key", "cmd-t"]);
    capture_navigation(&fixture, "new-tab");
    let bottom = fixture.ctl(&[
        "ui", "key", "down", "down", "down", "down", "down", "down", "down", "down", "down",
    ]);
    assert!(
        bottom["regions"]["launcher:item:settings"][3]
            .as_f64()
            .unwrap()
            >= 40.,
        "selected row must be fully visible"
    );
    fixture.ctl(&["ui", "launcher-scroll", "-100"]);
    assert_eq!(
        click_region(&fixture, "launcher:item:settings")["page"],
        "settings"
    );
    fixture.ctl(&["ui", "key", "cmd-t"]);
    type_keys(&fixture, &format!("goto {name}"));
    let jumped = fixture.ctl(&["ui", "key", "enter"]);
    assert_eq!(jumped["focused"], right, "{jumped}");
    assert_eq!(jumped["launcher_open"], false);
    fixture.ctl(&["ui", "key", "cmd-d"]);
    type_keys(&fixture, "claude");
    fixture.ctl(&["ui", "key", "right", "down", "right"]);
    let invalid = fixture.root.join("missing");
    type_keys(&fixture, invalid.to_str().unwrap());
    fixture.ctl(&["ui", "key", "enter"]);
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let level = fixture.ctl(&["ui", "layout"]);
        if level["launcher_params"]["runs"]
            .as_str()
            .unwrap()
            .starts_with("Directory does not exist")
        {
            break;
        }
        assert!(Instant::now() < until, "{level}");
        std::thread::sleep(Duration::from_millis(10));
    }
    fixture.ctl(&["ui", "key", "cmd-a"]);
    type_keys(&fixture, fixture.root.join("override").to_str().unwrap());
    fixture.ctl(&["ui", "key", "enter"]);
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let level = fixture.ctl(&["ui", "layout"]);
        if level["launcher_params"]["choosing"].is_null() {
            assert_eq!(
                level["launcher_params"]["fields"][1]["value"],
                fixture.root.join("override").to_str().unwrap()
            );
            break;
        }
        assert!(Instant::now() < until, "{level}");
        std::thread::sleep(Duration::from_millis(10));
    }
    let closed = fixture.ctl(&["ui", "key", "esc", "esc"]);
    assert_eq!(closed["launcher_open"], false);
    let empty = click_region(&fixture, "new-swarm");
    let empty_id = empty["swarm"].as_str().unwrap().to_owned();
    assert_ne!(
        empty_id, swarm,
        "page={} focused={} launcher={}",
        empty["page"], empty["focused"], empty["launcher_open"]
    );
    assert!(empty["focused"].is_null(), "{empty}");
    assert_eq!(
        click_region(&fixture, &format!("new-seat:{empty_id}"))["launcher_open"],
        true
    );
    type_keys(&fixture, "claude");
    let params = fixture.ctl(&["ui", "key", "right"]);
    assert_eq!(params["launcher_params"]["fields"][0]["label"], "Role");
    assert_eq!(
        click_region(&fixture, "launcher:item:param:0")["launcher_params"]["choosing"],
        "Role"
    );
    assert_eq!(
        click_region(&fixture, "launcher:item:value:1")["launcher_params"]["fields"][0]["value"],
        "architect"
    );
    fixture.ctl(&["ui", "key", "esc", "esc"]);
    let owners = fixture.owners();
    let mut old = fixture.app.take().unwrap();
    old.kill().unwrap();
    old.wait().unwrap();
    fixture.start();
    assert_eq!(fixture.owners(), owners);
    assert_eq!(fixture.ctl(&["ui", "layout"])["swarm"], empty_id);
    fixture.ctl(&["ui", "key", "cmd-t"]);
    type_keys(&fixture, &format!("goto swarm:{swarm}"));
    assert_eq!(fixture.ctl(&["ui", "key", "enter"])["swarm"], swarm);
    let settings = click_region(&fixture, "settings");
    assert_eq!(settings["page"], "settings");
    fixture.ctl(&["app", "stop"]);
    assert!(fixture.app.as_mut().unwrap().wait().unwrap().success());
}

fn capture_navigation(fixture: &Fixture, name: &str) {
    if let Some(directory) = std::env::var_os("BBOXY_SWARM_EVIDENCE") {
        fs::create_dir_all(&directory).unwrap();
        let path = PathBuf::from(directory).join(format!("{name}.png"));
        fixture.ctl(&["seat", "capture", "window", path.to_str().unwrap()]);
        fs::write(
            path.with_extension("json"),
            serde_json::to_vec_pretty(&fixture.ctl(&["ui", "layout"])).unwrap(),
        )
        .unwrap();
    }
}

#[test]
#[ignore = "private ctl swarm switching, messaging readiness and colored PTY GPU regression"]
fn swarm_switches_wait_for_membership_and_dim_real_inactive_seats() {
    fn capture(f: &Fixture, name: &str) -> (u32, Vec<u8>) {
        let path = f.root.join(name);
        f.ctl(&["seat", "capture", "window", path.to_str().unwrap()]);
        if let Some(directory) = std::env::var_os("BBOXY_SWITCH_EVIDENCE") {
            fs::create_dir_all(&directory).unwrap();
            fs::copy(&path, PathBuf::from(directory).join(name)).unwrap();
        }
        let mut reader = png::Decoder::new(std::io::BufReader::new(fs::File::open(path).unwrap()))
            .read_info()
            .unwrap();
        let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut bytes).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgba);
        bytes.truncate(info.buffer_size());
        (info.width, bytes)
    }
    fn clean(f: &Fixture) {
        let frame = f.ctl(&["ui", "layout"]);
        let errors = f.ctl(&["debug", "errors"]);
        for forbidden in [
            "unknown GUI stream",
            "unknown operator messaging swarm",
            "swarm changed; choose a destination",
        ] {
            assert!(!frame.to_string().contains(forbidden), "{frame}");
            assert!(!errors.to_string().contains(forbidden), "{errors}");
            assert!(!f.log().contains(forbidden), "{}", f.log());
        }
    }
    let mut f = Fixture::new();
    fs::write(f.root.join("bin/claude"), "#!/bin/sh\nprintf '\\033[2J\\033[HCWD:%s\\n' \"$PWD\"\nprintf '\\033]11;rgb:20/30/40\\007\\033[48;2;255;0;0m\\033[2K\\033[0m\\nCOLOR-READY\\n'\nexec /bin/cat\n").unwrap();
    f.start();
    let first_swarm = f.ctl(&["ui", "layout"])["swarm"]
        .as_str()
        .unwrap()
        .to_owned();
    let second_swarm = click_region(&f, "new-swarm")["swarm"]
        .as_str()
        .unwrap()
        .to_owned();
    let third_swarm = click_region(&f, "new-swarm")["swarm"]
        .as_str()
        .unwrap()
        .to_owned();
    for swarm in [
        &first_swarm,
        &third_swarm,
        &second_swarm,
        &first_swarm,
        &second_swarm,
    ] {
        assert_eq!(goto_swarm(&f, swarm)["swarm"], *swarm);
        std::thread::sleep(Duration::from_millis(40));
        clean(&f);
    }
    let first = f.spawn("claude", &second_swarm, None);
    f.ctl(&[
        "seat",
        "wait",
        &first,
        "--text",
        "COLOR-READY",
        "--timeout",
        "10000",
    ]);
    f.ctl(&[
        "ui",
        "compose",
        "--to",
        &first,
        "--text",
        "SWARM-READS-RESUMED",
    ]);
    let until = Instant::now() + Duration::from_secs(10);
    while !f
        .ctl(&["ui", "layout"])
        .to_string()
        .contains("SWARM-READS-RESUMED")
    {
        assert!(
            Instant::now() < until,
            "message reads did not resume\n{}",
            f.log()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    f.ctl(&["ui", "key", "cmd-d"]);
    type_keys(&f, "claude");
    f.ctl(&["ui", "key", "enter"]);
    let second = wait_harness(&f, "claude", 2);
    f.ctl(&[
        "seat",
        "wait",
        &second,
        "--text",
        "COLOR-READY",
        "--timeout",
        "10000",
    ]);
    f.ctl(&["ui", "clock", "freeze"]);
    let active = f.ctl(&["ui", "focus", &first]);
    assert_eq!(
        active["panes"].as_array().unwrap().len(),
        2,
        "both seats must stay visible"
    );
    f.ctl(&["ui", "clock", "advance", "900"]);
    let (width, vivid) = capture(&f, "swarm-seat-active.png");
    let pane = active["panes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["seat"] == first)
        .unwrap();
    let rect: Vec<_> = pane["rect"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap() as usize)
        .collect();
    let mut red = vec![];
    for y in rect[1] + 2..rect[1] + rect[3] - 2 {
        for x in rect[0] + 2..rect[0] + rect[2] - 2 {
            let i = (y * width as usize + x) * 4;
            if vivid[i] > 240 && vivid[i + 1] < 15 && vivid[i + 2] < 15 {
                red.push(i);
            }
        }
    }
    assert!(
        red.len() > 100,
        "actual focused PTY has no red background cells"
    );
    let inactive = f.ctl(&["ui", "focus", &second]);
    let inactive_pane = inactive["panes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["seat"] == first)
        .unwrap();
    assert_eq!(
        pane["rect"], inactive_pane["rect"],
        "focus changes paint, never pane geometry"
    );
    f.ctl(&["ui", "clock", "advance", "900"]);
    let (_, faded) = capture(&f, "swarm-seat-inactive.png");
    for &i in &red {
        let rgb = &faded[i..i + 3];
        assert!(
            rgb.iter().max().unwrap() - rgb.iter().min().unwrap() < 32,
            "inactive PTY stayed colorful: {rgb:?}"
        );
    }
    // Blank terminal pixels and the 8px padding must share a background;
    // otherwise the inactive wash looks like a thick internal border.
    let x = rect[0] + rect[2] / 2;
    let y = rect[1] + rect[3] / 2;
    let interior = (y * width as usize + x) * 4;
    for (x, y) in [(rect[0] - 4, y), (x, rect[1] - 4)] {
        let padding = (y * width as usize + x) * 4;
        for channel in 0..3 {
            assert!(
                faded[padding + channel].abs_diff(faded[interior + channel]) <= 2,
                "inactive padding differs from terminal background: {:?} vs {:?}",
                &faded[padding..padding + 4],
                &faded[interior..interior + 4]
            );
        }
    }
    f.ctl(&["ui", "focus", &first]);
    f.ctl(&["ui", "clock", "advance", "900"]);
    let (_, restored) = capture(&f, "swarm-seat-refocused.png");
    for &i in &red {
        assert_eq!(
            &vivid[i..i + 4],
            &restored[i..i + 4],
            "focus did not restore original cell pixels"
        );
    }
    let other = f.spawn("claude", &first_swarm, None);
    f.ctl(&[
        "seat",
        "wait",
        &other,
        "--text",
        "COLOR-READY",
        "--timeout",
        "10000",
    ]);
    let closed = f.spawn("claude", &second_swarm, None);
    f.ctl(&["seat", "close", &closed]);
    // Closing a tab updates backend focus. A subsequent window-local swarm
    // selection must drive both chrome and PTY paint in the very same frame.
    for _ in 0..2 {
        goto_swarm(&f, &first_swarm);
        let selected = goto_swarm(&f, &second_swarm);
        assert_eq!(selected["focused"], first);
        f.ctl(&["ui", "clock", "advance", "900"]);
        let (_, switched) = capture(&f, "swarm-seat-after-close-switch.png");
        for &i in &red {
            assert_eq!(
                &vivid[i..i + 4],
                &switched[i..i + 4],
                "closed tab/swarm switch left the selected terminal dimmed"
            );
        }
    }
    for swarm in [&third_swarm, &first_swarm, &second_swarm] {
        goto_swarm(&f, swarm);
        clean(&f);
    }
    let owners = f.owners();
    let before = f.ctl(&["seat", "ls"]);
    let mut old = f.app.take().unwrap();
    old.kill().unwrap();
    old.wait().unwrap();
    f.start();
    assert_eq!(f.owners(), owners);
    let after = f.ctl(&["seat", "ls"]);
    for seat in [&first, &second] {
        let get = |rows: &Value| {
            rows.as_array()
                .unwrap()
                .iter()
                .find(|r| r["record"]["id"] == *seat)
                .map(|r| {
                    (
                        r["record"]["generation"].clone(),
                        r["state"]["process"].clone(),
                    )
                })
                .unwrap()
        };
        assert_eq!(get(&before), get(&after));
    }
    clean(&f);
    f.ctl(&["app", "stop"]);
    assert!(f.app.as_mut().unwrap().wait().unwrap().success());
}

// keeps: task API and typed wake-cause upgrade contracts; same executable with old advertised versions.
#[test]
#[ignore = "private same-account logic upgrade; make test-task-migration"]
fn task_migration_catalogue_upgrade_retains_all_seats_and_shell_state() {
    use bbt_mux::mcp::bridge::{Bridge, Config};
    use serde_json::json;

    fn bridge(fixture: &Fixture, seat: &str) -> Bridge {
        // Only throwaway harness admission is read, never printed or persisted
        // outside this private HOME. The same bridge is retained across refresh.
        let admission =
            fs::read_to_string(fixture.root.join(format!("home/{seat}.admission"))).unwrap();
        let fields: std::collections::BTreeMap<_, _> = admission
            .lines()
            .filter_map(|line| line.split_once('='))
            .collect();
        let cap = fs::read_to_string(fields["BBOXY_CAPABILITY_FILE"]).unwrap();
        let cap = cap.trim();
        let mut bridge = Bridge::new(Config {
            socket: fields["BBOXY_SOCK"].into(),
            seat: seat.parse().unwrap(),
            generation: fields["BBOXY_GENERATION"].parse().unwrap(),
            capability: std::array::from_fn(|i| {
                u8::from_str_radix(&cap[i * 2..i * 2 + 2], 16).unwrap()
            }),
        });
        let initialized = rpc(
            &mut bridge,
            "initialize",
            json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"task-upgrade-fixture","version":"1"},"capabilities":{}}),
        );
        assert!(initialized.get("error").is_none(), "{initialized}");
        bridge
    }
    fn rpc(bridge: &mut Bridge, method: &str, params: Value) -> Value {
        bridge
            .handle(
                &serde_json::to_vec(
                    &json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}),
                )
                .unwrap(),
            )
            .unwrap()
    }
    fn assert_catalogue(fixture: &Fixture, oracle: &mut Bridge, worker: &mut Bridge) {
        for (bridge, authorized) in [(oracle, true), (worker, false)] {
            let tools = rpc(bridge, "tools/list", json!({}));
            assert!(tools.get("error").is_none(), "{tools}");
            let tools = tools["result"]["tools"].as_array().unwrap();
            for name in ["task_import_context", "task_import", "task_reconcile"] {
                assert_eq!(
                    tools.iter().any(|tool| tool["name"] == name),
                    authorized,
                    "{name} catalogue authority"
                );
                let reply = rpc(bridge, "tools/call", json!({"name":name,"arguments":{}}));
                assert!(reply.get("error").is_none(), "{reply}");
                if authorized && name == "task_import_context" {
                    assert_eq!(reply["result"]["isError"], false, "{reply}");
                    assert_eq!(
                        reply["result"]["structuredContent"]["expected_root"],
                        json!(
                            fixture
                                .root
                                .join("repository/.bboxy")
                                .canonicalize()
                                .unwrap()
                        )
                    );
                } else {
                    assert_eq!(reply["result"]["isError"], true, "{reply}");
                    if !authorized {
                        assert!(reply.to_string().contains("oracle-class"), "{reply}");
                    }
                }
            }
        }
    }
    fn retained(fixture: &Fixture, before: &Value) {
        let after = fixture.ctl(&["seat", "ls"]);
        assert_eq!(
            after.as_array().unwrap().len(),
            before.as_array().unwrap().len()
        );
        for old in before.as_array().unwrap() {
            let current = after
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["record"]["id"] == old["record"]["id"])
                .unwrap();
            for field in ["generation", "harness_session_id", "role", "swarm"] {
                assert_eq!(current["record"][field], old["record"][field], "{field}");
            }
            assert_eq!(current["state"]["process"], old["state"]["process"]);
            assert_eq!(current["state"]["generation"], old["state"]["generation"]);
        }
    }
    fn typed_readiness_refusal(oracle: &mut Bridge, target: &str) {
        // The private Claude replacement is /bin/cat: it emits no positive
        // composer proof. This is a real guarded MCP call, not a note parser.
        let reply = rpc(
            oracle,
            "tools/call",
            json!({
                "name":"seat_input_text",
                "arguments":{"seat_id":target,"expected_process_generation":"1",
                             "text":"PRIVATE-WAKE-CAUSE-MUST-NOT-WRITE","submit":true},
                "_meta":{"bboxy450/op_id":bbt_mux::Ulid::new().to_string()}
            }),
        );
        assert!(reply.get("error").is_none(), "{reply}");
        let result = &reply["result"];
        assert_eq!(result["isError"], true, "{result}");
        assert_eq!(
            result["structuredContent"]["error"]["code"],
            "not_submitted"
        );
        assert_eq!(
            result["structuredContent"]["cause"],
            "composer-readiness-missing"
        );
    }
    fn reattach(fixture: &mut Fixture) {
        let mut ui = fixture.app.take().unwrap();
        ui.kill().unwrap();
        ui.wait().unwrap();
        fixture.start();
    }
    fn shell_echo(fixture: &Fixture, shell: &str, label: &str) {
        let output = fixture.root.join(format!("{label}.shell"));
        fixture.ctl(&[
            "seat",
            "type",
            shell,
            &format!(
                "printf '{label}:%s:%s\\n' \"$KEEP_MIGRATION_WORK\" $$ | tee '{}'",
                output.display()
            ),
        ]);
        fixture.ctl(&["seat", "key", shell, "enter"]);
        fixture.ctl(&[
            "seat",
            "wait",
            shell,
            "--text",
            &format!("(?m)^{label}:private-state:[0-9]+$"),
            "--timeout",
            "10000",
        ]);
        let rows = fixture.ctl(&["seat", "ls"]);
        let row = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["record"]["id"] == shell)
            .unwrap();
        assert_eq!(
            fs::read_to_string(output).unwrap(),
            format!("{label}:private-state:{}\n", row["state"]["process"]["pid"])
        );
    }

    // Adapted from bboxy450-term, local signed commit 4a3528fb, this fixture.
    // Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
    fn expect_harness_cwd(fixture: &Fixture, seat: &str) {
        // Exact launch output, independent of the terminal's soft-wrapped rows.
        let path = fixture.root.join(format!("home/{seat}.cwd"));
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(cwd) = fs::read_to_string(&path) {
                assert_eq!(
                    cwd,
                    format!("{}\n", fixture.root.join("repository").display())
                );
                return;
            }
            assert!(
                Instant::now() < deadline,
                "private harness did not report cwd"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let mut fixture = Fixture::new();
    fs::create_dir_all(fixture.root.join("repository/.bboxy/notes")).unwrap();
    fs::write(
        fixture.root.join("repository/.bboxy/notes/private.md"),
        format!(
            "---\nid: {}\nnumber: 1\ntype: note\n---\nPrivate upgrade control.\n",
            bbt_mux::Ulid::new()
        ),
    )
    .unwrap();
    fs::write(fixture.root.join("bin/claude"),
        "#!/bin/sh\numask 077\nenv > \"$HOME/$BBOXY_SEAT_ID.admission\"\nprintf '%s\\n' \"$PWD\" > \"$HOME/$BBOXY_SEAT_ID.cwd\"\nprintf '\\nCWD:%s\\n' \"$PWD\"\nexec /bin/cat\n").unwrap();
    fixture.start();
    let swarm = fixture.ctl(&["ui", "layout"])["swarm"]
        .as_str()
        .unwrap()
        .to_owned();
    let oracle = fixture.spawn("claude", &swarm, None);
    let worker = fixture.ctl(&[
        "seat", "spawn", "claude", "--place", "tab", "--swarm", &swarm, "--role", "executor",
    ])["seat"]
        .as_str()
        .unwrap()
        .to_owned();
    for seat in [&oracle, &worker] {
        expect_harness_cwd(&fixture, seat);
    }
    let shell = fixture.spawn("zsh", &swarm, None);
    fixture.ctl(&["seat", "type", &shell, "KEEP_MIGRATION_WORK=private-state"]);
    fixture.ctl(&["seat", "key", &shell, "enter"]);
    shell_echo(&fixture, &shell, "BEFORE");
    let before = fixture.ctl(&["seat", "ls"]);
    assert_eq!(before.as_array().unwrap().len(), 3);
    for seat in [&oracle, &worker] {
        let row = before
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["record"]["id"] == *seat)
            .unwrap();
        assert!(
            row["record"]["harness_session_id"]
                .as_str()
                .is_some_and(|id| !id.is_empty())
        );
    }
    let mut oracle_bridge = bridge(&fixture, &oracle);
    let mut worker_bridge = bridge(&fixture, &worker);
    assert_catalogue(&fixture, &mut oracle_bridge, &mut worker_bridge);
    let owner_path = fixture.root.join("run/logic.owner.json");
    let owner: Value = serde_json::from_slice(&fs::read(&owner_path).unwrap()).unwrap();
    // The app's version constant is private. Bind to the freshly launched
    // binary, then prove its actual catalogue and refresh behavior below.
    let current_version = owner["ready"]["mcp_control_version"].as_u64().unwrap();
    assert!(
        current_version >= 9,
        "migration fixture requires its existing contract"
    );
    typed_readiness_refusal(&mut oracle_bridge, &worker);
    let owners = fixture.owners();
    reattach(&mut fixture);
    assert_eq!(
        fixture.owners(),
        owners,
        "same-version attach must retain logic"
    );
    retained(&fixture, &before);

    for version in [Some(current_version - 1), Some(6), None] {
        let owners = fixture.owners();
        let mut ui = fixture.app.take().unwrap();
        ui.kill().unwrap();
        ui.wait().unwrap();
        // Advertise an older or missing contract in this disposable owner only.
        // This tests the real attach/refresh path, not an old executable binary.
        let mut owner: Value = serde_json::from_slice(&fs::read(&owner_path).unwrap()).unwrap();
        if let Some(version) = version {
            owner["ready"]["mcp_control_version"] = json!(version);
        } else {
            owner["ready"]
                .as_object_mut()
                .unwrap()
                .remove("mcp_control_version");
        }
        fs::write(&owner_path, serde_json::to_vec(&owner).unwrap()).unwrap();
        fixture.start();
        let upgraded = fixture.owners();
        assert_eq!(upgraded[0], owners[0], "supervisor replaced");
        assert_ne!(upgraded[1], owners[1], "older logic retained");
        retained(&fixture, &before);
        assert_catalogue(&fixture, &mut oracle_bridge, &mut worker_bridge);
        typed_readiness_refusal(&mut oracle_bridge, &worker);
        let owner: Value = serde_json::from_slice(&fs::read(&owner_path).unwrap()).unwrap();
        assert_eq!(owner["ready"]["mcp_control_version"], current_version);
        let label = version.map_or_else(|| "AFTERMISSING".to_owned(), |v| format!("AFTER{v}"));
        shell_echo(&fixture, &shell, &label);
        eprintln!(
            "task/wake-cause catalogue upgrade (same executable): advertised={version:?}; supervisor={} retained; logic {} -> {}; all 3 seat PIDs/generations/native sessions retained; same Oracle context, typed readiness refusal and worker refusal; real shell state/PTY echo held",
            upgraded[0], owners[1], upgraded[1]
        );
    }
}

// keeps: spec mcp-control-plane
#[test]
#[ignore = "private unattended seat-MCP/GUI/PTY boundary; make test-oracle-control"]
fn oracle_mcp_splits_focuses_and_reattaches_without_restarting_harnesses() {
    use bbt_mux::mcp::bridge::{Bridge, Config};
    use serde_json::json;
    let mut fixture = Fixture::new();
    // This fake harness receives exactly the normal per-seat launch admission.
    // It exports that admission only into this disposable fixture's HOME.
    fs::write(fixture.root.join("bin/claude"),
        "#!/bin/sh\numask 077\nenv > \"$HOME/$BBOXY_SEAT_ID.admission\"\nprintf '%s' \"$PWD\" > \"$HOME/$BBOXY_SEAT_ID.cwd\"\nprintf '\\nCWD:%s\\n' \"$PWD\"\nexec /bin/cat\n").unwrap();
    let expect_cwd = |fixture: &Fixture, seat: &str, expected: &Path| {
        fixture.ctl(&["seat", "wait", seat, "--text", "CWD:", "--timeout", "30000"]);
        assert_eq!(
            fs::read_to_string(fixture.root.join(format!("home/{seat}.cwd"))).unwrap(),
            expected.to_str().unwrap()
        );
    };
    fixture.start();
    let initial = fixture.ctl(&["ui", "layout"]);
    let swarm = initial["swarm"].as_str().unwrap().to_owned();
    let oracle = fixture.spawn("claude", &swarm, None);
    expect_cwd(&fixture, &oracle, &fixture.root.join("repository"));
    let admission =
        fs::read_to_string(fixture.root.join(format!("home/{oracle}.admission"))).unwrap();
    let admission: std::collections::BTreeMap<_, _> = admission
        .lines()
        .filter_map(|l| l.split_once('='))
        .collect();
    let cap = fs::read_to_string(admission["BBOXY_CAPABILITY_FILE"]).unwrap();
    let cap = cap.trim();
    let capability =
        std::array::from_fn(|i| u8::from_str_radix(&cap[i * 2..i * 2 + 2], 16).unwrap());
    let mut bridge = Bridge::new(Config {
        socket: admission["BBOXY_SOCK"].into(),
        seat: oracle.parse().unwrap(),
        generation: 1,
        capability,
    });
    let rpc = |bridge: &mut Bridge, method: &str, params: Value| {
        bridge
            .handle(
                &serde_json::to_vec(
                    &json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}),
                )
                .unwrap(),
            )
            .unwrap()
    };
    let initialized = rpc(
        &mut bridge,
        "initialize",
        json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"oracle-fixture","version":"1"},"capabilities":{}}),
    );
    assert!(initialized.get("error").is_none(), "{initialized}");
    let call = |bridge: &mut Bridge, tool: &str, args: Value| {
        let reply = rpc(bridge, "tools/call", json!({"name":tool,"arguments":args}));
        assert!(reply.get("error").is_none(), "{reply}");
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        reply["result"]["structuredContent"].clone()
    };
    let tab = fixture.ctl(&["ui", "layout"])["tab"]
        .as_str()
        .unwrap()
        .to_owned();
    let split = |side: &str| json!({"swarm_id":swarm,"approved_profile":"claude","cwd":fixture.root.join("project with spaces"),"seat_id":oracle,"expected_process_generation":"1","tab_id":tab,"side":side,"role":"architect"});
    let right = call(
        &mut bridge,
        "ctl",
        json!({"command":"seat_split","arguments":split("right")}),
    );
    let right = right["seat_id"].as_str().unwrap().to_owned();
    expect_cwd(&fixture, &right, &fixture.root.join("project with spaces"));
    let frame = call(
        &mut bridge,
        "seat_focus",
        json!({"seat_id":right,"expected_process_generation":"1"}),
    );
    assert!(frame["frame"]["frame_seq"].as_u64().unwrap() > 0);
    let layout = fixture.ctl(&["ui", "layout"]);
    assert_eq!(layout["focused"], right);
    let panes = layout["panes"].as_array().unwrap();
    assert_eq!(panes.len(), 2, "{layout}");
    assert_eq!(panes[0]["rect"][1], panes[1]["rect"][1]);
    let before = fixture.ctl(&["seat", "ls"]);
    let owners = fixture.owners();
    let mut ui = fixture.app.take().unwrap();
    ui.kill().unwrap();
    ui.wait().unwrap();
    let below = call(&mut bridge, "seat_split", split("bottom"));
    let below = below["seat_id"].as_str().unwrap().to_owned();
    fixture.start();
    assert_eq!(fixture.owners(), owners);
    expect_cwd(&fixture, &below, &fixture.root.join("project with spaces"));
    call(
        &mut bridge,
        "ctl",
        json!({"command":"seat_focus","arguments":{"seat_id":below,"expected_process_generation":"1"}}),
    );
    let layout = fixture.ctl(&["ui", "layout"]);
    assert_eq!(layout["tab"], tab);
    assert_eq!(layout["panes"].as_array().unwrap().len(), 3, "{layout}");
    let after = fixture.ctl(&["seat", "ls"]);
    for old in before.as_array().unwrap() {
        let current = after
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["record"]["id"] == old["record"]["id"])
            .unwrap();
        assert_eq!(current["record"]["generation"], old["record"]["generation"]);
        assert_eq!(current["state"]["process"], old["state"]["process"]);
    }
    let record = after
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["record"]["id"] == below)
        .unwrap();
    assert_eq!(record["record"]["role"]["name"], "architect");
    // Simulate an installed older control service using only this private
    // fixture's owner record. The next ordinary UI attach upgrades logic,
    // preserving the supervisor and every harness PID/generation.
    let owner_path = fixture.root.join("run/logic.owner.json");
    for field in [
        "mcp_control_version",
        "swarm_metadata_version",
        "ui_control_version",
        "swarm_workspace_version",
    ] {
        let old_owners = fixture.owners();
        let mut ui = fixture.app.take().unwrap();
        ui.kill().unwrap();
        ui.wait().unwrap();
        let mut owner: Value = serde_json::from_slice(&fs::read(&owner_path).unwrap()).unwrap();
        owner["ready"].as_object_mut().unwrap().remove(field);
        fs::write(&owner_path, serde_json::to_vec(&owner).unwrap()).unwrap();
        fixture.start();
        let upgraded = fixture.owners();
        assert_eq!(
            upgraded[0], old_owners[0],
            "{field} replaced the supervisor"
        );
        assert_ne!(upgraded[1], old_owners[1], "{field} kept old logic");
        let upgraded_seats = fixture.ctl(&["seat", "ls"]);
        for old in after.as_array().unwrap() {
            let current = upgraded_seats
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["record"]["id"] == old["record"]["id"])
                .unwrap();
            assert_eq!(current["record"]["generation"], old["record"]["generation"]);
            assert_eq!(current["state"]["process"], old["state"]["process"]);
        }
    }
    call(
        &mut bridge,
        "ctl",
        json!({"command":"layout_read","arguments":{}}),
    );
    // Matching versions do not prove health: a retained owner may have lost
    // its socket. One start must recover it, keeping all existing PTYs.
    let old_owners = fixture.owners();
    let mut ui = fixture.app.take().unwrap();
    ui.kill().unwrap();
    ui.wait().unwrap();
    let mut owner: Value = serde_json::from_slice(&fs::read(&owner_path).unwrap()).unwrap();
    owner["ready"]["root"] = json!(fixture.root.join("missing-logic-endpoint"));
    fs::write(&owner_path, serde_json::to_vec(&owner).unwrap()).unwrap();
    fixture.start();
    let recovered_owners = fixture.owners();
    assert_eq!(old_owners[0], recovered_owners[0]);
    assert_ne!(old_owners[1], recovered_owners[1]);
    let recovered = fixture.ctl(&["seat", "ls"]);
    for old in after.as_array().unwrap() {
        let current = recovered
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["record"]["id"] == old["record"]["id"])
            .unwrap();
        assert_eq!(current["record"]["generation"], old["record"]["generation"]);
        assert_eq!(current["state"]["process"], old["state"]["process"]);
    }
    call(
        &mut bridge,
        "ctl",
        json!({"command":"layout_read","arguments":{}}),
    );
    println!(
        "Oracle MCP: right split + completed focus frame; detached bottom split + reattach; control-service upgrade and missing-endpoint recovery retained all {} process identities",
        after.as_array().unwrap().len()
    );
}

// keeps: MA-10 independently activates on attach, preserving real PTYs and native launch sessions.
#[test]
#[ignore = "private signed-mentions retained-session upgrade; make test-signed-mentions"]
fn signed_mentions_refresh_retains_sessions_and_shell_state() {
    use bbt_mux::{
        mcp::bridge::{Bridge, Config},
        messaging::wire::EnvelopeExt,
    };
    use serde_json::json;
    fn row(f: &Fixture, seat: &str) -> Value {
        f.ctl(&["seat", "ls"])
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["record"]["id"] == seat)
            .unwrap()
            .clone()
    }
    fn identity(row: &Value) -> Value {
        json!({"generation":row["record"]["generation"],
            "process":row["state"]["process"],
            "native_session":row["record"]["harness_session_id"]})
    }
    fn detach(f: &mut Fixture) {
        let mut ui = f.app.take().unwrap();
        ui.kill().unwrap();
        ui.wait().unwrap();
    }
    let mut f = Fixture::new();
    // Only this throwaway harness admission is retained; never print its capability.
    fs::write(f.root.join("bin/claude"),
        "#!/bin/sh\numask 077\nenv > \"$HOME/$BBOXY_SEAT_ID.admission\"\nprintf '%s\\n' \"$@\" > \"$HOME/$BBOXY_SEAT_ID.argv\"\nprintf '\\nCWD:%s\\n' \"$PWD\"\nexec /bin/cat\n").unwrap();
    f.start();
    let swarm = f.ctl(&["ui", "layout"])["swarm"]
        .as_str()
        .unwrap()
        .to_owned();
    let sender = f.spawn("claude", &swarm, None);
    f.expect_cwd(&sender, &f.root.join("repository"));
    let receiver = f.spawn("zsh", &swarm, None);
    f.ctl(&["seat", "rename", &receiver, "Mention Receiver"]);
    f.ctl(&[
        "seat",
        "type",
        &receiver,
        "export MENTION_STATE=retained-private-shell; printf 'BEFORE:%s\\n' \"$MENTION_STATE\"",
    ]);
    f.ctl(&["seat", "key", &receiver, "enter"]);
    f.ctl(&[
        "seat",
        "wait",
        &receiver,
        "--text",
        "BEFORE:retained-private-shell",
        "--timeout",
        "10000",
    ]);
    let before_sender = row(&f, &sender);
    let before_receiver = row(&f, &receiver);
    assert_eq!(before_receiver["record"]["role"]["class"], "worker");
    let session = before_sender["record"]["harness_session_id"]
        .as_str()
        .expect("real native launch session");
    assert!(!session.is_empty());
    let argv = fs::read_to_string(f.root.join(format!("home/{sender}.argv"))).unwrap();
    assert!(
        argv.lines()
            .collect::<Vec<_>>()
            .windows(2)
            .any(|pair| pair == ["--session-id", session]),
        "native launch session must reach the owned harness"
    );
    let owners = f.owners();
    detach(&mut f);
    f.start();
    assert_eq!(
        f.owners(),
        owners,
        "same-marker attach preserves healthy logic"
    );
    assert_eq!(identity(&row(&f, &sender)), identity(&before_sender));
    assert_eq!(identity(&row(&f, &receiver)), identity(&before_receiver));

    detach(&mut f);
    let owner_path = f.root.join("run/logic.owner.json");
    let mut owner: Value = serde_json::from_slice(&fs::read(&owner_path).unwrap()).unwrap();
    let current_marker = owner["ready"]["mcp_control_version"].as_u64().unwrap();
    const PRE_MENTION_MARKER: u64 = 7;
    assert!(
        current_marker > PRE_MENTION_MARKER,
        "signed mentions need their own activation marker"
    );
    // Advertise the old contract on this private owner. Both processes execute
    // the current test binary: this proves marker-driven refresh, not old-binary compatibility.
    owner["ready"]["mcp_control_version"] = json!(PRE_MENTION_MARKER);
    fs::write(&owner_path, serde_json::to_vec(&owner).unwrap()).unwrap();
    f.start();
    let refreshed = f.owners();
    assert_eq!(refreshed[0], owners[0]);
    assert_ne!(
        refreshed[1], owners[1],
        "old control marker must refresh only logic"
    );
    assert_eq!(identity(&row(&f, &sender)), identity(&before_sender));
    assert_eq!(identity(&row(&f, &receiver)), identity(&before_receiver));
    let owner: Value = serde_json::from_slice(&fs::read(&owner_path).unwrap()).unwrap();
    assert_eq!(owner["ready"]["mcp_control_version"], current_marker);
    f.ctl(&[
        "seat",
        "type",
        &receiver,
        "printf 'AFTER:%s\\n' \"$MENTION_STATE\"",
    ]);
    f.ctl(&["seat", "key", &receiver, "enter"]);
    f.ctl(&[
        "seat",
        "wait",
        &receiver,
        "--text",
        "AFTER:retained-private-shell",
        "--timeout",
        "10000",
    ]);

    let admission = fs::read_to_string(f.root.join(format!("home/{sender}.admission"))).unwrap();
    let admission: std::collections::BTreeMap<_, _> = admission
        .lines()
        .filter_map(|line| line.split_once('='))
        .collect();
    let cap = fs::read_to_string(admission["BBOXY_CAPABILITY_FILE"]).unwrap();
    let cap = cap.trim();
    let capability =
        std::array::from_fn(|i| u8::from_str_radix(&cap[i * 2..i * 2 + 2], 16).unwrap());
    let mut bridge = Bridge::new(Config {
        socket: admission["BBOXY_SOCK"].into(),
        seat: sender.parse().unwrap(),
        generation: 1,
        capability,
    });
    let rpc = |bridge: &mut Bridge, method: &str, params: Value| {
        bridge
            .handle(
                &serde_json::to_vec(
                    &json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}),
                )
                .unwrap(),
            )
            .unwrap()
    };
    let initialized = rpc(
        &mut bridge,
        "initialize",
        json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"mention-upgrade-fixture","version":"1"},"capabilities":{}}),
    );
    assert!(initialized.get("error").is_none());
    let op = bbt_mux::Ulid::new();
    let sent = rpc(
        &mut bridge,
        "tools/call",
        json!({"name":"message_send","arguments":{
            "op_id":op, "destination":format!("swarms/{swarm}/*"), "text":"@{mEnTiOn rEcEiVeR} refreshed sender"
        }}),
    );
    assert_eq!(sent["result"]["isError"], false, "{sent}");
    let envelope: bbt_proto::messaging::Envelope =
        serde_json::from_value(sent["result"]["structuredContent"]["message"]["envelope"].clone())
            .unwrap();
    assert_eq!(
        envelope.mentions,
        [receiver.parse::<bbt_mux::Ulid>().unwrap()]
    );
    let account =
        bbt_mux::identity::TestAccount::open(&f.root.join("account"), &f.root.join("run")).unwrap();
    envelope
        .verify_signature_in_account(Some(account.issued_by()))
        .unwrap();
    let receipts = rpc(
        &mut bridge,
        "tools/call",
        json!({"name":"message_receipts","arguments":{"message":op}}),
    );
    assert_eq!(receipts["result"]["isError"], false, "{receipts}");
    let receipt = receipts["result"]["structuredContent"]["page"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["recipient"] == receiver)
        .unwrap();
    assert_eq!(receipt["wake"], "now", "named default Executor admission");
    assert_eq!(identity(&row(&f, &sender)), identity(&before_sender));
    assert_eq!(identity(&row(&f, &receiver)), identity(&before_receiver));
    println!(
        "advertised-old MCP{PRE_MENTION_MARKER} -> {current_marker}; same current binary both launches; supervisor={} old_logic={} new_logic={}; generation/process/native-session and real shell state retained; signed mention admitted wake=now",
        owners[0], owners[1], refreshed[1]
    );
}

// keeps: spec c1-live-seats; a desktop-size snapshot must reach the painted pane
#[test]
#[ignore = "private large-window GUI/PTY boundary; make test-large-gui-frame"]
fn large_terminal_snapshot_survives_resize_and_ui_reattach() {
    let mut fixture = Fixture::new();
    fs::write(fixture.root.join("bin/claude"),r#"#!/bin/sh
read -r line
/usr/bin/awk 'BEGIN { for (r=0;r<120;r++) { for (c=0;c<240;c++) printf "\033[38;2;%d;30;40mX",(c%2)*200; printf "\033[0m\r\n" } printf "\r\nLARGE-VIEW-READY\r\n" }'
exec /bin/cat
"#).unwrap();
    fixture.start();
    let initial = fixture.ctl(&["ui", "layout"]);
    let swarm = initial["swarm"].as_str().unwrap().to_owned();
    let seat = fixture.spawn("claude", &swarm, None);
    fixture.ctl(&["app", "resize", "320x120"]);
    fixture.ctl(&["seat", "type", &seat, "render"]);
    fixture.ctl(&["seat", "key", &seat, "enter"]);
    fixture.ctl(&[
        "seat",
        "wait",
        &seat,
        "--text",
        "LARGE-VIEW-READY",
        "--timeout",
        "30000",
    ]);
    let screen = fixture.ctl(&["seat", "screen", &seat, "--cells"]);
    let bytes = serde_json::to_vec(&screen).unwrap().len();
    assert!(
        bytes > 1024 * 1024,
        "fixture must exercise a GUI reply above the previous 1 MiB cap: {bytes}"
    );
    let painted = |fixture: &Fixture, name: &str| {
        let path = fixture.root.join(name);
        fixture.ctl(&["seat", "capture", "window", path.to_str().unwrap()]);
        let decoder = png::Decoder::new(std::io::BufReader::new(fs::File::open(path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut bytes).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgba);
        let red = bytes[..info.buffer_size()]
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(i, p)| {
                let x = (*i as u32) % info.width;
                let y = (*i as u32) / info.width;
                x > 400 && y > 120 && y + 100 < info.height && p[0] > 140 && p[1] < 80 && p[2] < 100
            })
            .count();
        assert!(
            red > 1000,
            "large snapshot did not paint its colored terminal glyphs: {red} red pixels"
        );
    };
    painted(&fixture, "large-before.png");
    let before = fixture.ctl(&["seat", "ls"]);
    let old = before
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["record"]["id"] == seat)
        .unwrap();
    let owners = fixture.owners();
    let mut ui = fixture.app.take().unwrap();
    ui.kill().unwrap();
    ui.wait().unwrap();
    fixture.start();
    assert_eq!(fixture.owners(), owners);
    fixture.ctl(&[
        "seat",
        "wait",
        &seat,
        "--text",
        "LARGE-VIEW-READY",
        "--timeout",
        "30000",
    ]);
    painted(&fixture, "large-after.png");
    let after = fixture.ctl(&["seat", "ls"]);
    let current = after
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["record"]["id"] == seat)
        .unwrap();
    assert_eq!(old["record"]["generation"], current["record"]["generation"]);
    assert_eq!(old["state"]["process"], current["state"]["process"]);
    println!(
        "Large terminal: {bytes} byte styled reply painted on a 320x120 terminal and after UI reattach; same PTY PID/generation"
    );
}

#[test]
#[ignore = "private ctl vertical sidebar split/PTY/restart fixture"]
fn sidebar_vertical_splits_resize_save_and_restore_without_restarting_harnesses() {
    fn capture(f: &Fixture, name: &str, frame: &Value) {
        if let Some(directory) = std::env::var_os("BBOXY_VERTICAL_EVIDENCE") {
            let directory = PathBuf::from(directory);
            fs::create_dir_all(&directory).unwrap();
            let path = directory.join(format!("{name}.png"));
            f.ctl(&["seat", "capture", "window", path.to_str().unwrap()]);
            fs::write(
                directory.join(format!("{name}.json")),
                serde_json::to_vec_pretty(frame).unwrap(),
            )
            .unwrap();
        }
    }
    fn find<'a>(n: &'a Value, key: &str) -> Option<&'a Value> {
        if n["kind"].as_str() == Some(key) {
            return Some(n);
        }
        n["children"].as_array()?.iter().find_map(|n| find(n, key))
    }
    fn rect(frame: &Value, key: &str) -> [f64; 4] {
        let n = frame["tree"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|n| find(n, key))
            .unwrap();
        std::array::from_fn(|i| n["rect"][i].as_f64().unwrap())
    }
    fn drag(f: &Fixture, key: &str, delta: f64) -> Value {
        let frame = f.ctl(&["ui", "layout"]);
        let handle = &frame["regions"][key];
        let x = (handle[0].as_f64().unwrap() + handle[2].as_f64().unwrap() * 0.5)
            .round()
            .to_string();
        let y = (handle[1].as_f64().unwrap() + handle[3].as_f64().unwrap() * 0.5).round();
        f.ctl(&[
            "ui",
            "drag",
            &x,
            &y.to_string(),
            &x,
            &(y + delta).max(0.).to_string(),
        ])
    }
    fn process(f: &Fixture, seat: &str) -> (Value, Value) {
        let rows = f.ctl(&["seat", "ls"]);
        let seat = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["record"]["id"] == seat)
            .unwrap();
        (
            seat["state"]["process"].clone(),
            seat["record"]["generation"].clone(),
        )
    }
    fn fitted(frame: &Value) {
        let height = frame["size"][1].as_f64().unwrap();
        let conversation = rect(frame, "named:conversation");
        assert!(conversation[1] >= 0. && conversation[1] + conversation[3] <= height + 0.01);
        for key in [
            "named:conversation/rows",
            "named:composer/body-viewport",
            "named:composer/address",
            "named:composer/send",
            "named:composer/foot",
        ] {
            let r = rect(frame, key);
            assert!(
                r[1] >= conversation[1] && r[1] + r[3] <= conversation[1] + conversation[3] + 0.01,
                "{key}: {r:?}"
            );
        }
    }
    let mut f = Fixture::new();
    f.start();
    let initial = f.ctl(&["ui", "layout"]);
    let swarm = initial["swarm"].as_str().unwrap().to_owned();
    let seat = f.spawn("claude", &swarm, None);
    f.expect_cwd(&seat, &f.root.join("repository"));
    f.ctl(&[
        "ui",
        "compose",
        "--to",
        &seat,
        "--text",
        "Readable messages keep their full body, with a clear author and local time.",
    ]);
    // Read/ack only this fixture's startup diagnostics before normal-flow captures.
    f.ctl(&["debug", "errors"]);
    let before_process = process(&f, &seat);
    let initial = f.ctl(&["app", "resize", "180x64"]);
    let priority = rect(&initial, "named:composer/priority");
    let clicked = f.ctl(&[
        "ui",
        "click",
        &(priority[0] + priority[2] * 0.5).round().to_string(),
        &(priority[1] + priority[3] * 0.5).round().to_string(),
    ]);
    assert!(clicked.to_string().contains("Priority 1"));
    let body = rect(&clicked, "named:composer/body-viewport");
    f.ctl(&[
        "ui",
        "click",
        &(body[0] + body[2] * 0.5).round().to_string(),
        &(body[1] + body[3] * 0.5).round().to_string(),
    ]);
    let characters: Vec<_> = "Enter sends this message."
        .chars()
        .map(|c| c.to_string())
        .collect();
    let mut keys = vec!["ui", "key"];
    keys.extend(characters.iter().map(String::as_str));
    f.ctl(&keys);
    f.ctl(&["ui", "key", "enter"]);
    let deadline = Instant::now() + Duration::from_secs(10);
    let sent = loop {
        let frame = f.ctl(&["ui", "layout"]);
        let rows = frame["tree"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|node| find(node, "named:conversation/rows"))
            .unwrap();
        if rows.to_string().contains("Enter sends this message.") {
            break frame;
        }
        if Instant::now() >= deadline {
            fs::write(
                f.root.join("enter-send-last.json"),
                serde_json::to_vec_pretty(&frame).unwrap(),
            )
            .unwrap();
            panic!(
                "Enter did not publish the message to retained chat history; frame retained in {}",
                f.root.display()
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(
        !sent.to_string().contains("stored ·"),
        "storage acknowledgements stay out of the next draft"
    );
    let initial = sent;
    capture(&f, "initial", &initial);
    let history_before = rect(&initial, "named:conversation/rows")[3];
    let larger_chat = drag(&f, "sidebar-conversation-resize", -160.);
    fitted(&larger_chat);
    capture(&f, "chat-expanded", &larger_chat);
    assert!(rect(&larger_chat, "named:conversation/rows")[3] > history_before + 120.);
    let body_before = rect(&larger_chat, "named:composer/body-viewport")[3];
    let taller_editor = drag(&f, "sidebar-composer-resize", -60.);
    fitted(&taller_editor);
    capture(&f, "composer-expanded", &taller_editor);
    assert!(rect(&taller_editor, "named:composer/body-viewport")[3] > body_before + 40.);
    assert!(
        rect(&taller_editor, "named:conversation/rows")[3]
            < rect(&larger_chat, "named:conversation/rows")[3] - 40.
    );
    let config = f.root.join("account/config.toml");
    let saved = fs::read_to_string(&config).unwrap();
    let doc: toml_edit::DocumentMut = saved.parse().unwrap();
    assert!(doc["sidebar"]["conversation_fraction"].as_float().unwrap() > 0.5);
    assert!(doc["sidebar"]["composer_body_height"].as_float().unwrap() > 60.);
    let short = f.ctl(&["app", "resize", "40x24"]);
    fitted(&short);
    capture(&f, "short-window", &short);
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        saved,
        "window fitting must not save compressed values"
    );
    let enlarged = f.ctl(&["app", "resize", "180x64"]);
    fitted(&enlarged);
    assert_eq!(
        rect(&enlarged, "named:composer/body-viewport"),
        rect(&taller_editor, "named:composer/body-viewport")
    );
    assert_eq!(process(&f, &seat), before_process);
    let owners = f.owners();
    let mut old = f.app.take().unwrap();
    old.kill().unwrap();
    old.wait().unwrap();
    f.start();
    let until = Instant::now() + Duration::from_secs(10);
    let restored = loop {
        let frame = f.ctl(&["app", "resize", "180x64"]);
        if rect(&frame, "named:composer/body-viewport")
            == rect(&taller_editor, "named:composer/body-viewport")
        {
            break frame;
        }
        assert!(Instant::now() < until, "sidebar splits did not restore");
        std::thread::sleep(Duration::from_millis(20));
    };
    fitted(&restored);
    capture(&f, "restored", &restored);
    assert_eq!(f.owners(), owners);
    assert_eq!(process(&f, &seat), before_process);
    assert_eq!(fs::read_to_string(&config).unwrap(), saved);
    f.ctl(&["app", "stop"]);
    assert!(f.app.as_mut().unwrap().wait().unwrap().success());
}

// keeps: app overlays — captured targets, trapped input and authoritative rename persistence.
#[test]
#[ignore = "private ctl overlay/metadata/restart boundary; make test-app-overlays"]
fn context_menu_rename_is_trapped_validated_and_persistent() {
    fn right_click(fixture: &Fixture, key: &str) -> Value {
        let layout = fixture.ctl(&["ui", "layout"]);
        let r = layout["regions"][key]
            .as_array()
            .unwrap_or_else(|| panic!("missing {key}: {layout}"));
        let x = (r[0].as_f64().unwrap() + r[2].as_f64().unwrap() / 2.)
            .round()
            .to_string();
        let y = (r[1].as_f64().unwrap() + r[3].as_f64().unwrap() / 2.)
            .round()
            .to_string();
        fixture.ctl(&["ui", "right-click", &x, &y])
    }
    fn evidence(fixture: &Fixture, label: &str, frame: &Value) {
        if let Some(directory) = std::env::var_os("BBOXY_UI_OVERLAY_EVIDENCE") {
            let root = PathBuf::from(directory);
            fs::create_dir_all(&root).unwrap();
            fixture.ctl(&[
                "seat",
                "capture",
                "window",
                root.join(format!("{label}.png")).to_str().unwrap(),
            ]);
            fs::write(
                root.join(format!("{label}.json")),
                serde_json::to_vec_pretty(frame).unwrap(),
            )
            .unwrap();
            fs::write(
                root.join(format!("{label}-errors.json")),
                serde_json::to_vec_pretty(&fixture.ctl(&["debug", "errors"])).unwrap(),
            )
            .unwrap();
        }
    }
    fn text(frame: &Value) -> String {
        frame.to_string()
    }
    let mut fixture = Fixture::new();
    fixture.start();
    let layout = fixture.ctl(&["ui", "layout"]);
    let swarm = layout["swarm"].as_str().unwrap().to_owned();
    let seat = fixture.spawn("claude", &swarm, None);
    fixture.expect_cwd(&seat, &fixture.root.join("repository"));
    let original = fixture.ctl(&["ui", "layout"]);
    let focused = original["focused"].clone();
    let menu = right_click(&fixture, &format!("toggle-swarm:{swarm}"));
    assert_eq!(
        menu["focused"], focused,
        "secondary click must not focus/toggle underneath"
    );
    assert!(menu["regions"]["context-menu:rename"].is_array());
    evidence(&fixture, "context-menu", &menu);
    let dialog = fixture.ctl(&["ui", "key", "enter"]);
    assert!(dialog["regions"]["app-dialog:input"].is_array());
    evidence(&fixture, "rename-dialog", &dialog);
    fixture.ctl(&["ui", "key", "cmd-a", "backspace", "enter"]);
    let invalid = fixture.ctl(&["ui", "layout"]);
    assert!(invalid["regions"]["app-dialog:input"].is_array());
    assert!(
        text(&invalid).contains("1–64 printable"),
        "missing inline validation: {invalid}"
    );
    type_keys(&fixture, "cancelled purpose");
    let cancelled = fixture.ctl(&["ui", "key", "esc"]);
    assert!(cancelled["regions"]["app-dialog:input"].is_null());
    assert_eq!(cancelled["focused"], focused);
    assert!(!text(&cancelled).contains("cancelled purpose"));
    right_click(&fixture, &format!("toggle-swarm:{swarm}"));
    fixture.ctl(&["ui", "key", "enter"]);
    type_keys(&fixture, "🦊 render crew 👩🏽‍💻 🇺🇦");
    fixture.ctl(&["ui", "key", "enter"]);
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let frame = fixture.ctl(&["ui", "layout"]);
        if frame["regions"]["app-dialog:input"].is_null()
            && text(&frame).contains("🦊 RENDER CREW 👩🏽‍💻 🇺🇦")
        {
            break;
        }
        assert!(Instant::now() < until, "rename never completed: {frame}");
        std::thread::sleep(Duration::from_millis(20));
    }
    evidence(
        &fixture,
        "emoji-swarm-renamed",
        &fixture.ctl(&["ui", "layout"]),
    );
    let screen = fixture.ctl(&["seat", "screen", &seat]);
    assert!(
        !screen.to_string().contains("🦊 render crew 👩🏽‍💻 🇺🇦")
            && !screen.to_string().contains("cancelled purpose"),
        "dialog input leaked to PTY: {screen}"
    );
    right_click(&fixture, &format!("pane:{seat}"));
    fixture.ctl(&["ui", "key", "esc"]);
    let owners = fixture.owners();
    let mut ui = fixture.app.take().unwrap();
    ui.kill().unwrap();
    ui.wait().unwrap();
    fixture.start();
    assert_eq!(fixture.owners(), owners, "ordinary UI restart keeps owners");
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let frame = fixture.ctl(&["ui", "layout"]);
        if text(&frame).contains("🦊 RENDER CREW 👩🏽‍💻 🇺🇦") {
            break;
        }
        assert!(
            Instant::now() < until,
            "authoritative swarm name not hydrated after restart: {frame}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    evidence(
        &fixture,
        "emoji-swarm-restored",
        &fixture.ctl(&["ui", "layout"]),
    );
    // The UI-control wire marker independently refreshes old logic, preserving
    // supervisor, live harness identity and durable swarm metadata.
    let mut ui = fixture.app.take().unwrap();
    ui.kill().unwrap();
    ui.wait().unwrap();
    let owner_path = fixture.root.join("run/logic.owner.json");
    let mut owner: Value = serde_json::from_slice(&fs::read(&owner_path).unwrap()).unwrap();
    owner["ready"]
        .as_object_mut()
        .unwrap()
        .remove("ui_control_version");
    fs::write(&owner_path, serde_json::to_vec(&owner).unwrap()).unwrap();
    fixture.start();
    let upgraded = fixture.owners();
    assert_eq!(upgraded[0], owners[0]);
    assert_ne!(upgraded[1], owners[1]);
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let frame = fixture.ctl(&["ui", "layout"]);
        if text(&frame).contains("🦊 RENDER CREW 👩🏽‍💻 🇺🇦") {
            break;
        }
        assert!(
            Instant::now() < until,
            "metadata lost during UI-wire refresh: {frame}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    right_click(&fixture, &format!("toggle-swarm:{swarm}"));
    fixture.ctl(&["ui", "key", "enter"]);
    let frame = fixture.ctl(&["ui", "key", "tab", "enter"]);
    assert!(
        frame["regions"]["app-dialog:input"].is_null(),
        "Tab focuses Cancel; Enter closes without rename"
    );
}

// keeps: private document wire activation — independent markers preserve real sessions.
#[test]
#[ignore = "private document marker/paint admission; make test-documents-activation"]
fn document_observations_refresh_independent_markers_and_retain_native_sessions() {
    use serde_json::json;
    fn row(f: &Fixture, seat: &str) -> Value {
        f.ctl(&["seat", "ls"])
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["record"]["id"] == seat)
            .unwrap()
            .clone()
    }
    fn identity(row: &Value) -> Value {
        json!({"seat":row["record"]["id"], "generation":row["record"]["generation"],
            "process":row["state"]["process"], "native_session":row["record"]["harness_session_id"]})
    }
    fn detach(f: &mut Fixture) {
        let mut app = f.app.take().unwrap();
        app.kill().unwrap();
        let exit = app.wait().unwrap();
        println!("private document UI detach pid={} exit={exit}", app.id());
    }
    fn document(f: &Fixture) -> Value {
        f.ctl(&["ui", "open", "docs", "e2e/document-upgrade.md"]);
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let frame = f.ctl(&["ui", "layout"]);
            if let Some(observed) = frame["document_observation"].as_object() {
                assert_eq!(observed["frame_seq"], frame["frame_seq"]);
                assert_eq!(observed["source"]["path"], "e2e/document-upgrade.md");
                assert_eq!(observed["source"]["workspace"]["swarm"], frame["swarm"]);
                assert_ne!(observed["private_test_run"], "00000000000000000000000000");
                assert_eq!(
                    observed["omitted"],
                    json!({"text_runs":0,"paths":0,"path_commands":0,
                    "bytes":0,"walk_truncated":false,"unsupported_paint":false})
                );
                assert!(
                    observed["texts"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|run| run["text"] == "RetainedDocumentGlyphs")
                );
                return frame["document_observation"].clone();
            }
            assert!(
                Instant::now() < until,
                "current private source never produced native paint: {frame}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let mut f = Fixture::new();
    let records = f.root.join("repository/.bboxy/e2e");
    fs::create_dir_all(&records).unwrap();
    fs::write(records.join("document-upgrade.md"),
        "---\nid: \"00000000000000000000000001\"\nnumber: 1\ntype: e2e\ntitle: Private document upgrade\nfunction: D1\ngroup: documents\nstatus: untested\n---\n# RetainedDocumentGlyphs\n\n```mermaid\nflowchart LR\nA[RetainedAlpha] --> B[RetainedBeta]\n```\n").unwrap();
    f.start();
    let swarm = f.ctl(&["ui", "layout"])["swarm"]
        .as_str()
        .unwrap()
        .to_owned();
    let native = f.spawn("claude", &swarm, None);
    f.expect_cwd(&native, &f.root.join("repository"));
    let shell = f.spawn("zsh", &swarm, None);
    f.ctl(&["seat", "type", &shell, "export DOCUMENT_STATE=retained-private-shell; printf 'DOC-BEFORE:%s\\n' \"$DOCUMENT_STATE\""]);
    f.ctl(&["seat", "key", &shell, "enter"]);
    f.ctl(&[
        "seat",
        "wait",
        &shell,
        "--text",
        "DOC-BEFORE:retained-private-shell",
        "--timeout",
        "10000",
    ]);
    let native_before = identity(&row(&f, &native));
    let shell_before = identity(&row(&f, &shell));
    assert!(
        native_before["native_session"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    let initial = document(&f);
    let mut owners = f.owners();
    detach(&mut f);
    f.start();
    assert_eq!(f.owners(), owners, "same markers retain healthy logic");
    assert_eq!(
        document(&f)["private_test_run"],
        initial["private_test_run"]
    );
    let owner_path = f.root.join("run/logic.owner.json");
    let mut witnesses = vec![];
    for (marker, floor) in [("mcp_control_version", 10), ("ui_control_version", 8)] {
        detach(&mut f);
        let mut owner: Value = serde_json::from_slice(&fs::read(&owner_path).unwrap()).unwrap();
        let current = owner["ready"][marker].as_u64().unwrap();
        assert!(current >= floor);
        // Both processes run THIS binary. An advertised older contract proves
        // independent refresh, never compatibility with an older executable.
        owner["ready"][marker] = json!(current - 1);
        fs::write(&owner_path, serde_json::to_vec(&owner).unwrap()).unwrap();
        f.start();
        let refreshed = f.owners();
        assert_eq!(refreshed[0], owners[0], "marker refresh retains supervisor");
        assert_ne!(
            refreshed[1], owners[1],
            "{marker} refreshes logic independently"
        );
        assert_eq!(identity(&row(&f, &native)), native_before);
        assert_eq!(identity(&row(&f, &shell)), shell_before);
        let observed = document(&f);
        assert_eq!(observed["private_test_run"], initial["private_test_run"]);
        assert_eq!(observed["source"], initial["source"]);
        let owner: Value = serde_json::from_slice(&fs::read(&owner_path).unwrap()).unwrap();
        assert_eq!(owner["ready"][marker], current);
        witnesses.push(
            json!({"marker":marker,"advertised":current-1,"activated":current,
            "owners_before":owners,"owners_after":refreshed,"source":observed["source"],
            "private_test_run":observed["private_test_run"],"frame":observed["frame_seq"]}),
        );
        owners = refreshed;
    }
    f.ctl(&["ui", "key", "esc"]);
    f.ctl(&[
        "seat",
        "type",
        &shell,
        "printf 'DOC-AFTER:%s\\n' \"$DOCUMENT_STATE\"",
    ]);
    f.ctl(&["seat", "key", &shell, "enter"]);
    f.ctl(&[
        "seat",
        "wait",
        &shell,
        "--text",
        "DOC-AFTER:retained-private-shell",
        "--timeout",
        "10000",
    ]);
    println!(
        "document activation witness {}",
        json!({"native":native_before,"shell":shell_before,
        "markers":witnesses,"same_binary":true,"shell_state":"retained-private-shell"})
    );
}

// keeps: document-viewer — provenance disclosure changes only presentation;
// exact private source evidence survives expansion, collapse and reopening.
#[test]
#[ignore = "private ctl document disclosure; make test-document-provenance"]
fn document_provenance_disclosure_is_quiet_clickable_and_preserves_evidence() {
    use serde_json::json;
    const LOCATOR: &str = "tasks/provenance-disclosure.md";
    const BODY: &str = "DisclosureFixtureBodyMarker";
    const TOGGLE: &str = "metadata/provenance/toggle";
    fn named<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
        if node["kind"].as_str().is_some_and(|kind| {
            kind == format!("named:{key}") || kind.ends_with(&format!("/{key}"))
        }) {
            return Some(node);
        }
        node["children"]
            .as_array()?
            .iter()
            .find_map(|child| named(child, key))
    }
    fn node<'a>(frame: &'a Value, key: &str) -> Option<&'a Value> {
        frame["tree"]
            .as_array()?
            .iter()
            .find_map(|item| named(item, key))
    }
    fn text(value: &Value) -> String {
        let mut result = value["text"].as_str().unwrap_or_default().to_owned();
        if let Some(children) = value["children"].as_array() {
            for child in children {
                result.push_str(&text(child));
            }
        }
        result
    }
    fn visible_text(frame: &Value) -> String {
        frame["tree"].as_array().unwrap().iter().map(text).collect()
    }
    fn wait(f: &Fixture, after: u64, expanded: bool, values: &[String]) -> Value {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let frame = f.ctl(&["ui", "layout"]);
            let text = visible_text(&frame);
            if frame["frame_seq"].as_u64().unwrap() > after
                && frame["document"] == LOCATOR
                && node(&frame, TOGGLE).is_some()
                && text.contains(BODY)
                && node(&frame, "metadata/provenance/details").is_some() == expanded
                && values.iter().all(|value| text.contains(value) == expanded)
            {
                return frame;
            }
            assert!(
                Instant::now() < until,
                "provenance expanded={expanded} never produced the expected visible frame: {frame}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn click(f: &Fixture, frame: &Value) {
        let rect = node(frame, TOGGLE).unwrap()["rect"].as_array().unwrap();
        let [x, y, w, h] = std::array::from_fn(|i| rect[i].as_f64().unwrap());
        assert!(w > 1. && h > 1.);
        let point = [(x + w * 0.5).round(), (y + h * 0.5).round()];
        assert!(point[0] >= x && point[0] < x + w && point[1] >= y && point[1] < y + h);
        assert!(
            point
                .iter()
                .all(|n| n.is_finite() && *n >= 0. && *n <= u32::MAX as f64)
        );
        f.ctl(&[
            "ui",
            "click",
            &(point[0] as u32).to_string(),
            &(point[1] as u32).to_string(),
        ]);
    }
    let mut fixture = Fixture::new();
    let path = fixture.root.join("repository/.bboxy").join(LOCATOR);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let values = vec![
        "da7a".repeat(16),
        "s1g".repeat(24),
        "event:private-provenance-fixture/42".into(),
        format!("ed25519:{}", "5e".repeat(32)),
        "a91f".repeat(16),
    ];
    let metadata = json!({"id":"00000000000000000000000001","number":1,"type":"task",
        "title":"Private provenance disclosure","status":"open","verify":"true",
        "provenance":{"digest":values[0],"sig":values[1],"log":values[2],"signer":values[3]},
        "authorship":{"public_key":values[4],"issued_by":"private-disclosure-fixture"}});
    let original = format!("---\n{metadata}\n---\n# Ordinary task body\n\n{BODY}\n").into_bytes();
    fs::write(&path, &original).unwrap();
    fixture.start();
    fixture.ctl(&["app", "resize", "180x120"]);
    let before = fixture.ctl(&["record", "fetch", LOCATOR]);
    assert_eq!(before["frontmatter"], metadata);
    let frame = fixture.ctl(&["ui", "layout"]);
    fixture.ctl(&["ui", "open", "docs", LOCATOR]);
    fixture.ctl(&["ui", "key", "home"]);
    let initial = wait(
        &fixture,
        frame["frame_seq"].as_u64().unwrap(),
        false,
        &values,
    );
    click(&fixture, &initial);
    let expanded = wait(
        &fixture,
        initial["frame_seq"].as_u64().unwrap(),
        true,
        &values,
    );
    click(&fixture, &expanded);
    let collapsed = wait(
        &fixture,
        expanded["frame_seq"].as_u64().unwrap(),
        false,
        &values,
    );
    // Close while expanded so reopening proves reset, rather than merely
    // retaining an already collapsed controller.
    click(&fixture, &collapsed);
    let expanded = wait(
        &fixture,
        collapsed["frame_seq"].as_u64().unwrap(),
        true,
        &values,
    );
    fixture.ctl(&["ui", "key", "esc"]);
    let until = Instant::now() + Duration::from_secs(10);
    let closed = loop {
        let frame = fixture.ctl(&["ui", "layout"]);
        if frame["frame_seq"].as_u64().unwrap() > expanded["frame_seq"].as_u64().unwrap()
            && frame["document"].is_null()
        {
            break frame;
        }
        assert!(
            Instant::now() < until,
            "private document never closed: {frame}"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    fixture.ctl(&["ui", "open", "docs", LOCATOR]);
    fixture.ctl(&["ui", "key", "home"]);
    let reopened = wait(
        &fixture,
        closed["frame_seq"].as_u64().unwrap(),
        false,
        &values,
    );
    let after = fixture.ctl(&["record", "fetch", LOCATOR]);
    assert_eq!(after["frontmatter"], before["frontmatter"]);
    assert_eq!(after["etag"], before["etag"]);
    assert_eq!(after["digest"], before["digest"]);
    assert_eq!(
        fs::read(&path).unwrap(),
        original,
        "disclosure rewrote the stored evidence"
    );
    println!(
        "private provenance disclosure frames initial={} reopened={}; source bytes and etag unchanged",
        initial["frame_seq"], reopened["frame_seq"]
    );
}

// keeps: scoped native documents — colliding handles and held old-root replies.
#[test]
#[ignore = "private ctl/root-provider boundary; make test-scoped-workspaces"]
fn native_documents_capture_swarm_roots_and_drop_a_held_reply_after_cwd_change() {
    use std::{io::Write, os::unix::net::UnixListener};
    fn seed(root: &Path, body: &str) {
        fs::create_dir_all(root.join(".bboxy/notes")).unwrap();
        fs::write(
            root.join(".bboxy/notes/same.md"),
            format!(
                "---\nid: \"{}\"\nnumber: 1\ntype: note\ntitle: Same slug\n---\n{body}\n",
                bbt_mux::Ulid(1)
            ),
        )
        .unwrap();
    }
    fn contains(frame: &Value, expected: &str, foreign: &str) {
        let text = frame.to_string();
        assert!(
            text.contains(expected),
            "missing bound contents {expected}: {frame}"
        );
        assert!(
            !text.contains(foreign),
            "foreign root contents visible: {frame}"
        );
    }
    let mut fixture = Fixture::new();
    let first = fixture.root.join("project with spaces");
    let second = fixture.root.join("other swarm");
    seed(&first, "FIRST ROOT PRIVATE BODY");
    seed(&second, "SECOND ROOT PRIVATE BODY");
    let plugin_dir = fixture.root.join("repository/.bboxy/plugins");
    fs::create_dir_all(&plugin_dir).unwrap();
    let source = plugin_dir.join("bboxy450-term-data_source-root-fixture");
    let gate_path = fixture.root.join("held-fetch.sock");
    let armed = fixture.root.join("held-fetch.armed");
    let listener = UnixListener::bind(&gate_path).unwrap();
    listener.set_nonblocking(true).unwrap();
    let text = |path: &Path| Some(path.to_string_lossy().into_owned());
    bbt_plugin_fixture::Knobs {
        gate: text(&gate_path),
        gate_root: text(&first.join(".bboxy")),
        gate_armed: text(&armed),
        ..bbt_plugin_fixture::Knobs::root()
    }
    .install(&source);
    fixture.start();
    let first_swarm = fixture.ctl(&["ui", "layout"])["swarm"]
        .as_str()
        .unwrap()
        .to_owned();
    fixture.ctl(&["ui", "swarm-workdir", &first_swarm, first.to_str().unwrap()]);
    let first_seat = fixture.spawn("claude", &first_swarm, None);
    let other = fixture.ctl(&[
        "seat",
        "spawn",
        "claude",
        "--place",
        "space",
        "--cwd",
        second.to_str().unwrap(),
    ]);
    let second_swarm = other["swarm"].as_str().unwrap().to_owned();
    let second_seat = other["seat"].as_str().unwrap().to_owned();
    fixture.ctl(&[
        "ui",
        "swarm-workdir",
        &second_swarm,
        second.to_str().unwrap(),
    ]);
    for (seat, expected, foreign) in [
        (
            &first_seat,
            "FIRST ROOT PRIVATE BODY",
            "SECOND ROOT PRIVATE BODY",
        ),
        (
            &second_seat,
            "SECOND ROOT PRIVATE BODY",
            "FIRST ROOT PRIVATE BODY",
        ),
    ] {
        fixture.ctl(&["ui", "focus", seat]);
        for locator in ["#1", "same", &bbt_mux::Ulid(1).to_string()] {
            let frame = fixture.ctl(&["ui", "open", "docs", locator]);
            contains(&frame, expected, foreign);
            fixture.ctl(&["ui", "key", "esc"]);
        }
    }
    fixture.ctl(&["ui", "focus", &first_seat]);
    let trusted = fixture.ctl(&["plugin", "trust", source.to_str().unwrap()]);
    let candidate = trusted["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["candidate"]["source"] == source.to_str().unwrap())
        .unwrap()["candidate"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    fixture.ctl(&["plugin", "check", &candidate]);
    fixture.ctl(&["plugin", "enable", &candidate]);
    let status = fixture.ctl(&["knowledge", "status"]);
    let first_root = status["status"]["roots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|root| root["path"] == first.join(".bboxy").to_str().unwrap())
        .unwrap_or_else(|| panic!("first swarm root missing: {status}"))["id"]
        .as_str()
        .unwrap()
        .to_owned();
    fixture.ctl(&["knowledge", "select", &first_root, &candidate]);
    fs::write(&armed, "hold fetch only after explicit provider admission").unwrap();
    let mut held = fixture
        .command()
        .args(["ctl", "ui", "open", "docs", "#1", "--run-dir"])
        .arg(fixture.root.join("run"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    let mut gate = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => panic!("gate: {error}"),
        }
        assert!(
            held.try_wait().unwrap().is_none(),
            "document request ended before the real provider fetch was held"
        );
        assert!(
            Instant::now() < until,
            "provider never reached held fetch: {}",
            fixture.log()
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    // The metadata mutation is admitted while fetch is held by a real provider.
    let changed = fixture.ctl(&[
        "ui",
        "swarm-workdir",
        &first_swarm,
        second.to_str().unwrap(),
    ]);
    assert!(!changed.to_string().contains("FIRST ROOT PRIVATE BODY"));
    assert!(
        changed.to_string().contains("swarm_root_changed")
            || changed.to_string().contains("workspace_metadata_pending")
    );
    fixture.ctl(&["ui", "key", "esc"]);
    fixture.ctl(&["ui", "focus", &second_seat]);
    let ready_before_release = fixture.ctl(&["ui", "open", "docs", "#1"]);
    contains(
        &ready_before_release,
        "SECOND ROOT PRIVATE BODY",
        "FIRST ROOT PRIVATE BODY",
    );
    // Ready root B must settle while the actual root A provider remains held.
    gate.write_all(b"x").unwrap();
    drop(gate);
    fs::remove_file(&armed).unwrap();
    let old = held.wait_with_output().unwrap();
    assert!(
        !old.status.success(),
        "newer UI operation must supersede the pending open"
    );
    let after_release = fixture.ctl(&["ui", "layout"]);
    contains(
        &after_release,
        "SECOND ROOT PRIVATE BODY",
        "FIRST ROOT PRIVATE BODY",
    );
    fixture.ctl(&["ui", "key", "esc"]);
    let reopened = fixture.ctl(&["ui", "open", "docs", "#1"]);
    contains(
        &reopened,
        "SECOND ROOT PRIVATE BODY",
        "FIRST ROOT PRIVATE BODY",
    );
}

// Inspired by the existing private font/restart fixture in bboxy450-term; adapted for image custody.
// Origin/policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#[cfg(target_os = "macos")]
#[test]
#[ignore = "private real app/ctl image-paste, recipient read and restart; make test-image-paste-e2e"]
fn image_paste_ctl_owns_atomic_marker_and_recipient_png_survives_ui_and_logic_restart() {
    fn find<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
        if node["kind"] == key {
            return Some(node);
        }
        node["children"]
            .as_array()?
            .iter()
            .find_map(|child| find(child, key))
    }
    fn text(node: &Value) -> String {
        let mut value = node["text"].as_str().unwrap_or_default().to_owned();
        if let Some(children) = node["children"].as_array() {
            for child in children {
                value.push_str(&text(child));
            }
        }
        value
    }
    fn body(layout: &Value) -> &Value {
        layout["tree"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|node| find(node, "named:composer/body-viewport"))
            .unwrap()
    }
    fn click_body(f: &Fixture, layout: &Value) {
        let r = body(layout)["rect"].as_array().unwrap();
        let x = (r[0].as_f64().unwrap() + r[2].as_f64().unwrap() * 0.5)
            .round()
            .to_string();
        let y = (r[1].as_f64().unwrap() + r[3].as_f64().unwrap() * 0.5)
            .round()
            .to_string();
        f.ctl(&["ui", "click", &x, &y]);
    }
    fn recipient_envelope(
        f: &Fixture,
        swarm: &str,
        seat: &str,
        body: &str,
    ) -> Option<bbt_proto::messaging::Envelope> {
        use bbt_mux::messaging::wire::EnvelopeExt;
        // A display row is a projection, not an attachment receipt. Read only this
        // fixture's durable recipient route, then verify the original signed bytes.
        let database = f.root.join(format!("run/swarm-{swarm}/object.sqlite"));
        let output = Command::new("python3").args(["-I", "-c", r#"
import json, pathlib, sqlite3, sys
connection = sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri() + '?mode=ro', uri=True, timeout=2)
rows = connection.execute('SELECT m.envelope,d.evidence FROM msg_messages m JOIN msg_deliveries d ON d.message=m.seq WHERE d.recipient=? ORDER BY m.seq DESC LIMIT 128', (sys.argv[2],))
for raw, evidence in rows:
    envelope = json.loads(raw)
    if envelope.get('body', {}).get('text') == sys.argv[3]:
        print(json.dumps({'envelope': envelope, 'evidence': evidence}))
        break
else:
    print('null')
"#]).arg(database).arg(seat).arg(body).output().unwrap();
        assert!(
            output.status.success(),
            "read-only recipient evidence: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        if result.is_null() {
            return None;
        }
        assert!(
            matches!(
                result["evidence"].as_str(),
                Some(
                    "recipient-stored"
                        | "native-queued"
                        | "native-written"
                        | "native-unknown"
                        | "application-acknowledged"
                )
            ),
            "recipient storage evidence: {result}"
        );
        let envelope: bbt_proto::messaging::Envelope =
            serde_json::from_value(result["envelope"].clone()).unwrap();
        envelope
            .verify_signature()
            .expect("the recipient's image envelope must verify");
        assert_eq!(envelope.context, format!("seats/{seat}/inbox"));
        assert_eq!(envelope.body.text(), Some(body));
        Some(envelope)
    }
    fn recipient_reads(f: &Fixture, seat: &str, path: &Path, nonce: &str, png: &[u8]) {
        let command = format!("READ_IMAGE:{nonce}:{}", path.display());
        f.ctl(&["seat", "type", seat, &command]);
        f.ctl(&["seat", "key", seat, "enter"]);
        let expected = format!("PNG:{nonce}:{}:{}", png.len(), bbt_mux::store::digest(png));
        f.ctl(&[
            "seat",
            "wait",
            seat,
            "--text",
            &regex::escape(&expected),
            "--timeout",
            "10000",
        ]);
    }
    fn identity(f: &Fixture, seat: &str) -> (Value, Value) {
        let seats = f.ctl(&["seat", "ls"]);
        let row = seats
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["record"]["id"] == seat)
            .unwrap();
        (
            row["record"]["generation"].clone(),
            row["state"]["process"].clone(),
        )
    }
    let mut f = Fixture::new();
    fs::write(
        f.root.join("bin/claude"),
        r#"#!/usr/bin/env python3
import hashlib, os, pathlib, sys
print('CWD:'+os.getcwd(),flush=True)
for line in sys.stdin:
    if line.startswith('READ_IMAGE:'):
        _,nonce,path=line.rstrip('\r\n').split(':',2)
        data=pathlib.Path(path).read_bytes()
        assert data[:8] == bytes([137,80,78,71,13,10,26,10])
        print('PNG:'+nonce+':'+str(len(data))+':'+hashlib.sha256(data).hexdigest(),flush=True)
"#,
    )
    .unwrap();
    fs::set_permissions(f.root.join("bin/claude"), fs::Permissions::from_mode(0o700)).unwrap();
    let source = f.root.join("fixture.png");
    let mut png = Vec::new();
    {
        let mut writer = png::Encoder::new(&mut png, 1, 1).write_header().unwrap();
        writer.write_image_data(&[123]).unwrap();
    }
    fs::write(&source, &png).unwrap();
    f.start();
    let initial = f.ctl(&["ui", "layout"]);
    let swarm = initial["swarm"].as_str().unwrap().to_owned();
    let seat = f.spawn("claude", &swarm, None);
    f.expect_cwd(&seat, &f.root.join("repository"));
    let owners = f.owners();
    let original = identity(&f, &seat);
    let frame = f.ctl(&[
        "ui",
        "compose",
        "--to",
        &seat,
        "--text",
        "Image fixture initial message",
    ]);
    click_body(&f, &frame);
    type_keys(&f, "AB");
    f.ctl(&["ui", "key", "left"]);
    let pasted = f.ctl(&["ui", "paste-image", source.to_str().unwrap()]);
    let first = PathBuf::from(pasted["pasted_image"]["path"].as_str().unwrap());
    assert_eq!(pasted["pasted_image"]["marker"], "[Image #1]");
    assert_eq!(text(body(&pasted)), "A[Image #1]B");
    assert_eq!(fs::read(&first).unwrap(), png);
    assert_ne!(first, source);
    assert_eq!(
        fs::metadata(&first).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let removed = f.ctl(&["ui", "key", "backspace"]);
    assert_eq!(text(body(&removed)), "AB");
    let deadline = Instant::now() + Duration::from_secs(5);
    while first.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        !first.exists(),
        "removing closing bracket must remove the entire owned draft file"
    );
    assert_eq!(
        fs::read(&source).unwrap(),
        png,
        "source file is never owned by the composer"
    );
    let pasted = f.ctl(&["ui", "paste-image", source.to_str().unwrap()]);
    let sent = PathBuf::from(pasted["pasted_image"]["path"].as_str().unwrap());
    assert_ne!(sent, first);
    let submitted_text = text(body(&pasted));
    let marker = pasted["pasted_image"]["marker"].as_str().unwrap();
    let reference = format!("[[{}|{}]]", sent.display(), marker.trim_matches(['[', ']']));
    f.ctl(&["ui", "key", "enter"]);
    let deadline = Instant::now() + Duration::from_secs(10);
    let accepted = loop {
        if let Some(envelope) = recipient_envelope(&f, &swarm, &seat, &submitted_text) {
            break envelope;
        }
        assert!(
            Instant::now() < deadline,
            "signed image message not durably stored for recipient"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(accepted.attachments, vec![reference.clone()]);
    let received_path = PathBuf::from(
        accepted.attachments[0]
            .strip_prefix("[[")
            .unwrap()
            .split_once('|')
            .unwrap()
            .0,
    );
    assert_eq!(
        received_path, sent,
        "recipient reads the exact signed attachment path"
    );
    type_keys(&f, "Later plain text");
    f.ctl(&["ui", "key", "enter"]);
    let deadline = Instant::now() + Duration::from_secs(10);
    let later = loop {
        if let Some(envelope) = recipient_envelope(&f, &swarm, &seat, "Later plain text") {
            break envelope;
        }
        assert!(
            Instant::now() < deadline,
            "later plain-text message not durably stored for recipient"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(
        later.attachments.is_empty(),
        "later text send has no image attachment"
    );
    assert_eq!(
        fs::read(&sent).unwrap(),
        png,
        "a later text send must not release a prior image file"
    );
    recipient_reads(&f, &seat, &received_path, "pre", &png);
    let mut ui = f.app.take().unwrap();
    ui.kill().unwrap();
    ui.wait().unwrap();
    f.start();
    assert_eq!(f.owners(), owners);
    assert_eq!(identity(&f, &seat), original);
    assert_eq!(
        recipient_envelope(&f, &swarm, &seat, &submitted_text).unwrap(),
        accepted
    );
    recipient_reads(&f, &seat, &received_path, "ui", &png);
    // Advertised older UI control refreshes logic alone, retaining the same recipient process.
    let mut ui = f.app.take().unwrap();
    ui.kill().unwrap();
    ui.wait().unwrap();
    let owner_path = f.root.join("run/logic.owner.json");
    let mut owner: Value = serde_json::from_slice(&fs::read(&owner_path).unwrap()).unwrap();
    owner["ready"]["ui_control_version"] =
        serde_json::json!(bbt_proto::gui::UI_CONTROL_VERSION - 1);
    fs::write(owner_path, serde_json::to_vec(&owner).unwrap()).unwrap();
    f.start();
    let upgraded = f.owners();
    assert_eq!(upgraded[0], owners[0]);
    assert_ne!(upgraded[1], owners[1]);
    assert_eq!(identity(&f, &seat), original);
    assert_eq!(
        recipient_envelope(&f, &swarm, &seat, &submitted_text).unwrap(),
        accepted
    );
    recipient_reads(&f, &seat, &received_path, "logic", &png);
    assert_eq!(fs::read(&sent).unwrap(), png);
    assert_eq!(fs::read(&source).unwrap(), png);
    fs::remove_file(sent).unwrap();
}

// Origin: bboxy450-term displayed-cell selection/private clipboard regression.
// Credit: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#[test]
#[ignore = "private headless ctl terminal drag/copy receipt; make test-terminal-selection"]
fn terminal_selection_copies_actual_displayed_unicode_lines_without_operator_clipboard() {
    fn ready(f: &Fixture, seat: &str) -> Value {
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            let frame = f.ctl(&["ui", "layout"]);
            let pane = frame["panes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["seat"] == seat);
            if pane.is_some_and(|p| {
                let screen = f.ctl(&["seat", "screen", seat]);
                p["rendered"]["lines"][0] == "copy 界e\u{301}  row"
                    && p["rendered"]["pixel_size"].is_array()
                    && p["cols"] == screen["cols"]
                    && p["rows"].as_u64() == screen["rows"].as_array().map(|rows| rows.len() as u64)
                    && p["rendered"]["lines"]
                        .as_array()
                        .map(|rows| rows.len() as u64)
                        == p["rows"].as_u64()
            }) {
                return pane.unwrap().clone();
            }
            assert!(
                Instant::now() < until,
                "missing rendered selection fixture: {frame}\n{}",
                f.log()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn select(f: &Fixture, pane: &Value, end: [f64; 2]) {
        let r = pane["rect"].as_array().unwrap();
        let x = r[0].as_f64().unwrap();
        let y = r[1].as_f64().unwrap();
        let cw =
            pane["rendered"]["pixel_size"][0].as_f64().unwrap() / pane["cols"].as_f64().unwrap();
        let ch =
            pane["rendered"]["pixel_size"][1].as_f64().unwrap() / pane["rows"].as_f64().unwrap();
        let coords = [
            x + cw * 0.1,
            y + ch * 0.25,
            x + cw * end[0],
            y + ch * (end[1] + 0.25),
        ]
        .map(|n| n.round().to_string());
        f.ctl(&[
            "ui", "select", &coords[0], &coords[1], &coords[2], &coords[3],
        ]);
    }
    let mut f = Fixture::new();
    fs::write(f.root.join("bin/claude"), "#!/bin/sh\nprintf '\\033[?1000h\\033[?2004h\\033[2J\\033[Hcopy 界e\u{301}  row\\r\\nsecond   \\r\\n'\nexec /usr/bin/tee \"$HOME/terminal-pastes\"\n").unwrap();
    f.start();
    let initial = f.ctl(&["ui", "layout"]);
    let swarm = initial["swarm"].as_str().unwrap();
    let seat = f.spawn("claude", swarm, None);
    let pane = ready(&f, &seat);
    select(&f, &pane, [13., 0.]);
    f.ctl(&["ui", "key", "cmd-c"]);
    let first = f.ctl(&["ui", "clipboard-read"]);
    assert_eq!(first["test_clipboard"], "copy 界e\u{301}  row");
    f.ctl(&["seat", "type", &seat, "unrelated\r"]);
    f.ctl(&[
        "seat",
        "wait",
        &seat,
        "--text",
        "unrelated",
        "--timeout",
        "10000",
    ]);
    f.ctl(&["ui", "copy"]);
    assert_eq!(
        f.ctl(&["ui", "clipboard-read"])["test_clipboard"],
        first["test_clipboard"],
        "cursor and unrelated output preserve selected cells"
    );
    let pane = ready(&f, &seat);
    select(&f, &pane, [pane["cols"].as_f64().unwrap(), 1.]);
    f.ctl(&["ui", "copy"]);
    let multiline = f.ctl(&["ui", "clipboard-read"]);
    assert_eq!(multiline["test_clipboard"], "copy 界e\u{301}  row\nsecond");
    f.ctl(&["ui", "key", "cmd-v"]);
    f.ctl(&["seat", "key", &seat, "enter"]);
    let expected = b"unrelated\n\x1b[200~copy \xe7\x95\x8ce\xcc\x81  row\nsecond\x1b[201~\n";
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let pasted = fs::read(f.root.join("home/terminal-pastes")).unwrap_or_default();
        if pasted == expected {
            break;
        }
        assert!(
            Instant::now() < until,
            "Cmd-V did not reach the real private PTY: {pasted:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let other = f.spawn("claude", swarm, None);
    ready(&f, &other);
    f.ctl(&["ui", "copy"]);
    assert_eq!(
        f.ctl(&["ui", "clipboard-read"])["test_clipboard"],
        multiline["test_clipboard"],
        "another focused pane cannot copy the prior pane's selection"
    );
    f.ctl(&["app", "stop"]);
    assert!(f.app.as_mut().unwrap().wait().unwrap().success());
    println!(
        "actual Unicode/multiline copy and Cmd-V paste reach the private PTY with exact bracketed bytes; native Copy dispatch, selection retention and cross-pane fences; private provider only"
    );
}

// keeps: seat context actions — both entry points retain the chosen seat and working folder.
#[test]
#[ignore = "private app/PTY overlay controls; make test-seat-actions"]
fn seat_context_actions_assign_captured_tasks_and_confirm_only_the_target_kill() {
    fn right_click(fixture: &Fixture, key: &str) -> Value {
        let frame = fixture.ctl(&["ui", "layout"]);
        let rect = frame["regions"][key]
            .as_array()
            .unwrap_or_else(|| panic!("missing {key}: {frame}"));
        let x = (rect[0].as_f64().unwrap() + rect[2].as_f64().unwrap() / 2.)
            .round()
            .to_string();
        let y = (rect[1].as_f64().unwrap() + rect[3].as_f64().unwrap() / 2.)
            .round()
            .to_string();
        fixture.ctl(&["ui", "right-click", &x, &y])
    }
    fn process(fixture: &Fixture, seat: &str) -> Value {
        fixture
            .ctl(&["seat", "ls"])
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["record"]["id"] == seat)
            .unwrap()["state"]["process"]
            .clone()
    }
    fn seed(root: &Path, id: u128, title: &str) -> PathBuf {
        fs::create_dir_all(root.join(".bboxy/tasks")).unwrap();
        let path = root.join(".bboxy/tasks/captured.md");
        fs::write(&path, format!("---\nid: {}\nnumber: 1\ntype: task\ntitle: {title}\nstatus: open\nassignee: none\n---\nPrivate captured task body.\n", bbt_mux::Ulid(id))).unwrap();
        path
    }
    let mut fixture = Fixture::new();
    let first_root = fixture.root.join("project with spaces");
    let second_root = fixture.root.join("other swarm");
    let first_task = seed(&first_root, 31, "FIRST ROOT TASK");
    let second_task = seed(&second_root, 32, "SECOND ROOT TASK");
    fixture.start();
    let swarm = fixture.ctl(&["ui", "layout"])["swarm"]
        .as_str()
        .unwrap()
        .to_owned();
    fixture.ctl(&["ui", "swarm-workdir", &swarm, first_root.to_str().unwrap()]);
    let first = fixture.spawn("claude", &swarm, None);
    let peer = fixture.spawn("claude", &swarm, None);
    fixture.expect_cwd(&first, &first_root);
    fixture.expect_cwd(&peer, &first_root);
    let before = process(&fixture, &first);
    let peer_before = process(&fixture, &peer);
    fixture.ctl(&["ui", "focus", &first]);
    let pane_menu = right_click(&fixture, &format!("pane:{first}"));
    for action in ["role", "assign-task", "kill", "restart", "mute", "close"] {
        assert!(
            pane_menu["regions"][format!("context-menu:{action}")].is_array(),
            "{pane_menu}"
        );
    }
    click_region(&fixture, "context-menu:assign-task");
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let frame = fixture.ctl(&["ui", "layout"]);
        if frame["regions"]["seat-choice:0"].is_array() {
            assert!(frame.to_string().contains("FIRST ROOT TASK"));
            assert!(!frame.to_string().contains("SECOND ROOT TASK"));
            break;
        }
        assert!(Instant::now() < until, "task picker did not load: {frame}");
        std::thread::sleep(Duration::from_millis(20));
    }
    fixture.ctl(&["ui", "swarm-workdir", &swarm, second_root.to_str().unwrap()]);
    let changed = fixture.ctl(&["ui", "layout"]);
    assert!(
        changed["regions"]["seat-choice:0"].is_null(),
        "stale task choices survive cwd change: {changed}"
    );
    assert!(
        changed.to_string().contains("working folder changed"),
        "{changed}"
    );
    assert!(
        fs::read_to_string(&first_task)
            .unwrap()
            .contains("assignee: none")
    );
    assert!(
        fs::read_to_string(&second_task)
            .unwrap()
            .contains("assignee: none")
    );
    fixture.ctl(&["ui", "key", "esc"]);
    fixture.ctl(&["ui", "swarm-workdir", &swarm, first_root.to_str().unwrap()]);
    right_click(&fixture, &format!("pane:{first}"));
    click_region(&fixture, "context-menu:assign-task");
    // Change focus after opening; the task still belongs to the captured first seat.
    fixture.ctl(&["ui", "focus", &peer]);
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let frame = fixture.ctl(&["ui", "layout"]);
        if frame["regions"]["seat-choice:0"].is_array() {
            break;
        }
        assert!(
            Instant::now() < until,
            "restored-root task picker did not load: {frame}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    click_region(&fixture, "seat-choice:0");
    let assigned = fs::read_to_string(&first_task).unwrap();
    assert!(assigned.contains(&format!("seat:{first}")), "{assigned}");
    assert!(!assigned.contains(&format!("seat:{peer}")), "{assigned}");
    assert!(assigned.contains("claimed"));
    assert!(
        fs::read_to_string(&second_task)
            .unwrap()
            .contains("assignee: none")
    );
    assert_eq!(process(&fixture, &first), before);
    let original_roles = fixture.ctl(&["seat", "ls"]);
    let original_session = original_roles
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["record"]["id"] == first)
        .unwrap()["record"]["harness_session_id"]
        .clone();
    right_click(&fixture, &format!("seat:{first}"));
    let role_dialog = click_region(&fixture, "context-menu:role");
    assert!(
        role_dialog.to_string().contains("next explicit Restart"),
        "{role_dialog}"
    );
    let applied = click_region(&fixture, "seat-choice:1"); // Builtin Claude policy: Architect.
    assert!(
        applied["regions"]["app-overlay"].is_null(),
        "role click must return after its correlated success; a refusal/unknown stays visible: {applied}"
    );
    let roles = fixture.ctl(&["seat", "ls"]);
    let changed = roles
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["record"]["id"] == first)
        .unwrap();
    assert_eq!(changed["record"]["role"]["name"], "architect", "{changed}");
    assert_eq!(
        changed["state"]["process"], before,
        "live role change preserves the process"
    );
    assert_eq!(
        changed["record"]["harness_session_id"], original_session,
        "live role change preserves the session"
    );
    let sidebar_menu = right_click(&fixture, &format!("seat:{first}"));
    assert_eq!(
        sidebar_menu["focused"], peer,
        "right click never activates a background tab"
    );
    click_region(&fixture, "context-menu:kill");
    fixture.ctl(&["ui", "key", "esc"]);
    assert_eq!(process(&fixture, &first), before, "cancel does not kill");
    right_click(&fixture, &format!("seat:{first}"));
    click_region(&fixture, "context-menu:kill");
    click_region(&fixture, "app-dialog:submit");
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let actual = process(&fixture, &first);
        if actual["kind"] == "exited" {
            break;
        }
        assert!(Instant::now() < until, "target did not exit: {actual}");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        process(&fixture, &peer),
        peer_before,
        "another seat keeps its process"
    );
    assert!(
        fixture.ctl(&["app", "status"])["close"]["grace"]
            .as_array()
            .unwrap()
            .is_empty(),
        "kill is distinct from undo-close grace"
    );
}

#[test]
#[ignore = "private retained settings drag/copy; make test-text-selection-e2e"]
fn ui_selection_copies_read_only_settings_text_through_native_copy() {
    fn find(nodes: &Value, text: &str) -> Option<Value> {
        for n in nodes.as_array()? {
            if n["text"].as_str() == Some(text) {
                return Some(n.clone());
            }
            if let Some(found) = find(&n["children"], text) {
                return Some(found);
            }
        }
        None
    }
    let mut f = Fixture::new();
    f.start();
    f.ctl(&["ui", "key", "cmd-t"]);
    type_keys(&f, "settings roles");
    f.ctl(&["ui", "key", "enter"]);
    let label = "Default system prompt";
    let frame = f.ctl(&["ui", "layout"]);
    let node =
        find(&frame["tree"], label).unwrap_or_else(|| panic!("missing settings text: {frame}"));
    let r = node["rect"].as_array().unwrap();
    let x = r[0].as_f64().unwrap();
    let y = r[1].as_f64().unwrap() + r[3].as_f64().unwrap() / 2.;
    let end = x + r[2].as_f64().unwrap() - 0.5;
    let coords = [x + 0.5, y, end, y].map(|n| n.round().to_string());
    f.ctl(&[
        "ui", "select", &coords[0], &coords[1], &coords[2], &coords[3],
    ]);
    f.ctl(&["ui", "key", "cmd-c"]);
    assert_eq!(f.ctl(&["ui", "clipboard-read"])["test_clipboard"], label);
    f.ctl(&["ui", "copy"]);
    assert_eq!(f.ctl(&["ui", "clipboard-read"])["test_clipboard"], label);
    f.ctl(&["ui", "key", "esc"]);
    let swarm = f.ctl(&["ui", "layout"])["swarm"]
        .as_str()
        .unwrap()
        .to_owned();
    let seat = f.spawn("claude", &swarm, None);
    let chat = "Selectable chat text";
    f.ctl(&["ui", "compose", "--to", &seat, "--text", chat]);
    let until = Instant::now() + Duration::from_secs(10);
    let node = loop {
        let frame = f.ctl(&["ui", "layout"]);
        if let Some(node) = find(&frame["tree"], chat) {
            break node;
        }
        assert!(Instant::now() < until, "chat was not displayed: {frame}");
        std::thread::sleep(Duration::from_millis(20));
    };
    let r = node["rect"].as_array().unwrap();
    let x = r[0].as_f64().unwrap();
    let y = r[1].as_f64().unwrap() + r[3].as_f64().unwrap() / 2.;
    let coords = [x + 0.5, y, x + r[2].as_f64().unwrap() - 0.5, y].map(|n| n.round().to_string());
    f.ctl(&[
        "ui", "select", &coords[0], &coords[1], &coords[2], &coords[3],
    ]);
    f.ctl(&["ui", "copy"]);
    assert_eq!(f.ctl(&["ui", "clipboard-read"])["test_clipboard"], chat);
    f.ctl(&["app", "stop"]);
    assert!(f.app.as_mut().unwrap().wait().unwrap().success());
}

#[path = "swarm_workdir/rich_detach.rs"]
mod rich_detach;
#[path = "swarm_workdir/launch_context.rs"]
mod launch_context;

#[path = "swarm_workdir/wasm_artifacts.rs"]
mod wasm_artifacts;
