// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Host-side plugin contract models (feature `model`), shipped with this
//! package as `models/*.tla` and `models/*.cfg`: activation, live
//! connections, the hook gate, setup and the hook queue many plugins share.
//! Each family is the model and its
//! `Broken` control (one guard removed), checked by `make test-formal` with
//! the native `bboxy450-tlc` checker and Java TLC.
use bboxy450_tlc::Expr::{Int, Var};
use bboxy450_tlc::build::{action, all, eq, implies, model, ne, no_bad, safe};
use bboxy450_tlc::{Expr, Model, Response};

/// Every shipped family of this crate.
mod artifacts;
mod closed_exit_follower;
mod hook_budget;
mod managed_workspace;
mod measured_work_debt;
mod transport_launch;
mod workspace_ready;
mod workspace_retention;

pub fn families() -> [fn(bool) -> Model; 29] {
    [
        plugin_activation,
        plugin_connection,
        plugin_staging,
        plugin_hook_gate,
        plugin_setup,
        plugin_hook_queue,
        hook_budget::plugin_hook_budget,
        transport_launch::plugin_transport_launch,
        transport_launch::plugin_transport_progress,
        workspace_ready::workspace_ready,
        workspace_retention::workspace_retention,
        crate::mcp::live_models::live_catalogue,
        crate::mcp::live_models::delegation_pointer,
        crate::mcp::live_models::absent_seat_close,
        crate::mcp::live_models::shared_codex_close,
        crate::mcp::oracle_hint_model::oracle_in_turn,
        managed_workspace::managed_workspace_create,
        managed_workspace::managed_workspace_writer,
        managed_workspace::managed_workspace_fence,
        managed_workspace::managed_workspace_release,
        managed_workspace::managed_workspace_ownership,
        managed_workspace::managed_workspace_provider_lease,
        dream_read_prepare,
        dream_live_status,
        dream_permit_monitor,
        dream_native_pty_drain,
        dream_native_exit,
        dream_automatic_close_admission,
        dream_checkpoint_transaction,
    ]
}

/// All shipped cases, including the writer's independent probe control.
pub fn cases() -> Vec<(Model, &'static str)> {
    families()
        .into_iter()
        .flat_map(bboxy450_tlc::build::family)
        .chain([(
            managed_workspace::broken_managed_workspace_writer_probe(),
            "safety",
        )])
        .chain(artifacts::cases())
        .chain(measured_work_debt::cases())
        .chain(closed_exit_follower::cases())
        .collect()
}

fn dream_native_pty_drain(broken: bool) -> Model {
    const PTY: usize = 0;
    const MEASURE: usize = 1;
    const SIDE: usize = 2;
    let mut m = model(
        "TermDreamC1NativePtyDrain",
        broken,
        &[("pty", 2, 0), ("measuring", 1, 0), ("sideComplete", 1, 0)],
    );
    action(&mut m, "QueueWarmMarker", eq(PTY, 0), &[(PTY, Int(1))]);
    action(&mut m, "ApplyWarmMarker", eq(PTY, 1), &[(PTY, Int(2))]);
    action(&mut m, "JoinSideLoads", eq(SIDE, 0), &[(SIDE, Int(1))]);
    action(
        &mut m,
        "EnterMeasurement",
        if broken {
            eq(MEASURE, 0)
        } else {
            all([eq(MEASURE, 0), eq(PTY, 2), eq(SIDE, 1)])
        },
        &[(MEASURE, Int(1))],
    );
    safe(
        &mut m,
        "MeasurementRequiresAppliedWarmMarker",
        implies(eq(MEASURE, 1), all([eq(PTY, 2), eq(SIDE, 1)])),
    );
    m
}

fn dream_native_exit(broken: bool) -> Model {
    const GPU: usize = 0;
    const CONTROLS: usize = 1;
    const CLOSED: usize = 2;
    let mut m = model(
        "TermDreamC1NativeExit",
        broken,
        &[("frameReport", 1, 0), ("controlsSettled", 1, 0), ("closed", 1, 0)],
    );
    action(&mut m, "FrameReport", eq(GPU, 0), &[(GPU, Int(1))]);
    action(&mut m, "ControlWitness", eq(CONTROLS, 0), &[(CONTROLS, Int(1))]);
    action(
        &mut m,
        "ClosePrivateLogic",
        if broken {
            all([eq(CLOSED, 0), eq(GPU, 1)])
        } else {
            all([eq(CLOSED, 0), eq(GPU, 1), eq(CONTROLS, 1)])
        },
        &[(CLOSED, Int(1))],
    );
    safe(
        &mut m,
        "ExitRequiresControlsAndFrameReport",
        implies(eq(CLOSED, 1), all([eq(GPU, 1), eq(CONTROLS, 1)])),
    );
    m
}

fn dream_automatic_close_admission(broken: bool) -> Model {
    const PUBLIC: usize = 2;
    let mut m = model(
        "TermDreamC1AutomaticCloseAdmission",
        broken,
        &[("rootA", 2, 0), ("rootB", 2, 0), ("publicFull", 1, 1)],
    );
    for (root, register, reject) in [(0, "RegisterA", "RejectA"), (1, "RegisterB", "RejectB")] {
        action(
            &mut m,
            register,
            if broken { all([eq(root, 0), eq(PUBLIC, 0)]) } else { eq(root, 0) },
            &[(root, Int(1))],
        );
        if broken {
            action(&mut m, reject, all([eq(root, 0), eq(PUBLIC, 1)]), &[(root, Int(2))]);
        }
    }
    action(&mut m, "ReleasePublic", eq(PUBLIC, 1), &[(PUBLIC, Int(0))]);
    safe(&mut m, "NoAutomaticCloseLostToPublicCapacity", all([ne(0, 2), ne(1, 2)]));
    m
}

fn dream_checkpoint_transaction(broken: bool) -> Model {
    const TX: usize = 0;
    const VISIBLE: usize = 1;
    let mut m = model(
        "TermDreamC1CheckpointTransaction",
        broken,
        &[("transaction", 3, 0), ("newRecordVisible", 1, 0)],
    );
    action(&mut m, "Begin", eq(TX, 0), &[(TX, Int(1))]);
    action(&mut m, "Write", eq(TX, 1), &[(TX, Int(2))]);
    action(&mut m, "Commit", eq(TX, 2), &[(TX, Int(3))]);
    action(&mut m, "RollBack", eq(TX, 1).or(eq(TX, 2)), &[(TX, Int(0))]);
    action(
        &mut m,
        "Observe",
        all([eq(VISIBLE, 0), eq(TX, if broken { 2 } else { 3 })]),
        &[(VISIBLE, Int(1))],
    );
    safe(&mut m, "NewRecordRequiresCommit", implies(eq(VISIBLE, 1), eq(TX, 3)));
    m
}

// The one-shot Permit is the only prepared proof reader until paid Hello.
fn dream_permit_monitor(broken: bool) -> Model {
    const PHASE: usize = 0;
    const MONITOR_BORROWED: usize = 1;
    let mut m = model(
        "TermDreamC1PermitMonitor",
        broken,
        &[
            ("phase", 3, 0), // preparing, permitted, paid Hello, false Busy
            ("monitorBorrowed", 1, 0),
        ],
    );
    action(
        &mut m,
        "BorrowPreparedProofForMonitor",
        if broken {
            eq(MONITOR_BORROWED, 0)
        } else {
            all([eq(MONITOR_BORROWED, 0), eq(PHASE, 2)])
        },
        &[(MONITOR_BORROWED, Int(1))],
    );
    action(
        &mut m,
        "ReleaseMonitorProof",
        eq(MONITOR_BORROWED, 1),
        &[(MONITOR_BORROWED, Int(0))],
    );
    action(
        &mut m,
        "CheckAndGrantPermit",
        all([eq(PHASE, 0), eq(MONITOR_BORROWED, 0)]),
        &[(PHASE, Int(1))],
    );
    action(
        &mut m,
        "PermitRefusedByMonitorBorrow",
        all([eq(PHASE, 0), eq(MONITOR_BORROWED, 1)]),
        &[(PHASE, Int(3))],
    );
    action(&mut m, "ObservePaidHello", eq(PHASE, 1), &[(PHASE, Int(2))]);
    safe(
        &mut m,
        "PermitCannotReturnBusyFromItsOwnMonitor",
        ne(PHASE, 3),
    );
    m
}

// An owned, published run stays addressable while the compute session is held.
fn dream_live_status(broken: bool) -> Model {
    const BINDING: usize = 0;
    const PUBLISHED: usize = 1;
    const BORROWED: usize = 2;
    const REPLY: usize = 3;
    let mut m = model(
        "TermDreamC1LiveStatus",
        broken,
        &[
            ("currentBinding", 2, 0), // A1, B2, A3
            ("published", 1, 0),
            ("borrowed", 2, 0), // no borrow, prepared compute, public metadata
            ("statusReply", 3, 0), // pending, visible, stale, missing
        ],
    );
    let current_run = all([eq(BINDING, 0), eq(PUBLISHED, 1)]);
    action(&mut m, "Publish", all([eq(BINDING, 0), eq(PUBLISHED, 0)]), &[(PUBLISHED, Int(1))]);
    action(&mut m, "BorrowComputeSession", all([eq(PUBLISHED, 1), eq(BORROWED, 0)]), &[(BORROWED, Int(1))]);
    action(&mut m, "ReleaseRead", ne(BORROWED, 0), &[(BORROWED, Int(0))]);
    action(&mut m, "SelectB", eq(BINDING, 0), &[(BINDING, Int(1)), (REPLY, Int(0))]);
    action(&mut m, "SelectAAgain", eq(BINDING, 1), &[(BINDING, Int(2)), (REPLY, Int(0))]);
    action(
        &mut m,
        "StatusWhileIdle",
        all([current_run.clone(), eq(BORROWED, 0), eq(REPLY, 0)]),
        &[(REPLY, Int(1))],
    );
    action(
        &mut m,
        "StatusWhileBorrowed",
        all([current_run.clone(), ne(BORROWED, 0), eq(REPLY, 0)]),
        &[(REPLY, Int(if broken { 3 } else { 1 }))],
    );
    action(
        &mut m,
        "RefuseStaleStatus",
        all([ne(BINDING, 0), eq(PUBLISHED, 1), eq(REPLY, 0)]),
        &[(REPLY, Int(2))],
    );
    action(
        &mut m,
        "BorrowPublicMetadata",
        all([eq(PUBLISHED, 1), eq(BORROWED, 0)]),
        &[(BORROWED, Int(2))],
    );
    safe(&mut m, "OnlyCurrentRunVisible", implies(eq(REPLY, 1), current_run));
    safe(&mut m, "ComputeBorrowDoesNotHideRun", ne(REPLY, 3));
    m
}

// One immutable producer pin, one Child/permit, two purposes and two
// Start modes. The detailed debt/authority/custody laws remain in
// C1BootstrapAdmission; this model checks the protocol selected by that gate.
fn dream_read_prepare(broken: bool) -> Model {
    let (stage, purpose, probe, hello, started) = (0, 1, 2, 3, 4);
    let mut m = model(
        "DreamReadPreparePurpose",
        broken,
        &[
            ("stage", 6, 0),
            ("purpose", 1, 0),
            ("probe", 1, 0),
            ("hello", 1, 0),
            ("started", 1, 0),
        ],
    );
    for (mode, value) in [("Inspect", 0), ("Prepare", 1)] {
        for (kind, is_probe) in [("Job", 0), ("Probe", 1)] {
            action(
                &mut m,
                &format!("Admit{mode}{kind}"),
                eq(stage, 0),
                &[
                    (stage, Int(1)),
                    (purpose, Int(value)),
                    (probe, Int(is_probe)),
                ],
            );
        }
        let ready = if broken {
            eq(stage, 3)
        } else {
            all([eq(stage, 3), eq(purpose, value)])
        };
        action(
            &mut m,
            &format!("Accept{mode}Hello"),
            ready,
            &[(stage, Int(4)), (hello, Int(value))],
        );
    }
    action(
        &mut m,
        "SpawnBoundCommand",
        eq(stage, 1),
        &[(stage, Int(2))],
    );
    action(&mut m, "GrantPaidPermit", eq(stage, 2), &[(stage, Int(3))]);
    action(
        &mut m,
        "SendBoundStart",
        all([eq(stage, 4), eq(probe, 0)]),
        &[(stage, Int(5)), (started, Int(1))],
    );
    action(
        &mut m,
        "RetireOwnedChild",
        Int(1).lt(Var(stage)).and(Var(stage).lt(Int(6))),
        &[(stage, Int(6))],
    );
    safe(
        &mut m,
        "OnlyPurposeMatchedHello",
        implies(eq(stage, 4).or(eq(started, 1)), Var(purpose).eq(Var(hello))),
    );
    safe(
        &mut m,
        "ProbeCannotStart",
        implies(eq(probe, 1), eq(started, 0)),
    );
    m
}

// The per-root hook queue (plugins/hooks.rs, HOOK_QUEUE) shared by many
// plugins: two plugins here, a FIFO of two slots, three offers. Each queued
// delivery carries its plugin and that plugin's activation generation; a
// disable/re-enable supersedes a generation at any time; a full queue drops
// and counts the offer. The head is delivered only while its generation is
// current, else skipped as `stale`. The broken control delivers a stale head.
pub fn plugin_hook_queue(b: bool) -> Model {
    use bboxy450_tlc::Expr::Bound;
    const PLUGINS: usize = 2;
    const SLOTS: usize = 2;
    let (generation, len, plugin, slot_generation, offers, bad) = (0, 2, 3, 5, 7, 8);
    let mut m = model(
        "PluginHookQueue",
        b,
        &[
            ("generation_a", 1, 0),
            ("generation_b", 1, 0),
            ("len", 2, 0),
            ("slot0_plugin", 1, 0),
            ("slot1_plugin", 1, 0),
            ("slot0_generation", 1, 0),
            ("slot1_generation", 1, 0),
            ("offers", 3, 0),
            ("bad", 1, 0),
        ],
    );
    let current =
        |slot: Expr| Expr::pick(generation, PLUGINS, Expr::pick(plugin, SLOTS, slot.clone()));
    for p in 0..PLUGINS {
        // Enqueue at index `len`: every slot keeps its value unless it is that index.
        let mut updates = vec![
            (len, Var(len).plus(Int(1))),
            (offers, Var(offers).plus(Int(1))),
        ];
        for slot in 0..SLOTS {
            let here = Var(len).eq(Int(slot as i64));
            updates.push((
                plugin + slot,
                here.clone().ite(Int(p as i64), Var(plugin + slot)),
            ));
            updates.push((
                slot_generation + slot,
                here.ite(Var(generation + p), Var(slot_generation + slot)),
            ));
        }
        action(
            &mut m,
            &format!("Offer{p}"),
            all([Var(len).lt(Int(SLOTS as i64)), Var(offers).lt(Int(3))]),
            &updates,
        );
        action(
            &mut m,
            &format!("DropWhenFull{p}"),
            all([eq(len, SLOTS as i64), Var(offers).lt(Int(3))]),
            &[(offers, Var(offers).plus(Int(1)))],
        );
        action(
            &mut m,
            &format!("Supersede{p}"),
            eq(generation + p, 0),
            &[(generation + p, Int(1))],
        );
    }
    // Pop the head: the second slot moves up and the vacated slot clears.
    let pop = |extra: Option<(usize, Expr)>| {
        let mut updates = vec![
            (len, Var(len).minus(Int(1))),
            (plugin, Var(plugin + 1)),
            (slot_generation, Var(slot_generation + 1)),
            (plugin + 1, Int(0)),
            (slot_generation + 1, Int(0)),
        ];
        updates.extend(extra);
        updates
    };
    let head_current = Var(slot_generation).eq(current(Int(0)));
    let queued = Int(0).lt(Var(len));
    action(
        &mut m,
        "DeliverCurrentHead",
        all([queued.clone(), head_current.clone()]),
        &pop(None),
    );
    action(
        &mut m,
        "SkipStaleHead",
        all([queued.clone(), head_current.clone().negate()]),
        &pop(None),
    );
    if b {
        action(
            &mut m,
            "DeliverStaleHead",
            all([queued, head_current.negate()]),
            &pop(Some((bad, Int(1)))),
        );
    }
    no_bad(&mut m, bad);
    // Every queued delivery's generation is at most its plugin's current one.
    safe(
        &mut m,
        "QueuedGenerationsNeverAhead",
        Expr::forall(
            0,
            SLOTS as i64 - 1,
            implies(
                Bound(0).lt(Var(len)),
                Expr::pick(slot_generation, SLOTS, Bound(0)).le(current(Bound(0))),
            ),
        ),
    );
    m
}

// Plugin activation (plugins/registry.rs): an inspection result is accepted
// only for the source digest, approval and activation generation it ran for.
pub fn plugin_activation(b: bool) -> Model {
    let mut m = model(
        "PluginActivation",
        b,
        &[
            ("source_digest", 2, 1),
            ("approved_digest", 2, 1),
            ("enabled", 1, 1),
            ("generation", 2, 1),
            ("job_generation", 2, 0),
            ("job_digest", 2, 0),
            ("job", 2, 0),
            ("bad", 1, 0),
        ],
    );
    action(
        &mut m,
        "StartInspection",
        all([eq(6, 0), eq(2, 1)]),
        &[(4, Var(3)), (5, Var(0)), (6, Int(1))],
    );
    action(&mut m, "Disable", eq(2, 1), &[(2, Int(0)), (3, Int(2))]);
    action(&mut m, "SourceChanged", eq(0, 1), &[(0, Int(2))]);
    let valid = all([
        eq(2, 1),
        Var(4).eq(Var(3)),
        Var(5).eq(Var(0)),
        Var(5).eq(Var(1)),
    ]);
    action(
        &mut m,
        "AcceptCurrentInspection",
        all([eq(6, 1), valid.clone()]),
        &[(6, Int(2))],
    );
    action(
        &mut m,
        "RefuseOldInspection",
        all([eq(6, 1), valid.clone().negate()]),
        &[(6, Int(2))],
    );
    if b {
        action(
            &mut m,
            "AcceptOldInspection",
            all([eq(6, 1), valid.negate()]),
            &[(7, Int(1))],
        );
    }
    no_bad(&mut m, 7);
    m
}

pub fn plugin_connection(b: bool) -> Model {
    let mut m = model(
        "PluginConnection",
        b,
        &[
            ("generation", 4, 1),
            ("enabled", 1, 1),
            ("connection", 1, 0),
            ("connection_generation", 4, 0),
            ("call", 1, 0),
            ("call_generation", 4, 0),
            ("reconcile_pending", 1, 0),
            ("bad", 1, 0),
        ],
    );
    let current = all([eq(1, 1), Var(3).eq(Var(0))]);
    action(
        &mut m,
        "OpenConnection",
        all([eq(2, 0), eq(1, 1)]),
        &[(2, Int(1)), (3, Var(0))],
    );
    action(
        &mut m,
        "ReplaceStaleConnection",
        all([eq(2, 1), eq(1, 1), Var(3).eq(Var(0)).negate()]),
        &[(3, Var(0))],
    );
    action(
        &mut m,
        "StartCall",
        all([eq(4, 0), eq(2, 1), current.clone()]),
        &[(4, Int(1)), (5, Var(3))],
    );
    let bump = Var(0).plus(Int(1));
    action(
        &mut m,
        "ReloadCheckedGeneration",
        all([eq(1, 1), Var(0).lt(Int(4))]),
        &[(0, bump.clone()), (6, Int(1))],
    );
    action(
        &mut m,
        "Disable",
        all([eq(1, 1), Var(0).lt(Int(4))]),
        &[(1, Int(0)), (0, bump.clone()), (6, Int(1))],
    );
    action(
        &mut m,
        "Enable",
        all([eq(1, 0), Var(0).lt(Int(4))]),
        &[(1, Int(1)), (0, bump), (6, Int(1))],
    );
    action(
        &mut m,
        "ReconcileKeep",
        all([eq(6, 1), current.clone().or(eq(2, 0))]),
        &[(6, Int(0))],
    );
    action(
        &mut m,
        "ReconcileClose",
        all([eq(6, 1), eq(2, 1), current.clone().negate()]),
        &[(6, Int(0)), (2, Int(0))],
    );
    action(
        &mut m,
        "CallFailsOnClosedConnection",
        all([eq(4, 1), eq(2, 0)]),
        &[(4, Int(0))],
    );
    let call_current = all([eq(1, 1), Var(5).eq(Var(0))]);
    action(
        &mut m,
        "DeliverCurrentResult",
        all([eq(4, 1), eq(2, 1), call_current.clone()]),
        &[(4, Int(0))],
    );
    action(
        &mut m,
        "RefuseSupersededResult",
        all([eq(4, 1), eq(2, 1), call_current.clone().negate()]),
        &[(4, Int(0)), (2, Int(0))],
    );
    if b {
        // Without the completion recheck a superseded generation's result is delivered.
        action(
            &mut m,
            "DeliverWithoutGenerationCheck",
            all([eq(4, 1), eq(2, 1), call_current.negate()]),
            &[(4, Int(0)), (7, Int(1))],
        );
    }
    no_bad(&mut m, 7);
    safe(
        &mut m,
        "NoConnectionSurvivesDisable",
        implies(all([eq(1, 0), eq(6, 0)]), eq(2, 0)),
    );
    m
}

// One receiver, one immutable digest. Other pins use disjoint directories.
// Only the atomic link publishes bytes. A failed or cancelled pull starts over.
pub fn plugin_staging(b: bool) -> Model {
    let mut m = model(
        "PluginStaging",
        b,
        &[
            ("signed_pin", 1, 0),
            ("matching_bytes", 1, 0),
            ("published", 1, 0),
            ("published_verified", 1, 0),
        ],
    );
    action(&mut m, "VerifyManifest", eq(0, 0), &[(0, Int(1))]);
    action(&mut m, "VerifyBytes", eq(0, 1), &[(1, Int(1))]);
    action(&mut m, "CancelOrReject", eq(0, 1), &[(0, Int(0)), (1, Int(0))]);
    let ready = if b { eq(0, 1) } else { all([eq(0, 1), eq(1, 1)]) };
    action(
        &mut m,
        "Publish",
        all([ready, eq(2, 0)]),
        &[(2, Int(1)), (3, Var(1))],
    );
    safe(&mut m, "PublishedBytesVerified", implies(eq(2, 1), eq(3, 1)));
    m
}

// The hook shim's wait for a plugin decision (adapters/hook.rs, seat_socket
// HookDecide). The host's gate file lags the real blocking subscriptions; the
// shim waits only when the gate lists the event, at most three ticks (the
// ceiling minus a margin), while the host decides by tick two. The host may
// be lost at any point. One tick advances the shim's and the host's clocks.
pub fn plugin_hook_gate(b: bool) -> Model {
    let mut m = model(
        "PluginHookGate",
        b,
        &[
            ("blocking", 1, 0),
            ("gate", 1, 0),
            ("shim", 3, 0),
            ("clock", 3, 0),
            ("host", 3, 0),
            ("reply", 2, 0),
            ("plugin", 2, 0),
            ("fail_closed", 1, 0),
            ("exit", 2, 0),
        ],
    );
    // Enable/disable or re-trust changes the blocking subscriptions; the
    // host rewrites the gate file afterwards.
    action(&mut m, "GrantBlock", eq(0, 0), &[(0, Int(1))]);
    action(&mut m, "RevokeBlock", eq(0, 1), &[(0, Int(0))]);
    action(
        &mut m,
        "WriteGate",
        Var(1).eq(Var(0)).negate(),
        &[(1, Var(0))],
    );
    action(
        &mut m,
        "ChooseFailClosed",
        all([eq(2, 0), eq(7, 0)]),
        &[(7, Int(1))],
    );
    // Not listed: the unchanged fire-and-forget path, never a veto.
    action(
        &mut m,
        "ShimFastPath",
        all([eq(2, 0), eq(1, 0)]),
        &[(2, Int(3)), (8, Int(1))],
    );
    action(
        &mut m,
        "ShimAsks",
        all([eq(2, 0), eq(1, 1)]),
        &[(2, Int(2)), (4, Int(1))],
    );
    action(
        &mut m,
        "HostNoBlocker",
        all([eq(4, 1), eq(0, 0)]),
        &[(4, Int(2)), (5, Int(1))],
    );
    action(
        &mut m,
        "PluginAllows",
        all([eq(4, 1), eq(0, 1), eq(6, 0)]),
        &[(6, Int(1))],
    );
    action(
        &mut m,
        "PluginDenies",
        all([eq(4, 1), eq(0, 1), eq(6, 0)]),
        &[(6, Int(2))],
    );
    action(
        &mut m,
        "HostAccepts",
        all([eq(4, 1), ne(6, 0), Var(3).lt(Int(2))]),
        &[(4, Int(2)), (5, Var(6))],
    );
    let host_late = all([eq(4, 1), Var(3).lt(Int(2)).negate()]);
    action(
        &mut m,
        "HostTimeoutFailsOpen",
        all([host_late.clone(), eq(7, 0)]),
        &[(4, Int(2)), (5, Int(1))],
    );
    action(
        &mut m,
        "HostTimeoutFailsClosed",
        all([host_late, eq(7, 1)]),
        &[(4, Int(2)), (5, Int(2))],
    );
    action(
        &mut m,
        "HostLost",
        all([eq(2, 2), eq(4, 1).or(eq(4, 2))]),
        &[(4, Int(3))],
    );
    action(
        &mut m,
        "Tick",
        all([eq(2, 2), Var(3).lt(Int(3))]),
        &[(3, Var(3).plus(Int(1)))],
    );
    action(
        &mut m,
        "ShimReceives",
        all([eq(2, 2), eq(4, 2)]),
        &[(2, Int(3)), (8, Var(5))],
    );
    // The broken control waits for the reply without a bound.
    if !b {
        let expired = all([eq(2, 2), eq(3, 3), ne(4, 2)]);
        action(
            &mut m,
            "ShimTimeoutFailsOpen",
            all([expired.clone(), eq(7, 0)]),
            &[(2, Int(3)), (8, Int(1))],
        );
        action(
            &mut m,
            "ShimTimeoutFailsClosed",
            all([expired, eq(7, 1)]),
            &[(2, Int(3)), (8, Int(2))],
        );
    }
    safe(
        &mut m,
        "DenyOnlyByPluginOrPolicy",
        implies(eq(8, 2), eq(6, 2).or(eq(7, 1))),
    );
    safe(&mut m, "FastPathNeverVetoes", implies(eq(4, 0), ne(8, 2)));
    safe(&mut m, "FastPathNeverWaits", implies(eq(4, 0), eq(3, 0)));
    m.responses.push(Response {
        name: "ShimAlwaysAnswers".into(),
        request: eq(2, 2),
        response: eq(2, 3),
    });
    // Time, the host and the shim progress; grants, loss and plugin replies do not.
    let mut fair = vec![];
    for (index, action) in m.actions.iter().enumerate() {
        if [
            "WriteGate",
            "HostNoBlocker",
            "HostAccepts",
            "HostTimeoutFailsOpen",
            "HostTimeoutFailsClosed",
            "Tick",
            "ShimReceives",
            "ShimTimeoutFailsOpen",
            "ShimTimeoutFailsClosed",
        ]
        .contains(&action.name.as_str())
        {
            fair.push(index);
        }
    }
    for index in fair {
        m.weak_fair.push(vec![index]);
    }
    m
}

// Plugin setup (plugins/setup.rs): status, then a login in a bare login
// terminal when not logged in, then status again. The login may start a
// child and may never end; its budget is three ticks. Ending the login ends
// its whole process group, and a result is recorded only for an unchanged pin.
// The login runs in a visible login row (logic.rs plugin_login): the row is
// open exactly while the login runs. Its setup job (the owner) can be lost
// with a stopped logic owner; the next owner's attach then ends the orphaned
// login's process group and closes its row (phase 5), and nothing is recorded.
pub fn plugin_setup(b: bool) -> Model {
    let mut m = model(
        "PluginSetup",
        b,
        &[
            ("phase", 5, 0),
            ("login", 1, 0),
            ("child", 1, 0),
            ("clock", 3, 0),
            ("pin_changed", 1, 0),
            ("recorded", 1, 0),
            ("bad", 1, 0),
            ("row", 1, 0),
            ("owner", 1, 1),
        ],
    );
    action(&mut m, "StartStatus", eq(0, 0), &[(0, Int(1))]);
    action(&mut m, "StatusLoggedIn", eq(0, 1), &[(0, Int(4))]);
    action(
        &mut m,
        "StatusLoggedOut",
        eq(0, 1),
        &[(0, Int(2)), (1, Int(1)), (3, Int(0)), (7, Int(1))],
    );
    action(
        &mut m,
        "LoginStartsChild",
        all([eq(0, 2), eq(1, 1)]),
        &[(2, Int(1))],
    );
    action(
        &mut m,
        "LoginExits",
        all([eq(0, 2), eq(1, 1)]),
        &[(1, Int(0))],
    );
    action(
        &mut m,
        "Tick",
        all([eq(0, 2), eq(1, 1), Var(3).lt(Int(3))]),
        &[(3, Var(3).plus(Int(1)))],
    );
    // The broken control ends only the login, not its process group (the
    // supervisor's bare-terminal group cleanup), on exit, at the budget and
    // when an orphaned login is cleaned up on attach.
    let end = |phase: i64| -> Vec<(usize, Expr)> {
        let mut updates = vec![(1, Int(0)), (7, Int(0)), (0, Int(phase))];
        if !b {
            updates.push((2, Int(0)));
        }
        updates
    };
    let ended = all([eq(0, 2), eq(8, 1), eq(1, 0).or(eq(3, 3))]);
    action(&mut m, "EndProcessGroup", ended, &end(3));
    action(
        &mut m,
        "LoseOwner",
        all([eq(0, 2), eq(8, 1)]),
        &[(8, Int(0))],
    );
    action(
        &mut m,
        "CleanUpOrphanOnAttach",
        all([eq(0, 2), eq(8, 0)]),
        &end(5),
    );
    action(&mut m, "StatusAgain", eq(0, 3), &[(0, Int(4))]);
    action(&mut m, "Retrust", eq(4, 0), &[(4, Int(1))]);
    action(
        &mut m,
        "RecordCurrentPin",
        all([eq(0, 4), eq(5, 0), eq(4, 0), eq(8, 1)]),
        &[(5, Int(1))],
    );
    no_bad(&mut m, 6);
    safe(
        &mut m,
        "NoProcessOutlivesTheLogin",
        implies(Var(0).lt(Int(3)).negate(), all([eq(1, 0), eq(2, 0)])),
    );
    safe(&mut m, "LoginWithinBudget", Var(3).le(Int(3)));
    safe(
        &mut m,
        "RowOpenOnlyWhileLoginRuns",
        implies(eq(7, 1), eq(0, 2)),
    );
    safe(
        &mut m,
        "NothingRecordedWithoutOwner",
        implies(eq(5, 1), eq(8, 1)),
    );
    m
}

#[cfg(test)]
#[test]
fn dream_read_prepare_purpose_has_reachable_start_and_broken_hello() {
    use bboxy450_tlc::build::family;
    let output = std::env::var_os("BBOXY_DREAM_READ_PREPARE_MODELS");
    let mut manifest = String::new();
    for (model, expected) in family(dream_read_prepare) {
        let checked = model.check(1_000).unwrap();
        assert_eq!(checked.violations.is_empty(), expected == "pass");
        assert!(checked.states.iter().any(|s| s[1] == 1 && s[4] == 1));
        if let Some(root) = output.as_deref().map(std::path::Path::new) {
            std::fs::create_dir_all(root).unwrap();
            bboxy450_tlc::corpus::export(model, expected, root, &mut manifest).unwrap();
        }
    }
    if let Some(root) = output.as_deref().map(std::path::Path::new) {
        std::fs::write(root.join("manifest.tsv"), manifest).unwrap();
    }
}
