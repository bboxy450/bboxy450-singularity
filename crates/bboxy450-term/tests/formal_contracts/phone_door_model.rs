// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! The phone door follows its token file: none, A, B, up to three changes, with a
//! phone presenting A or B at any moment. Admission reads the file at the hello.
use super::{action, all, eq, model, ne, safe};
use bboxy450_tlc::{
    Expr::{Int, Var},
    Model, Response,
};

const TOKEN: usize = 0;
const BOUND: usize = 1;
const LINK: usize = 2;
const CHANGES: usize = 3;
const STALE: usize = 4;

fn door(broken: bool) -> Model {
    let mut m = model(
        "PhoneDoor",
        broken,
        &[
            // The token file: 0 absent, 1 token A, 2 token B.
            ("token", 2, 0),
            // The token the listener was opened for; 0 is not listening.
            ("bound", 2, 0),
            // The token in the published pairing link; 0 is no link.
            ("link", 2, 0),
            ("changes", 3, 0),
            // A hello was admitted with a token the file no longer holds.
            ("admitted_stale", 1, 0),
        ],
    );
    // Settings (or the operator) creates, replaces or deletes the token.
    for to in 0..=2 {
        action(
            &mut m,
            &format!("SetToken{to}"),
            all([ne(TOKEN, to), Var(CHANGES).lt(Int(3))]),
            &[(TOKEN, Int(to)), (CHANGES, Var(CHANGES).plus(Int(1)))],
        );
    }
    // The door's two-second look at the file: rebind and republish, or stop.
    action(
        &mut m,
        "Follow",
        Var(BOUND).eq(Var(TOKEN)).negate(),
        &[(BOUND, Var(TOKEN)), (LINK, Var(TOKEN))],
    );
    // A phone presents A or B while the door listens.
    for presented in 1..=2 {
        let current = eq(TOKEN, presented);
        // The control trusts the token captured when the listener opened.
        let accept = if broken {
            eq(BOUND, presented)
        } else {
            current.clone()
        };
        action(
            &mut m,
            &format!("Hello{presented}"),
            all([ne(BOUND, 0), accept]),
            &[(STALE, current.ite(Var(STALE), Int(1)))],
        );
    }
    safe(&mut m, "OnlyTheCurrentTokenAdmits", eq(STALE, 0));
    safe(
        &mut m,
        "PublishedLinkIsTheBoundToken",
        Var(LINK).eq(Var(BOUND)),
    );
    m.responses.push(Response {
        name: "DoorFollowsTheToken".into(),
        request: Var(BOUND).eq(Var(TOKEN)).negate(),
        response: Var(BOUND).eq(Var(TOKEN)),
    });
    let follow = m
        .actions
        .iter()
        .position(|action| action.name == "Follow")
        .unwrap();
    m.weak_fair.push(vec![follow]);
    m
}

pub fn cases() -> Vec<(Model, &'static str)> {
    vec![(door(false), "pass"), (door(true), "safety")]
}
