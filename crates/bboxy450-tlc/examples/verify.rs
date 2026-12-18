// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Export the bounded differential corpus. Java TLC remains the reference.
// Standalone development tool, outside the UI; depending on bbt-rt would invert layering.
#![allow(clippy::disallowed_methods)]
use Expr::{Bool as B, Int as I, Var as V};
use bboxy450_tlc::corpus::export;
use bboxy450_tlc::{Action, Expr, Invariant, Model, Response, Variable};
use std::path::Path;

fn counter(name: &str, bad: bool, deadlock: bool) -> Model {
    let mut m = Model::new(name, vec![Variable::new("counter", 0, 2, 0)]);
    m.actions.push(Action::new(
        "increment",
        V(0).lt(I(2)),
        vec![(0, V(0).plus(I(1)))],
    ));
    if !deadlock {
        m.actions.push(Action::new(
            "decrement",
            I(0).lt(V(0)),
            vec![(0, V(0).minus(I(1)))],
        ));
    }
    m.invariants.push(Invariant {
        name: "counter_bound".into(),
        condition: V(0).le(I(if bad { 1 } else { 2 })),
    });
    m
}
fn response(name: &str, fair: bool, flicker: bool) -> Model {
    let mut m = Model::new(
        name,
        vec![
            Variable::new("done", 0, 1, 0),
            Variable::new("tick", 0, 1, 0),
        ],
    );
    let mut guard = V(0).eq(I(0));
    if flicker {
        guard = guard.and(V(1).eq(I(0)));
    }
    m.actions.push(Action::new("serve", guard, vec![(0, I(1))]));
    m.actions
        .push(Action::new("busy", B(true), vec![(1, I(1).minus(V(1)))]));
    if fair {
        m.weak_fair.push(vec![0]);
    }
    m.responses.push(Response {
        name: "request_is_served".into(),
        request: B(true),
        response: V(0).eq(I(1)),
    });
    m
}
// IF-THEN-ELSE and several initial states: every pair of starting operands
// yields their maximum. The broken variant takes the minimum.
fn ite_max(name: &str, bad: bool) -> Model {
    let mut m = Model::new(
        name,
        vec![
            Variable::choice("a", 0, 2, &[0, 1, 2]),
            Variable::choice("b", 0, 2, &[0, 2]),
            Variable::new("max", 0, 2, 0),
            Variable::new("done", 0, 1, 0),
        ],
    );
    let (bigger, smaller) = if bad { (V(0), V(1)) } else { (V(1), V(0)) };
    m.actions.push(Action::new(
        "compute",
        V(3).eq(I(0)),
        vec![(2, V(0).lt(V(1)).ite(bigger, smaller)), (3, I(1))],
    ));
    m.invariants.push(Invariant {
        name: "max_bounds_both".into(),
        condition: V(3).eq(I(0)).or(V(0).le(V(2)).and(V(1).le(V(2)))),
    });
    m.check_deadlock = false;
    m
}
// Bounded quantifiers over an array of three slots read by a dynamic index
// (Pick): a scan finds a marked slot exactly when one exists. The broken
// scan overwrites an earlier find with a later unmarked slot.
fn pick_scan(name: &str, bad: bool) -> Model {
    let mut m = Model::new(
        name,
        vec![
            Variable::choice("slot0", 0, 1, &[0, 1]),
            Variable::choice("slot1", 0, 1, &[0, 1]),
            Variable::choice("slot2", 0, 1, &[0, 1]),
            Variable::new("cursor", 0, 3, 0),
            Variable::new("found", 0, 1, 0),
        ],
    );
    let marked = Expr::pick(0, 3, V(3)).eq(I(1));
    let keep = if bad { I(0) } else { V(4) };
    m.actions.push(Action::new(
        "scan",
        V(3).lt(I(3)),
        vec![(4, marked.ite(I(1), keep)), (3, V(3).plus(I(1)))],
    ));
    let any = Expr::exists(0, 2, Expr::pick(0, 3, Expr::Bound(0)).eq(I(1)));
    let none = Expr::forall(0, 2, Expr::pick(0, 3, Expr::Bound(0)).eq(I(0)));
    let scanned = V(3).eq(I(3));
    m.invariants.push(Invariant {
        name: "found_iff_marked".into(),
        condition: scanned
            .clone()
            .negate()
            .or(V(4).eq(I(1)).and(any).or(V(4).eq(I(0)).and(none))),
    });
    m.check_deadlock = false;
    m
}
// Strong fairness: `serve` is enabled only while `tick` is 0 and `busy`
// toggles forever, so weak fairness cannot force it (WeakFairFlicker) but
// strong fairness does. The broken control puts strong fairness on `busy`.
fn strong_flicker(name: &str, bad: bool) -> Model {
    let mut m = response(name, false, true);
    // `busy` keeps toggling (weak fairness), so `serve` is enabled
    // infinitely often without being continuously enabled.
    m.weak_fair.push(vec![1]);
    m.strong_fair.push(vec![if bad { 1 } else { 0 }]);
    m
}
fn checkpoint(name: &str, bad: bool) -> Model {
    // Contract: bbt-mux/src/checkpoint.rs, Saves::start/complete. Two generations,
    // one save and two cursor steps; no disk durability or parser-byte claim.
    let mut m = Model::new(
        name,
        vec![
            Variable::new("generation", 0, 1, 0),
            Variable::new("parsed", 0, 2, 0),
            Variable::new("confirmed", 0, 2, 0),
            Variable::new("inflight", 0, 1, 0),
            Variable::new("save_generation", 0, 1, 0),
            Variable::new("save_cursor", 0, 2, 0),
        ],
    );
    m.actions.push(Action::new(
        "parse",
        V(1).lt(I(2)),
        vec![(1, V(1).plus(I(1)))],
    ));
    m.actions.push(Action::new(
        "submit",
        V(3).eq(I(0)),
        vec![(3, I(1)), (4, V(0)), (5, V(1))],
    ));
    m.actions.push(Action::new(
        "replace_generation",
        V(0).eq(I(0)),
        vec![(0, I(1)), (1, I(0)), (2, I(0))],
    ));
    let guard = if bad {
        V(3).eq(I(1))
    } else {
        V(3).eq(I(1)).and(V(4).eq(V(0)))
    };
    m.actions
        .push(Action::new("confirm", guard, vec![(2, V(5)), (3, I(0))]));
    m.actions.push(Action::new(
        "discard_stale",
        V(3).eq(I(1)).and(V(4).eq(V(0)).negate()),
        vec![(3, I(0))],
    ));
    m.invariants.push(Invariant {
        name: "confirmed_never_ahead_of_current_parser".into(),
        condition: V(2).le(V(1)),
    });
    m
}
fn input(name: &str, bad: bool) -> Model {
    // Contract: supervisor lease fencing + accept_input stable-id deduplication.
    // One operation, two leases. Unknown outcome does not become a new input id.
    let mut m = Model::new(
        name,
        vec![
            Variable::new("lease", 0, 1, 0),
            Variable::new("sender_lease", 0, 1, 0),
            Variable::new("pending", 0, 1, 0),
            Variable::new("applied", 0, 1, 0),
            Variable::new("writes", 0, 2, 0),
            Variable::new("ack_lost", 0, 1, 0),
        ],
    );
    m.actions.push(Action::new(
        "send",
        V(2).eq(I(0)).and(V(3).eq(I(0))),
        vec![(2, I(1)), (1, V(0))],
    ));
    m.actions
        .push(Action::new("replace_lease", V(0).eq(I(0)), vec![(0, I(1))]));
    m.actions.push(Action::new(
        "write",
        V(2).eq(I(1)).and(V(1).eq(V(0))).and(V(3).eq(I(0))),
        vec![(2, I(0)), (3, I(1)), (4, V(4).plus(I(1)))],
    ));
    m.actions.push(Action::new(
        "fence_stale",
        V(2).eq(I(1)).and(V(1).eq(V(0)).negate()),
        vec![(2, I(0))],
    ));
    m.actions
        .push(Action::new("lose_ack", V(3).eq(I(1)), vec![(5, I(1))]));
    m.actions.push(Action::new(
        "query_original_id",
        V(5).eq(I(1)),
        vec![(5, I(0))],
    ));
    if bad {
        m.actions.push(Action::new(
            "unsafe_retry",
            V(5).eq(I(1)).and(V(4).lt(I(2))),
            vec![(4, V(4).plus(I(1)))],
        ));
    }
    m.check_deadlock = false;
    m.invariants.push(Invariant {
        name: "input_applied_at_most_once".into(),
        condition: V(4).le(I(1)),
    });
    m
}
fn snapshot() -> Model {
    let mut m = Model::new(
        "SimultaneousUpdates",
        vec![
            Variable::new("left", 0, 1, 0),
            Variable::new("right", 0, 1, 1),
        ],
    );
    m.actions
        .push(Action::new("swap", B(true), vec![(0, V(1)), (1, V(0))]));
    m.invariants.push(Invariant {
        name: "swap_uses_prestate".into(),
        condition: V(0).plus(V(1)).eq(I(1)),
    });
    m
}
fn stutter() -> Model {
    let mut m = Model::new(
        "StutteringIsNotFairProgress",
        vec![Variable::new("done", 0, 1, 0)],
    );
    m.actions.push(Action::new("noop", B(true), vec![]));
    m.weak_fair.push(vec![0]);
    m.responses.push(Response {
        name: "eventually_done".into(),
        request: B(true),
        response: V(0).eq(I(1)),
    });
    m
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::env::args()
        .nth(1)
        .ok_or("usage: verify OUTPUT_DIRECTORY")?;
    let root = Path::new(&output);
    std::fs::create_dir_all(root)?;
    let mut manifest = String::new();
    for (m, expected) in [
        (counter("Counter", false, false), "pass"),
        (counter("BrokenSafety", true, false), "safety"),
        (counter("Deadlock", false, true), "deadlock"),
        (response("FairResponse", true, false), "pass"),
        (response("UnfairResponse", false, false), "liveness"),
        (response("WeakFairFlicker", true, true), "liveness"),
        (checkpoint("CheckpointFence", false), "pass"),
        (checkpoint("BrokenCheckpointFence", true), "safety"),
        (input("InputReceipt", false), "pass"),
        (input("BrokenInputRetry", true), "safety"),
        (snapshot(), "pass"),
        (stutter(), "liveness"),
        (ite_max("IteMax", false), "pass"),
        (ite_max("BrokenIteMax", true), "safety"),
        (pick_scan("QuantifiedScan", false), "pass"),
        (pick_scan("BrokenQuantifiedScan", true), "safety"),
        (strong_flicker("StrongFairFlicker", false), "pass"),
        (strong_flicker("BrokenStrongFairFlicker", true), "liveness"),
    ] {
        export(m, expected, root, &mut manifest)?;
    }
    std::fs::write(root.join("manifest.tsv"), manifest)?;
    Ok(())
}
