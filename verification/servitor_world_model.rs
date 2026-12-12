// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

//! A servitor's world has one writer. Home moves it A -> B -> A -> B, one generation up
//! each time, and never stops the body it leaves: every old body keeps computing and its
//! worlds, and a duplicate of an old load, may arrive at any later moment.
use super::{action, all, eq, implies, model, safe};
use bboxy450_tlc::{
    Expr::{Int, Var},
    Model, Response,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    /// The replica takes a world without comparing its generation.
    StaleWorld,
    /// A body takes a load that is not newer than what it has run.
    StaleLoad,
}

fn world(fault: Fault) -> Model {
    const HOME: usize = 0;
    const A: usize = 1;
    const B: usize = 2;
    const SHOWN: usize = 3;
    const WENT_BACK: usize = 4;

    let name = match fault {
        Fault::None => "ServitorWorld",
        Fault::StaleWorld => "ServitorStaleWorld",
        Fault::StaleLoad => "ServitorStaleLoad",
    };
    let mut m = model(
        name,
        fault != Fault::None,
        &[
            ("home_generation", 4, 1),
            ("body_a_generation", 4, 1), // zero is no servitor
            ("body_b_generation", 4, 0),
            ("shown_generation", 4, 0), // zero is no world yet
            ("body_went_back", 1, 0),
        ],
    );

    // Home loads the next generation on the other body and starts a fresh replica for it.
    for (from, body, label) in [
        (1, B, "MoveToB"),
        (2, A, "MoveBackToA"),
        (3, B, "MoveToBAgain"),
    ] {
        action(
            &mut m,
            label,
            eq(HOME, from),
            &[
                (HOME, Int(from + 1)),
                (body, Int(from + 1)),
                (SHOWN, Int(0)),
            ],
        );
    }
    // Any running body may deliver a world at any time, tagged with the generation it runs.
    for (body, label) in [(A, "WorldFromA"), (B, "WorldFromB")] {
        let running = Int(0).lt(Var(body));
        let admitted = if fault == Fault::StaleWorld {
            running
        } else {
            all([running, Var(body).eq(Var(HOME))])
        };
        action(&mut m, label, admitted, &[(SHOWN, Var(body))]);
    }
    // The load of generation 2, already issued to B, arrives again late.
    let issued = Int(1).lt(Var(HOME));
    let newer = Var(B).lt(Int(2));
    let taken = if fault == Fault::StaleLoad {
        issued
    } else {
        all([issued, newer])
    };
    action(
        &mut m,
        "LateLoadOfTwoOnB",
        taken,
        &[
            (B, Int(2)),
            (WENT_BACK, Int(2).lt(Var(B)).ite(Int(1), Var(WENT_BACK))),
        ],
    );
    safe(
        &mut m,
        "HomeShowsOnlyItsGenerationAndNoBodyGoesBack",
        all([eq(WENT_BACK, 0), eq(SHOWN, 0).or(Var(SHOWN).eq(Var(HOME)))]),
    );
    m
}

/// One helper, one outstanding request, two successive acknowledged worlds.
/// Startup, frame replies, close and the watchdog are independently scheduled.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StageFault {
    None,
    Rewind,
    Orphan,
}

fn stage(fault: StageFault) -> Model {
    const PHASE: usize = 0;
    const CLOSED: usize = 1;
    const SHOWN: usize = 2;
    const KEPT: usize = 3;
    const START: i64 = 0;
    const READY: i64 = 1;
    const STEP: i64 = 2;
    const REAP: i64 = 3;
    const LOCAL: i64 = 4;
    const END: i64 = 5;

    let name = match fault {
        StageFault::None => "ServitorStage",
        StageFault::Rewind => "ServitorStageRewind",
        StageFault::Orphan => "ServitorStageOrphan",
    };
    let mut m = model(
        name,
        fault != StageFault::None,
        &[
            ("phase", END, START),
            ("closed", 1, 0),
            ("shown", 2, 0),
            ("kept", 2, 0),
        ],
    );
    let open = |phase| all([eq(PHASE, phase), eq(CLOSED, 0)]);
    action(&mut m, "Hello", open(START), &[(PHASE, Int(READY))]);
    action(&mut m, "Request", open(READY), &[(PHASE, Int(STEP))]);
    // The first answer accepts the cart. A rejected swap can still show the
    // old cart's next frame. The checkpoint must advance in either case.
    for (from, label) in [(0, "Accepted"), (1, "OldCartAfterRejectedSwap")] {
        let kept = if fault == StageFault::Rewind && from == 1 {
            1
        } else {
            from + 1
        };
        action(
            &mut m,
            label,
            all([open(STEP), eq(SHOWN, from)]),
            &[
                (PHASE, Int(READY)),
                (SHOWN, Int(from + 1)),
                (KEPT, Int(kept)),
            ],
        );
    }
    action(&mut m, "Close", eq(CLOSED, 0), &[(CLOSED, Int(1))]);
    let wait = eq(PHASE, START).or(eq(PHASE, STEP));
    let timeout = m.actions.len();
    action(
        &mut m,
        "TimeoutOrFailure",
        all([wait.clone(), eq(CLOSED, 0)]),
        &[(PHASE, Int(REAP))],
    );
    let cancel = m.actions.len();
    let child = Var(PHASE).lt(Int(REAP));
    let cancellable = if fault == StageFault::Orphan {
        eq(PHASE, READY)
    } else {
        child
    };
    action(
        &mut m,
        "Cancel",
        all([eq(CLOSED, 1), cancellable]),
        &[(PHASE, Int(REAP))],
    );
    let join = m.actions.len();
    action(
        &mut m,
        "Reap",
        eq(PHASE, REAP),
        &[(PHASE, eq(CLOSED, 1).ite(Int(END), Int(LOCAL)))],
    );
    let finish = m.actions.len();
    action(
        &mut m,
        "FinishLocal",
        all([eq(PHASE, LOCAL), eq(CLOSED, 1)]),
        &[(PHASE, Int(END))],
    );
    safe(
        &mut m,
        "ResumeLastShownWorld",
        implies(eq(PHASE, LOCAL), Var(KEPT).eq(Var(SHOWN))),
    );
    m.responses.push(Response {
        name: "CloseEventuallyReaps".into(),
        request: eq(CLOSED, 1),
        response: eq(PHASE, END),
    });
    m.responses.push(Response {
        name: "OutstandingCallSettles".into(),
        request: wait,
        response: eq(PHASE, READY).or(eq(PHASE, LOCAL)).or(eq(PHASE, END)),
    });
    for index in [timeout, cancel, join, finish] {
        m.weak_fair.push(vec![index]);
    }
    m
}

pub fn cases() -> Vec<(Model, &'static str)> {
    Vec::from([
        (stage(StageFault::None), "pass"),
        (stage(StageFault::Rewind), "safety"),
        (stage(StageFault::Orphan), "liveness"),
        (world(Fault::None), "pass"),
        (world(Fault::StaleWorld), "safety"),
        (world(Fault::StaleLoad), "safety"),
    ])
}
