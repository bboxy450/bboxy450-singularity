// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md

//! A swarm's wallet allowance under concurrent spenders (`crates/bboxy450-wallet`).
//! Two spenders, one spend each, a budget of one spend. `out` counts transactions
//! that may have left the machine (broadcast accepted or outcome unknown); `charged`
//! is what the ledger has charged the allowance.
use super::{action, all, eq, model, safe};
use bboxy450_tlc::{
    Expr::{Int, Var},
    Model,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    /// Check the budget, release the lock, charge later.
    Unlocked,
    /// Refund a spend whose reply was lost.
    RefundUnknown,
    /// Broadcast again when the same operation is retried.
    Resend,
}

// Spender program counter.
const IDLE: i64 = 0;
const CHECKED: i64 = 1; // budget looked at, not yet charged (only the unlocked fault)
const CHARGED: i64 = 2; // ledger line written, transaction signed, not yet sent
const DONE: i64 = 3;

fn allowance(fault: Fault) -> Model {
    const BUDGET: i64 = 1;
    const CHARGED_V: usize = 0;
    const OUT: usize = 1;
    let pc = |p: usize| 2 + p;
    let name = match fault {
        Fault::None => "WalletAllowance",
        Fault::Unlocked => "WalletUnlockedCharge",
        Fault::RefundUnknown => "WalletRefundUnknown",
        Fault::Resend => "WalletReplayResend",
    };
    let mut m = model(
        name,
        fault != Fault::None,
        &[
            ("charged", 2, 0),
            ("out", 4, 0),
            ("p0", 3, IDLE),
            ("p1", 3, IDLE),
        ],
    );
    let fits = Var(CHARGED_V).plus(Int(1)).lt(Int(BUDGET + 1));
    for p in 0..2 {
        let me = pc(p);
        if fault == Fault::Unlocked {
            action(
                &mut m,
                &format!("Check{p}"),
                all([eq(me, IDLE), fits.clone()]),
                &[(me, Int(CHECKED))],
            );
            action(
                &mut m,
                &format!("Charge{p}"),
                eq(me, CHECKED),
                &[(CHARGED_V, Var(CHARGED_V).plus(Int(1))), (me, Int(CHARGED))],
            );
        } else {
            // One wallet lock: check and charge are one step.
            action(
                &mut m,
                &format!("Reserve{p}"),
                all([eq(me, IDLE), fits.clone()]),
                &[(CHARGED_V, Var(CHARGED_V).plus(Int(1))), (me, Int(CHARGED))],
            );
        }
        action(
            &mut m,
            &format!("Accepted{p}"),
            eq(me, CHARGED),
            &[(OUT, Var(OUT).plus(Int(1))), (me, Int(DONE))],
        );
        action(
            &mut m,
            &format!("Rejected{p}"),
            eq(me, CHARGED),
            &[(CHARGED_V, Var(CHARGED_V).minus(Int(1))), (me, Int(DONE))],
        );
        let lost_charge = if fault == Fault::RefundUnknown {
            Var(CHARGED_V).minus(Int(1))
        } else {
            Var(CHARGED_V)
        };
        action(
            &mut m,
            &format!("Lost{p}"),
            eq(me, CHARGED),
            &[
                (OUT, Var(OUT).plus(Int(1))),
                (CHARGED_V, lost_charge),
                (me, Int(DONE)),
            ],
        );
        // A crash after the charge: nothing left, the charge stays (over-count is allowed).
        action(
            &mut m,
            &format!("Crash{p}"),
            eq(me, CHARGED),
            &[(me, Int(DONE))],
        );
        if fault == Fault::Resend {
            action(
                &mut m,
                &format!("Retry{p}"),
                all([eq(me, DONE), Var(OUT).lt(Int(3))]),
                &[(OUT, Var(OUT).plus(Int(1)))],
            );
        }
    }
    safe(
        &mut m,
        "NothingLeavesUncharged",
        all([
            Var(OUT).lt(Var(CHARGED_V).plus(Int(1))),
            Var(CHARGED_V).lt(Int(BUDGET + 1)),
        ]),
    );
    m
}

pub fn cases() -> Vec<(Model, &'static str)> {
    Vec::from([
        (allowance(Fault::None), "pass"),
        (allowance(Fault::Unlocked), "safety"),
        (allowance(Fault::RefundUnknown), "safety"),
        (allowance(Fault::Resend), "safety"),
    ])
}
