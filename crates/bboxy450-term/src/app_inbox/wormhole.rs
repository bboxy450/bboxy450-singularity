// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! A dialog owns one host reader. Dropping it ends follow and discards late replies.
use super::*;
use serde_json::json;
use std::{sync::mpsc, time::Duration};
use ui::text_edit::Editor;

const INPUT: &str = "host/input";
const PAGE: usize = 5;

struct Reply {
    request: Value,
    result: Result<Value, String>,
    refresh: bool,
}

#[expect(
    clippy::disallowed_methods,
    reason = "only the host reader waits for the client socket to become ready"
)]
fn exchange(machine: Option<&str>, request: &Value) -> Result<Value, String> {
    use bbt_mux::wormhole;
    let run = crate::usage_strip::run_dir().ok_or("No run directory")?;
    let Some(machine) = machine else {
        return Ok(json!(wormhole::machines(&run)));
    };
    match request["method"].as_str() {
        Some("connect") => wormhole::connect(&run, machine)?,
        Some("disconnect") => {
            wormhole::disconnect(&run, machine)?;
            return Ok(Value::Null);
        }
        _ => {}
    }
    let mut wire = match request["method"].as_str() {
        Some("inspect" | "connect") => json!({"method":"summary"}),
        _ => request.clone(),
    };
    wire["id"] = json!(Ulid::new());
    // connect starts the client process before its socket is ready.
    let mut result = wormhole::call(&run, machine, wire);
    if request["method"] == "connect" {
        for _ in 0..20 {
            if !matches!(&result, Err(e) if e == "disconnected") {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
            result = wormhole::call(&run, machine, json!({"method":"summary","id":Ulid::new()}));
        }
    }
    // A lost reply must never replay a write. Look up the original operation.
    let reply = result.or_else(|reason| {
        if reason == "disconnected" && request["method"] == "inspect" {
            return Ok(Value::Null);
        }
        if reason != "outcome_unknown" {
            return Err(reason);
        }
        let method = match request["method"].as_str() {
            Some("answer") => "answer_status",
            Some("input") => "status",
            _ => return Err(reason),
        };
        let mut lookup = request.clone();
        if let Some(fields) = lookup.as_object_mut() {
            fields.remove("reply");
            fields.remove("bytes");
            fields.remove("revision");
        }
        lookup["id"] = json!(Ulid::new());
        lookup["method"] = json!(method);
        wormhole::call(&run, machine, lookup)
    })?;
    if request["method"] == "follow"
        && (reply["node"] != request["node"]
            || reply["seat"] != request["seat"]
            || reply["generation"] != request["generation"]
            || !reply["revision"].is_string()
            || !reply["cursor"].is_string()
            || !reply["lines"]
                .as_array()
                .is_some_and(|lines| lines.iter().all(Value::is_string)))
    {
        return Err("Invalid follow frame or changed seat".into());
    }
    Ok(reply)
}

fn selection(machines: &[String], offset: usize, id: &str) -> Option<String> {
    let name = id.strip_prefix("machine/")?;
    machines
        .iter()
        .skip(offset)
        .take(PAGE)
        .find(|m| *m == name)
        .cloned()
}

#[derive(Default)]
struct Follow {
    cursor: Option<String>,
    revision: String,
    writer: bool,
    lines: Vec<String>,
}

impl Follow {
    fn permits(&self, action: &str) -> bool {
        !self.revision.is_empty()
            && if self.writer {
                matches!(action, "input" | "resize" | "release")
            } else {
                action == "take"
            }
    }

    fn update(&mut self, cursor: &str, revision: &str, reset: bool, lines: Vec<String>) {
        if self.revision != revision || reset {
            self.writer = false;
            self.revision = revision.into();
        }
        if reset {
            self.lines.clear();
        } else if self.cursor.as_deref() == Some(cursor) {
            return;
        }
        self.cursor = Some(cursor.into());
        self.lines.extend(lines);
        self.lines.drain(..self.lines.len().saturating_sub(8));
    }
}

pub(crate) struct Panel {
    machine: Option<String>,
    machines: Vec<String>,
    send: mpsc::SyncSender<Value>,
    receive: mpsc::Receiver<Reply>,
    pending: bool,
    node: Option<String>,
    summary: Value,
    questions: Option<Vec<InboxQuestion>>,
    next: Value,
    offset: usize,
    answer: Option<(usize, Form)>,
    seat: Option<usize>,
    follow: Follow,
    input: String,
    editor: Editor,
    status: String,
}

#[expect(
    clippy::disallowed_methods,
    reason = "bounded channel waits run on the dedicated host reader, never on the UI thread"
)]
fn read_host(
    host: Option<String>,
    requests: mpsc::Receiver<Value>,
    results: mpsc::SyncSender<Reply>,
    wake: impl Fn(),
) {
    let mut poll: Option<Value> = None;
    let mut previous = None;
    loop {
        let (request, refresh) = if let Some(next) = &poll {
            match requests.recv_timeout(Duration::from_secs(1)) {
                Ok(r) => (r, false),
                Err(mpsc::RecvTimeoutError::Timeout) => (next.clone(), true),
                Err(_) => break,
            }
        } else if let Ok(r) = requests.recv() {
            (r, false)
        } else {
            break;
        };
        let result = if request["method"] == "overview" {
            // Local inventory plus read-only summaries. Never connect, follow or take a PTY.
            poll = Some(request.clone());
            let snapshot = overview(exchange);
            if previous.as_ref() == Some(&snapshot) {
                continue;
            }
            previous = Some(snapshot.clone());
            snapshot
        } else {
            exchange(host.as_deref(), &request)
        };
        match (&result, request["method"].as_str()) {
            (_, Some("overview")) => {}
            (Ok(value), Some("follow")) => {
                let mut next = request.clone();
                next["cursor"] = value["cursor"].clone();
                poll = Some(next);
            }
            (Ok(_), Some("take" | "release" | "input" | "resize")) => {}
            _ => poll = None,
        }
        if results
            .send(Reply {
                request,
                result,
                refresh,
            })
            .is_err()
        {
            break;
        }
        wake();
    }
}

fn overview(
    exchange: impl Fn(Option<&str>, &Value) -> Result<Value, String>,
) -> Result<Value, String> {
    let names: Vec<String> = serde_json::from_value(exchange(None, &json!({"method":"machines"}))?)
        .map_err(|e| e.to_string())?;
    let mut hosts = vec![];
    for name in names {
        let mut summary = match exchange(Some(&name), &json!({"method":"inspect"})) {
            Ok(Value::Null) => json!({"status":"Disconnected"}),
            Ok(v) if v["node"].is_string() && v["seats"].is_array() => v,
            _ => json!({"status":"Unavailable"}),
        };
        // Cursor pages stay bound to the first node. Flag a partial result on failure.
        for _ in 1..32 {
            if summary["next"].is_null() {
                break;
            }
            let Ok(page) = exchange(
                Some(&name),
                &json!({"method":"summary","node":summary["node"],"cursor":summary["next"]}),
            ) else {
                break;
            };
            if page["node"] != summary["node"] || page["next"] == summary["next"] {
                break;
            }
            let Some(rows) = page["seats"].as_array() else {
                break;
            };
            if let Some(all) = summary["seats"].as_array_mut() {
                all.extend(rows.iter().cloned());
            }
            summary["next"] = page["next"].clone();
        }
        summary["machine"] = json!(name);
        hosts.push(summary);
    }
    Ok(Value::Array(hosts))
}

#[test]
fn spatial_overview_preserves_nodes_and_partial_results() {
    let result = overview(|host, request| {
        Ok(match (host, request["method"].as_str()) {
            (None, Some("machines")) => json!(["left", "right", "down"]),
            (Some("down"), Some("inspect")) => Value::Null,
            (Some(name), Some("inspect")) => {
                json!({"node":name,"seats":[{"name":"first"}],"next":"p2"})
            }
            (Some(name), Some("summary")) => {
                assert_eq!(request["node"], name);
                assert_eq!(request["cursor"], "p2");
                json!({"node":"left","seats":[{"name":"second"}]})
            }
            _ => panic!("unexpected operation"),
        })
    })
    .unwrap();
    assert_eq!(result[0]["seats"].as_array().unwrap().len(), 2);
    assert_eq!(result[1]["seats"].as_array().unwrap().len(), 1);
    assert_eq!(result[1]["next"], "p2");
    assert_eq!(result[2]["status"], "Disconnected");
}

pub(crate) struct Overview {
    _requests: mpsc::SyncSender<Value>,
    results: mpsc::Receiver<Reply>,
}
impl Overview {
    pub(crate) fn open(wake: impl Fn() + Send + 'static) -> Self {
        let (send, requests) = mpsc::sync_channel(1);
        let (results, receive) = mpsc::sync_channel(1);
        let _ = send.try_send(json!({"method":"overview"}));
        std::thread::spawn(move || read_host(None, requests, results, wake));
        Self {
            _requests: send,
            results: receive,
        }
    }
    pub(crate) fn latest(&self) -> Option<Value> {
        self.results
            .try_recv()
            .ok()
            .map(|r| r.result.unwrap_or(Value::Null))
    }
}

impl Panel {
    fn open(machine: Option<String>, wake: impl Fn() + Send + 'static) -> Self {
        let (send, requests) = mpsc::sync_channel::<Value>(1);
        let (results, receive) = mpsc::sync_channel(1);
        let host = machine.clone();
        std::thread::spawn(move || read_host(host, requests, results, wake));
        let mut panel = Self::new(machine, send, receive);
        let method = if panel.machine.is_some() {
            "inspect"
        } else {
            "machines"
        };
        panel.start(json!({"method":method}));
        panel
    }

    fn new(
        machine: Option<String>,
        send: mpsc::SyncSender<Value>,
        receive: mpsc::Receiver<Reply>,
    ) -> Self {
        Self {
            machine,
            machines: vec![],
            send,
            receive,
            pending: false,
            node: None,
            summary: Value::Null,
            questions: None,
            next: Value::Null,
            offset: 0,
            answer: None,
            seat: None,
            follow: Follow::default(),
            input: String::new(),
            editor: Editor::new(""),
            status: String::new(),
        }
    }

    fn start(&mut self, mut request: Value) {
        if let Some(node) = &self.node {
            request["node"] = json!(node);
        }
        self.pending = self.send.try_send(request).is_ok();
        if !self.pending {
            self.status = "Host reader unavailable".into();
        }
    }

    fn apply(&mut self, request: &Value, value: Value) -> Result<(), String> {
        let method = request["method"].as_str().ok_or("Missing method")?;
        if method == "machines" {
            self.machines = serde_json::from_value(value).map_err(|e| e.to_string())?;
            self.offset = 0;
            return Ok(());
        }
        if method == "disconnect" || (method == "inspect" && value.is_null()) {
            self.node = None;
            self.summary = Value::Null;
            self.status = "Disconnected".into();
            return Ok(());
        }
        if matches!(
            method,
            "summary" | "connect" | "inspect" | "questions" | "follow"
        ) {
            let node = value["node"]
                .as_str()
                .filter(|v| !v.is_empty())
                .ok_or("Missing host identity")?;
            if self.node.as_deref().is_some_and(|n| n != node) {
                return Err("Host identity changed".into());
            }
            self.node = Some(node.into());
        }
        match method {
            "summary" | "connect" | "inspect" => {
                self.next = value["next"].clone();
                self.summary = value;
                self.questions = None;
                self.answer = None;
                self.seat = None;
                self.offset = 0;
                self.follow = Follow::default();
                self.input.clear();
                self.editor = Editor::new("");
                self.status.clear();
            }
            "questions" => {
                self.questions = Some(
                    serde_json::from_value(value["questions"].clone())
                        .map_err(|e| e.to_string())?,
                );
                self.next = value["next"].clone();
                self.offset = 0;
            }
            "answer" => {
                if value["op_id"] != request["op_id"] || value["result"].is_null() {
                    return Err("Answer receipt mismatch".into());
                }
                self.status = format!("{} · {}", request["op_id"], value["result"]);
                self.answer = None;
                self.questions = None;
                self.next = self.summary["next"].clone();
                self.offset = 0;
            }
            "follow" => {
                let lines =
                    serde_json::from_value(value["lines"].clone()).map_err(|e| e.to_string())?;
                self.follow.update(
                    value["cursor"].as_str().ok_or("Missing cursor")?,
                    value["revision"].as_str().ok_or("Missing revision")?,
                    value["reset"] == true,
                    lines,
                );
            }
            "take" | "release" => {
                self.follow.revision = value["revision"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("Missing revision")?
                    .into();
                self.follow.writer = method == "take";
            }
            "input" | "resize" => {
                self.status = value.to_string();
                if method == "input" {
                    self.input.clear();
                    self.editor = Editor::new("");
                }
            }
            _ => return Err("Unknown response".into()),
        }
        Ok(())
    }

    fn action(&mut self, id: &str) {
        if self.pending {
            return;
        }
        self.status.clear();
        if self.machine.is_none() {
            match id {
                PREVIOUS => self.offset = self.offset.saturating_sub(PAGE),
                MORE if self.offset + PAGE < self.machines.len() => self.offset += PAGE,
                _ => {}
            }
            return;
        }
        let mut req = match id {
            "connect" | "disconnect" | "questions" | "summary" => json!({"method":id}),
            PREVIOUS => {
                self.offset = self.offset.saturating_sub(PAGE);
                return;
            }
            MORE => {
                if self.offset + PAGE < self.count() {
                    self.offset += PAGE;
                    return;
                }
                if self.next.is_null() {
                    return;
                }
                let method = if self.questions.is_some() {
                    "questions"
                } else {
                    "summary"
                };
                json!({"method": method, "cursor": self.next})
            }
            BACK => {
                self.answer = None;
                return;
            }
            _ if self.answer.is_some() => {
                let Some((index, form)) = &mut self.answer else {
                    return;
                };
                let Some(result) = form.act(id) else { return };
                let reply = match result {
                    Ok(v) => v,
                    Err(e) => {
                        self.status = e.into();
                        return;
                    }
                };
                let item = &self.questions.as_ref().unwrap()[*index];
                json!({
                    "method": "answer", "seat": item.seat, "generation": item.generation,
                    "swarm": item.swarm, "item": item.item, "reply": reply, "op_id": Ulid::new()
                })
            }
            _ if id.starts_with(ITEM_PREFIX) => {
                let Ok(index) = id[ITEM_PREFIX.len()..].parse::<usize>() else {
                    return;
                };
                if let Some(items) = &self.questions {
                    if let Some(item) = items.get(index) {
                        self.answer = Some((index, form(item)));
                    }
                    return;
                }
                if index >= self.count() {
                    return;
                }
                self.seat = Some(index);
                json!({"method":"follow"})
            }
            "take" | "release" | "input" | "resize" if self.seat.is_some() => {
                if !self.follow.permits(id) {
                    return;
                }
                let mut r = json!({"method":id,"revision":self.follow.revision});
                if id == "input" {
                    r["bytes"] = json!(format!("{}\r", self.input).into_bytes());
                    r["op_id"] = json!(Ulid::new());
                } else if id == "resize" {
                    r["cols"] = json!(120);
                    r["rows"] = json!(40);
                    r["op_id"] = json!(Ulid::new());
                }
                r
            }
            _ => return,
        };
        if let Some(i) = self.seat
            && id != "summary"
        {
            let seat = &self.summary["seats"][i];
            if req["method"] != "follow" && seat["rich"] != false {
                return;
            }
            req["seat"] = seat["id"].clone();
            req["generation"] = seat["generation"].clone();
            req["swarm"] = seat["swarm"].clone();
        }
        self.start(req);
    }

    fn count(&self) -> usize {
        self.questions.as_ref().map_or_else(
            || self.summary["seats"].as_array().map_or(0, Vec::len),
            Vec::len,
        )
    }

    pub(crate) fn render(&mut self, dialog: &mut Dialog, ctx: ui::Context) {
        while let Ok(Reply {
            request,
            result,
            refresh,
        }) = self.receive.try_recv()
        {
            if !refresh {
                self.pending = false;
            }
            if let Err(reason) = result.and_then(|v| self.apply(&request, v)) {
                self.follow = Follow::default();
                self.seat = None;
                self.questions = None;
                self.answer = None;
                self.summary = Value::Null;
                self.next = Value::Null;
                self.status = if let Some(op) = request["op_id"].as_str() {
                    format!("Outcome unknown · {op} · {reason}")
                } else {
                    format!("Unavailable · {reason}. Check the pairing and host, then reconnect.")
                };
            }
        }
        let focus = dialog.controller.focused().map(str::to_owned);
        let mut controls = vec![];
        let mut body = vec![];
        let mut default = None;
        macro_rules! add {
            ($id:expr,$label:expr) => {
                add_button(ctx, &mut body, &mut controls, $id, $label)
            };
        }
        if let Some(node) = &self.node {
            body.push(text(format!("Node {node}")).into());
        }
        if self.pending {
            body.push(text("Waiting for host…").into());
        } else if self.machine.is_none() {
            if self.machines.is_empty() {
                body.push(text("No paired hosts. Check machine.json and pin under <run>/wormhole/machines/<id>, then refresh.").into());
            }
            for name in self.machines.iter().skip(self.offset).take(PAGE) {
                add!(&format!("machine/{name}"), name);
            }
            if self.offset > 0 {
                add!(PREVIOUS, "Previous");
            }
            if self.offset + PAGE < self.machines.len() {
                add!(MORE, "More");
            }
            add!(HOSTS, "Refresh hosts");
        } else if let Some((index, form)) = &self.answer {
            let item = &self.questions.as_ref().unwrap()[*index];
            body.push(text(format!("{} · {}", item.seat_name, item.message)).into());
            form.compose(ctx, focus.as_deref(), true, &mut body, &mut controls);
            default = Some(question_form::SUBMIT.to_owned());
            add!(BACK, "Back");
        } else if let Some(index) = self.seat {
            let seat = &self.summary["seats"][index];
            body.push(
                text(format!(
                    "{} · {} · {}",
                    string(seat, "swarm_name"),
                    string(seat, "name"),
                    if self.follow.writer {
                        "In control"
                    } else {
                        "Following"
                    }
                ))
                .into(),
            );
            body.push(
                text(
                    self.follow
                        .lines
                        .iter()
                        .map(|line| line.chars().take(64).collect::<String>())
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
                .into(),
            );
            if self.follow.writer {
                let focused = focus.as_deref() == Some(INPUT);
                let field = ui::widgets::Input {
                    value: self.input.clone(),
                    placeholder: "Send a line to this PTY".into(),
                    state: if focused {
                        ui::widgets::InputState::Focus
                    } else {
                        ui::widgets::InputState::Value
                    },
                    icon: None,
                    error: None,
                    edit: focused.then(|| self.editor.edit()),
                };
                body.push(
                    c::Element::Named {
                        name: INPUT.into(),
                        content: Box::new(field.element(ctx)),
                    }
                    .into(),
                );
                controls.push(Control::new(INPUT, ControlKind::Field));
                add!("input", "Send line");
                add!("resize", "Resize to 120 × 40");
                add!("release", "Release control");
                default = Some("input".into());
            } else if seat["rich"] == false && self.follow.permits("take") {
                add!("take", "Take control");
            }
            add!("summary", "Back to host");
        } else if self.node.is_some() && !self.summary.is_null() {
            if self.questions.is_none() {
                let names = self.summary["swarms"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|v| string(v, "name"))
                    .collect::<Vec<_>>();
                body.push(text(format!("Swarms · {}", names.join(" · "))).into());
                add!("questions", "Questions and approvals");
            } else if self.count() == 0 {
                body.push(text("No open questions").into());
            }
            for i in self.offset..self.count().min(self.offset + PAGE) {
                let label = if let Some(items) = &self.questions {
                    format!("{} · {}", items[i].seat_name, items[i].message)
                } else {
                    let s = &self.summary["seats"][i];
                    format!(
                        "Follow {} · {} · {}",
                        string(s, "swarm_name"),
                        string(s, "name"),
                        string(s, "activity")
                    )
                };
                add!(&format!("{ITEM_PREFIX}{i}"), &label);
            }
            if self.offset > 0 {
                add!(PREVIOUS, "Previous");
            }
            if self.offset + PAGE < self.count() || !self.next.is_null() {
                add!(MORE, "More");
            }
            add!(
                "summary",
                if self.questions.is_some() {
                    "Back to host"
                } else {
                    "Refresh"
                }
            );
            add!("disconnect", "Disconnect");
        } else {
            add!("connect", "Connect");
            add!("disconnect", "Disconnect");
        }
        if !self.status.is_empty() {
            body.push(text(&self.status).into());
        }
        if self.machine.is_some() && !self.pending {
            add!(HOSTS, "All paired hosts");
        }
        add!(CLOSE, "Close");
        let title = self
            .machine
            .as_ref()
            .map_or_else(|| "Paired hosts".to_owned(), |id| format!("Hosts · {id}"));
        dialog.modal = modal(&title, body);
        dialog.controller = dialog::Controller::new(controls, default);
        if let Some(id) = focus {
            dialog.controller.handle(dialog::Command::Focus(id));
        }
    }
}

fn string<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("—")
}

impl App {
    pub(crate) fn open_wormhole(&mut self, machine: Option<String>) {
        self.show_app_dialog(Dialog {
            modal: modal("Hosts", vec![]),
            controller: dialog::Controller::new(vec![], None),
            composing: false,
            on_action: App::host_action,
            on_edit: Some(App::host_edit),
        });
        let dirty = self.inbox.dirty.source(5);
        self.app_overlays.wormhole = Some(Panel::open(machine, move || {
            dirty.mark();
        }));
    }
    fn host_action(&mut self, id: &str) {
        if id == CLOSE {
            self.close_app_overlay();
        } else if id == HOSTS {
            self.open_wormhole(None);
        } else if let Some(panel) = &mut self.app_overlays.wormhole {
            if let Some(machine) = selection(&panel.machines, panel.offset, id) {
                self.open_wormhole(Some(machine));
                return;
            }
            panel.action(id);
        }
    }
    fn host_edit(&mut self, command: EditCommand) {
        if let Some(Surface::Dialog { dialog, .. }) = &mut self.app_overlays.surface
            && let Some(panel) = &mut self.app_overlays.wormhole
            && !panel.pending
            && let Some(id) = dialog.controller.focused()
        {
            if let Some((_, form)) = &mut panel.answer {
                dialog.composing = form.edit(id, command);
            } else if id == INPUT && panel.follow.writer {
                panel.editor.handle(&mut panel.input, command);
                dialog.composing = panel.editor.composing();
            }
            self.app_overlays.layout = None;
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod request_tests {
    use super::*;

    #[test]
    fn follow_and_control_pin_host_generation_and_observed_revision() {
        let (send, requests) = mpsc::sync_channel(1);
        let (_, receive) = mpsc::sync_channel(1);
        let mut panel = Panel::new(Some("test".into()), send, receive);
        let seat = Ulid::new();
        let swarm = Ulid::new();
        panel.apply(&json!({"method":"summary"}), json!({
            "node":"verified", "seats":[{"id":seat,"generation":7,"swarm":swarm,"rich":false}]
        })).unwrap();
        panel.action("inbox/item/0");
        let follow = requests.try_recv().unwrap();
        assert_eq!(
            follow,
            json!({"method":"follow","node":"verified","seat":seat,"generation":7,"swarm":swarm})
        );
        assert!(panel.apply(&follow, json!({"node":"other"})).is_err());
        panel.pending = false;
        panel.apply(&follow, json!({"node":"verified","seat":seat,"generation":7,"revision":"A","cursor":"1","lines":[]})).unwrap();
        panel.action("input");
        assert!(requests.try_recv().is_err());
        panel.action("take");
        let take = requests.try_recv().unwrap();
        assert_eq!(take["revision"], "A");
        panel.pending = false;
        panel.apply(&take, json!({"revision":"B"})).unwrap();
        panel.input = "hello".into();
        panel.action("input");
        let input = requests.try_recv().unwrap();
        assert_eq!(input["revision"], "B");
        assert_eq!(input["bytes"], json!(b"hello\r"));
        assert!(input["op_id"].is_string());
    }
}

#[cfg(test)]
mod tests {
    use super::{Follow, PAGE, selection};

    #[test]
    fn only_visible_pairings_can_be_selected() {
        let mut names = vec!["us-west.1".to_owned()];
        names.extend((1..=PAGE).map(|n| format!("box-{n}")));
        assert_eq!(
            selection(&names, 0, "machine/us-west.1").as_deref(),
            Some("us-west.1")
        );
        assert_eq!(selection(&names, 0, "machine/ssh:us-west.1"), None);
        assert_eq!(selection(&names, 0, "machine/unknown"), None);
        assert_eq!(selection(&names, PAGE, "machine/us-west.1"), None);
        let last = format!("machine/box-{PAGE}");
        assert_eq!(selection(&names, 0, &last), None);
        assert_eq!(selection(&names, PAGE, &last), names.last().cloned());
    }

    #[test]
    fn only_explicit_take_enables_input_and_resize() {
        let mut view = Follow::default();
        assert!(!view.permits("take"));
        view.update("1", "A", false, vec![]);
        assert!(view.permits("take"));
        assert!(!view.permits("input"));
        assert!(!view.permits("resize"));
        view.writer = true;
        assert!(view.permits("input"));
        assert!(view.permits("resize"));
        assert!(view.permits("release"));
        view.update("1", "B", false, vec![]);
        assert!(!view.permits("input"));
        assert!(!view.permits("resize"));
    }

    #[test]
    fn duplicate_frames_do_not_duplicate_output_or_restore_control() {
        let mut view = Follow::default();
        view.update("1", "A", true, vec!["start".into()]);
        view.writer = true;
        view.update("1", "B", false, vec!["start".into()]);
        assert!(!view.writer);
        view.update("2", "A", false, vec!["next".into()]);
        assert!(!view.writer);
        assert_eq!(view.lines, ["start", "next"]);
    }

    #[test]
    fn reset_replaces_tail_and_requires_explicit_take() {
        let mut view = Follow::default();
        view.update("1", "A", false, (0..20).map(|i| i.to_string()).collect());
        assert_eq!(view.lines.len(), 8);
        assert_eq!(view.lines[0], "12");
        view.writer = true;
        view.update("1", "A", true, vec!["snapshot".into()]);
        assert!(!view.writer);
        assert_eq!(view.lines, ["snapshot"]);
    }
}
