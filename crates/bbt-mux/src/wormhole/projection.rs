// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Read projections and first-winner answers for an authenticated Wormhole peer.

use crate::logic::{LogicClient, inbox::AnswerRequest};
use bbt_proto::{
    GuiAction, GuiReply,
    gui::{QuestionClient, QuestionCursor},
    registry::Lifecycle,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{LazyLock, Mutex},
};
use ulid::Ulid;

static EPOCH: LazyLock<Ulid> = LazyLock::new(Ulid::new);
const ROWS: usize = 128;
// Leave room for both cursors and the node, revision and mirror envelope.
const BODY: usize = 48 * 1024 - 1024;

fn id(request: &Value, field: &str) -> Result<Ulid, String> {
    request[field]
        .as_str()
        .and_then(|s| s.parse().ok())
        .filter(|id| *id != Ulid::nil())
        .ok_or_else(|| format!("invalid {field}"))
}

fn scope(request: &Value, phone: bool) -> Result<Option<Ulid>, String> {
    if phone || request.get("swarm").is_some() {
        Ok(Some(id(request, "swarm")?))
    } else {
        Ok(None)
    }
}

fn cursor<T: serde::de::DeserializeOwned>(
    request: &Value,
    swarm: Option<Ulid>,
) -> Result<Option<T>, String> {
    if request["cursor"].is_null() {
        return Ok(None);
    }
    let (epoch, bound, key): (Ulid, Option<Ulid>, T) =
        serde_json::from_str(request["cursor"].as_str().ok_or("invalid cursor")?)
            .map_err(|_| "invalid cursor")?;
    if epoch != *EPOCH || bound != swarm {
        return Err("cursor gap".into());
    }
    Ok(Some(key))
}

fn token(swarm: Option<Ulid>, key: impl serde::Serialize) -> Value {
    Value::String(json!([*EPOCH, swarm, key]).to_string())
}

#[derive(Default)]
struct Page {
    count: usize,
    bytes: usize,
    last: Value,
}

impl Page {
    fn push(&mut self, rows: &mut Vec<Value>, mut row: Value, key: Value) -> bool {
        let mut size = row.to_string().len() + 1;
        if size > BODY {
            row.as_object_mut().unwrap().retain(|k, _| {
                matches!(
                    k.as_str(),
                    "id" | "seat" | "generation" | "swarm" | "item" | "asked_at"
                )
            });
            row["abbreviated"] = json!(true);
            size = row.to_string().len() + 1;
        }
        if self.count >= ROWS || self.bytes + size > BODY {
            return false;
        }
        self.count += 1;
        self.bytes += size;
        self.last = key;
        rows.push(row);
        true
    }
}

// Adapted from bboxy450-singularity crates/bbt-mux/src/phone_door.rs seat_message.
// https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
async fn summary(
    client: &LogicClient,
    request: &Value,
    swarm: Option<Ulid>,
) -> Result<Value, String> {
    let after = cursor::<(u8, Ulid)>(request, swarm)?;
    let origin = crate::mcp::Origin {
        door: crate::mcp::Door::Ctl,
        issued_by: Some("wormhole".into()),
    };
    let Ok(GuiReply::Swarms { records, .. }) = client
        .gui_swarm(GuiAction::SwarmList { id: Ulid::new() }, origin)
        .await
    else {
        return Err("swarm list unavailable".into());
    };
    let groups: BTreeMap<_, _> = records
        .into_iter()
        .filter(|s| !s.archived && swarm.is_none_or(|id| id == s.id))
        .map(|s| (s.id, s))
        .collect();
    let mut seats = client.gui_seats().await.map_err(|e| e.to_string())?;
    seats.retain(|s| {
        s.record.lifecycle == Lifecycle::Open && swarm.is_none_or(|id| id == s.record.swarm)
    });
    seats.sort_unstable_by_key(|s| s.record.id);
    let mut page = Page::default();
    let mut listed = Vec::new();
    let mut rows = Vec::new();
    let mut next = Value::Null;
    for seat in seats {
        let r = seat.record;
        let key = (0u8, r.id);
        if after.is_some_and(|a| key <= a) {
            continue;
        }
        let name = groups
            .get(&r.swarm)
            .and_then(|s| s.name.as_ref().or(s.workdir.as_ref()));
        let tasks: Vec<_> = seat
            .attention
            .as_ref()
            .and_then(|v| v["tasks"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|t| t["title"].as_str().filter(|s| !s.is_empty()))
            .collect();
        let row = json!({"id":r.id,"generation":r.generation,"name":r.name,
            "swarm":r.swarm,"swarm_name":name.map(String::as_str).unwrap_or_default(),
            "role":r.role.name,"harness":r.harness_kind,"rich":seat.rich_socket.is_some(),
            "activity":json!(seat.state)["activity"],"title":seat.state.title,
            "detail":seat.state.detail,"stale":seat.state.stale,"tasks":tasks});
        if !page.push(&mut rows, row, token(swarm, key)) {
            next = page.last.clone();
            break;
        }
    }
    if next.is_null() {
        for (id, s) in groups {
            let key = (1u8, id);
            if after.is_some_and(|a| key <= a) {
                continue;
            }
            if !page.push(
                &mut listed,
                json!({"id":id,"name":s.name,"cwd":s.workdir}),
                token(swarm, key),
            ) {
                next = page.last.clone();
                break;
            }
        }
    }
    Ok(json!({"epoch":*EPOCH,"cursor":page.last,"next":next,"seats":rows,"swarms":listed}))
}

async fn questions(
    client: &LogicClient,
    request: &Value,
    swarm: Option<Ulid>,
) -> Result<Value, String> {
    let mut after = cursor::<QuestionCursor>(request, swarm)?;
    let mut page = Page::default();
    let mut rows = Vec::new();
    loop {
        let (items, next) = client
            .gui_questions(after)
            .await
            .map_err(|e| e.to_string())?;
        for q in items {
            if swarm.is_some_and(|id| id != q.swarm) {
                continue;
            }
            if !page.push(&mut rows, json!(q), token(swarm, q.cursor())) {
                return Ok(json!({"questions":rows,"next":page.last}));
            }
        }
        match next {
            None => return Ok(json!({"questions":rows,"next":null})),
            Some(c) if Some(c) > after => after = Some(c),
            _ => return Err("question cursor gap".into()),
        }
    }
}

fn screen(
    request: &Value,
    swarm: Option<Ulid>,
    screen: bbt_proto::gui::SeatScreen,
) -> Result<Value, String> {
    let key = (screen.seat, screen.generation, screen.sequence);
    if let Some((seat, generation, seq)) = cursor::<(Ulid, u64, u64)>(request, swarm)? {
        if (seat, generation) != (key.0, key.1) || seq > key.2 {
            return Err("screen cursor gap".into());
        }
        if seq == key.2 {
            return Ok(
                json!({"seat":seat,"generation":generation,"cursor":token(swarm,key),"reset":false,"lines":[]}),
            );
        }
    }
    // Capture sequence includes non-output records. Never splice across a gap.
    let mut lines = Vec::new();
    let mut bytes = 0;
    let count = screen.rows.len();
    for line in screen.rows.into_iter().rev().take(ROWS) {
        bytes += json!(line).to_string().len() + 1;
        if bytes > BODY {
            break;
        }
        lines.push(line);
    }
    lines.reverse();
    Ok(
        json!({"seat":key.0,"generation":key.1,"cursor":token(swarm,key),"reset":true,
        "abbreviated":lines.len()!=count,"lines":lines}),
    )
}

// gui_answer can submit again while its first waiter is pending. Reserve before
// awaiting it. A cancelled waiter leaves unknown evidence, never a resend.
#[derive(PartialEq, Clone)]
struct Target {
    principal: String,
    phone: bool,
    swarm: Ulid,
    seat: Ulid,
    generation: u64,
    item: Ulid,
}

struct Receipt {
    target: Target,
    reply: Value,
    result: Value,
}

impl Receipt {
    fn lookup(
        &self,
        request: &Value,
        principal: &str,
        phone: bool,
        swarm: Option<Ulid>,
    ) -> Result<(Target, Value), String> {
        let t = &self.target;
        if t.principal != principal
            || t.phone != phone
            || swarm.is_some_and(|id| id != t.swarm)
            || request.get("seat").is_some() && id(request, "seat")? != t.seat
            || request.get("item").is_some() && id(request, "item")? != t.item
            || request.get("generation").is_some()
                && request["generation"].as_u64() != Some(t.generation)
            || request
                .get("reply")
                .is_some_and(|reply| reply != &self.reply)
        {
            return Err("answer operation conflict".into());
        }
        Ok((t.clone(), self.result.clone()))
    }
}

static ANSWERS: Mutex<BTreeMap<Ulid, Receipt>> = Mutex::new(BTreeMap::new());

fn reserve(
    book: &mut BTreeMap<Ulid, Receipt>,
    op: Ulid,
    target: Target,
    reply: &Value,
) -> Result<Option<Value>, String> {
    if let Some(old) = book.get(&op) {
        if old.target != target || old.reply != *reply {
            return Err("answer operation conflict".into());
        }
        return Ok(Some(old.result.clone()));
    }
    if book.len() >= 1024 {
        // Keep a moving ULID floor so eviction cannot authorize a replay.
        if op < *book.first_key_value().unwrap().0 {
            return Err("answer operation expired".into());
        }
        book.pop_first();
    }
    book.insert(
        op,
        Receipt {
            target,
            reply: reply.clone(),
            result: json!({"status":"unknown"}),
        },
    );
    Ok(None)
}

async fn check(
    client: &LogicClient,
    swarm: Option<Ulid>,
    seat: Ulid,
    generation: u64,
) -> Result<Ulid, String> {
    let record = client.record(seat).await.map_err(|_| "seat unavailable")?;
    if record.lifecycle != Lifecycle::Open
        || record.generation != generation
        || swarm.is_some_and(|id| id != record.swarm)
    {
        return Err("seat unavailable".into());
    }
    Ok(record.swarm)
}

pub(super) async fn dispatch(
    client: &LogicClient,
    principal: &str,
    request: &Value,
    phone: bool,
) -> Result<Value, String> {
    let swarm = scope(request, phone)?;
    match request["method"].as_str() {
        Some("summary") => summary(client, request, swarm).await,
        Some("questions") => questions(client, request, swarm).await,
        Some("follow") => {
            let seat = id(request, "seat")?;
            let generation = request["generation"].as_u64().ok_or("missing generation")?;
            let actual = check(client, swarm, seat, generation).await?;
            let view = client
                .gui_screen(seat, false)
                .await
                .map_err(|_| "screen unavailable")?;
            if view.seat != seat || view.generation != generation {
                return Err("stale screen".into());
            }
            check(client, Some(actual), seat, generation).await?;
            screen(request, swarm, view)
        }
        Some("answer") => {
            let seat = id(request, "seat")?;
            let generation = request["generation"].as_u64().ok_or("missing generation")?;
            let item = id(request, "item")?;
            let op = id(request, "op_id")?;
            let reply = request.get("reply").ok_or("missing reply")?;
            let actual = check(client, swarm, seat, generation).await?;
            let target = Target {
                principal: principal.into(),
                phone,
                swarm: actual,
                seat,
                generation,
                item,
            };
            let cached = reserve(&mut ANSWERS.lock().unwrap(), op, target, reply)?;
            let result = if let Some(result) = cached {
                result
            } else {
                let by = QuestionClient {
                    name: principal.into(),
                    key: principal.into(),
                };
                let answer = AnswerRequest {
                    seat,
                    generation,
                    item,
                    op,
                    reply: reply.clone(),
                    by,
                };
                let result = match client.gui_answer(answer).await {
                    Ok(value) => json!(value),
                    Err(_) => json!({"status":"unknown"}),
                };
                if let Some(receipt) = ANSWERS.lock().unwrap().get_mut(&op) {
                    receipt.result = result.clone();
                }
                result
            };
            Ok(json!({"op_id":op,"result":result}))
        }
        Some("answer_status" | "status") => {
            let op = id(request, "op_id")?;
            let (target, result) = {
                let book = ANSWERS.lock().unwrap();
                let Some(receipt) = book.get(&op) else {
                    return Ok(json!({"op_id":op,"result":{"status":"unknown"}}));
                };
                receipt.lookup(request, principal, phone, swarm)?
            };
            check(client, Some(target.swarm), target.seat, target.generation).await?;
            Ok(json!({"op_id":op,"result":result}))
        }
        _ => Err("unsupported projection".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_and_cursor_require_the_same_swarm() {
        let swarm = Ulid::new();
        assert!(scope(&json!({}), true).is_err());
        assert!(scope(&json!({"swarm":null}), false).is_err());
        let request = json!({"swarm":swarm,"cursor":token(Some(swarm),42)});
        assert_eq!(scope(&request, true).unwrap(), Some(swarm));
        assert_eq!(cursor::<u64>(&request, Some(swarm)).unwrap(), Some(42));
        assert!(cursor::<u64>(&request, Some(Ulid::new())).is_err());
        assert!(cursor::<u64>(&request, None).is_err());
    }

    #[test]
    fn encoded_pages_keep_the_last_accepted_cursor() {
        let mut page = Page::default();
        let mut rows = Vec::new();
        let id = Ulid::new();
        assert!(page.push(
            &mut rows,
            json!({"id":id,"name":"x".repeat(BODY)}),
            json!(0)
        ));
        assert_eq!(rows[0], json!({"id":id,"abbreviated":true}));
        let escaped = json!({"name":"\n".repeat(BODY/3)});
        assert!(page.push(&mut rows, escaped.clone(), json!(1)));
        assert!(!page.push(&mut rows, escaped, json!(2)));
        assert_eq!(page.last, json!(1));
        assert!(json!(rows).to_string().len() < 48 * 1024);
        for i in 2..=ROWS {
            assert_eq!(page.push(&mut rows, json!({}), json!(i)), i < ROWS);
        }
    }

    #[test]
    fn follow_resets_from_output_and_rejects_future_cursors() {
        let seat = Ulid::new();
        let view = bbt_proto::gui::SeatScreen {
            seat,
            generation: 2,
            sequence: 8,
            rows: vec!["current".into()],
            cursor: (0, 0),
            modes: 0,
            title: String::new(),
            cols: 80,
            cursor_style: Value::Null,
            cells: None,
        };
        let frame = screen(&json!({}), None, view.clone()).unwrap();
        assert_eq!(frame["lines"], json!(["current"]));
        assert_eq!(screen(&frame, None, view.clone()).unwrap()["reset"], false);
        for key in [(seat, 2, 9), (seat, 1, 8), (Ulid::new(), 2, 8)] {
            assert!(screen(&json!({"cursor":token(None,key)}), None, view.clone()).is_err());
        }
    }

    #[test]
    fn evicted_operations_cannot_forward_again() {
        let mut book = BTreeMap::new();
        let target = Target {
            principal: "alice".into(),
            phone: false,
            swarm: Ulid::new(),
            seat: Ulid::new(),
            generation: 1,
            item: Ulid::new(),
        };
        for i in 1..=1025u128 {
            assert!(
                reserve(&mut book, Ulid::from(i), target.clone(), &json!("deny"))
                    .unwrap()
                    .is_none()
            );
        }
        assert_eq!(book.len(), 1024);
        assert!(reserve(&mut book, Ulid::from(1u128), target, &json!("deny")).is_err());
    }

    #[test]
    fn only_the_first_matching_answer_forwards() {
        let mut book = BTreeMap::new();
        let op = Ulid::new();
        let mut t = Target {
            principal: "alice".into(),
            phone: true,
            swarm: Ulid::new(),
            seat: Ulid::new(),
            generation: 1,
            item: Ulid::new(),
        };
        let reply = json!("deny");
        assert!(reserve(&mut book, op, t.clone(), &reply).unwrap().is_none());
        assert_eq!(
            reserve(&mut book, op, t.clone(), &reply).unwrap(),
            Some(json!({"status":"unknown"}))
        );
        book.get_mut(&op).unwrap().result = json!({"status":"applied"});
        let receipt = &book[&op];
        let mut status = json!({"method":"answer_status","op_id":op,"swarm":t.swarm});
        let lookup = |request: &Value| receipt.lookup(request, "alice", true, Some(t.swarm));
        assert_eq!(lookup(&status).unwrap().1, json!({"status":"applied"}));
        assert!(receipt.lookup(&status, "bob", true, Some(t.swarm)).is_err());
        assert!(
            receipt
                .lookup(&status, "alice", false, Some(t.swarm))
                .is_err()
        );
        assert!(
            receipt
                .lookup(&status, "alice", true, Some(Ulid::new()))
                .is_err()
        );
        status["reply"] = reply.clone();
        assert!(lookup(&status).is_ok());
        status["reply"] = json!("allow");
        assert!(lookup(&status).is_err());
        status["reply"] = Value::Null;
        assert!(lookup(&status).is_err());
        assert_eq!(
            reserve(&mut book, op, t.clone(), &reply).unwrap(),
            Some(json!({"status":"applied"}))
        );
        assert!(reserve(&mut book, op, t.clone(), &json!("allow")).is_err());
        t.principal = "bob".into();
        assert!(reserve(&mut book, op, t, &reply).is_err());
    }
}
