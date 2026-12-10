// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

//! Single-owner cartridge operations. Values stand for exact state byte strings
//! of two widths. Ports can retain a pending inbox/outbox entry across a swap.
use super::{action, all, eq, model, safe};
use bboxy450_tlc::{
    Expr::{Bool, Int, Var},
    Model,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    FreshMatching,
    LoseFailedQueue,
    WrongRewind,
}

fn cart(fault: Fault) -> Model {
    const CODE: usize = 0;
    const WORLD: usize = 1;
    const QUEUE: usize = 2;
    const NEWEST: usize = 3;
    const OLDEST: usize = 4;
    const WRONG: usize = 5;

    let name = match fault {
        Fault::None => "WasmCartridge",
        Fault::FreshMatching => "WasmMatchingSwap",
        Fault::LoseFailedQueue => "WasmFailedSwap",
        Fault::WrongRewind => "WasmRewind",
    };
    let mut m = model(
        name,
        fault != Fault::None,
        &[
            ("cartridge", 3, 0), // 0 and 1 share a size and tag; 2 is wider; 3 has another tag
            ("world", 2, 0),
            ("queued", 3, 0), // one bit each for a pending input and output
            ("newest", 6, 0), // zero is empty; small worlds are 1..=3, wide 4..=6
            ("oldest", 6, 0),
            ("wrong", 1, 0),
        ],
    );

    action(
        &mut m,
        "Tick",
        Bool(true),
        &[(WORLD, eq(WORLD, 2).ite(Int(0), Var(WORLD).plus(Int(1))))],
    );
    for queued in 0..=3 {
        action(
            &mut m,
            &format!("Queue{queued}"),
            Bool(true),
            &[(QUEUE, Int(queued))],
        );
    }
    for (target, label) in ["A", "B", "Wide", "Retagged"].into_iter().enumerate() {
        let target = target as i64;
        let matches_layout = if target < 2 {
            Var(CODE).lt(Int(2))
        } else {
            eq(CODE, target)
        };
        let expected = matches_layout.ite(Var(WORLD), Int(0));
        let actual = if fault == Fault::FreshMatching {
            Int(0)
        } else {
            expected.clone()
        };
        action(
            &mut m,
            &format!("Swap{label}"),
            Bool(true),
            &[
                (CODE, Int(target)),
                (WORLD, actual.clone()),
                (WRONG, actual.eq(expected).ite(Var(WRONG), Int(1))),
            ],
        );
    }
    let retained = if fault == Fault::LoseFailedQueue {
        Int(0)
    } else {
        Var(QUEUE)
    };
    for stage in ["Load", "Init"] {
        action(
            &mut m,
            &format!("Refuse{stage}"),
            Bool(true),
            &[
                (QUEUE, retained.clone()),
                (
                    WRONG,
                    retained.clone().eq(Var(QUEUE)).ite(Var(WRONG), Int(1)),
                ),
            ],
        );
    }
    let wide = eq(CODE, 2);
    let base = wide.clone().ite(Int(4), Int(1));
    action(
        &mut m,
        "Save",
        Bool(true),
        &[
            (NEWEST, base.clone().plus(Var(WORLD))),
            (OLDEST, Var(NEWEST)),
        ],
    );
    let same_width = wide.eq(Int(3).lt(Var(NEWEST)));
    // Rewind::back pops an item even if set_state then refuses the wrong size.
    // Byte sets are compared by their entire abstract value. Tags affect swap,
    // while set_state only checks the bytes' length.
    let expected = same_width.ite(Var(NEWEST).minus(base), Var(WORLD));
    let actual = if fault == Fault::WrongRewind {
        Var(WORLD)
    } else {
        expected.clone()
    };
    action(
        &mut m,
        "Back",
        Int(0).lt(Var(NEWEST)),
        &[
            (WORLD, actual.clone()),
            (NEWEST, Var(OLDEST)),
            (OLDEST, Int(0)),
            (WRONG, actual.eq(expected).ite(Var(WRONG), Int(1))),
        ],
    );
    safe(
        &mut m,
        "SwapAndRewindPreserveTheSpecifiedWorldAndQueues",
        all([eq(WRONG, 0), eq(NEWEST, 0).negate().or(eq(OLDEST, 0))]),
    );
    m
}

pub fn cases() -> Vec<(Model, &'static str)> {
    Vec::from([
        (cart(Fault::None), "pass"),
        (cart(Fault::FreshMatching), "safety"),
        (cart(Fault::LoseFailedQueue), "safety"),
        (cart(Fault::WrongRewind), "safety"),
    ])
}
