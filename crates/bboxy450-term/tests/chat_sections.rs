// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
// Adapted from this project's tests/swarm_workdir.rs private Fixture and vertical split test.
// Changes: backend-arriving chat, independent Tasks scroll, and third-handle persistence.
#![allow(
    clippy::disallowed_methods,
    reason = "private unattended app/PTY fixture"
)]
use serde_json::Value;
use std::{
    fs,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
const BIN: &str = env!("CARGO_BIN_EXE_bboxy450-singularity");
const DEADLINE: Duration = Duration::from_secs(15);

struct Fixture {
    directory: tempfile::TempDir,
    root: PathBuf,
    app: Option<Child>,
}
impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().canonicalize().unwrap();
        fs::create_dir(root.join("home")).unwrap();
        let tasks = root.join("repository/.bboxy/tasks");
        fs::create_dir_all(&tasks).unwrap();
        fs::write(root.join("home/.zshrc"), "PROMPT='%# '\n").unwrap();
        for number in 1..=24 {
            let id = bbt_mux::Ulid(100 + number);
            fs::write(tasks.join(format!("{id}.md")), format!(
                "---\nid: {id}\nnumber: {number}\ntype: task\ntitle: Private section task {number:02}\nstatus: open\nassignee: none\nverify: 'true'\n---\nPrivate repository task body.\n"
            )).unwrap();
        }
        // Historical Markdown remains knowledge, without becoming a native task
        // or rejecting the valid task page beside it.
        for number in 25..=26 {
            let id = bbt_mux::Ulid(100 + number);
            let status = if number == 25 {
                ""
            } else {
                "status: legacy-complete\n"
            };
            fs::write(tasks.join(format!("{id}.md")),format!(
                "---\nid: {id}\nnumber: {number}\ntype: task\ntitle: Historical record\n{status}---\nHistorical body.\n"
            )).unwrap();
        }
        Self {
            directory,
            root,
            app: None,
        }
    }
    fn command(&self) -> Command {
        let mut command = Command::new(BIN);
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
        command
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
    fn start(&mut self, theme: &str) {
        let log = fs::File::create(self.root.join("app.log")).unwrap();
        self.app = Some(
            self.command()
                .args([
                    "--headless",
                    "--ctl",
                    "--unattended",
                    "--theme",
                    theme,
                    "--test-account",
                ])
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
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            assert!(
                self.app.as_mut().unwrap().try_wait().unwrap().is_none(),
                "{}",
                self.log()
            );
            let output = self
                .command()
                .args(["ctl", "app", "status", "--run-dir"])
                .arg(self.root.join("run"))
                .output()
                .unwrap();
            if output.status.success() {
                let status: Value = serde_json::from_slice(&output.stdout).unwrap();
                if status["data"]["gui_ready"] == true && status["data"]["backend_ready"] == true {
                    break;
                }
            }
            assert!(
                Instant::now() < deadline,
                "app did not become ready: {}",
                self.log()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn wait_frame(&self, what: &str, condition: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let frame = self.ctl(&["ui", "layout"]);
            if condition(&frame) {
                return frame;
            }
            assert!(Instant::now() < deadline, "{what}: {frame}\n{}", self.log());
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn incoming(&self, swarm: &str, marker: &str) {
        // Deliberately bypass UiRequest::Compose, whose explicit send follows the tail.
        let body = format!(
            "{marker}\nIncoming backend message.\nSecond retained line.\nThird retained line."
        );
        let sent = self.ctl(&[
            "message",
            "send",
            &format!("swarms/{swarm}"),
            &body,
            "--swarm",
            swarm,
        ]);
        assert_eq!(sent["kind"], "stored", "{sent}");
    }
    fn owners(&self) -> Vec<u64> {
        ["supervisor", "logic"]
            .map(|name| {
                let owner: Value = serde_json::from_slice(
                    &fs::read(self.root.join(format!("run/{name}.owner.json"))).unwrap(),
                )
                .unwrap();
                owner["process"]["pid"].as_u64().unwrap()
            })
            .into()
    }
    fn process(&self, seat: &str) -> (Value, Value) {
        let rows = self.ctl(&["seat", "ls"]);
        let row = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["record"]["id"] == seat)
            .unwrap();
        (
            row["state"]["process"].clone(),
            row["record"]["generation"].clone(),
        )
    }
    fn drag(&self, key: &str, delta: f64) -> Value {
        let frame = self.ctl(&["ui", "layout"]);
        let handle = frame["regions"][key]
            .as_array()
            .unwrap_or_else(|| panic!("missing {key}: {frame}"));
        let x = (handle[0].as_f64().unwrap() + handle[2].as_f64().unwrap() / 2.)
            .round()
            .to_string();
        let y = (handle[1].as_f64().unwrap() + handle[3].as_f64().unwrap() / 2.).round();
        self.ctl(&[
            "ui",
            "drag",
            &x,
            &y.to_string(),
            &x,
            &(y + delta).max(0.).to_string(),
        ])
    }
    fn capture(&self, name: &str, frame: &Value) {
        if let Some(directory) = std::env::var_os("BBOXY_CHAT_SECTIONS_EVIDENCE") {
            let directory = PathBuf::from(directory);
            fs::create_dir_all(&directory).unwrap();
            let path = directory.join(format!("{name}.png"));
            let captured = self.ctl(&["seat", "capture", "window", path.to_str().unwrap()]);
            assert!(
                captured["frame_seq"].as_u64().unwrap() >= frame["frame_seq"].as_u64().unwrap()
            );
            assert!(fs::read(&path).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
            fs::write(
                directory.join(format!("{name}.json")),
                serde_json::to_vec_pretty(frame).unwrap(),
            )
            .unwrap();
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let old = std::mem::replace(&mut self.directory, tempfile::tempdir().unwrap());
            eprintln!(
                "failed private chat sections fixture retained: {}",
                old.keep().display()
            );
        }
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

fn section(frame: &Value, name: &str) -> [f64; 2] {
    let value = &frame["sidebar_sections"][name];
    let offset = value["offset"]
        .as_f64()
        .unwrap_or_else(|| panic!("missing {name} receipt: {frame}"));
    let max = value["max"].as_f64().unwrap();
    assert!(offset.is_finite() && max.is_finite() && offset >= 0. && offset <= max);
    if name == "tasks" {
        assert_eq!(value["following"], false);
    }
    [offset, max]
}
fn rect(frame: &Value, key: &str) -> [f64; 4] {
    fn find<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
        if node["kind"].as_str() == Some(key) {
            return Some(node);
        }
        node["children"]
            .as_array()?
            .iter()
            .find_map(|child| find(child, key))
    }
    let node = frame["tree"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|node| find(node, key))
        .unwrap_or_else(|| panic!("missing {key}: {frame}"));
    std::array::from_fn(|i| node["rect"][i].as_f64().unwrap())
}
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.1
}
fn follows(frame: &Value) -> bool {
    let [offset, max] = section(frame, "chat");
    frame["sidebar_sections"]["chat"]["following"] == true && near(offset, max)
}

#[test]
#[ignore = "private ctl chat/task scrolling, third resize and UI restart; root warm gate"]
fn incoming_chat_follows_tail_manual_scroll_and_tasks_resize_are_independent() {
    let mut f = Fixture::new();
    f.start("dark");
    let swarm = f.ctl(&["ui", "layout"])["swarm"]
        .as_str()
        .unwrap()
        .to_owned();
    let seat = f.ctl(&["seat", "spawn", "zsh", "--place", "tab", "--swarm", &swarm])["seat"]
        .as_str()
        .unwrap()
        .to_owned();
    f.ctl(&[
        "ui",
        "swarm-workdir",
        &swarm,
        f.root.join("repository").to_str().unwrap(),
    ]);
    f.ctl(&["app", "resize", "180x72"]);
    f.drag("sidebar-conversation-resize", -180.);
    let loaded = f.wait_frame("repository Tasks loaded in their own viewport", |frame| {
        frame["sidebar_sections"]["tasks"]["max"]
            .as_f64()
            .is_some_and(|max| max > 100.)
            && frame.to_string().contains("Private section task")
    });
    let chat = rect(&loaded, "named:conversation/chat-section");
    let tasks_rect = rect(&loaded, "named:conversation/task-section");
    assert!(chat[3] > 0. && tasks_rect[3] > 0.);
    assert!(near(
        tasks_rect[1] + tasks_rect[3] + bbt_ui_model::TOKENS.layout.cohort_gap,
        chat[1]
    ));
    let tasks = section(&loaded, "tasks");
    for number in 0..18 {
        f.incoming(&swarm, &format!("INCOMING-{number:02}"));
    }
    let tail = f.wait_frame(
        "incoming messages advance the same view to its tail",
        |frame| {
            frame["sidebar_sections"]["chat"]["max"]
                .as_f64()
                .is_some_and(|max| max > 400.)
                && frame.to_string().contains("INCOMING-17")
                && follows(frame)
        },
    );
    assert_eq!(section(&tail, "tasks"), tasks, "arriving chat moved Tasks");
    f.capture("dark-tail", &tail);
    let up = f.ctl(&["ui", "chat-wheel", "-160"]);
    let manual = section(&up, "chat");
    assert!(manual[0] < manual[1] - 100.);
    assert_eq!(up["sidebar_sections"]["chat"]["following"], false);
    f.incoming(&swarm, "ARRIVED-WHILE-SCROLLED-UP");
    let retained = f.wait_frame("arriving message preserves manual chat offset", |frame| {
        section(frame, "chat")[1] > manual[1] + 1.
    });
    assert!(near(section(&retained, "chat")[0], manual[0]), "{retained}");
    assert_eq!(retained["sidebar_sections"]["chat"]["following"], false);
    let moved_tasks = f.ctl(&["ui", "task-wheel", "84"]);
    let scrolled_tasks = section(&moved_tasks, "tasks");
    assert!(scrolled_tasks[0] > tasks[0] + 40.);
    assert_eq!(section(&moved_tasks, "chat"), section(&retained, "chat"));
    let down = f.ctl(&["ui", "chat-wheel", "32768"]);
    assert!(follows(&down));
    assert_eq!(section(&down, "tasks"), scrolled_tasks);
    let previous_max = section(&down, "chat")[1];
    f.incoming(&swarm, "FOLLOWING-AGAIN");
    let followed = f.wait_frame(
        "wheel to bottom resumes incoming-message following",
        |frame| {
            section(frame, "chat")[1] > previous_max + 1.
                && frame.to_string().contains("FOLLOWING-AGAIN")
                && follows(frame)
        },
    );
    assert_eq!(section(&followed, "tasks"), scrolled_tasks);

    // The third handle gives Tasks space while leaving the outer navigation split and editor intact.
    let outer = rect(&followed, "named:conversation");
    let body = rect(&followed, "named:composer/body-viewport");
    let task_height = rect(&followed, "named:conversation/task-section")[3];
    let chat_height = rect(&followed, "named:conversation/chat-section")[3];
    let resized = f.drag("sidebar-tasks-resize", 52.);
    let larger_tasks = rect(&resized, "named:conversation/task-section")[3];
    assert!(larger_tasks > task_height + 40.);
    assert!(rect(&resized, "named:conversation/chat-section")[3] < chat_height - 40.);
    assert_eq!(rect(&resized, "named:conversation"), outer);
    assert!(near(
        rect(&resized, "named:composer/body-viewport")[3],
        body[3]
    ));
    assert!(follows(&resized));
    f.capture("dark-tasks-expanded", &resized);
    let config = f.root.join("account/config.toml");
    let saved = fs::read_to_string(&config).unwrap();
    let doc: toml_edit::DocumentMut = saved.parse().unwrap();
    assert!(near(
        doc["sidebar"]["tasks_height"].as_float().unwrap(),
        larger_tasks
    ));
    let process = f.process(&seat);
    let owners = f.owners();
    let mut old = f.app.take().unwrap();
    old.kill().unwrap();
    old.wait().unwrap();
    f.start("light");
    f.ctl(&["app", "resize", "180x72"]);
    let restored = f.wait_frame("third Tasks height restores after UI restart", |frame| {
        near(
            rect(frame, "named:conversation/task-section")[3],
            larger_tasks,
        ) && section(frame, "tasks")[1] > 100.
            && frame.to_string().contains("FOLLOWING-AGAIN")
            && follows(frame)
    });
    assert_eq!(rect(&restored, "named:conversation"), outer);
    assert_eq!(fs::read_to_string(config).unwrap(), saved);
    assert_eq!(f.owners(), owners);
    assert_eq!(f.process(&seat), process);
    f.capture("light-restored", &restored);
    f.ctl(&["app", "stop"]);
    assert!(f.app.as_mut().unwrap().wait().unwrap().success());
}

#[test]
#[ignore = "private ctl accordion persistence and live seat boundary; make test-sidebar-panels-e2e"]
fn tasks_and_chat_are_last_independent_accordions_and_restore_after_ui_restart() {
    fn click(f: &Fixture, key: &str) -> Value {
        let frame = f.ctl(&["ui", "layout"]);
        let r = frame["regions"][key].as_array().unwrap();
        let x = (r[0].as_f64().unwrap() + r[2].as_f64().unwrap() / 2.)
            .round()
            .to_string();
        let y = (r[1].as_f64().unwrap() + r[3].as_f64().unwrap() / 2.)
            .round()
            .to_string();
        f.ctl(&["ui", "click", &x, &y])
    }
    let mut f = Fixture::new();
    f.start("dark");
    let initial = f.ctl(&["ui", "layout"]);
    let swarm = initial["swarm"].as_str().unwrap();
    let spawned = f.ctl(&["seat", "spawn", "zsh", "--place", "tab", "--swarm", swarm]);
    let seat = spawned["seat"].as_str().unwrap().to_owned();
    let stage = f.ctl(&["ui", "layout"]);
    let focus = stage["focused"].clone();
    let chat = rect(&stage, "named:conversation/chat-section");
    let tasks = rect(&stage, "named:conversation/task-section");
    assert!(tasks[1] + tasks[3] < chat[1]);
    let draft_box = rect(&stage, "named:composer/body-viewport");
    f.ctl(&[
        "ui",
        "click",
        &(draft_box[0] + draft_box[2] / 2.).round().to_string(),
        &(draft_box[1] + draft_box[3] / 2.).round().to_string(),
    ]);
    f.ctl(&["ui", "key", "d", "r", "a", "f", "t"]);
    let process = f.process(&seat);
    let owners = f.owners();
    let hidden = click(&f, "toggle-section:panels/Chat");
    assert_eq!(hidden["sidebar_open"]["panels/Chat"], false);
    assert_eq!(hidden["sidebar_open"]["panels/Tasks"], true);
    assert_eq!(hidden["focused"], focus);
    assert!(!hidden.to_string().contains("named:composer/body-viewport"));
    f.incoming(swarm, "FOLDED-MESSAGE");
    assert_eq!(
        f.ctl(&["ui", "layout"])["sidebar_open"]["panels/Chat"],
        false
    );
    click(&f, "toggle-section:panels/Chat");
    f.wait_frame(
        "draft survives folding and incoming message remains live",
        |v| {
            v.to_string().contains("\"text\":\"draft\"") && v.to_string().contains("FOLDED-MESSAGE")
        },
    );
    click(&f, "toggle-section:panels/Chat");
    let both = click(&f, "toggle-section:panels/Tasks");
    assert_eq!(both["sidebar_open"]["panels/Tasks"], false);
    assert!(rect(&both, "named:conversation")[3] < rect(&stage, "named:conversation")[3]);
    f.capture("accordions-both-closed", &both);
    // A UI process restart preserves only saved expansion data; PTYs/logic remain live.
    let mut old = f.app.take().unwrap();
    old.kill().unwrap();
    old.wait().unwrap();
    f.start("light");
    let restored = f.wait_frame("both folded sections restore", |v| {
        v["sidebar_open"]["panels/Tasks"] == false && v["sidebar_open"]["panels/Chat"] == false
    });
    assert_eq!(restored["focused"], focus);
    assert_eq!(f.owners(), owners);
    assert_eq!(f.process(&seat), process);
    let open = click(&f, "toggle-section:panels/Chat");
    assert_eq!(open["sidebar_open"]["panels/Tasks"], false);
    assert!(open.to_string().contains("named:composer/body-viewport"));
    let reopened = click(&f, "toggle-section:panels/Tasks");
    assert_eq!(reopened["focused"], focus);
    f.capture("accordions-open-tasks-chat-last", &reopened);
    f.ctl(&["app", "stop"]);
    assert!(f.app.as_mut().unwrap().wait().unwrap().success());
}

#[test]
#[ignore = "private deterministic frame clock; make test-sidebar-panels-e2e"]
fn accordion_motion_has_intermediate_frames_reverses_and_keeps_task_inventory_live() {
    fn click(f: &Fixture, key: &str) -> Value {
        let frame = f.ctl(&["ui", "layout"]);
        let r = frame["regions"][key].as_array().unwrap();
        f.ctl(&[
            "ui",
            "click",
            &(r[0].as_f64().unwrap() + r[2].as_f64().unwrap() / 2.)
                .round()
                .to_string(),
            &(r[1].as_f64().unwrap() + r[3].as_f64().unwrap() / 2.)
                .round()
                .to_string(),
        ])
    }
    let mut f = Fixture::new();
    f.start("dark");
    f.wait_frame("valid tasks survive historical records", |v| {
        v.to_string().contains("Private section task")
    });
    f.ctl(&["ui", "clock", "freeze"]);
    let start = f.ctl(&["ui", "layout"]);
    let high = rect(&start, "named:conversation/task-section")[3];
    let focus = start["focused"].clone();
    click(&f, "toggle-section:panels/Tasks");
    let half = f.ctl(&["ui", "clock", "advance", "60"]);
    let middle = rect(&half, "named:conversation/task-section")[3];
    assert!(middle < high - 1. && middle > 20., "{middle} / {high}");
    f.capture("accordion-motion-middle", &half);
    let reverse = click(&f, "toggle-section:panels/Tasks");
    assert!((rect(&reverse, "named:conversation/task-section")[3] - middle).abs() < 0.1);
    let done = f.ctl(&["ui", "clock", "advance", "120"]);
    assert!((rect(&done, "named:conversation/task-section")[3] - high).abs() < 0.1);
    assert_eq!(done["focused"], focus);
    f.capture("accordion-motion-settled", &done);
    f.ctl(&["ui", "clock", "resume"]);
    drop(f);
}
