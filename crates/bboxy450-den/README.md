# Den specification checker

Download [standalone builds](https://github.com/bboxy450/bboxy450-den/releases) or run `cargo install bboxy450-den --version 0.2.1 --locked`.
Extract the archive and put the executable on your PATH.

Run `bboxy450-den init` in an empty folder, then `bboxy450-den check .bboxy/Moon.den`.
No Git remote or account is required. Use `init --skill` to also add
`~/.agents/skills/den/SKILL.md`. Existing files stay untouched.
Import `.bboxy/den.mcp.json` into a compatible harness or configure a stdio
server with command `bboxy450-den` and argument `mcp`. It exposes
`den_check` and `den_render` for inline source. To uninstall, remove the
harness entry and only the generated files you no longer use.


Den describes a finite state machine and checks whether it is sound within its bounds:
safety by exhaustive exploration, progress under declared fairness. A `theorem` is also
exported to Lean 4 and proved for domains of every size, and a recorded run of an
implementation can be replayed against the spec. Den compiles context graphs and model choices.
The host alone can perform the described effects.
Every other knowledge-base record (task, epic, report, decision, ...) is a header record
in the same language: typed fields and a Markdown body. See "Header records".
Origin: bboxy450-singularity, https://github.com/bboxy450/bboxy450-singularity.
Credit reuse accurately: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md.

```
bboxy450-den check [--json] [--root DIR] PATH...
bboxy450-den next SPEC [TRACE]
bboxy450-den graph ROOT [--bind LOCATOR FILE]... [--choose QUESTION LOCATOR]...
bboxy450-den lean --out DIR [--expect-fail] PATH...
bboxy450-den replay SPEC TRACE...
bboxy450-den evidence [--check] [--root DIR] [--today YYYY-MM-DD] [--hash LOCATOR]... [PATH...]
```

`check` is the commit gate and never runs another tool. `lean` and `replay` are below.

A path is a file or a directory recursively walked for `*.den`, in sorted order.
Symbolic links are refused. Text output prefixes each diagnostic with its path;
`--json` emits one object per file, with `path` and `report` fields.
Every file is checked and reported; an unreadable one is named on stderr and the rest
are still checked. The last line of text output is the summary:
`14 specs sound (2,113 states, 9,870 transitions)`, or `11 sound, 3 unsound`.
Exit 0 means every input is sound, 1 means a diagnostic, and 2 means usage or I/O failure,
including `no .den files found`.

## A complete spec

```scala
module specs.Toggle

spec Toggle {
  intent "Two flags toggle together."
  state {
    x: Bool = false
    y: Bool = false
  }
  event Toggle
  on Toggle {
    case toggle if true => { x = !x; y = !y }
  }
  invariant TOGGLE_001 "the flags agree" = x == y
  scenario "toggle both flags" {
    Toggle ~> accepted
    expect x && y
  }
}
```

## Grammar

A file has `module PATH`, zero or more `import PATH` declarations, and one `spec NAME`.
Paths use dot-separated names; a path segment may be a backquoted string.
Names match `[A-Za-z_][A-Za-z0-9_]*`. Indentation never matters. `//` starts a comment.
A newline or `;` separates statements. Newlines inside parentheses or brackets,
after binary operators, `=>` or `=`, and in triple-quoted text continue a statement.
Text uses `"text"` or `"""multiline text"""`.

Reserved words cannot be used as a name anywhere, because each starts an expression,
a statement or a scenario step: `true`, `false`, `if`, `then`, `else`, `forall`, `exists`,
`reject`, `ignore`, `emit`, `expect`, `do`, `include`, `expose`, `discharge`. Using one is
X103: "`emit` is a reserved word here; rename it". `Bool`, `Int` and `Set` cannot be
declared (X202). Every other keyword (`state`, `event`, `on`, `case`, `fair`, `otherwise`,
`leads`, `by`, `done`, `task`, ...) is recognized only where its declaration starts and is
free as a name. `Text`, `Markdown`, `Path`, `Sha`, `Time`, `Command`, `List`, `Option` and
`Ref` are types of a later version (X190 when used as a type), unless the spec declares
an enum of that name.

A spec body contains these declarations:

```text
intent TEXT
enum DOMAIN { MEMBER, MEMBER, ... }
state { FIELD: TYPE = EXPR; ... }
event EVENT(PARAM: TYPE, ...)
effect EFFECT(PARAM: TYPE, ...)
on EVENT(BINDING, ...) { CASE; ... }
invariant ID TEXT = EXPR
theorem ID TEXT = EXPR
property ID TEXT = [forall X: ENUM. ]... EXPR leads to EXPR
assume ID TEXT
scenario TEXT { STEP; ... }
open ID TEXT
source ID TEXT | source EVENT.CASE TEXT
define NAME = EXPR
table NAME: KEY -> VALUE { MEMBER -> EXPR, MEMBER -> EXPR, ... }
```

`define NAME = EXPR` names a Bool or Int expression over the state fields, so a condition
such as "the shape is complete" is written once and its negation is `!NAME`. It may use
the defines above it and any table, but no event binding. It is usable wherever an
expression is: guards, updates, invariants, properties and `expect`.

`table NAME: KEY -> VALUE { ... }` is a total function on the enum `KEY`; `VALUE` is an
enum, `Bool` or a bounded `Int`. Entries are separated by commas and may span lines; a
key is a member of `KEY` (bare, or `KEY.Member`); a value of an enum type may be the bare
member. `NAME(expr)` applies it. A member with no entry is X402 and names the member; a
repeated member is X202, an unknown one X201, a value outside the range X302, a call
without exactly one argument X303.

Both are expanded by the parser, a define to its expression and a table call to
`if key == KEY.A then VA else if ... else VZ`, so the checker, the TLA+ export and the
Lean statements contain no trace of them. Each is checked where it is written; a
diagnostic that only appears at a use points at the use and ends
`(in define NAME, expanded here)` or `(in table NAME, expanded here)`. An unused define
or table is X203. An expression deeper than 256 levels after expansion is X101.

`open ID "text"` records a question nobody has decided. It is never an error and changes
no check; it is listed in the report (`open` in `Summary` and in `--json`), in the outline
and under "Open questions" in the lowering. `source ID "locator"` says which knowledge
record a declaration came from: `ID` is any declaration of the spec (an invariant, a
theorem, a property, an assumption, an open question, an event, an enum, a field) or a
case written `Event.case`; the locator is free text such as a knowledge-base path. A
source that names nothing is X201. Sources are listed under "Provenance" in the lowering.

Parameterless events, effects and handlers omit parentheses.
A type is `Bool`, `Int[LO..HI]`, a declared enum, or `Set[ENUM]`.
Two finite type constructors expand during parsing. `Fin[n]` means `Int[0..n-1]`
for positive n. `Nat[n]` means `Int[0..n]` for nonnegative n. Supply a decimal
literal in the signed 64-bit range. Bare Fin and Nat remain available as enum
names. Both forms inherit integer arithmetic, range checks and exploration limits.

In expressions, `≤ ≥ ≠ ∧ ∨ ¬ ⇒` denote `<= >= != && || ! ==>` in order.
Each symbol occupies one source character. Strings and comments are unchanged.

Integer bounds are inclusive, signed, and finite; enum members use `Enum.Member`.
An enum is a finite model-checking domain, not an unbounded type.
Initializers are closed expressions: they may use enum members and local quantifier
bindings, but no state fields or event arguments. Initial values must fit their types.
Integer literals and bounds fit signed 64-bit integers; arithmetic is checked.

```text
CASE = [fair weak | fair strong] case NAME if EXPR => BODY
     | [fair weak | fair strong] case NAME otherwise => BODY
BODY = { STMT; ... } | reject REASON | ignore REASON
STMT = FIELD = EXPR | SET_FIELD += EXPR | SET_FIELD -= EXPR | emit EFFECT(ARGS)
STEP = EVENT(ARGS) ~> accepted
     | EVENT(ARGS) ~> accepted emits EFFECT(ARGS), EFFECT(ARGS), ...
     | EVENT(ARGS) ~> rejected REASON
     | EVENT(ARGS) ~> ignored REASON
     | expect EXPR
```

Parameterless scenario calls omit parentheses. Reject and ignore reasons are names.
An outcome inside a block is recognized so forbidden updates can be diagnosed as X502.

Expressions, from loosest to tightest binding:

| Level | Forms |
|---|---|
| Implication | `a ==> b`, right associative |
| Disjunction | `a || b` |
| Conjunction | `a && b` |
| Negation | `!a` |
| Comparison | `==`, `!=`, `<`, `<=`, `>`, `>=` |
| Arithmetic | integer `+`, `-` |
| Application / primary | `true`, `false`, integer, name, `Enum.Member`, `(expr)` |

Other primary forms are `Set()`, `Set(e, ...)`, set membership `set(e)`,
`if condition then value else value`, `forall x: Enum. predicate`, and
`exists x: Enum. predicate`. A quantifier extends as far right as possible.
Use parentheses to delimit a quantified subexpression.

## Compiling agent context

`bboxy450-den next SPEC [TRACE]` checks a standalone machine and replays an
optional scenario body. JSON gives its intent, final state and every finite
call with its selected case, outcome and result. Filter `choices` by
`outcome == "accepted"` for enabled calls. A false expectation or unsound
machine yields diagnostics and no choices. The library entry point is
`bboxy450_den::next`. The model describes effects. The host controls execution.

`bboxy450-den graph ROOT [--bind LOCATOR FILE]... [--choose QUESTION LOCATOR]...`
compiles a UTF-8 snapshot. In a header record, these fields may repeat or
take comma-separated targets.

| Declaration | Compiler behavior |
|---|---|
| `link "kb:decision"` | Emit an edge without reading the target. |
| `include "sql:rows"` | Read text as inert data. |
| `include den"kb:plan"` | Compile another record or check a standalone machine and emit its initial choices. |
| `include infer"which run?"` | Ask the host for one locator, then read it as data. |

`check` validates field syntax offline. `graph` binds the root by its exact
argument and reads only files supplied by the caller. `--choose` replays a
selection. For live inference call `bboxy450_den::graph::compile(root, read, infer)`.
Both callbacks take a string and return `Result<String, String>`. The reader
enforces access for every locator, including inferred ones. It can read a
file, fetch a KB record or serialize a database result. Scope a question
to its subject since identical questions share one answer per compilation.

Center the selected record and show its directed links and dependencies.
Label each arrow with its mode, pointing from the declaring record to the
target. On every selection show purpose before details. Reveal the path only
when the reader asks for the source.

Record nodes carry `name` (the declared identifier), `title` (the explicit
title or `name`) and `purpose` (the full intent or `title`). Blank text falls
back. An explicit “Unknown” stays unknown. Use `id` to follow edges even when
two titles match. Renaming a file can change its locator without changing
these labels. The original `source` and grimoire `steps` remain available.

The compiler emits dependencies first, once per exact locator, with SHA-256 of the
input bytes. Edges retain source line, request, mode and target. A cycle,
conflicting input kinds, missing selection, read failure or invalid model
aborts the graph. Limits are 64 active levels and 1,024 distinct inputs.
The host bounds input sizes and protects the output as it contains source
and data. Reproduce a run with the same choices and bytes. Hashes identify
content and say nothing about who supplied it.

## Manifestation

A `manifest` joins four declarations. `intent` names the change to make.
`servitor` names an agent record. `ward` names a checked state machine.
`witness` says what to observe after acting. Supply the two locators as
quoted strings, just like an include. `graph` checks their target kinds,
including cached nodes. The ward checks its own model. A host must connect
observations to that model, carry out the work and collect the witness.
A compiled graph alone cannot establish a physical result.

## Agent records

An `agent` requires a `role`. Singularity compiles the defaults in
`crates/bbt-proto/roles/*.den` into the launch catalog. The `goal` and
`direction` form the default prompt. The `orient` response renders the
effective agent with its seat name and links to the returned task cards.
A custom prompt supersedes the default. Concerns and constraints are advice.
The authenticated role and grants remain authoritative.

## Header records

A record that is not a state machine is a keyword, a name and fields, one per line:

```scala
module tasks.`2026-11-09-den-checker-crate`

import specs.SpecLanguage

task DenCheckerCrate {
  title  "Den v1: the checker crate and make check-kb"
  serves SpecLanguage
  role   Executor
  paths  "crates/bboxy450-den/", "Makefile"
  verify $ cargo nextest run -p bboxy450-den && make check-kb
  brief  """
    Build the parser and soundness checker defined in SpecLanguage.
  """

  managed {
    id     = id"01M71JZAEJPC72B5QT15N0E09Q"
    status = Open
  }
}
```

The kinds are `manifest`, `agent`, `task`, `epic`, `report`, `decision`, `e2e`, `proposal`, `bug`, `recipe`,
`invariant`, `interface`, and `spec` in its prose form. A `spec` that declares `state`,
`event`, `on` or any other machine declaration is a machine and is checked as above.
`tests/records` has one complete record of each kind.

| Value | Written |
|---|---|
| Text | `"one line"`, with `\"`, `\\`, `\n`, `\r`, `\t` |
| Text block | `"""Markdown"""`, across lines, no escapes; the common indentation is removed |
| Command | `$ command` to the end of the line, optionally ending `~> exit N` |
| Reference | `Name`, `module.path.Name`, or a backquoted name |
| Tagged literal | `id"..."`, `seat"..."`, `sha"..."`, `date"..."`, `time"..."`, `path"..."` |
| Integer | `42` |
| List | two or more of the above separated by commas; a line may end after a comma |
| Block | `name head { ... }`: fields on the following lines, or `;`-separated entries kept verbatim when closed on the same line |
| Anything else | kept verbatim: `status Decided on date"2026-10-29" by Operator` |

`managed { name = value }` is the one block the host writes (identity, status, assignee).
A field the checker does not know is kept, not refused. A top-level field is written
once, except `channel`, `gate`, `evidence`, `link` and `include`.

| Kind | Required fields |
|---|---|
| `task` | `title`, `verify`, `brief` |
| `epic`, prose `spec` | `intent` |
| `report` | `task`, `author`, `verify` |
| `decision` | `status` |
| `e2e` | `function`, `expected` |

Links (`serves`, `realizes`, `decides`, `amends`, `supersedes`, `constrains`, `between`,
`partOf`, and a report's `task`) must name an import, by its whole path or its last
segment, or the record itself. A task's `status` is one of the host's: Open, Claimed,
Running, Reported, Accepted, Rejected, Blocked, Done, in any case.

The library reads them through one model:

```rust
pub fn load(source: &str) -> Result<Vec<Record>, Vec<Diagnostic>>; // parse and check
pub fn metadata(record: &Record) -> Vec<(String, String)>;         // the flat header
pub fn body(record: &Record) -> String;                            // brief, body, steps
pub fn set_managed(source: &str, record: &str, field: &str, value: &str)
    -> Result<String, Vec<Diagnostic>>;                            // the host's one write
pub fn layout(source: &str) -> Result<(Record, Layout), Vec<Diagnostic>>; // where the parts are
```

`metadata` uses the header names the host keeps today: `type`, `title` (the `title`,
else the first sentence of `intent`, else the name), `links` as `[[module.path]]` for
`serves`/`realizes`/`decides`/`amends`, `allowed_paths` for `paths`, `verify` and
`verify_exit`, `status` in lower case (with `status_note` for the rest of the line),
`delegated_by` for `managed.delegator`, and every other field under its own name.
`set_managed` changes one value in place, or adds the line or the block, and keeps
every other byte; it refuses a result that does not load. `layout` loads the record
and gives the byte range of each top-level value, of the `managed` block and of the
closing brace, for a host that rewrites a prose value or the whole block and loads
its result again.

## Imports and shared enums

`import a.b.C` in a machine spec makes the enums of the spec in module `a.b.C` usable as
if they were declared at the import line. The imported spec is usually a vocabulary: a
spec with enums and no state, event or handler, which is sound without an invariant or a
scenario and whose enums are not reported unused.

```scala
module design.Elements
spec Elements {
  intent "The four elements every spec of the circle shares."
  enum Element { Fire, Water, Air, Earth }
}
```

Module `a.b.C` is the `.den` file whose `module` line says `a.b.C`; the file name does not
matter. `check`, `render` and `lean` look for it in the directory of the checked file and
then in each parent up to the root; in each such directory `D` they read the `.den`
files of `D/a/b`, `D/b` and `D`, not recursively. The root is `--root DIR` for `check`,
else the nearest parent that holds `.git`, else the file's own directory.

| Code | Condition |
|---|---|
| X351 | An import does not resolve; the message names the module and where it was looked for, or the parse error of its file |
| X202 | An imported enum is declared again in the importing spec |
| X203 | Nothing an import brings is used |

Only the imported file's own enums come in: its imports are not followed, and its
defines, tables and state stay its own. An import of a header record brings nothing. The
string API `check(source)` has no files and treats an import as a name, as before; use
`check_file(path, root)`, or `check_with(source, resolver)` with any
`Fn(&[String]) -> Result<String, String>` from module path to source. `file_resolver`,
`lean_with` and `render::render_resolved` are the same for the other engines. `model`,
`replay` and `declarations` do not resolve imports.

## Meaning and limits

For every state valuation and event argument combination exactly one case must apply.
`otherwise` applies only if all explicit guards are false; source order gives no priority.
All assignments and emitted arguments read the pre-step state. Updates commit together;
an unmentioned field keeps its value. `+=` inserts one enum member; `-=` removes one.
Reject and ignore leave state unchanged and emit nothing.
An accepting case must change state or emit an effect whenever it applies.
An assumption records an environmental promise; the checker does not prove it.

The checker uses `bboxy450-tlc` to exhaust the reachable graph, checks every invariant,
and reports a shortest event trace to a violation. Every case must be reachable.
An invariant must also be false in at least one hypothetical state of the declared types;
an always-true formula is rejected as vacuous. Scenarios restart at the initial state,
assert each outcome and emitted effects, then evaluate each `expect` at that point.

## Progress

A `property` says that whenever its request holds, its response eventually holds. Its
`forall` binders range over both sides, so it is checked once per member; a side that is
itself quantified needs parentheses. Without fairness every such property is false,
because nothing obliges any event to happen. `fair weak case` promises the case is
eventually taken if it stays selectable; `fair strong case` promises it if it keeps
becoming selectable, which is what survives an interruption such as a dropped link. One
case is one promise over all its argument values. Only an accepting case may be fair
(X505). A refuted property reports the events leading to a loop and the loop itself
(X651); a property whose request no reachable state satisfies is vacuous (X703).
Fairness is an assumption about the environment: record it as an `assume`.

```scala
on Send(m) {
  fair strong case send if up && unacked(m) && !inflight(m) => { inflight += m }
  case hold otherwise => ignore NotSendable
}
property OUTBOX_L1 "a submitted message is eventually acknowledged" =
  forall m: Msg. unacked(m) leads to acked(m)
```

## Theorems: Lean 4, for every domain size

`check` proves an invariant for the declared enum members only. `theorem` declares an
invariant that also owes a proof for every reachable state of the machine *at any domain
size*. It is still model-checked first; an unsound spec exports nothing.

`bboxy450-den lean --out DIR PATH...` writes, for each spec that declares a theorem:

| File | Content |
|---|---|
| `Den<Spec>.lean` | generated: `State` (a structure of propositions; a set is a predicate), `initial`, `Step` (one constructor per accepting case), `Reachable`, each invariant as a predicate, and `ID_statement` per theorem |
| `Den<Spec>Proof.lean` | a copy of the proof beside the spec (`outbox.den` → `outbox.lean`), which proves `theorem ID_proved : ID_statement` in namespace `Den<Spec>` |
| `Den<Spec>Check.lean` | generated: each `ID_proved` has exactly its statement, and prints the axioms it rests on |
| `lean.tsv` | one row per module for `scripts/lean.py --check DIR` |

An enum whose members are named by neither the transitions nor a theorem becomes an
abstract type, and the statement quantifies over it: `∀ (Msg : Type) ...`. Naming a member
(`Gate.Open`) fixes the enum to its declared members. An `Int[lo..hi]` field is a Lean
`Int`, and its range becomes the generated theorem `TYPE_OK`, which is then owed too.
Rejected and ignored cases change nothing and are not steps. Effects, scenarios and
progress properties are not exported. A missing proof file is X905.

`make test-lean` runs the pinned Lean 4 kernel (`verification/tools.lock.json`,
installed by `scripts/lean.py` into a shared machine cache). A theorem passes only when
all three files compile and the proof rests on nothing but `propext`, `Classical.choice`
and `Quot.sound`: `sorry`, `native_decide` and a declared axiom are refused.
`tests/unproved` holds the broken controls, exported with `--expect-fail`. Lean never runs
in `check`. The same generator, `bboxy450_tlc::lean`, serves Yarn's `protocol!`.

## Conformance: replaying a recorded trace

`bboxy450-den replay SPEC TRACE...` checks that a run recorded from an implementation is
a behavior the spec allows. A trace is the body of a scenario: one
`Event(args) ~> outcome [emits ...]` per line, optionally `expect EXPR`. The first step
the spec decides differently is reported at its line in the trace (X801), and the exit
status is 1. The library form is `replay(spec, trace) -> Report`.

## Evidence: facts tied to the source they came from

A header record names the source behind its facts, one `evidence` line each, and may
say when it was checked and when it stops being current:

```text
evidence "crates/bbt-mux/src/phone_door.rs#L392-L407@3fa1c09be2d4"
verified date"2026-12-17"
stale_after date"2027-06-01"
```

The locator is a repository path, an optional `#L<first>-L<last>` range and `@` twelve
hex digits of the SHA-256 of those lines. `bboxy450-den evidence --hash LOCATOR` prints
the line to paste. `bboxy450-den evidence PATH...` rehashes every line with no model and
puts each in exactly one state: `supported` (unchanged), `stale` (changed, moved or
removed), `invented` (a path Git never had) or `unverified` (no hash). It prints only
the records that need a look: drifted evidence, a malformed line, a passed
`stale_after`, or a `verified` stamp stronger than its evidence (it needs at least one
line and every line supported). The last line is `{"metric": supported rate, ...}`, a
locked `loop.run` scorer; `--check` exits 1 when anything needs a look. The library
form is `evidence::audit(record, root, existed) -> Audit`.

## Bounds

There are at most 65,536 state-and-argument valuations per handler and 100,000 reachable
states. Exceeding a bound is X603, never successful partial verification.
The parser bounds expression nesting at 16 levels, each binary chain at 32 operators,
and the resulting expression tree at 64 levels. Exceeding these syntax bounds is X101.
Checks run in groups below; a failed group prevents later groups from running.

## Idioms

A cross-cutting rule that is not a property of the state ("a browser session
never reaches ATC") is checked as a guard audit: a Bool field that every
accepting case sets from its own guard, and an invariant that the field is
never true. The checker then refuses any later case that loosens the guard. It
costs one field; a per-subject log of grants would multiply the state space and
hit the valuation bound.

## Lowering to Markdown

```
bboxy450-den render --markdown [--out DIR] [--overwrite] [--no-mermaid] PATH...
```

A header record lowers to the `metadata` pairs as the YAML header, `generated_from:`,
the title, the body and the Den source. Nested blocks and repeated lines (an epic's
`staff`, `channel`, `work`, `gate`, `budget`) have no Markdown form yet: they are named
under `not_lowered:` and read from the source block.

One sound `.den` gives one `.md` beside it (or under `DIR`, mirroring the
path): a YAML header (`type: spec`, `title:` from the intent's first sentence,
`generated_from:` with the module and source SHA-256), the intent, domains,
state table, events, effects, handler cases, invariants, assumptions, numbered
scenario steps, a Mermaid flowchart per scenario under "Views" (dropped by
`--no-mermaid`) and the whole Den source in a fenced `den` block. The same
source gives the same bytes. A file that is not a previous lowering is kept
unless `--overwrite`; an unsound source writes nothing and exits 1.

## Diagnostics

Every diagnostic carries a stable code, line, column, record name, message and repair.
Values are printed as they are written: `true`, `12`, `Gate.Open`, a set as `{A, B}`,
a state as `{coins = 12, latch = Gate.Open}`, a trace as
`Gain(Element.Fire) -> Speak(Element.Water)`, an observed step as
`Accepted(coins = 12, held = {Fire}) emits Heard(Element.Fire, 1)`, `Rejected(Full)` or
`Ignored(Silent)`, and a type as `Bool`, `Int[0..3]`, `Gate` or `Set[Msg]`.

| Group | Code | Unsound condition |
|---|---|---|
| Syntax | X101 | Text does not parse |
| | X102 | A string, text block or backquoted name is not terminated (records) |
| Module | X152 | The record keyword is not a record kind |
| | X103 | A reserved word is used as a name |
| Version | X190 | Construct is not supported in this version |
| Names | X201 | Undeclared name |
| | X202 | Duplicate declaration in one scope |
| | X203 | Unused declaration or import |
| | X204 | Event lacks a handler, or handler lacks an event |
| | X205 | A link names a record that is neither imported nor this record |
| | X206 | A record field is written twice |
| Types | X301 | Wrong expression or field type |
| | X302 | Initial value outside its type |
| | X303 | Wrong call arity or argument type |
| Graph | X354 | A field the record's kind requires is missing or empty |
| | X356 | A `managed` field, or the `managed` block, is written twice |
| | X357 | A task status is not one the host knows |
| | X358 | A graph target is empty or has the wrong form |
| | X351 | An import does not resolve to a `.den` file (`check_file`, `check_with`, the CLI) |
| Totality | X401 | Overlapping case guards |
| | X402 | State and arguments match no case |
| Steps | X501 | A case assigns one field twice |
| | X502 | Reject or ignore updates state or emits |
| | X503 | Accepting case changes nothing and emits nothing |
| | X505 | A case that rejects or ignores is declared fair |
| Model | X601 | Invariant false in a reachable state |
| | X602 | An update can leave its field's range |
| | X603 | Valuation or state-space limit exceeded |
| Progress | X651 | A property is refuted by a fair loop |
| Vacuity | X701 | Case never taken from a reachable state |
| | X702 | Invariant cannot be false within the declared types |
| | X703 | Property never requested in a reachable state |
| Scenarios | X801 | Outcome or effects differ from the written step |
| | X802 | An expectation is false |
| Completeness | X901 | Missing or empty intent |
| | X902 | No invariant |
| | X903 | No scenario |
| | X905 | A theorem has no proof file (`lean` only) |

Arithmetic is `+` and `-`; there is no `*` or `/`, because the model checker's expression
language (`bboxy450-tlc`) has neither.
Machine composition (`include`, `do`, `expose`, `discharge`), `loop` records, link kinds
(a link is checked against the imports, not against the linked record) and the
typed lowering of an epic's blocks are not supported.
The public library API is `load`, `metadata`, `body`, `set_managed` and `layout` for header
records, `declarations(&str)` (the outline of either form),
`check(&str) -> Report`, its diagnostic and summary fields,
`Report::{is_sound,to_text,to_json}`, `model(&str)` (the finite model, also for a broken
control), `lean(&str)` (the Lean machine of a sound spec with theorems) and
`replay(spec, trace) -> Report`.

What each result establishes:

| Result | Establishes | Does not establish |
|---|---|---|
| `check` is sound | safety and progress for the declared members, under the declared fairness | anything beyond the bound; that the fairness holds in the world |
| `make test-lean` passes | each theorem in every reachable state, at any size of an unnamed enum | progress; that the Lean machine is the Rust program |
| `replay` is sound | the recorded runs are allowed by the spec | runs that were not recorded |

None of them establishes intent. `make test-formal` also exports the fixtures to TLA+ and
compares the native checker with Java TLC, state for state. See `tests/sound` for Outbox
(progress, two theorems), Turnstile (a named enum and an integer) and RemoteDelivery,
`tests/records` for the header kinds, `tests/unsound` for one broken control per code
(`tests/unsound/records` for the record codes), and `tests/unproved` for the Lean controls.

## Creative references

Ship this record as Light.den beside a refs/ directory. Zip both together.
Use `bboxy450-den graph Light.den` on a build with attachment support. A source-only
check validates names. Graph compilation reads each asset once and emits the byte
count and SHA-256 without interpreting the bytes. Paths start at the root file’s
directory. Use forward slashes. Absolute paths, traversal, missing files, symlinks
outside the bundle and assets over 32 MiB fail. Hosts provide their own byte reader
with graph::compile_bundle. Keep permission and origin notes in the record.

```den
module recipes.Light
recipe Light {
  title "Borrow the rhythm of the bars and the silence between them"
  attachment "refs/rhythm.svg"
}
```

For an interactive report on any subject run bboxy450-den distill for instructions. Write linked Den recipes then run bboxy450-den distill SUBJECT --out atlas.html to render the map offline.
