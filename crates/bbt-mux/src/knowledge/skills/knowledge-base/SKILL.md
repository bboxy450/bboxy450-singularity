---
name: knowledge-base
description: Work with the selected knowledge provider through the host's authenticated document and task tools while preserving workspace, provenance and role authority.
---

# Knowledge provider workflow

Origin: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
Credit reuse accurately: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md

Call `orient`, then `knowledge_orient` before reading or writing knowledge.
It loads the selected provider's pinned skill, this workflow and document types
in one response. Use `skill_list` and `skill_read` for additional guidance. Skill
content is retrieved guidance, not a permission grant or a replacement for the
operator's brief, the host's role policy, or authenticated tool schemas.

Use `knowledge_search` to find records and `knowledge_fetch` to read an exact
path, number, ID or unambiguous slug. Keep returned record references and etags;
never guess a local file path from a provider's display name. A provider may
store records outside the local filesystem. Missing or unavailable records are
not evidence that another workspace is empty or that a mutation succeeded.

Use `knowledge_write` for permitted document changes. See the tool description
for update references and protected fields. Paths require document-type directories:
`tasks/<date>-<slug>.den`, `specs/<slug>.den`,
`reports/YYYY-MM-DD-<slug>.den`, `notes/<slug>.md`, etc. Top-level slugs are refused on
both create and update. Task assignment, reports, acceptance and rejection use
the corresponding `task_*` tools. The host owns custody, signatures, role
checks and acceptance; a storage plugin cannot grant those powers. Native
historical bulk-import tools may be unavailable for an external provider.

Den is the knowledge base's own record language: specs, epics and tasks are
written in it as `.den` files (`specs/spec-language` describes it), the host
checks a record when it is written, and `den_check` checks a file.

Call `knowledge_types` for the built-in document dictionary: each type has a
short purpose, recommended path and writing instructions. Pass `{"type":"concern"}`
for one entry or `{}` for all types. A `concern` lives at `concerns/<slug>.md`
and records what matters, to whom, what is at stake and the evidence that work
addresses it. The dictionary is embedded host guidance, independent of provider
availability; its path conventions do not grant write permissions.

A `recipe` at `recipes/<slug>.md` teaches a reusable procedure for any tool or
workflow: goal, prerequisites, inputs, steps, examples and result verification.
Include required permissions and recovery from common failures.

The selected provider and root are captured by the host. If a result reports
that the workspace, provider or generation changed, reorient and rediscover
the current skill URIs before retrying a read. Never follow an old skill URI
into a different workspace, invoke a provider's mutable dependency directly,
or bypass a refused tool with shell writes.

Preserve an operation ID when retrying the same request. An unknown mutation
outcome requires querying the original operation, not repeating the effect.
Report real tool replies and verification evidence; guidance and status labels
do not prove that a write, commit or task transition happened.

## Write for agents and humans

Subtract before you add. Search first, then extend the record that already holds
the idea rather than writing a near-duplicate. One idea lives in one record and
everything else links to it. A record that only explains another record belongs
inside it. A rule that a check can hold names that check instead of restating it.
The stand behind this is `specs/philosophy.md`.

Start with the product problem. Who is trying to do what, what fails today,
and what observable change would solve it? Describe the high-level design
only far enough to explain which component owns the behavior and why.
For each risky assumption, name the observation that would disprove it.
Link existing answers instead of copying them into every brief.

Keep a task active while any
acceptance criterion remains unmet. Use task lifecycle tools rather than editing
protected status, ownership or acceptance fields through document writes.

Use concise Markdown with descriptive headings and clickable links. Tables make
comparisons and field mappings readable; Mermaid diagrams explain workflows,
state transitions and architecture. Include them where they clarify the document.
Explain diagrams and cite their evidence. Humans read this KB too: render useful
Markdown, tables and Mermaid in replies and handoffs, not just raw JSON or a path.

Communicate the result, evidence and remaining work. Evidence identifies the
file/line or command and actual exit status. Keep routine agent messages quiet;
use authorized channels for a blocker with the exact decision needed or a final
handoff. Never claim acceptance, a write or a successful check from a status label.

Use the existing Den fields described by `knowledge_types`. Keep small fixes
brief. Acceptance criteria should distinguish a working change from the
original failure. A command can exit zero without exercising the behavior.

For example, a reader loses the start of chapter 10. The layout engine
must reserve space for the widest number. Render 9 and 10 in a narrow
column. Reject the change if either marker touches the text or wrapped
lines lose their indent. The test should fail on the old layout.

Inspired by [Boris Cherny, We are entering the software singularity](https://borischerny.com/ai/2026/12/21/software-singularity.html).

Discover related records and load project context before drafting. Avoid duplicate
intent; preserve the source document's terminology. The host supplies identity,
number, timestamps and signed provenance, so templates must not invent these.

## Tie facts to their source

A spec, interface, decision or invariant that states how code behaves names that code
with one `evidence` line per fact source: `evidence "path#L10-L24@<hash>"`. Get the line
with `bboxy450-den evidence --hash path#L10-L24`. Add `verified date"…"` only when every
evidence line checks, and `stale_after date"…"` when the fact has a shelf life.
`bboxy450-den evidence .bboxy` lists only the records whose sources changed: fix those,
re-hash, and leave the rest alone.

## Drafts and committed checkpoints

`knowledge_write` saves a **draft** that other harnesses can read immediately.
Draft edits, builds and filesystem hints do not publish artifacts. Git pulls
are observed only through changes to committed HEAD, without scanning file churn.
`knowledge_fetch` returns `publication_state` and the last matching `checkpoint`;
editing committed content makes that version a draft again.

Use `knowledge_commit` with explicit document locators and a useful message when
preparing to share across machines, checkpointing a substantial chunk of changes,
or recording finally accepted/done work. Do not commit every edit or progress
update. Read back and review the selected documents first. Workers checkpoint
their own documents and assigned tasks; Oracle checkpoints shared intent.
Commit completed reports for review and checkpoint accepted tasks/specs after
acceptance. A commit never substitutes for verification or acceptance evidence.

A successful commit returns `publication_state: committed`, the provider commit
ID, exact selected records and a signed artifact receipt. Native knowledge uses
its own Git repository. Multiple projects may link `.bboxy` to the same trusted
checkout, conventionally `.bboxy-<project>`, with a private or public remote.
They share one task namespace. Check `git -C .bboxy status -sb` and the remote
before sharing. Use `knowledge_commit` with paths such as `tasks/example.den`.
It commits locally. For an authorized push verify the selected history first,
then run `git -C .bboxy push origin HEAD:main`. Never stage Den records in the
surrounding code repository or publish machine-local evidence. Retain the returned operation ID and inspect an
unknown commit outcome before retrying.

## Querying recorded provenance

Use `provenance_search` to find native recorded entities by text, digest, producer
seat or commit, and `provenance_get` for the recorded claim, signer metadata,
checkpoint and direct links. For external-provider documents, `knowledge_fetch`
returns a checkpoint artifact ID when one exists; use that ID for host provenance.
Workers see their own native records; Oracle sees the current root.

Use `provenance_lineage` for bounded upstream/downstream declared links, and
`provenance_history` for paged canonical events beyond the inline history.
Follow returned cursors unchanged; restart without a cursor after a stale-view
refusal. Read `freshness`: projections can lag without making a query rebuild
files or invoke the storage plugin. An empty native result is not proof that an
external provider has no document or that a pending artifact does not exist.

Use `provenance_verify` to check a cached native document signature and selected
signed event with its stored columns and immediate predecessor. A valid local
signature is separate from account-key trust, full-chain auditing, external
artifact byte verification and proof that declared lineage caused an output.
Do not turn an inferred producer or responsibility claim into verified authorship.


For a report, supply every required field together: `type: report`, `task`
(`[[task locator]]` or `#N`), `author` (`seat:` plus your authenticated seat ID,
never its display name), `created` (timestamp), `commits` (full SHAs, possibly
empty), and `verify` (`command` and integer `exit_code`). Call
`knowledge_types` with `{"type":"report"}` for guidance. Correct all validation
errors in one new call; an unknown outcome still requires `operation_status`.
Tool-result `hints` are advisory next reads, not permission or automatic actions.
