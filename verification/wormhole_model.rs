// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// bboxy450-singularity. Credit copied, adapted or translated reuse. Inspiration credit requested.
// https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
//! Wormhole-ready §§1–5. Independent projections fix one delayed request to
//! node X, desktop A, attachment/boot/generation 1. Y has the same native IDs.
//! Each control changes one decision in the same transition system.
use super::{action, all, eq, implies, model, ne, no_bad, safe};
use bboxy450_tlc::{
    Expr::{Int, Var},
    Model, Response,
};

fn links(fault: &str) -> Model {
    // 0 detached, 1 negotiating, 2 authenticated, 3 replacement, 4 refused.
    let mut m = model(
        "WormholeLinks",
        false,
        &[
            ("ax", 4, 0),
            ("bx", 4, 0),
            ("ay", 4, 0),
            ("ownerX", 1, 1),
            ("ownerY", 1, 1),
            ("saved", 2, 0),
            ("invalidProof", 1, 0),
            ("created", 1, 0),
            ("peer", 1, 0),
        ],
    );
    let (ax, bx, ay, x, y, saved, bad, created, peer) = (0, 1, 2, 3, 4, 5, 6, 7, 8);
    for (link, owner, tag) in [(ax, x, "AX"), (bx, x, "BX"), (ay, y, "AY")] {
        action(
            &mut m,
            &format!("Connect{tag}"),
            eq(link, 0),
            &[(link, Int(1))],
        );
        let start = m.actions.len();
        action(
            &mut m,
            &format!("Authenticate{tag}"),
            all([eq(link, 1), eq(owner, 1)]),
            &[(link, Int(2))],
        );
        // Deadline covers absent bridge, old major and absent mandatory methods.
        action(
            &mut m,
            &format!("Refuse{tag}"),
            eq(link, 1),
            &[(link, Int(4)), (created, Int(i64::from(fault == "Spawn")))],
        );
        m.weak_fair.push(vec![start, start + 1]);
        m.responses.push(Response {
            name: format!("NegotiationEnds{tag}"),
            request: eq(link, 1),
            response: ne(link, 1),
        });
        action(
            &mut m,
            &format!("Detach{tag}"),
            ne(link, 0),
            &[
                (link, Int(0)),
                (peer, Int(0)),
                (bad, if link == ax { Int(0) } else { Var(bad) }),
                (saved, Int(0)),
                (
                    owner,
                    if fault == "SharedOwner" {
                        Int(0)
                    } else {
                        Var(owner)
                    },
                ),
            ],
        );
    }
    action(
        &mut m,
        "BadChallengeOrChangedKey",
        eq(ax, 1),
        &[
            (ax, Int(if fault == "Proof" { 2 } else { 4 })),
            (bad, Int(1)),
        ],
    );
    action(
        &mut m,
        "ReplaceOrAlias",
        eq(ax, 2),
        &[
            (ax, Int(3)),
            (saved, Int(1)),
            (
                bx,
                if fault == "SingleSubscriber" {
                    Int(0)
                } else {
                    Var(bx)
                },
            ),
            (peer, eq(bx, 2).ite(Int(1), Int(0))),
        ],
    );
    action(
        &mut m,
        "LateDetach",
        all([eq(saved, 1), eq(ax, 3)]),
        &[
            (saved, Int(2)),
            (ax, Int(if fault == "LateDetach" { 0 } else { 3 })),
        ],
    );
    action(
        &mut m,
        "StopX",
        eq(x, 1),
        &[
            (x, Int(0)),
            (ax, Int(0)),
            (bx, Int(0)),
            (peer, Int(0)),
            (saved, Int(0)),
            (bad, Int(0)),
        ],
    );
    safe(&mut m, "Seatless", eq(created, 0));
    safe(
        &mut m,
        "PeerSurvivesReplacement",
        implies(eq(peer, 1), eq(bx, 2)),
    );
    safe(&mut m, "IndependentY", eq(y, 1));
    safe(&mut m, "RejectBadProof", implies(eq(bad, 1), eq(ax, 4)));
    safe(
        &mut m,
        "ReplacementSurvives",
        implies(eq(saved, 2), eq(ax, 3)),
    );
    m
}

fn follow(fault: &str) -> Model {
    // Cursor 0 needs snapshot, 1 retained prefix, 2 current. One outstanding
    // old delta, one reboot. Stall of Y may be permanent. X can lose its grant.
    let mut m = model(
        "WormholeFollow",
        false,
        &[
            ("link", 3, 0),
            ("cursor", 2, 0),
            ("boot", 2, 1),
            ("slowY", 1, 0),
            ("reset", 1, 0),
            ("visible", 1, 1),
            ("bad", 1, 0),
        ],
    );
    let (link, cursor, boot, slow, reset, visible, bad) = (0, 1, 2, 3, 4, 5, 6);
    action(&mut m, "Join", eq(link, 0), &[(link, Int(1))]);
    action(&mut m, "StallY", eq(slow, 0), &[(slow, Int(1))]);
    action(&mut m, "Drop", eq(link, 1), &[(link, Int(2))]);
    action(&mut m, "Reauthorize", eq(link, 2), &[(link, Int(3))]);
    let live = eq(link, 1).or(eq(link, 3)).and(eq(visible, 1));
    action(
        &mut m,
        "HideOrRevoke",
        eq(visible, 1),
        &[(visible, Int(0)), (cursor, Int(0)), (reset, Int(0))],
    );
    action(
        &mut m,
        "Reboot",
        eq(boot, 1),
        // A new snapshot may reuse the old prefix number.
        &[(boot, Int(2)), (cursor, Int(0)), (reset, Int(0))],
    );
    action(
        &mut m,
        "GapOrOverflow",
        all([live.clone(), eq(cursor, 1), eq(reset, 0)]),
        &[(reset, Int(1)), (cursor, Int(0))],
    );
    let dispatch = if fault == "GlobalReader" {
        live.clone().and(eq(slow, 0))
    } else {
        live.clone()
    };
    let first = m.actions.len();
    action(
        &mut m,
        "Snapshot",
        dispatch.clone().and(eq(cursor, 0)),
        &[(cursor, eq(reset, 1).ite(Int(2), Int(1))), (reset, Int(0))],
    );
    action(
        &mut m,
        "Deliver",
        dispatch.and(eq(cursor, 1)),
        &[(cursor, Int(2))],
    );
    m.weak_fair.extend([vec![first], vec![first + 1]]);
    // Late frame is tagged X/boot1/attachment1/cursor2.
    let guards = [
        ("Hidden", live.clone()),
        ("Attachment", ne(link, 3)),
        ("Boot", eq(boot, 1)),
        ("Gap", eq(cursor, 1)),
    ];
    let accept = all(guards
        .iter()
        .filter(|(name, _)| *name != fault)
        .map(|(_, e)| e.clone()));
    action(
        &mut m,
        "DelayedDelta",
        accept,
        &[
            (cursor, Int(2)),
            (bad, all(guards.map(|(_, e)| e)).ite(Int(0), Int(1))),
        ],
    );
    no_bad(&mut m, bad);
    m.responses.push(Response {
        name: "ReachableCatchesUp".into(),
        request: live.clone(),
        response: live.negate().or(eq(cursor, 2)),
    });
    m
}

fn writer(fault: &str) -> Model {
    // First take A, B observes revision 1, A observes revision 2.
    // A submitted one delayed operation at revision 1. Generation change
    // races final dispatch. Pending is admission, never a client timeout.
    let mut m = model(
        "WormholeWriter",
        false,
        &[
            ("revision", 4, 0),
            ("owner", 2, 0),
            ("submitted", 1, 0),
            ("receipt", 3, 0),
            ("transfer", 1, 0),
            ("generation", 2, 1),
            ("attached", 1, 0),
            ("bad", 1, 0),
            ("raw", 1, 1),
            ("timedOut", 1, 0),
        ],
    );
    let (rev, owner, queued, receipt, moving, generation, attached, bad) = (0, 1, 2, 3, 4, 5, 6, 7);
    action(
        &mut m,
        "Authenticate",
        eq(attached, 0),
        &[(attached, Int(1))],
    );
    action(
        &mut m,
        "TakeOrNativeInput",
        all([eq(attached, 1), eq(rev, 0)]),
        &[
            (owner, Int(1)),
            (rev, Int(1)),
            (8, Int(i64::from(fault == "RawWriter"))),
        ],
    );
    action(
        &mut m,
        "Submit",
        all([eq(rev, 1), eq(generation, 1), eq(moving, 0)]),
        &[(queued, Int(1))],
    );
    for (r, next) in [(1, 2), (2, 1)] {
        action(
            &mut m,
            &format!("RequestTake{next}"),
            all([eq(rev, r), eq(moving, 0)]),
            &[(moving, Int(1))],
        );
        let mut guard = all([eq(rev, r), eq(moving, 1)]);
        if fault != "Drain" {
            guard = guard.and(ne(receipt, 1));
        }
        let grant = m.actions.len();
        action(
            &mut m,
            &format!("TransferTo{next}"),
            guard,
            &[(owner, Int(next)), (rev, Int(r + 1)), (moving, Int(0))],
        );
        m.weak_fair.push(vec![grant]);
    }
    let checks = [
        ("Revision", eq(rev, 1)),
        ("Holder", eq(owner, 1)),
        ("Generation", eq(generation, 1)),
        ("DuringTransfer", eq(moving, 0)),
    ];
    let admissible = all(checks
        .iter()
        .filter(|(n, _)| *n != fault)
        .map(|(_, g)| g.clone()));
    action(
        &mut m,
        "DispatchInputOrResize",
        all([eq(queued, 1), eq(receipt, 0), admissible]),
        &[
            (receipt, Int(1)),
            (bad, all(checks.map(|(_, g)| g)).ite(Int(0), Int(1))),
        ],
    );
    let finish = m.actions.len();
    for (n, outcome) in [("PtyWritten", 2), ("PartialUnknown", 3)] {
        action(&mut m, n, eq(receipt, 1), &[(receipt, Int(outcome))]);
    }
    m.weak_fair.push(vec![finish, finish + 1]);
    action(
        &mut m,
        "Timeout",
        eq(receipt, 1),
        &[
            (receipt, Int(if fault == "Timeout" { 0 } else { 1 })),
            (9, Int(1)),
        ],
    );
    action(
        &mut m,
        "ReleaseOrRevoke",
        all([ne(owner, 0), ne(receipt, 1)]),
        &[
            (owner, Int(0)),
            (rev, Int(4)),
            (moving, Int(0)),
            (attached, Int(0)),
        ],
    );
    action(
        &mut m,
        "SeatRestart",
        all([eq(generation, 1), eq(receipt, 0), eq(queued, 1)]),
        &[
            (generation, Int(2)),
            (owner, Int(0)),
            (rev, Int(0)),
            (moving, Int(0)),
        ],
    );
    action(
        &mut m,
        "SupervisorLost",
        eq(generation, 1),
        &[
            (generation, Int(2)),
            (owner, Int(0)),
            (rev, Int(4)),
            (attached, Int(0)),
            (moving, Int(0)),
            (receipt, eq(receipt, 1).ite(Int(3), Var(receipt))),
        ],
    );
    safe(
        &mut m,
        "TimeoutRetainsAdmission",
        implies(eq(9, 1), ne(receipt, 0)),
    );
    safe(&mut m, "NoBypass", implies(ne(owner, 0), eq(8, 0)));
    safe(
        &mut m,
        "DrainBeforeGrant",
        implies(eq(receipt, 1), eq(rev, 1)),
    );
    no_bad(&mut m, bad);
    m.responses.push(Response {
        name: "TransferSettles".into(),
        request: eq(moving, 1),
        response: eq(moving, 0),
    });
    m
}

fn effects(fault: &str) -> Model {
    // Fixed original node X and item. A is a phone via Mac X, B a desktop.
    // Operation status 0 absent, 1 waiting, 2 unknown, 3 applied, 4 prior.
    let mut m = model(
        "WormholeEffects",
        false,
        &[
            ("route", 2, 0),
            ("winner", 2, 0),
            ("effects", 2, 0),
            ("status", 4, 0),
            ("evidence", 1, 0),
            ("bad", 1, 0),
        ],
    );
    let (route, winner, count, status, evidence, bad) = (0, 1, 2, 3, 4, 5);
    action(&mut m, "SelectOriginal", eq(route, 0), &[(route, Int(1))]);
    action(
        &mut m,
        "Submit",
        all([eq(route, 1), eq(status, 0)]),
        &[(status, Int(1))],
    );
    action(&mut m, "SwitchMac", eq(route, 1), &[(route, Int(2))]);
    action(
        &mut m,
        "DesktopAnswer",
        eq(winner, 0),
        &[(winner, Int(2)), (count, Int(1))],
    );
    let vacant = if fault == "FirstWinner" {
        ne(winner, 1)
    } else {
        eq(winner, 0)
    };
    action(
        &mut m,
        "Answer",
        all([eq(status, 1), vacant]),
        &[
            (winner, Int(1)),
            (count, Var(count).plus(Int(1))),
            (evidence, Int(1)),
            (
                bad,
                if fault == "Focus" {
                    Var(route).eq(Int(2)).ite(Int(1), Int(0))
                } else {
                    Int(0)
                },
            ),
        ],
    );
    action(&mut m, "LoseReceipt", eq(status, 1), &[(status, Int(2))]);
    action(&mut m, "Expire", eq(evidence, 1), &[(evidence, Int(0))]);
    action(
        &mut m,
        "QueryOriginal",
        eq(status, 2),
        &[(
            status,
            eq(evidence, 1).ite(Int(3), Int(if fault == "Unknown" { 3 } else { 2 })),
        )],
    );
    action(
        &mut m,
        "AlreadyAnswered",
        all([eq(status, 1), eq(winner, 2)]),
        &[(status, Int(4))],
    );
    action(
        &mut m,
        "ReplayOrPayloadChange",
        all([eq(status, 2), eq(count, 1)]),
        &[(count, Int(if fault == "Replay" { 2 } else { 1 }))],
    );
    safe(&mut m, "AtMostOne", ne(count, 2));
    safe(
        &mut m,
        "AppliedHasWinner",
        implies(eq(status, 3), eq(winner, 1)),
    );
    no_bad(&mut m, bad);
    m
}

fn mirror(fault: &str) -> Model {
    // 0 absent, 1 pinned hello, 2 consented, 3 lost (old token/keys dead).
    // Slot 1 has an in-flight request. Slot 2 remains independent.
    let mut m = model(
        "WormholeMirror",
        false,
        &[
            ("pair", 3, 0),
            ("slotOne", 2, 0),
            ("slotTwo", 1, 0),
            ("grantX", 1, 0),
            ("grantY", 1, 0),
            ("hop", 1, 0),
            ("queued", 1, 0),
            ("bad", 1, 0),
        ],
    );
    let (pair, one, two, x, y, hop, queued, bad) = (0, 1, 2, 3, 4, 5, 6, 7);
    action(&mut m, "PinnedHello", eq(pair, 0), &[(pair, Int(1))]);
    action(
        &mut m,
        "Consent",
        eq(pair, 1),
        &[(pair, Int(2)), (x, Int(1)), (y, Int(1)), (hop, Int(1))],
    );
    action(
        &mut m,
        "JoinOne",
        all([eq(pair, 2), eq(one, 0)]),
        &[(one, Int(1))],
    );
    action(&mut m, "JoinTwo", eq(pair, 2), &[(two, Int(1))]);
    action(
        &mut m,
        "Submit",
        all([eq(one, 1), eq(x, 1), eq(hop, 1)]),
        &[(queued, Int(1))],
    );
    action(&mut m, "ReconnectOne", eq(one, 1), &[(one, Int(2))]);
    action(
        &mut m,
        "WithdrawX",
        eq(x, 1),
        &[
            (x, Int(0)),
            (
                y,
                if fault == "OtherSwarm" {
                    Int(0)
                } else {
                    Var(y)
                },
            ),
        ],
    );
    action(&mut m, "DisableOrDrop", eq(hop, 1), &[(hop, Int(0))]);
    action(
        &mut m,
        "LostPhone",
        eq(pair, 2),
        &[
            (pair, Int(3)),
            (one, Int(0)),
            (
                two,
                if fault == "Rotation" {
                    Var(two)
                } else {
                    Int(0)
                },
            ),
            (x, Int(0)),
            (y, Int(0)),
            (hop, Int(0)),
        ],
    );
    let checks = [
        ("SlotEpoch", eq(one, 1)),
        ("Revoked", eq(x, 1)),
        ("Offline", eq(hop, 1)),
    ];
    let valid = all(checks
        .iter()
        .filter(|(n, _)| *n != fault)
        .map(|(_, g)| g.clone()));
    action(
        &mut m,
        "DeliverOrAnswer",
        eq(queued, 1).and(valid),
        &[
            (queued, Int(0)),
            (bad, all(checks.map(|(_, g)| g)).ite(Int(0), Int(1))),
        ],
    );
    safe(
        &mut m,
        "BothSlotsClosed",
        implies(eq(pair, 3), all([eq(one, 0), eq(two, 0)])),
    );
    safe(&mut m, "IndependentConsent", implies(eq(pair, 2), eq(y, 1)));
    no_bad(&mut m, bad);
    m
}

fn pages(fault: &str) -> Model {
    // Two ordinary rows fit the row bound. The middle row alone exceeds
    // the encoded budget, so it needs a marked one-row abbreviation.
    let mut m = model(
        "WormholePages",
        false,
        &[("cursor", 3, 0), ("rows", 3, 0), ("size", 3, 0)],
    );
    let (cursor, rows, size) = (0, 1, 2);
    for i in 0..3 {
        action(
            &mut m,
            &format!("Page{i}"),
            eq(cursor, i),
            &[
                (cursor, Int(i + 1)),
                (
                    rows,
                    Var(rows).plus(Int(i64::from(i != 1 || fault != "Omit"))),
                ),
                (size, Int(if i == 1 && fault == "Oversize" { 3 } else { 2 })),
            ],
        );
    }
    m.weak_fair.push(vec![0, 1, 2]);
    safe(&mut m, "AllIdentities", Var(cursor).eq(Var(rows)));
    safe(&mut m, "FitsEnvelope", Var(size).le(Int(2)));
    m.responses.push(Response {
        name: "SnapshotEnds".into(),
        request: eq(cursor, 0),
        response: eq(cursor, 3),
    });
    m
}

fn authority(fault: &str) -> Model {
    // Representative requests admitted to a queue before final authorization.
    // 1 valid, 2 foreign node, 3 wildcard, 4 wrong swarm, 5 no slot proof,
    // 6 raw input, 7 legacy page, 8 foreign status, 9 implicit forward.
    let mut m = model(
        "WormholeAuthority",
        false,
        &[
            ("request", 9, 0),
            ("expired", 1, 0),
            ("effect", 9, 0),
            ("stale", 1, 0),
        ],
    );
    let (request, expired, effect, stale) = (0, 1, 2, 3);
    for (i, kind) in [
        "Valid",
        "Node",
        "Wildcard",
        "Swarm",
        "SecondProof",
        "Raw",
        "Legacy",
        "ForeignStatus",
        "ImplicitForward",
    ]
    .into_iter()
    .enumerate()
    {
        let id = i as i64 + 1;
        action(
            &mut m,
            &format!("Queue{kind}"),
            eq(request, 0),
            &[(request, Int(id))],
        );
        if id == 1 || fault == kind {
            let guard = if fault == "Expiry" {
                eq(request, id)
            } else {
                eq(request, id).and(eq(expired, 0))
            };
            action(
                &mut m,
                &format!("Apply{kind}"),
                guard,
                &[(effect, Var(request)), (stale, Var(expired))],
            );
        }
    }
    action(&mut m, "Expire", eq(expired, 0), &[(expired, Int(1))]);
    safe(
        &mut m,
        "ExactLiveAuthority",
        Var(effect).le(Int(1)).and(eq(stale, 0)),
    );
    m
}

// A live link after authentication. Two tiny deltas fill the count budget,
// one large delta fills the byte budget. Neither queue owns the receipt.
fn pressure(fault: &str) -> Model {
    let mut m = model(
        "WormholePressure",
        false,
        &[
            ("misses", 2, 0),
            ("depth", 3, 0),
            ("bytes", 4, 0),
            ("reset", 2, 0),
            ("receipt", 1, 0),
            ("submitted", 1, 0),
            ("offlineWrite", 1, 0),
        ],
    );
    let (misses, depth, bytes, reset, receipt, submitted, offline) = (0, 1, 2, 3, 4, 5, 6);
    action(
        &mut m,
        "Miss",
        ne(misses, 2),
        &[(misses, Var(misses).plus(Int(1)))],
    );
    action(&mut m, "Heartbeat", eq(misses, 1), &[(misses, Int(0))]);
    action(
        &mut m,
        "TransportFailure",
        ne(misses, 2),
        &[(misses, Int(2))],
    );
    let live = ne(misses, 2);
    action(
        &mut m,
        "Write",
        if fault == "Stale" {
            eq(submitted, 0)
        } else {
            live.clone().and(eq(submitted, 0))
        },
        &[
            (submitted, Int(1)),
            (receipt, Int(1)),
            (offline, live.clone().ite(Int(0), Int(1))),
        ],
    );
    for n in [1, 2] {
        let size = Var(bytes).plus(Int(n));
        let fits = if fault == "Bytes" {
            ne(depth, 2)
        } else {
            ne(depth, 2).and(size.clone().le(Int(2)))
        };
        action(
            &mut m,
            &format!("Delta{n}"),
            live.clone().and(eq(reset, 0)).and(Var(bytes).le(Int(2))),
            &[
                (depth, fits.clone().ite(Var(depth).plus(Int(1)), Int(0))),
                (bytes, fits.clone().ite(size, Int(0))),
                (reset, fits.clone().ite(Int(0), Int(1))),
                (
                    receipt,
                    if fault == "EvictReceipt" {
                        fits.ite(Var(receipt), Int(0))
                    } else {
                        Var(receipt)
                    },
                ),
            ],
        );
    }
    action(
        &mut m,
        "Coalesce",
        eq(reset, 1),
        &[(reset, Int(if fault == "Coalesce" { 2 } else { 1 }))],
    );
    action(&mut m, "Refresh", eq(reset, 1), &[(reset, Int(0))]);
    safe(&mut m, "OneReset", Var(reset).le(Int(1)));
    safe(
        &mut m,
        "Bounded",
        Var(depth).le(Int(2)).and(Var(bytes).le(Int(2))),
    );
    safe(&mut m, "SeparateReceipts", Var(submitted).eq(Var(receipt)));
    no_bad(&mut m, offline);
    m
}

pub fn cases() -> Vec<(Model, &'static str)> {
    let mut cases = vec![(pressure(""), "pass")];
    for fault in ["Bytes", "Coalesce", "EvictReceipt", "Stale"] {
        let mut m = pressure(fault);
        m.name = format!("Broken{}{fault}", m.name);
        cases.push((m, "safety"));
    }
    cases.push((links(""), "pass"));
    for fault in [
        "Spawn",
        "Proof",
        "LateDetach",
        "SingleSubscriber",
        "SharedOwner",
    ] {
        let mut m = links(fault);
        m.name = format!("Broken{}{fault}", m.name);
        cases.push((m, "safety"));
    }
    cases.push((follow(""), "pass"));
    for fault in ["GlobalReader", "Boot", "Attachment", "Gap", "Hidden"] {
        let mut m = follow(fault);
        m.name = format!("Broken{}{fault}", m.name);
        cases.push((
            m,
            if fault == "GlobalReader" {
                "liveness"
            } else {
                "safety"
            },
        ));
    }
    cases.push((writer(""), "pass"));
    for fault in [
        "Revision",
        "DuringTransfer",
        "Generation",
        "Drain",
        "Timeout",
        "RawWriter",
    ] {
        let mut m = writer(fault);
        m.name = format!("Broken{}{fault}", m.name);
        cases.push((m, "safety"));
    }
    cases.push((effects(""), "pass"));
    for fault in ["FirstWinner", "Focus", "Unknown", "Replay"] {
        let mut m = effects(fault);
        m.name = format!("Broken{}{fault}", m.name);
        cases.push((m, "safety"));
    }
    cases.push((mirror(""), "pass"));
    for fault in ["SlotEpoch", "Revoked", "Offline", "OtherSwarm", "Rotation"] {
        let mut m = mirror(fault);
        m.name = format!("Broken{}{fault}", m.name);
        cases.push((m, "safety"));
    }
    cases.push((pages(""), "pass"));
    for fault in ["Omit", "Oversize"] {
        let mut m = pages(fault);
        m.name = format!("Broken{}{fault}", m.name);
        cases.push((m, "safety"));
    }
    cases.push((authority(""), "pass"));
    for fault in [
        "Node",
        "Wildcard",
        "Swarm",
        "SecondProof",
        "Raw",
        "Legacy",
        "ForeignStatus",
        "ImplicitForward",
        "Expiry",
    ] {
        let mut m = authority(fault);
        m.name = format!("Broken{}{fault}", m.name);
        cases.push((m, "safety"));
    }
    cases
}
