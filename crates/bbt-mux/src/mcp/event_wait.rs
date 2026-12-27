// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! A bounded, read-only cursor over verified event headers. No consumer or new queue.
use super::{Call, error, success};
use crate::{bus::BusHandle, logic::LogicClient, store::Result};
use serde::Deserialize;
use serde_json::{Value, json};
use ulid::Ulid;

pub(crate) fn catalogue() -> Value {
    json!({
        "name":"event_wait",
        "description":"Read verified event headers. Omit after to get the current cursor, then pass after=cursor on the same topic. Loop inside one Python run until events arrive and return for a completion wake. Topics: task/*/status in your swarm, doc/<id>/* in your KB, seat/<your-id>/state, ext/<plugin>/<kind> from a plugin publishing ext/<your-swarm>/<kind>. No payloads. Save cursor after handling. Use after=0 to replay retained history.",
        "inputSchema":{"type":"object","additionalProperties":false,"required":["topic"],
            "properties":{"topic":{"type":"string","maxLength":200},"after":{"type":"integer","minimum":0},
                "wait_ms":{"type":"integer","minimum":0,"maximum":4000}}},
        "outputSchema":{"type":"object","additionalProperties":true},
        "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    topic: String,
    after: Option<u64>,
    wait_ms: Option<u64>,
}

fn route(context: &Value, topic: &str) -> Option<(String, String)> {
    if context["role"]["class"] != "oracle" || topic.len() > 200 {
        return None;
    }
    let swarm = context["swarm_id"].as_str()?.parse::<Ulid>().ok()?;
    let binding = &context["knowledge_binding"];
    if binding["swarm"] != context["swarm_id"] || binding["root_id"].as_str()?.is_empty() {
        return None;
    }
    crate::bus::validate_subject(topic, true).ok()?;
    let parts: Vec<_> = topic.split('/').collect();
    match parts.as_slice() {
        ["task", id, "status"] if *id == "*" || id.parse::<Ulid>().is_ok() => {
            Some((format!("swarm-{swarm}"), topic.into()))
        }
        ["doc", id, kind] if (*id == "*" || id.parse::<Ulid>().is_ok()) && *kind != ">" => {
            Some(("index".into(), topic.into()))
        }
        ["seat", id, "state"] if context["seat_id"] == *id => {
            Some((format!("seat-{id}"), topic.into()))
        }
        ["ext", plugin, kind] if !matches!(*plugin, "*" | ">") && *kind != ">" => Some((
            "account".into(),
            format!("plugin/{plugin}/ext/{swarm}/{kind}"),
        )),
        _ => None,
    }
}

async fn read(
    bus: &BusHandle,
    ctx: &Value,
    req: Read,
    stream: String,
    pattern: String,
) -> Result<Value> {
    let Some(after) = req.after else {
        return Ok(json!({"topic":req.topic,"cursor":bus.read_head(stream).await?,"events":[]}));
    };
    let (rows, next, cursor) = bus
        .read_page_wait(
            &stream,
            vec![pattern],
            after,
            128,
            Some(req.wait_ms.unwrap_or(4000)),
        )
        .await?;
    let mut events = Vec::new();
    for row in rows {
        let e = row.event;
        if stream == "index"
            && e.payload["knowledge_root_id"] != ctx["knowledge_binding"]["root_id"]
        {
            continue;
        }
        let topic = if stream == "account" {
            let plugin = req.topic.split('/').nth(1).unwrap();
            if e.source != format!("plugin:{plugin}") {
                continue;
            }
            format!("ext/{plugin}/{}", e.subject.rsplit('/').next().unwrap())
        } else {
            e.subject
        };
        events.push(json!({"seq":row.seq,"id":e.id,"ts":e.ts,"topic":topic}));
    }
    Ok(json!({"topic":req.topic,"cursor":cursor,"more":next.is_some(),"events":events}))
}

pub(crate) async fn execute(
    client: &LogicClient,
    bus: &BusHandle,
    id: Ulid,
    generation: u64,
    context: Value,
    call: Call,
) -> Result<Value> {
    call.validate()?;
    let op = call.op_id;
    let req = match super::tools::parse::<Read>(&call.args) {
        Ok(r) if r.wait_ms.unwrap_or(0) <= 4000 => r,
        _ => {
            return Ok(error(
                op,
                "invalid_arguments",
                "expected topic, optional after and wait_ms up to 4000",
            ));
        }
    };
    let Some((stream, pattern)) = route(&context, &req.topic) else {
        return Ok(error(
            op,
            "forbidden",
            "topic unavailable in this seat scope",
        ));
    };
    let page = read(bus, &context, req, stream, pattern).await?;
    let fresh = client
        .control_call(
            id,
            generation,
            Call {
                op_id: Ulid::new(),
                tool: "python_execution_context".into(),
                args: json!({}),
            },
        )
        .await?;
    if !super::python_context_matches(&context, &fresh["structuredContent"]["context"]) {
        return Ok(error(
            op,
            "execution_context_changed",
            "discarded page after seat or grant change",
        ));
    }
    Ok(success(op, page))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bus::Broker, store::events::Draft};
    use ed25519_dalek::SigningKey;

    fn context() -> Value {
        json!({"guard_version":1,"role":{"class":"oracle"},"seat_id":Ulid(2),"swarm_id":Ulid(1),
            "knowledge_binding":{"swarm":Ulid(1),"root_id":"here","revision":1}})
    }

    #[test]
    fn reactive_scope_and_generation() {
        let ctx = context();
        for denied in [
            ">",
            "inbox/*/*",
            "task/*/>",
            "seat/*/state",
            "seat/*/output",
            "ext/*/build",
            "doc/*/a/b",
        ] {
            assert!(route(&ctx, denied).is_none());
        }
        assert!(route(&ctx, &format!("seat/{}/state", Ulid(2))).is_some());
        assert!(route(&ctx, &format!("seat/{}/state", Ulid(3))).is_none());
        let mut changed = ctx.clone();
        changed["role"]["class"] = json!("worker");
        assert!(route(&changed, "task/*/status").is_none());
        changed = ctx.clone();
        changed["knowledge_binding"]["revision"] = json!(3);
        assert!(!super::super::python_context_matches(&ctx, &changed));
    }

    async fn page(bus: &BusHandle, topic: &str, after: Option<u64>, wait: u64) -> Value {
        let ctx = context();
        let (stream, pattern) = route(&ctx, topic).unwrap();
        read(
            bus,
            &ctx,
            Read {
                topic: topic.into(),
                after,
                wait_ms: Some(wait),
            },
            stream,
            pattern,
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn reactive_bus_wait_replays_and_filters_without_exposing_payloads() {
        let dir = tempfile::tempdir().unwrap();
        let broker = Broker::open(dir.path(), SigningKey::from_bytes(&[67; 32])).unwrap();
        let bus = BusHandle::start(&tokio::runtime::Handle::current(), broker, 8).unwrap();
        let topic = "task/*/status";
        let head = page(&bus, topic, None, 0).await;
        let cursor = head["cursor"].as_u64().unwrap();
        let stream = format!("swarm-{}", Ulid(1));
        let record = Draft::new(
            format!("task/{}/status", Ulid(3)),
            "test",
            json!({"hidden":true}),
        );
        let (seen, sent) = tokio::join!(page(&bus, topic, Some(cursor), 3000), async {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            bus.publish(stream, record).await.unwrap()
        });
        assert_eq!(seen["events"][0]["id"], json!(sent.event.id));
        assert!(!seen.to_string().contains("hidden"));
        assert_eq!(page(&bus, topic, Some(cursor), 0).await, seen);
        assert_eq!(
            page(&bus, topic, Some(sent.seq), 1).await["events"],
            json!([])
        );
        for root in ["elsewhere", "here"] {
            bus.publish(
                "index",
                Draft::new(
                    format!("doc/{}/written", Ulid(5)),
                    "index",
                    json!({"knowledge_root_id":root}),
                ),
            )
            .await
            .unwrap();
        }
        assert_eq!(
            page(&bus, "doc/*/*", Some(0), 0).await["events"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        for (swarm, source) in [(2, "plugin:ci"), (1, "plugin:other"), (1, "plugin:ci")] {
            bus.publish(
                "account",
                Draft::new(
                    format!("plugin/ci/ext/{}/done", Ulid(swarm)),
                    source,
                    json!({}),
                ),
            )
            .await
            .unwrap();
        }
        let ext = page(&bus, "ext/ci/*", Some(0), 0).await;
        assert_eq!(ext["events"].as_array().unwrap().len(), 1);
        assert_eq!(ext["events"][0]["topic"], "ext/ci/done");
        bus.shutdown().await.unwrap();
    }
}
