// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
use crate::{Diagnostic, Report, Summary, ast::*, eval::*, lower, parser, types};
use std::collections::BTreeSet;

pub(crate) fn check(source: &str, resolver: Option<&crate::Resolver>) -> Report {
    let spec = match parser::parse_with(source, resolver) {
        Ok(s) => s,
        Err(diagnostics) => {
            return Report {
                records: vec![],
                diagnostics,
            };
        }
    };
    let s = &spec;
    let mut summary = Summary {
        kind: "spec",
        name: s.name.text.clone(),
        intent: s.intent.clone(),
        domains: s
            .enums
            .iter()
            .map(|d| (d.name.text.clone(), d.members.len()))
            .collect(),
        states: 0,
        transitions: 0,
        invariants: s
            .invariants
            .iter()
            .map(|i| (i.name.text.clone(), i.text.clone()))
            .collect(),
        assumptions: s
            .assumptions
            .iter()
            .map(|a| (a.name.text.clone(), a.text.clone()))
            .collect(),
        properties: s
            .properties
            .iter()
            .map(|p| (p.name.text.clone(), p.text.clone()))
            .collect(),
        theorems: s
            .invariants
            .iter()
            .filter(|i| i.theorem)
            .map(|i| i.name.text.clone())
            .collect(),
        scenarios: s.scenarios.len(),
        open: s
            .opens
            .iter()
            .map(|o| (o.name.text.clone(), o.text.clone()))
            .collect(),
    };
    // Module identity is parsed here; filesystem/import resolution belongs to the next version.
    let _module = &s.module;
    let mut diagnostics = well_formed(s);
    if diagnostics.is_empty() {
        diagnostics = model(s, &mut summary)
    }
    if diagnostics.is_empty() {
        diagnostics = scenarios(s, |_, _| {})
    }
    if diagnostics.is_empty() {
        diagnostics = completeness(s)
    }
    Report {
        records: vec![summary],
        diagnostics: expanded(s, diagnostics),
    }
}
/// Names the define or table a diagnostic at its use site came through.
fn expanded(s: &Spec, mut diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    for d in &mut diagnostics {
        let here = |pos: &Pos| pos.line == d.line && pos.column == d.column;
        if let Some((_, what)) = s.expansions.iter().find(|(pos, _)| here(pos)) {
            d.message = format!("{} (in {what}, expanded here)", d.message);
        }
    }
    diagnostics
}
/// Names, types, totality and steps: everything a machine needs to have one meaning.
fn well_formed(s: &Spec) -> Vec<Diagnostic> {
    let mut diagnostics = types::names(s);
    if diagnostics.is_empty() {
        diagnostics = types::types(s)
    }
    if diagnostics.is_empty() {
        diagnostics = argument_bounds(s)
    }
    if diagnostics.is_empty() {
        diagnostics = totality(s)
    }
    if diagnostics.is_empty() {
        diagnostics = steps(s)
    }
    diagnostics
}
/// A well-formed spec, or the diagnostics that say why it has no single meaning.
pub(crate) fn load(
    source: &str,
    resolver: Option<&crate::Resolver>,
) -> Result<Spec, Vec<Diagnostic>> {
    let spec = parser::parse_with(source, resolver)?;
    let diagnostics = well_formed(&spec);
    if diagnostics.is_empty() {
        Ok(spec)
    } else {
        Err(expanded(&spec, diagnostics))
    }
}
/// Replays recorded steps against a sound spec, as one more scenario.
pub(crate) fn replay(source: &str, trace: &str, observe: impl FnMut(&Spec, &State)) -> Report {
    let report = check(source, None);
    if !report.is_sound() {
        return report;
    }
    let mut spec = load(source, None).expect("sound");
    let diagnostics = match parser::parse_trace(trace, &spec.name.text) {
        Err(diagnostics) => diagnostics,
        Ok(mut steps) => {
            parser::expand_steps(&spec, &mut steps);
            // Only the trace is checked: the spec's own scenarios already hold.
            spec.scenarios = vec![Scenario {
                name: "the recorded trace".into(),
                pos: Pos { line: 1, column: 1 },
                steps,
            }];
            let mut diagnostics = types::names(&spec);
            // Dropping the spec's scenarios can leave a declaration only they used.
            diagnostics.retain(|d| d.code != "X203");
            if diagnostics.is_empty() {
                diagnostics = types::types(&spec)
            }
            if diagnostics.is_empty() {
                diagnostics = scenarios(&spec, observe)
            }
            diagnostics
        }
    };
    Report {
        records: report.records,
        diagnostics,
    }
}
fn too_large(s: &Spec, pos: Pos) -> Diagnostic {
    diagnostic(
        s,
        pos,
        "X603",
        "the finite state/argument space exceeds the checking limit",
        "reduce the finite domains or state variables",
    )
}
fn universe(s: &Spec) -> Option<Vec<State>> {
    product(
        s,
        &s.fields
            .iter()
            .map(|f| f.ty.kind.clone())
            .collect::<Vec<_>>(),
        VALUATIONS,
    )
}
fn args(s: &Spec, h: &Handler) -> Option<Vec<Vec<Value>>> {
    let ev = s
        .events
        .iter()
        .find(|e| e.name.text == h.event.text)
        .expect("checked event");
    product(
        s,
        &ev.params
            .iter()
            .map(|p| p.ty.kind.clone())
            .collect::<Vec<_>>(),
        VALUATIONS,
    )
}
// Check value-dependent bounded argument types without requiring unbounded enumeration.
// Oversized universes are rejected by the totality limit immediately after this group.
fn argument_bounds(s: &Spec) -> Vec<Diagnostic> {
    let Some(states) = universe(s) else {
        return vec![];
    };
    for inv in &s.invariants {
        for state in &states {
            if let Err(error) = eval(s, &inv.expr, state, &vec![], Some(&Ty::Bool)) {
                return vec![diagnostic(
                    s,
                    inv.expr.pos,
                    "X301",
                    error,
                    "keep invariant arithmetic within the supported integer range",
                )];
            }
        }
    }
    for h in &s.handlers {
        let Some(args) = args(s, h) else { continue };
        if states
            .len()
            .checked_mul(args.len())
            .is_none_or(|n| n > VALUATIONS)
        {
            continue;
        }
        for state in &states {
            for a in &args {
                let p = bindings(s, h, a);
                let Ok(selected) = selected(s, h, state, &p) else {
                    continue;
                };
                for ci in selected {
                    for stmt in &h.cases[ci].stmts {
                        if let StmtKind::Emit(call) = &stmt.kind {
                            let signature = s
                                .effects
                                .iter()
                                .find(|e| e.name.text == call.name.text)
                                .expect("checked effect");
                            for (expr, param) in call.args.iter().zip(&signature.params) {
                                if !eval(s, expr, state, &p, Some(&param.ty.kind))
                                    .is_ok_and(|value| in_range(s, &value, &param.ty.kind))
                                {
                                    return vec![diagnostic(
                                        s,
                                        expr.pos,
                                        "X303",
                                        format!(
                                            "argument {} of {} is outside its declared type at {}",
                                            param.name.text,
                                            call.name.text,
                                            describe(s, state, &p)
                                        ),
                                        "guard the effect or pass an argument within its declared type",
                                    )];
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    vec![]
}
fn totality(s: &Spec) -> Vec<Diagnostic> {
    let Some(states) = universe(s) else {
        return vec![too_large(s, s.name.pos)];
    };
    let mut ds = vec![];
    for h in &s.handlers {
        let Some(args) = args(s, h) else {
            return vec![too_large(s, h.event.pos)];
        };
        if states
            .len()
            .checked_mul(args.len())
            .is_none_or(|n| n > VALUATIONS)
        {
            return vec![too_large(s, h.event.pos)];
        }
        let mut overlap = false;
        let mut gap = false;
        for state in &states {
            for a in &args {
                let p = bindings(s, h, a);
                match selected(s, h, state, &p) {
                    Ok(cases) if cases.len() > 1 && !overlap => {
                        overlap = true;
                        ds.push(diagnostic(
                            s,
                            h.event.pos,
                            "X401",
                            format!(
                                "{} selects multiple cases at {}",
                                h.event.text,
                                describe(s, state, &p)
                            ),
                            "make the case guards disjoint",
                        ))
                    }
                    Ok(cases) if cases.is_empty() && !gap => {
                        gap = true;
                        ds.push(diagnostic(
                            s,
                            h.event.pos,
                            "X402",
                            format!(
                                "{} selects no case at {}",
                                h.event.text,
                                describe(s, state, &p)
                            ),
                            "cover the missing values or add an otherwise case",
                        ))
                    }
                    Err(e) => {
                        return vec![diagnostic(
                            s,
                            h.event.pos,
                            "X301",
                            e,
                            "keep guard arithmetic within the supported integer range",
                        )];
                    }
                    _ => {}
                }
            }
        }
    }
    ds
}
fn steps(s: &Spec) -> Vec<Diagnostic> {
    let mut ds = vec![];
    for h in &s.handlers {
        for c in &h.cases {
            let mut assigned = BTreeSet::new();
            for stmt in &c.stmts {
                if let StmtKind::Assign(n, _, _) = &stmt.kind
                    && !assigned.insert(&n.text)
                {
                    ds.push(diagnostic(
                        s,
                        stmt.pos,
                        "X501",
                        format!("{} assigns {} twice", c.name.text, n.text),
                        "assign each state variable at most once per case",
                    ))
                }
            }
            if let (Some((_, pos)), false) = (c.fair, matches!(c.outcome, Outcome::Accept)) {
                ds.push(diagnostic(
                    s,
                    pos,
                    "X505",
                    format!(
                        "case {} is fair but rejects or ignores its event",
                        c.name.text
                    ),
                    "promise fairness only for a case that accepts the event",
                ))
            }
            if !matches!(c.outcome, Outcome::Accept) && !c.stmts.is_empty() {
                ds.push(diagnostic(
                    s,
                    c.name.pos,
                    "X502",
                    "a rejected or ignored case updates state or emits an effect",
                    "remove the updates and effects or accept the event",
                ))
            }
        }
    }
    if !ds.is_empty() {
        return ds;
    }
    let states = universe(s).expect("totality bounded");
    for h in &s.handlers {
        let mut noops = BTreeSet::new();
        for a in args(s, h).expect("totality bounded") {
            let p = bindings(s, h, &a);
            for state in &states {
                let ci = selected(s, h, state, &p).expect("totality checked")[0];
                if !noops.contains(&ci)
                    && let Ok(Decision::Accepted(next, effects)) = apply(s, &h.cases[ci], state, &p)
                    && next == *state
                    && effects.is_empty()
                {
                    noops.insert(ci);
                    ds.push(diagnostic(s,h.cases[ci].name.pos,"X503",format!("accepting case {} changes nothing and emits nothing at {}",h.cases[ci].name.text,describe(s,state,&p)),"ignore this event or make the accepted step change state or emit an effect"));
                }
            }
        }
    }
    ds
}
fn explore(s: &Spec) -> Result<(bboxy450_tlc::Model, bboxy450_tlc::Report), Diagnostic> {
    let model = lower::model(s).map_err(|message| {
        diagnostic(
            s,
            s.name.pos,
            "X602",
            message,
            "keep updates within the declared variable ranges",
        )
    })?;
    let graph = model.check(STATES).map_err(|message| {
        diagnostic(
            s,
            s.name.pos,
            if message.contains("limit") {
                "X603"
            } else {
                "X602"
            },
            message,
            "reduce the bounds or keep updates within their declared ranges",
        )
    })?;
    Ok((model, graph))
}

fn model(s: &Spec, summary: &mut Summary) -> Vec<Diagnostic> {
    let (m, graph) = match explore(s) {
        Ok(result) => result,
        Err(diagnostic) => return vec![diagnostic],
    };
    let steps = Steps::of(s);
    summary.states = graph.states.len();
    summary.transitions = graph.edges.iter().map(Vec::len).sum();
    let trace = |path: &[usize]| steps.trace(s, &graph, path);
    let ds: Vec<_> = graph
        .violations
        .iter()
        .filter_map(|v| {
            s.invariants
                .iter()
                .find(|i| i.name.text == v.property)
                .map(|inv| {
                    let trace = trace(&v.prefix);
                    diagnostic(
                        s,
                        inv.name.pos,
                        "X601",
                        format!(
                            "invariant {} \"{}\" is false at {{{}}}; shortest trace: {}",
                            inv.name.text,
                            inv.text,
                            show_state(
                                s,
                                &lower::unflatten(
                                    s,
                                    &graph.states[*v.prefix.last().expect("a violating state")]
                                )
                            ),
                            if trace.is_empty() {
                                "initial state"
                            } else {
                                &trace
                            }
                        ),
                        "repair the transition to uphold the invariant",
                    )
                })
        })
        .collect();
    if !ds.is_empty() {
        return ds;
    }
    // One counterexample per property: its other binder values usually repeat it.
    let ds: Vec<_> = s
        .properties
        .iter()
        .filter_map(|p| {
            let v = graph.violations.iter().find(|v| {
                !v.cycle.is_empty() && v.property.split('(').next() == Some(p.name.text.as_str())
            })?;
            let prefix = trace(&v.prefix);
            Some(diagnostic(
                s,
                p.name.pos,
                "X651",
                format!(
                    "property {} \"{}\" is false: after {} the fair loop {} never reaches the response",
                    v.property,
                    p.text,
                    if prefix.is_empty() {
                        "the initial state"
                    } else {
                        &prefix
                    },
                    trace(&v.cycle)
                ),
                "mark the case that makes progress `fair weak` or `fair strong` when the scheduler guarantees it. Change the property only when the requirement changes",
            ))
        })
        .collect();
    if !ds.is_empty() {
        return ds;
    }
    // Explicit rejected and ignored self-loops also count as taking a case.
    let mut ds = vec![];
    let mut taken = BTreeSet::new();
    for edges in &graph.edges {
        for edge in edges {
            let suffix = m.actions[edge.action]
                .name
                .rsplit('#')
                .next()
                .expect("action case");
            taken.insert(suffix.to_string());
        }
    }
    for (hi, h) in s.handlers.iter().enumerate() {
        for (ci, c) in h.cases.iter().enumerate() {
            if !taken.contains(&format!("{hi}:{ci}")) {
                ds.push(diagnostic(
                    s,
                    c.name.pos,
                    "X701",
                    format!("case {} is never taken from a reachable state", c.name.text),
                    "remove the case or make its guard reachable",
                ))
            }
        }
    }
    let states = universe(s).expect("totality bounded");
    for inv in &s.invariants {
        if states
            .iter()
            .all(|st| eval(s, &inv.expr, st, &vec![], Some(&Ty::Bool)).is_ok_and(|v| v.truth()))
        {
            ds.push(diagnostic(
                s,
                inv.name.pos,
                "X702",
                format!(
                    "invariant {} cannot be false in any state of the declared types",
                    inv.name.text
                ),
                "state a property that excludes some typed states",
            ))
        }
    }
    for p in &s.properties {
        for (params, label) in lower::property_instances(s, p) {
            if !graph.states.iter().any(|flat| {
                eval(
                    s,
                    &p.request,
                    &lower::unflatten(s, flat),
                    &params,
                    Some(&Ty::Bool),
                )
                .is_ok_and(|v| v.truth())
            }) {
                ds.push(diagnostic(
                    s,
                    p.request.pos,
                    "X703",
                    format!(
                        "property {}{label} is never requested in a reachable state",
                        p.name.text
                    ),
                    "state a request that some reachable state satisfies",
                ))
            }
        }
    }
    ds
}
fn scenarios(s: &Spec, mut observe: impl FnMut(&Spec, &State)) -> Vec<Diagnostic> {
    let mut ds = vec![];
    for scenario in &s.scenarios {
        let mut state = initial(s).expect("checked initial");
        for step_ in &scenario.steps {
            match step_ {
                ScenarioStep::Expect(e) => {
                    if !eval(s, e, &state, &vec![], Some(&Ty::Bool)).is_ok_and(|v| v.truth()) {
                        ds.push(diagnostic(
                            s,
                            e.pos,
                            "X802",
                            format!("expect is false in scenario {}", scenario.name),
                            "correct the expectation or the preceding steps",
                        ));
                        break;
                    }
                }
                ScenarioStep::Call {
                    call,
                    outcome,
                    effects,
                } => {
                    let h = s
                        .handlers
                        .iter()
                        .find(|h| h.event.text == call.name.text)
                        .expect("checked handler");
                    let ev = s
                        .events
                        .iter()
                        .find(|e| e.name.text == call.name.text)
                        .expect("checked event");
                    let a = call
                        .args
                        .iter()
                        .zip(&ev.params)
                        .map(|(e, p)| eval(s, e, &state, &vec![], Some(&p.ty.kind)))
                        .collect::<Result<Vec<_>, _>>();
                    let a = match a {
                        Ok(a)
                            if a.iter()
                                .zip(&ev.params)
                                .all(|(v, p)| in_range(s, v, &p.ty.kind)) =>
                        {
                            a
                        }
                        _ => {
                            ds.push(diagnostic(
                                s,
                                call.name.pos,
                                "X303",
                                "an event argument is outside its declared type",
                                "pass arguments within the event's declared types",
                            ));
                            break;
                        }
                    };
                    let result = step(s, h, &state, &a).map(|(_, d)| d);
                    let expected_effects = effects
                        .iter()
                        .map(|e| call_effect(s, e, &state, &vec![]))
                        .collect::<Result<Vec<_>, _>>();
                    if expected_effects.is_err() {
                        ds.push(diagnostic(
                            s,
                            call.name.pos,
                            "X303",
                            "an expected effect argument is outside its declared type",
                            "pass arguments within the effect's declared types",
                        ));
                        break;
                    }
                    let matched = match (&result, outcome, &expected_effects) {
                        (Ok(Decision::Accepted(_, actual)), Outcome::Accept, Ok(expected)) => {
                            actual == expected
                        }
                        (Ok(Decision::Rejected(r)), Outcome::Reject(n), _)
                        | (Ok(Decision::Ignored(r)), Outcome::Ignore(n), _) => {
                            *r == n.text && effects.is_empty()
                        }
                        _ => false,
                    };
                    if !matched {
                        ds.push(diagnostic(s,call.name.pos,"X801",format!("{} has a different outcome or effects in scenario {}; observed {}",call.name.text,scenario.name,show_decision(s,&result)),"write the actual outcome and exact emitted effects or repair the event"));
                        break;
                    }
                    if let Ok(Decision::Accepted(next, _)) = result {
                        state = next
                    }
                }
            }
        }
        if ds.is_empty() {
            observe(s, &state);
        }
    }
    ds
}
fn completeness(s: &Spec) -> Vec<Diagnostic> {
    let mut ds = vec![];
    if s.intent.trim().is_empty() {
        ds.push(diagnostic(
            s,
            s.name.pos,
            "X901",
            "intent is missing or empty",
            "add a nonempty intent string",
        ))
    }
    // A spec that declares only enums is a vocabulary for others to import:
    // it has no machine to hold an invariant or run a scenario.
    if types::is_vocabulary(s) {
        return ds;
    }
    if s.invariants.is_empty() {
        ds.push(diagnostic(
            s,
            s.name.pos,
            "X902",
            "the spec has no invariant",
            "state at least one nonvacuous safety invariant",
        ))
    }
    if s.scenarios.is_empty() {
        ds.push(diagnostic(
            s,
            s.name.pos,
            "X903",
            "the spec has no scenario",
            "add a checked event trace and expectations",
        ))
    }
    ds
}

/// The model's actions in order, one per event instance and case: the event
/// call and the case it takes, so a trace reads in the spec's own words.
struct Steps(Vec<String>);
impl Steps {
    fn of(s: &Spec) -> Self {
        let mut labels = vec![];
        for (hi, args) in instances(s).expect("the model was built") {
            let handler = &s.handlers[hi];
            let event = s
                .events
                .iter()
                .find(|e| e.name.text == handler.event.text)
                .expect("checked event");
            let call = show_call(s, event, &args);
            for case in &handler.cases {
                labels.push(format!("{call} takes {}", case.name.text));
            }
        }
        Self(labels)
    }
    /// An edge's event and case: `Coin takes pay`.
    fn label(&self, edge: &bboxy450_tlc::Edge) -> &str {
        &self.0[edge.action]
    }
    /// One step: `Coin takes pay (latch = Gate.Open, coins = 1)`. Only the
    /// fields the step changes are named.
    fn step(
        &self,
        s: &Spec,
        graph: &bboxy450_tlc::Report,
        from: usize,
        edge: &bboxy450_tlc::Edge,
    ) -> String {
        let before = lower::unflatten(s, &graph.states[from]);
        let after = lower::unflatten(s, &graph.states[edge.to]);
        let changed = s
            .fields
            .iter()
            .zip(before.iter().zip(&after))
            .filter(|(_, (b, a))| b != a)
            .map(|(f, (_, a))| format!("{} = {}", f.name.text, show(s, a, &f.ty.kind)))
            .collect::<Vec<_>>();
        format!("{} ({})", self.label(edge), changed.join(", "))
    }
    /// The steps along a path of states; a repeated state is an implicit stutter.
    fn trace(&self, s: &Spec, graph: &bboxy450_tlc::Report, path: &[usize]) -> String {
        path.windows(2)
            .map(|w| {
                graph.edges[w[0]]
                    .iter()
                    .find(|e| e.to == w[1] && w[0] != w[1])
                    .map_or_else(
                        || "(nothing happens)".to_owned(),
                        |edge| self.step(s, graph, w[0], edge),
                    )
            })
            .collect::<Vec<_>>()
            .join(" -> ")
    }
}

/// A machine's reachable graph drawn as a Mermaid statechart: every state, and
/// every step that changes one labelled with its event and case. States where
/// an invariant is false are marked `bad`. Past `max` states only the counts
/// are given.
// Inspired by Lauren Tan's talk "All Code Is Slop (Except Mine)".
pub(crate) fn chart(s: &Spec, max: usize) -> Result<crate::Statechart, Diagnostic> {
    use crate::render::mermaid_label;

    let (_, graph) = explore(s)?;
    let violated: Vec<String> = graph
        .violations
        .iter()
        .filter(|v| v.cycle.is_empty())
        .map(|v| v.property.clone())
        .collect();
    let changing = |from: usize| graph.edges[from].iter().filter(move |e| e.to != from);
    let transitions = (0..graph.states.len()).map(|i| changing(i).count()).sum();
    let mermaid = (graph.states.len() <= max).then(|| {
        let steps = Steps::of(s);
        let invariants = s
            .invariants
            .iter()
            .filter(|inv| violated.contains(&inv.name.text))
            .collect::<Vec<_>>();
        let mut out = String::from("flowchart TD\n");
        for (i, state) in graph.states.iter().enumerate() {
            let state = lower::unflatten(s, state);
            // The checker reports the first violation of each invariant. The
            // diagram marks every reachable state where one is false.
            let bad = invariants.iter().any(|inv| {
                !eval(s, &inv.expr, &state, &vec![], Some(&Ty::Bool))
                    .expect("checked invariant")
                    .truth()
            });
            let text = mermaid_label(&show_state(s, &state));
            let (open, close) = if i == 0 { ("([", "])") } else { ("[", "]") };
            let class = if bad { ":::bad" } else { "" };
            out.push_str(&format!("    q{i}{open}\"{text}\"{close}{class}\n"));
        }
        for from in 0..graph.states.len() {
            for edge in changing(from) {
                let text = mermaid_label(steps.label(edge));
                out.push_str(&format!("    q{from} -->|\"{text}\"| q{}\n", edge.to));
            }
        }
        if !violated.is_empty() {
            out.push_str("    classDef bad stroke:#c62828,stroke-width:3px\n");
        }
        out
    });
    Ok(crate::Statechart {
        mermaid,
        states: graph.states.len(),
        transitions,
        violated,
    })
}

/// Compile the checked end of a trace into JSON. No modeled effect is run.
pub fn next(source: &str, trace: &str) -> Result<String, Report> {
    use crate::quote;
    let mut output = String::new();
    let report = replay(source, trace, |s, state| {
        let mut choices = Vec::new();
        for (hi, args) in instances(s).expect("checked event domains") {
            let h = &s.handlers[hi];
            let event = s
                .events
                .iter()
                .find(|e| e.name.text == h.event.text)
                .expect("checked event");
            let (i, decision) = step(s, h, state, &args).expect("checked transition");
            let outcome = match &decision {
                Decision::Accepted(..) => "accepted",
                Decision::Rejected(_) => "rejected",
                Decision::Ignored(_) => "ignored",
            };
            choices.push(format!(
                r#"{{"call":{},"case":{},"outcome":"{}","result":{}}}"#,
                quote(&show_call(s, event, &args)),
                quote(&h.cases[i].name.text),
                outcome,
                quote(&show_decision(s, &Ok(decision)))
            ));
        }
        output = format!(
            r#"{{"intent":{},"state":{},"choices":[{}]}}"#,
            quote(&s.intent),
            quote(&show_state(s, state)),
            choices.join(",")
        );
    });
    if report.is_sound() {
        Ok(output)
    } else {
        Err(report)
    }
}
