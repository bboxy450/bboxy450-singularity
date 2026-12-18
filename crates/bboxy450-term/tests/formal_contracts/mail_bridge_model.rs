// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! A single operation can supervise one loopback bridge. Seat identity includes its generation.
use super::{action, all, eq, model, safe};
use bboxy450_tlc::{Expr::Int, Model};

const PHASE: usize = 0;
const GENERATION: usize = 1;
const CHILDREN: usize = 2;
const FOREIGN_STOP: usize = 3;
const EMPTY: i64 = 0;
const STARTING: i64 = 1;
const RUNNING: i64 = 2;
const STOPPING: i64 = 3;
const DONE: i64 = 4;

pub(super) fn cases() -> Vec<(Model, &'static str)> {
    vec![
        (bridge(false, false), "pass"),
        (bridge(true, false), "safety"),
        (bridge(false, true), "safety"),
    ]
}

fn bridge(duplicate: bool, foreign_stop: bool) -> Model {
    let name = match (duplicate, foreign_stop) {
        (true, _) => "MailBridgeDuplicate",
        (_, true) => "MailBridgeForeignStop",
        _ => "MailBridge",
    };
    let mut m = model(
        name,
        duplicate || foreign_stop,
        &[
            ("phase", 5, EMPTY),
            ("generation", 3, 0),
            ("children", 3, 0),
            ("foreign_stop", 2, 0),
        ],
    );
    action(
        &mut m,
        "Reserve",
        eq(PHASE, EMPTY),
        &[(PHASE, Int(STARTING)), (CHILDREN, Int(1))],
    );
    action(
        &mut m,
        "RetryStart",
        eq(PHASE, STARTING),
        &[(CHILDREN, Int(if duplicate { 2 } else { 1 }))],
    );
    action(
        &mut m,
        "Ready",
        eq(PHASE, STARTING),
        &[(PHASE, Int(RUNNING))],
    );
    action(
        &mut m,
        "OwnerStop",
        all([eq(PHASE, RUNNING), eq(GENERATION, 0)]),
        &[(PHASE, Int(STOPPING))],
    );
    for (source, next) in [(0, 1), (1, 2)] {
        action(
            &mut m,
            &format!("Replace{source}"),
            eq(GENERATION, source),
            &[(GENERATION, Int(next))],
        );
    }
    action(
        &mut m,
        "ForeignStop",
        all([eq(PHASE, RUNNING), eq(GENERATION, 0).negate()]),
        if foreign_stop {
            &[(PHASE, Int(STOPPING)), (FOREIGN_STOP, Int(1))]
        } else {
            &[]
        },
    );
    for phase in [STARTING, RUNNING, STOPPING] {
        action(
            &mut m,
            &format!("Exit{phase}"),
            eq(PHASE, phase),
            &[(PHASE, Int(DONE)), (CHILDREN, Int(0))],
        );
    }
    safe(&mut m, "OneChild", eq(CHILDREN, 2).negate());
    safe(&mut m, "OnlyOwnerCanStop", eq(FOREIGN_STOP, 0));
    m
}
