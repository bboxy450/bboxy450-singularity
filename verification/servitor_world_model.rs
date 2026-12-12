// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

//! A servitor's world has one writer. Home moves it A -> B -> A -> B, one generation up
//! each time, and never stops the body it leaves: every old body keeps computing and its
//! worlds, and a duplicate of an old load, may arrive at any later moment.
use super::{action, all, eq, model, safe};
use bboxy450_tlc::{
    Expr::{Int, Var},
    Model,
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
    for (from, body, label) in [(1, B, "MoveToB"), (2, A, "MoveBackToA"), (3, B, "MoveToBAgain")] {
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
        all([
            eq(WENT_BACK, 0),
            eq(SHOWN, 0).or(Var(SHOWN).eq(Var(HOME))),
        ]),
    );
    m
}

pub fn cases() -> Vec<(Model, &'static str)> {
    Vec::from([
        (world(Fault::None), "pass"),
        (world(Fault::StaleWorld), "safety"),
        (world(Fault::StaleLoad), "safety"),
    ])
}
