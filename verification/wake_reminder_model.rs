// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! A wake's reminder (focus and live tasks) is true when the model reads it.
//!
//! Settle: a delegation writes its task and queues a wake at once; the task
//! index settles later, or never. The wake waits for the settled index at most
//! `DEADLINE` ticks (logic `REMINDER_SETTLE`), then goes out saying the tasks
//! were not read. The broken control is 0.3.7: deliver at once and read an
//! unsettled index as "no tasks".
//!
//! Admission: a completion wake waits in the harness actor's queue while a turn
//! runs and the turn changes the focus. The reminder is stamped when the actor
//! admits the wake (`Completion::admit`). The broken control stamps when the
//! wake is sent, as 0.3.7 did.
use super::{action, all, eq, implies, model, safe};
use bboxy450_tlc::{
    Expr::{Bool, Int, Var},
    Model, Response,
};

const DEADLINE: i64 = 3;

fn settle(broken: bool) -> Model {
    // seen: 0 not delivered, 1 the task, 2 "no tasks" (a lie), 3 tasks_error.
    let mut m = model(
        "WakeReminderSettle",
        broken,
        &[("settled", 1, 0), ("waited", DEADLINE, 0), ("seen", 3, 0)],
    );
    let (settled, waited, seen) = (0, 1, 2);
    action(&mut m, "Settle", eq(settled, 0), &[(settled, Int(1))]);
    let tick = m.actions.len();
    action(
        &mut m,
        "Tick",
        all([eq(seen, 0), eq(settled, 0), Var(waited).lt(Int(DEADLINE))]),
        &[(waited, Var(waited).plus(Int(1)))],
    );
    let ready = if broken {
        eq(seen, 0)
    } else {
        all([eq(seen, 0), eq(settled, 1).or(eq(waited, DEADLINE))])
    };
    let deliver = m.actions.len();
    action(
        &mut m,
        "Deliver",
        ready,
        &[(
            seen,
            eq(settled, 1).ite(Int(1), Int(if broken { 2 } else { 3 })),
        )],
    );
    m.weak_fair.extend([vec![tick], vec![deliver]]);
    safe(
        &mut m,
        "NeverClaimsNoTasksUnread",
        Var(seen).lt(Int(2)).or(eq(seen, 3)),
    );
    m.responses.push(Response {
        name: "EventuallyDelivered".into(),
        request: Bool(true),
        response: Int(0).lt(Var(seen)),
    });
    m
}

fn admission(broken: bool) -> Model {
    // focus 0..2 changes while the wake is queued behind a busy turn; stamped is
    // the focus the wake carries (+1, 0 = unstamped); admitted ends the queue.
    let mut m = model(
        "WakeReminderAdmission",
        broken,
        &[("focus", 2, 0), ("stamped", 3, 0), ("admitted", 1, 0), ("sent", 1, 0)],
    );
    let (focus, stamped, admitted, sent) = (0, 1, 2, 3);
    let send = m.actions.len();
    action(
        &mut m,
        "Send",
        eq(sent, 0),
        &[
            (sent, Int(1)),
            (stamped, if broken { Var(focus).plus(Int(1)) } else { Var(stamped) }),
        ],
    );
    action(
        &mut m,
        "TurnChangesFocus",
        eq(admitted, 0),
        &[(focus, eq(focus, 2).ite(Int(0), Var(focus).plus(Int(1))))],
    );
    let admit = m.actions.len();
    action(
        &mut m,
        "Admit",
        all([eq(sent, 1), eq(admitted, 0)]),
        &[
            (admitted, Int(1)),
            (stamped, if broken { Var(stamped) } else { Var(focus).plus(Int(1)) }),
        ],
    );
    m.weak_fair.extend([vec![send], vec![admit]]);
    safe(
        &mut m,
        "ReadsTheFocusAtAdmission",
        implies(
            eq(admitted, 1),
            Var(stamped)
                .le(Var(focus).plus(Int(1)))
                .and(Var(focus).plus(Int(1)).le(Var(stamped))),
        ),
    );
    m.responses.push(Response {
        name: "EventuallyAdmitted".into(),
        request: Bool(true),
        response: eq(admitted, 1),
    });
    m
}

pub fn cases() -> Vec<(Model, &'static str)> {
    vec![
        (settle(false), "pass"),
        (settle(true), "safety"),
        (admission(false), "pass"),
        (admission(true), "safety"),
    ]
}
