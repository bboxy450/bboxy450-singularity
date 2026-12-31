// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
//! Built-in document dictionary. Paths are conventions; write authority remains host policy.

use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct DocumentType {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub purpose: &'static str,
    pub path: &'static str,
    pub writing: &'static str,
}

pub const DOCUMENT_TYPES: &[DocumentType] = &[
    DocumentType {
        kind: "concern",
        purpose: "An ongoing area of care or responsibility that gives work its purpose. It records what is at stake and links the work and evidence that address it.",
        path: "concerns/<slug>.md",
        writing: "Name what matters, to whom, what is at stake, and what would show it is being addressed. Link related decisions, specs, epics, tasks and evidence; the concern may remain active after individual tasks finish. Requires Oracle authority.",
    },
    DocumentType {
        kind: "epic",
        purpose: "An outcome spanning several specifications and tasks. It groups the work needed to achieve that outcome.",
        path: "epics/<slug>.den",
        writing: "Name the affected users and the outcome they need. Link child specs and tasks to the acceptance criteria they cover. Create open and unassigned with Oracle authority; use task_* for assignment and lifecycle. Written in Den (crate bboxy450-den) and checked on write: pass the Den source as the body with frontmatter holding only type; den_check checks a file.",
    },
    DocumentType {
        kind: "spec",
        purpose: "A design and behavioral contract for one concern. It states what must be built and how acceptance will be checked.",
        path: "specs/<slug>.den",
        writing: "State the product problem in intent. Outline the high-level design, interfaces, constraints and failure cases. For each risky assumption give an acceptance example and the observation that would disprove it. Cite the concern, decisions and research. Requires Oracle authority. Written in Den (crate bboxy450-den) and checked on write: pass the Den source as the body with frontmatter holding only type; den_check checks a file.",
    },
    DocumentType {
        kind: "task",
        purpose: "One scoped assignment with an owner, boundaries and a verification command. It tracks implementation through reporting and acceptance.",
        path: "tasks/<date>-<slug>.den",
        writing: "For the same outcome, fetch and refine the live task with its current ref and etag. Accepted and closed tasks are frozen. Create a continuation with a top-level link to the earlier task. See knowledge_orient().den.history. The delegator updates acceptance and keeps a progress log in the brief. Reread the task and linked specs after amendments and before reporting. In the brief link the spec or state the problem, intended outcome and design boundary. Provide allowed_paths and acceptance criteria. Choose a verify command that catches the original failure and say what result would refute the assumption. For a provider-allocated blank, open, unowned task, fetch its ref and etag, then initialize only its brief, verify and allowed_paths with knowledge_write; the host sets the delegator and swarm before task_delegate. Existing ownership or a populated brief cannot be adopted. Oracle creates open and unassigned; use task_delegate, task_report and task_accept for lifecycle. An assignee may update only its permitted report fields through knowledge_write. Written in Den (crate bboxy450-den) and checked on write: pass the Den source as the body with frontmatter holding only type; den_check checks a file.",
    },
    DocumentType {
        kind: "bug",
        purpose: "A reproducible defect in expected behavior. It connects the failure to affected specifications, invariants and repair work.",
        path: "bugs/<slug>.den",
        writing: "Record reproduction steps, expected and actual behavior, and evidence. Oracle creates open and unassigned; assignment, reports and lifecycle use task_*. Written in Den at the .den path: the host generates it from frontmatter and body, or takes the Den source as the body.",
    },
    DocumentType {
        kind: "note",
        purpose: "General knowledge worth retaining, including runbooks, observations and supporting evidence. Use it when a more specific document type does not fit.",
        path: "notes/<slug>.md",
        writing: "Write the useful context and sources; link related records. Workers and Oracles may create and update notes.",
    },
    DocumentType {
        kind: "invariant",
        purpose: "A property that must hold before and after changes. It includes an executable check and the cost of violating the property.",
        path: "invariants/<slug>.den",
        writing: "State the property, check command, successful exit status and cost of failure; link constrained specs. Requires Oracle authority. Written in Den at the .den path: the host generates it from frontmatter and body, or takes the Den source as the body.",
    },
    DocumentType {
        kind: "artifact",
        purpose: "A record of a produced file, commit, release or other output. It preserves responsibility, provenance and links to the work that produced it.",
        path: "artifacts/<slug>.md",
        writing: "Artifacts describe committed checkpoints, not work in progress. Use knowledge_commit for document checkpoints or commit source changes with Git. Generated artifact records and provenance are derived views; do not recursively checkpoint them. Use artifact_claim and artifact_release for responsibility; claims, observations and protected lineage fields cannot be set through generic knowledge_write.",
    },
    DocumentType {
        kind: "decision",
        purpose: "A durable record of a choice, its alternatives and rationale. It explains why the resulting design or policy exists.",
        path: "decisions/<slug>.den",
        writing: "Record alternatives, choice, reasons and date; link the affected proposal or spec. Create with this unnumbered path; the Index returns decisions/d<number>-<slug>.den. Requires Oracle authority. Written in Den at the .den path: the host generates it from frontmatter and body, or takes the Den source as the body.",
    },
    DocumentType {
        kind: "proposal",
        purpose: "A design offered for review before a decision is made. It records motivation, alternatives and unresolved questions.",
        path: "proposals/<slug>.den",
        writing: "Describe motivation, proposed design, alternatives and open questions; link review comments and the eventual decision. Requires Oracle authority. Written in Den at the .den path: the host generates it from frontmatter and body, or takes the Den source as the body.",
    },
    DocumentType {
        kind: "comment",
        purpose: "One review remark about a particular document version. It preserves a question, objection, suggestion or approval with its context.",
        path: "comments/<date>-<slug>.md",
        writing: "Set on to the reviewed document, on_digest to its digest, anchor to the reviewed section and kind to question, objection, suggestion or approval. Workers and Oracles may write comments.",
    },
    DocumentType {
        kind: "research",
        purpose: "Findings supported by precise source references. It supplies evidence for specifications and decisions.",
        path: "research/<slug>.md",
        writing: "Record file:line and source references with the facts they establish. Use parent/children for a research tree, derived_from for origins, and links with rel used or evidence for sources.",
    },
    DocumentType {
        kind: "grimoire",
        purpose: "A Den graph of checked steps.",
        path: "grimoire/<slug>.den",
        writing: "Declare intent and named step blocks with run, optional needs, gives and check. Reference an input as Step.port. For named swarms and seats see grimoire_orient and standalone e-den.",
    },
    DocumentType {
        kind: "principle",
        purpose: "An engineering principle distilled from evidence.",
        path: "principles/<slug>.den",
        writing: "State essence, scope, counterexample and witness. Pin the sources with evidence and retest each application.",
    },
    DocumentType {
        kind: "recipe",
        purpose: "A reusable procedure for achieving a particular purpose with a tool or workflow. It gives people and harnesses practical steps, examples and a way to check the result.",
        path: "recipes/<slug>.md",
        writing: "State the goal, prerequisites, inputs, steps, examples, expected result and verification. Name the tools and permissions needed, plus common failures and recovery steps. A recipe may describe any tool or workflow; reading it grants no execution authority. Requires Oracle authority to write through MCP.",
    },
    DocumentType {
        kind: "skill",
        purpose: "Repository-crafted guidance a harness loads into its context for a kind of work. Served by skill_list, skill_search and skill_read, with signed revisions and provenance like any document, so skills can be improved from evidence.",
        path: "skills/<name>/SKILL.md",
        writing: "Agent Skills format: frontmatter name (lowercase words joined by hyphens, equal to the directory name) and description (when to use it), then concise Markdown instructions. Link the reports or research that motivated a revision with derived_from. A roles: [executor, oracle] list (role name or class) limits which seats see it; seats reach skills through MCP and their launch, never a repository link. A skill grants no authority. Requires Oracle authority to write through MCP.",
    },
    DocumentType {
        kind: "e2e",
        purpose: "An end-to-end acceptance record for one promised user-facing function. It records the procedure, observed result and coverage gaps.",
        path: "e2e/<slug>.den",
        writing: "Provide function, group, steps, expected, status, coverage, last_run, result, run_by and evidence. Name missing checks for partial coverage and link failing or partial results to repair tasks. Written in Den at the .den path: the host generates it from frontmatter and body, or takes the Den source as the body.",
    },
    DocumentType {
        kind: "report",
        purpose: "An append-only record of completed work and its verification evidence. Corrections preserve the earlier report and identify what they supersede.",
        path: "reports/YYYY-MM-DD-<slug>.den",
        writing: "Set task to a [[task locator]] or #N, author to your authenticated seat:ULID (never its display name), created to a timestamp such as 2026-11-05T15:00:00Z, commits to a list of full commit SHAs (possibly empty), and verify to an object with command and integer exit_code. Record changes and compare each expected outcome with observed evidence. Name untested assumptions and gaps. Use task_report to hand it back. Create a new report with supersedes for corrections. Written in Den at the .den path: the host generates it from frontmatter and body, or takes the Den source as the body.",
    },
    DocumentType {
        kind: "interface",
        purpose: "A contract between components or subsystems. It defines the data, operations and obligations at their boundary.",
        path: "interfaces/<slug>.den",
        writing: "Identify the participants, data and operation shapes, ownership, ordering, errors and compatibility rules. Link the relevant specs and verification evidence. Requires Oracle authority. Written in Den at the .den path: the host generates it from frontmatter and body, or takes the Den source as the body.",
    },
];
