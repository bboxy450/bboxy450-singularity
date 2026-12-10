// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! One split slot across close/reopen, with a delayed artifact preparation.
use super::{action, eq, implies, model, safe};
use bboxy450_tlc::{
    Expr::{Int, Var},
    Model, Response,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    IgnoreRevision,
    IgnoreInstance,
}

fn artifact_pane(fault: Fault) -> Model {
    const ACTIVE: usize = 0;
    const PANE: usize = 1;
    const DESIRED: usize = 2;
    const JOB: usize = 3;
    const JOB_REV: usize = 4;
    const PRESENTED: usize = 5;
    const PRESENTED_REV: usize = 6;
    const INVALID: usize = 7;
    let name = match fault {
        Fault::None => "ArtifactPaneReload",
        Fault::IgnoreRevision => "ArtifactPaneRevision",
        Fault::IgnoreInstance => "ArtifactPaneInstance",
    };
    let mut m = model(
        name,
        fault != Fault::None,
        &[
            ("active", 1, 1),
            ("pane", 2, 1),
            ("desired", 3, 1),
            ("job", 2, 0),
            ("jobRevision", 3, 0),
            ("presented", 2, 0),
            ("presentedRevision", 3, 0),
            ("invalid", 1, 0),
        ],
    );

    action(
        &mut m,
        "Register",
        Var(DESIRED).lt(Int(3)),
        &[(DESIRED, Var(DESIRED).plus(Int(1)))],
    );
    let request = m.actions.len();
    action(
        &mut m,
        "Request",
        eq(ACTIVE, 1).and(eq(JOB, 0)),
        &[(JOB, Var(PANE)), (JOB_REV, Var(DESIRED))],
    );
    action(
        &mut m,
        "Close",
        eq(ACTIVE, 1),
        &[
            (ACTIVE, Int(0)),
            (PRESENTED, Int(0)),
            (PRESENTED_REV, Int(0)),
        ],
    );
    action(
        &mut m,
        "Reopen",
        eq(ACTIVE, 0).and(eq(PANE, 1)),
        &[(ACTIVE, Int(1)), (PANE, Int(2))],
    );

    let current_instance = Var(JOB).eq(Var(PANE));
    let current_revision = Var(JOB_REV).eq(Var(DESIRED));
    let correct = eq(ACTIVE, 1)
        .and(current_instance.clone())
        .and(current_revision.clone());
    let admit = match fault {
        Fault::None => correct.clone(),
        Fault::IgnoreRevision => eq(ACTIVE, 1).and(current_instance),
        Fault::IgnoreInstance => eq(ACTIVE, 1).and(current_revision),
    };
    let complete = m.actions.len();
    action(
        &mut m,
        "Complete",
        Int(0).lt(Var(JOB)),
        &[
            (JOB, Int(0)),
            (JOB_REV, Int(0)),
            (PRESENTED, admit.clone().ite(Var(JOB), Var(PRESENTED))),
            (
                PRESENTED_REV,
                admit.clone().ite(Var(JOB_REV), Var(PRESENTED_REV)),
            ),
            (
                INVALID,
                admit.and(correct.negate()).ite(Int(1), Var(INVALID)),
            ),
        ],
    );
    action(
        &mut m,
        "Fail",
        Int(0).lt(Var(JOB)).and(Var(JOB_REV).lt(Int(3))),
        &[(JOB, Int(0)), (JOB_REV, Int(0))],
    );
    safe(&mut m, "NoStaleFrameInstalled", eq(INVALID, 0));
    safe(
        &mut m,
        "PictureBelongsToItsPane",
        implies(
            Int(0).lt(Var(PRESENTED)),
            eq(ACTIVE, 1).and(Var(PRESENTED).eq(Var(PANE))),
        ),
    );
    // Revision three represents a published, readable and valid final build.
    m.weak_fair.push(vec![request]);
    m.weak_fair.push(vec![complete]);
    m.responses.push(Response {
        name: "StableValidRevisionPresentedOrPaneClosed".into(),
        request: eq(ACTIVE, 1).and(eq(PANE, 2)).and(eq(DESIRED, 3)),
        response: eq(ACTIVE, 0).or(eq(PRESENTED, 2).and(eq(PRESENTED_REV, 3))),
    });
    m
}

pub fn cases() -> Vec<(Model, &'static str)> {
    vec![
        (artifact_pane(Fault::None), "pass"),
        (artifact_pane(Fault::IgnoreRevision), "safety"),
        (artifact_pane(Fault::IgnoreInstance), "safety"),
    ]
}
