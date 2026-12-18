// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! One native presentation site across close/reopen, with delayed artifact preparation.
//! Hide includes scrolling an inline game out of view or covering its host.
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
    IgnoreVisibility,
    IgnoreInputFocus,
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
    const VISIBLE: usize = 8;
    const FOCUSED: usize = 9;
    const INPUT_WRONG: usize = 10;
    const HIDDEN_REQUEST: usize = 11;
    let name = match fault {
        Fault::None => "ArtifactPaneReload",
        Fault::IgnoreRevision => "ArtifactPaneRevision",
        Fault::IgnoreInstance => "ArtifactPaneInstance",
        Fault::IgnoreVisibility => "ArtifactPaneVisibility",
        Fault::IgnoreInputFocus => "ArtifactPaneInputFocus",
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
            ("visible", 1, 1),
            ("focused", 1, 0),
            ("inputWrong", 1, 0),
            ("hiddenRequest", 1, 0),
        ],
    );

    action(
        &mut m,
        "Register",
        Var(DESIRED).lt(Int(3)),
        &[(DESIRED, Var(DESIRED).plus(Int(1)))],
    );
    action(
        &mut m,
        "Hide",
        eq(ACTIVE, 1).and(eq(VISIBLE, 1)),
        &[(VISIBLE, Int(0)), (FOCUSED, Int(0))],
    );
    action(
        &mut m,
        "Show",
        eq(ACTIVE, 1).and(eq(VISIBLE, 0)),
        &[(VISIBLE, Int(1))],
    );
    action(
        &mut m,
        "Focus",
        eq(ACTIVE, 1).and(eq(VISIBLE, 1)).and(eq(FOCUSED, 0)),
        &[(FOCUSED, Int(1))],
    );
    action(&mut m, "Blur", eq(FOCUSED, 1), &[(FOCUSED, Int(0))]);
    let focused = eq(VISIBLE, 1).and(eq(FOCUSED, 1));
    action(
        &mut m,
        "SendInput",
        eq(ACTIVE, 1).and(if fault == Fault::IgnoreInputFocus {
            eq(VISIBLE, 1)
        } else {
            focused.clone()
        }),
        &[(INPUT_WRONG, focused.negate().ite(Int(1), Var(INPUT_WRONG)))],
    );
    let request = m.actions.len();
    action(
        &mut m,
        "Request",
        eq(ACTIVE, 1)
            .and(eq(JOB, 0))
            .and(if fault == Fault::IgnoreVisibility {
                Int(0).eq(Int(0))
            } else {
                eq(VISIBLE, 1)
            }),
        &[
            (JOB, Var(PANE)),
            (JOB_REV, Var(DESIRED)),
            (
                HIDDEN_REQUEST,
                eq(VISIBLE, 0).ite(Int(1), Var(HIDDEN_REQUEST)),
            ),
        ],
    );
    action(
        &mut m,
        "Close",
        eq(ACTIVE, 1),
        &[
            (ACTIVE, Int(0)),
            (VISIBLE, Int(0)),
            (FOCUSED, Int(0)),
            (PRESENTED, Int(0)),
            (PRESENTED_REV, Int(0)),
        ],
    );
    action(
        &mut m,
        "Reopen",
        eq(ACTIVE, 0).and(eq(PANE, 1)),
        &[(ACTIVE, Int(1)), (VISIBLE, Int(1)), (PANE, Int(2))],
    );

    let current_instance = Var(JOB).eq(Var(PANE));
    let current_revision = Var(JOB_REV).eq(Var(DESIRED));
    let correct = eq(ACTIVE, 1)
        .and(current_instance.clone())
        .and(current_revision.clone());
    let admit = match fault {
        Fault::None | Fault::IgnoreVisibility | Fault::IgnoreInputFocus => correct.clone(),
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
        "HiddenPanesDoNotRequestFrames",
        eq(HIDDEN_REQUEST, 0),
    );
    safe(&mut m, "OnlyFocusedPanesAcceptInput", eq(INPUT_WRONG, 0));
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
        request: eq(ACTIVE, 1)
            .and(eq(VISIBLE, 1))
            .and(eq(PANE, 2))
            .and(eq(DESIRED, 3)),
        response: eq(ACTIVE, 0)
            .or(eq(VISIBLE, 0))
            .or(eq(PRESENTED, 2).and(eq(PRESENTED_REV, 3))),
    });
    m
}

/// One running game, one frame producer, three possible presentation surfaces.
fn presentation(duplicate: bool) -> Model {
    let mut m = model(
        if duplicate {
            "ArtifactWindowDuplicate"
        } else {
            "ArtifactWindowOwnership"
        },
        duplicate,
        &[
            ("surface", 2, 0),
            ("inlineDriver", 1, 1),
            ("windowDriver", 1, 0),
        ],
    );
    action(&mut m, "Zoom", eq(0, 0), &[(0, Int(1))]);
    action(&mut m, "Restore", eq(0, 1), &[(0, Int(0))]);
    action(
        &mut m,
        "Float",
        Var(0).lt(Int(2)),
        &[(0, Int(2)), (1, Int(i64::from(duplicate))), (2, Int(1))],
    );
    action(
        &mut m,
        "CloseWindow",
        eq(0, 2),
        &[(0, Int(0)), (1, Int(1)), (2, Int(0))],
    );
    safe(
        &mut m,
        "ExactlyOneFrameDriver",
        Var(1).plus(Var(2)).eq(Int(1)),
    );
    m
}

pub fn cases() -> Vec<(Model, &'static str)> {
    vec![
        (presentation(false), "pass"),
        (presentation(true), "safety"),
        (artifact_pane(Fault::None), "pass"),
        (artifact_pane(Fault::IgnoreRevision), "safety"),
        (artifact_pane(Fault::IgnoreInstance), "safety"),
        (artifact_pane(Fault::IgnoreVisibility), "safety"),
        (artifact_pane(Fault::IgnoreInputFocus), "safety"),
    ]
}
