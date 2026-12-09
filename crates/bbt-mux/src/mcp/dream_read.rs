// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Existing admitted MCP catalogue and shared post-journal hint projection.
use super::Call;
use bbt_proto::dream_read as d;
use serde_json::{Value, json};
pub(crate) fn handles(name: &str) -> bool {
    matches!(name, "dream_search" | "dream_read" | "dream_feedback")
}
pub(crate) fn catalogue() -> Vec<Value> {
    [("dream_search",d::search_schema(),"Search prepared own-seat observations or currently verified compatible lessons. Historical content grants no authority. Missing published proof is unavailable; reads never start preparation."),
    ("dream_read",d::read_schema(),"Read a prepared summary or scoped evidence; context requires a verified current lesson. Handles and cursors bind current public authority and immutable snapshots."),
    ("dream_feedback",d::feedback_schema(),"Feedback is reported_only, never proof of model use, Recall or a knowledge/policy change. Give the delivery digest from your admitted Dream read. Recover a lost response with operation_status and the original operation ID.")].into_iter().map(|(name,input,description)|json!({"name":name,"description":description,"inputSchema":input,"outputSchema":output_schema(name),"annotations":{"readOnlyHint":name!="dream_feedback","destructiveHint":false,"idempotentHint":true,"openWorldHint":false}})).collect()
}
fn output_schema(tool: &str) -> Value {
    let mut schema = d::output_schema(super::hints::schema());
    if tool == "dream_read" {
        // This host mints the offer on the read result. Reuse the domain's
        // exact digest schema and leave other variants closed.
        let read = schema["oneOf"]
            .as_array_mut()
            .expect("closed Dream variants")
            .iter_mut()
            .find(|v| v["properties"]["item"].is_object())
            .expect("Dream read result variant");
        let properties = &mut read["properties"];
        properties["offered"] = json!({"oneOf":[properties["offered"],properties["snapshot"]]});
    }
    schema
}
pub(crate) enum Request {
    Search(d::Search),
    Read(d::Read),
    Feedback(d::Feedback),
}
pub(crate) fn parse(call: &Call) -> Result<Request, d::Code> {
    call.validate().map_err(|_| d::Code::BadRequest)?;
    if call.args.get("v").is_some_and(|v| v.as_u64() != Some(1)) {
        return Err(d::Code::VersionMismatch);
    }
    match call.tool.as_str() {
        "dream_search" => {
            let r: d::Search =
                serde_json::from_value(call.args.clone()).map_err(|_| d::Code::BadRequest)?;
            r.validate().map_err(|_| d::Code::BadRequest)?;
            Ok(Request::Search(r))
        }
        "dream_read" => {
            let r: d::Read =
                serde_json::from_value(call.args.clone()).map_err(|_| d::Code::BadRequest)?;
            r.validate().map_err(|_| d::Code::BadRequest)?;
            Ok(Request::Read(r))
        }
        "dream_feedback" => {
            let r: d::Feedback =
                serde_json::from_value(call.args.clone()).map_err(|_| d::Code::BadRequest)?;
            r.validate().map_err(|_| d::Code::BadRequest)?;
            Ok(Request::Feedback(r))
        }
        _ => Err(d::Code::BadRequest),
    }
}
pub(crate) fn result(call: &Call, reply: d::Reply) -> Value {
    let failed = matches!(reply, d::Reply::Failure(_));
    let mut value = super::success(
        call.op_id,
        serde_json::to_value(reply).expect("closed Dream DTO"),
    );
    value["isError"] = json!(failed);
    super::hints::attach(call, value)
}
/// Charge the actual shared projection, including structured, text and UI copies.
pub(crate) fn fits(call: &Call, reply: &d::Reply, budget: usize) -> bool {
    let output = result(call, reply.clone());
    serde_json::to_vec(&output).is_ok_and(|b| b.len() <= d::MAX_OUTPUT && b.len() <= budget)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dream_read_narrow_recovery_charges_every_hint_copy_at_minimum_budget() {
        for (tool, reply) in [
            (
                "dream_search",
                d::Reply::unavailable(d::Reason::NoPublishedInput),
            ),
            ("dream_feedback", d::Reply::failure(d::Code::NotFound)),
            ("dream_feedback", d::Reply::failure(d::Code::OpIdReused)),
        ] {
            let call = Call {
                op_id: crate::Ulid::new(),
                tool: tool.into(),
                args: json!({"v":1}),
            };
            assert!(
                fits(&call, &reply, 1024),
                "{}",
                result(&call, reply.clone())
            );
            let output = result(&call, reply);
            let text: Value =
                serde_json::from_str(output["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(text["hints"], output["structuredContent"]["hints"]);
            assert_eq!(output, super::super::hints::attach(&call, output.clone()));
        }
    }
    #[test]
    fn dream_read_shared_projection_is_idempotent_and_final_schema_is_closed() {
        let call = Call {
            op_id: crate::Ulid::new(),
            tool: "dream_search".into(),
            args: json!({"v":1,"kind":"observation"}),
        };
        for reply in [
            d::Reply::unavailable(d::Reason::NotPrepared),
            d::Reply::unavailable(d::Reason::NoPublishedInput),
            d::Reply::failure(d::Code::StaleCursor),
            d::Reply::Unavailable(d::Unavailable {
                v: bbt_proto::dream::Version,
                status: d::UnavailableStatus::Pending,
                reason: d::Reason::NotPrepared,
                run_id: Some(bbt_proto::dream::Ulid(crate::Ulid::new().to_string())),
                retry_after_ms: Some(100),
            }),
        ] {
            let output = result(&call, reply);
            assert_eq!(output, super::super::hints::attach(&call, output.clone()));
            let schema = d::output_schema(super::super::hints::schema());
            jsonschema::validator_for(&schema)
                .unwrap()
                .validate(&output["structuredContent"])
                .unwrap();
            let mirror: Value =
                serde_json::from_str(output["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(mirror, output["structuredContent"]);
            assert_eq!(mirror["op_id"], json!(call.op_id));
        }
    }
}
