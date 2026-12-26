# bboxy450-term-plugin-sdk

Build bboxy450-singularity plugins in Rust. A plugin is one executable that prints its
shape with `--shape` (or with no arguments and a closed stdin) and otherwise
serves newline-delimited JSON-RPC MCP on stdio. The SDK owns that runtime; a
plugin implements one contract trait (or [`Plugin`] itself) and calls [`run`].

## Build a plugin

### 1. Pick the contracts

A plugin fulfils one or more of the app's systems. Each contract has typed
requests and results in `bboxy450-plugin` (`bbt_plugin::<contract>`) and a
JSON Schema in `schemas/` that both the host and the SDK use.

| Contract | What it is for | Methods | Trait / adapter | Example |
|---|---|---|---|---|
| `data_source` 1.0 | documents and links under one root | resolve, fetch, search, list, links, graph, write, changes_since (+ commit) | `DataSource` / `AsDataSource` | `bboxy450-term-data_source-example` |
| `task_system` 1.0 | tasks and their host-signed lifecycle | list, status, changes_since, delegate, reassign, report, accept, reject | `TaskSystem` / `AsTaskSystem` | `bboxy450-term-task_system-example` |
| `event_sink` 1.0 | host-only fan-out of signed envelopes | deliver | `EventSink` / `AsEventSink` | `bboxy450-term-event_sink-example` |
| `decision_model` 1.0 | choose one named criterion | choose | `DecisionModel` / `AsDecisionModel` | `bboxy450-term-decision_model-example` |
| `repo_graph` 1.0 | repositories under a root and their relations | describe, changes_since | `RepoGraph` / `AsRepoGraph` | `bboxy450-term-repo_graph-example` |
| `session` 0.1 | external harness sessions | describe | `Session` / `AsSession` | `bboxy450-term-session-example` |
| `provider` 0.1 | hosts seats may run on | describe | `Provider` / `AsProvider` | `bboxy450-term-provider-example` |
| `transport` 1.0 | host-only command wrapper with declared launcher fields | wrap | `Transport` / `AsTransport` | `bboxy450-term-transport-example` |

The executable is named `bboxy450-term-<contract>-<provider>`
(`[a-z0-9-]` provider). Authority never crosses a contract: `root`, `author`,
`signer`, `device` and `account` in tool arguments are refused (except one a
contract request itself declares, the host-chosen `root` of `repo_graph`
`describe`, which only the host sends), the host signs
writes (`signed_record` is opaque and returned byte for byte) and the host,
not the plugin, decides who may call what.

### 2. Implement it

One contract: implement `contracts::Base` (descriptor and root binding) and
the contract trait, then run the adapter. Arguments arrive typed; results are
encoded and size-checked for you; `invalid_arguments` and `unknown_method`
refusals are automatic.

```rust,ignore
use bbt_plugin::decision_model as dm;
use bbt_plugin_sdk::contracts::{AsDecisionModel, Base, DecisionModel};
use bbt_plugin_sdk::{Ctx, Init, Manifest, Refusal, run};

struct First;

impl Base for First {
    fn manifest() -> Manifest {
        Manifest::new("bboxy450-term-decision_model-first", "First", "Always the first criterion")
    }
    fn initialize(_init: Init, _ctx: &Ctx) -> Result<Self, Refusal> {
        Ok(First)
    }
}

impl DecisionModel for First {
    fn choose(&mut self, req: dm::ChooseRequest, _ctx: &Ctx) -> Result<dm::ChooseResult, Refusal> {
        let choice = req.criteria.keys().next().cloned().unwrap_or_default();
        let probabilities = req.criteria.keys().map(|k| (k.clone(), if *k == choice { 1. } else { 0. })).collect();
        Ok(dm::ChooseResult { choice, confidence: 1., probabilities, model: "first-1".into() })
    }
}

fn main() {
    run::<AsDecisionModel<First>>();
}
```

Several contracts in one binary: implement [`Plugin`] and route each call
with `contracts::serve_task_system(self, method, args, ctx)`,
`serve_event_sink`, … (`Plugin::call` receives the contract). The examples
under `examples/` are complete plugins, one per contract:
`cargo build -p bboxy450-term-plugin-sdk --examples`.

The runtime calls a plugin on one worker thread, one request at a time.
`notifications/cancelled` flips the request's [`Ctx`]; each call gets a
deadline just inside its declared `timeout_ms` (`Manifest::timeout`, default
2 s). Long work calls `ctx.check()?` between steps. Frame (8 MiB), result
(256 KiB), pending-request (8) and duplicate-id limits are enforced; a panic
becomes an `internal_error` result.

### 3. Seat tools

A plugin is one object in a seat's Python: `plugins.<provider>`. It adds
nothing to the MCP tool catalogue. Every contract method a seat may call is a
method named `<contract>_<method>` (worker or oracle by contract; host-only
`event_sink` and methods needing host fields are never offered). For anything
beyond the contracts, declare `Manifest::tool(name, description, input_schema,
output_schema, RoleClass::Worker | RoleClass::Oracle)` and serve it in
`call_tool`; seats call `plugins.<provider>.<name>(...)`. The host validates
arguments and results against the declared schemas and admits every declared
method once per op_id.

**`sql` is the query convention.** A plugin with something to query declares a
tool named `sql` taking `{query, params?}` and returning `{rows: [...]}` (or a
bare list). Seats call `plugins.<provider>.sql("select ...", *params)` and get
rows as objects. The host passes the text through unchanged: what a query
means, and whether there is any SQL engine behind it, is the plugin's business.
A plugin with nothing to query leaves `sql` out.

Outside Python one MCP tool carries every call: `plugin_call {plugin, method,
arguments}`; `orient` lists the objects under `plugins`.

### 4. Hooks

Declare `Manifest::hook(event, Phase::Before | Phase::After, budget_ms)` for
a harness event (`PreToolUse`, `PostToolUse`, `UserPromptSubmit`,
`PermissionRequest`, `SessionStart`, `SessionEnd`, `Interrupt`, `SeatState`)
or `Manifest::bus_hook(subject_pattern, budget_ms)` for bus events (`*` one
token, `>` the tail; never `inbox/…` or `plugin/…`). Events arrive in
`on_hook` as [`HookEvent`]; reply `HookReply::Allow` or `HookReply::Deny {
reason }`. Budgets are capped (1 s for ending events, 2 s before a tool,
else 5 s). `payload` is present only when the operator granted it, and a deny
vetoes only a `before` hook holding the operator's block grant.

### 5. Host API: records, events, messages

Request methods with `Manifest::host_api(..)`; the operator grants them at
trust. While serving a call, `ctx.host()`:

- `records_search(json!({"query": …}))`, `records_fetch(json!({"ref": …}))`:
  your own knowledge root (data_source `search`/`fetch` shapes);
- `events_publish("build/done", json!({…}))`: bus event
  `plugin/<candidate>/build/done` (an object of at most 64 KiB);
- `messages_send("seats/<seat>/inbox", "text")`: plain text to a destination
  the operator listed in `messages_to`, signed by the host as
  `plugin:<candidate>`, never as a seat or the operator.

Each request waits at most until the calling request's deadline. Ungranted:
`host_api_not_granted`; outside a served call: `host_unavailable`.

### 6. Setup and login

`Manifest::auth("auth-status", "auth-login")` declares setup. The host runs
`<binary> auth-status` (route: `auth_status`, exit 0 logged in, 1 not) and,
when not logged in, `<binary> auth-login` (route: `auth_login`) in a visible
"plugin login" row in the app: a bare terminal the operator types into, with
stdin, stdout and stderr on its PTY, `TERM=dumb`, a scrubbed environment and
the plugin's data directory as cwd. It has no MCP, hooks or OSC side
channels; device flows print their URL or code there. When it exits (or after
120 s) its whole process group is ended. Store credentials under the data
directory; the host never reads them.

### 7. Trace spans

The host measures every call and hook itself (Settings shows timelines and
phases). Declare `Manifest::trace()` to add your own steps: `let _scan =
ctx.span("scan");` times the step until the guard drops. Spans travel beside
the result (`_meta.bboxy450.spans`) only when the host enabled trace at
`initialize`; at most 32 per call, kept only inside the host's `plugin` phase.

A call made for a seat may carry that seat's ATC session attribution
(`_meta["bboxy450/attribution"]`). `ctx.attribution()` returns it, validated
and limited to the names `git-kb` reads for activity export; it is empty for
operator and host calls. Set it only on that call's own child processes.

### 8. Skills

`Manifest::skill(Skill { name, description, content })` embeds a `SKILL.md`
(at most 16, 64 KiB each). Seats of a root where the plugin is enabled and
checked read them through `skill_list`/`skill_read`; their origin stays the
plugin and its pin, and they grant no authority.

### 9. Test it

- Unit-test the trait methods directly with `Ctx::detached(budget)`.
- Smoke-test the built plugin offline with the plugin doctor
  (`testkit::doctor`, `make plugin-doctor`; see "Smoke-test your plugin").
- `testkit::Client::spawn(binary, data_dir, &testkit::allowed_env())` drives
  the built executable over stdio (`initialize`, `call`, `close`), exactly as
  the host does; `testkit::shape(binary)` reads the descriptor.
- `Manifest::validate()` runs the host's own descriptor validator.
- The host conformance checker (`bbt_mux::plugins::check(binary)`, also
  `bboxy450-singularity plugin check <binary>`) runs every contract method with
  additive-field probes in a disposable fixture account. Each example here
  passes it in `bboxy450-term-mux`'s `tests/plugin_sdk_examples.rs`.
- Host-side behaviour (trust, hooks, host API, setup) is tested with the
  compile-time variants of `bboxy450-term-plugin-fixture`
  (`Knobs { .. }.build()` / `.install(path)`): each variant is its own pinned
  binary, built small (`--release`, opt-level s, stripped) because the host
  hashes the pinned copy per call.

### 10. Models

The plugin runtime's own contract (request admission, cancellation and host
callbacks during a call) and the host's activation, connection, hook, host
API and setup protocols are TLA+ models checked by `make test-formal` with
both the native `bboxy450-tlc` checker and Java TLC; see
`verification/README.md`. Change a lifecycle or concurrency rule only with
its model and a broken control that must fail.

### 11. Focus and attention in a wake

A harness that runs a seat receives wakes whose text may begin with a
`<seat-attention>` block. Its words have fixed meanings:

- **Focus** is what the seat is working on right now. The seat sets it; it changes
  neither wakes nor task ownership.
- **Attention** is everything the seat is accountable for: its live tasks, read
  from the task records. A task leaves attention when it is closed.
- A task in attention that the focus does not name is **due**, and the block says
  what the seat owes on it.

The three forms (produced in one place, bboxy450-term-mux `src/mcp/attention.rs`):

```text
<seat-attention>Focus: "A". 2 live tasks, nothing due: "A" (claimed, your focus); "B" (reported, awaiting acceptance).</seat-attention>

<seat-attention>
Focus: "A"
Due before anything else:
- "B" (claimed): what to do next
Also in attention: "A" (claimed, your focus)
</seat-attention>

<seat-attention>Focus: "F". Your tasks could not be read (why): what to do.</seat-attention>
```

`Focus:` is `none` when unset. Each task in attention is its quoted title (cut at
sixty characters), its status, and `your focus`, `awaiting acceptance` or
`awaiting close` where that holds; at most five, then `+N more`. The block is followed by a blank line and the message. Pass the
text to the model unchanged; draw the block however suits your face (the bboxy
harness draws a `Focus:` tag and an `Attention:` tag) and keep the stored text as
sent. The same facts are structured in `attention_get`: `focus`, `tasks`,
`reminder.due` and `reminder.brief`.

## Smoke-test your plugin

The plugin doctor runs your plugin through the host contract offline, with no
running app, and prints every gap it finds: the check, the evidence it saw and
how to fix it. From this repository:

```sh
make plugin-doctor PLUGIN=path/to/bboxy450-term-<contract>-<provider>   # or a package directory
```

`JSON=1` prints JSON for CI; the exit status is 1 when any gap is an error.
`DOCTOR_ARGS` passes `--root <dir>` (a real root, read-only), `--scratch <dir>`
(a disposable root it may write to), `--child <name>` (a program your plugin
starts through `PATH`, to check what environment it receives) and `--models
<dir>`. Without a root it uses a temporary one of its own. A package directory
is built first and its `models/*.tla` are checked with the native
`bboxy450-tlc` and, when `make test-formal` has fetched it, Java TLC.
The tool itself is the SDK example `bboxy450-term-plugin-doctor`
(`cargo run -p bboxy450-term-plugin-sdk --example bboxy450-term-plugin-doctor -- <path>`).

It checks the descriptor, name and trust digest; the tool catalogue and
skills; that every method, tool, hook and health answers a valid typed DTO;
that every failure is a typed refusal (never a panic or protocol error, which
tear the connection down); deadlines (`min(timeout_ms, 2 s)`, cold start
included); result size; `limit`, cursors and keyset order across page sizes;
stable ids, digests and etags; that a write reads back exactly as written
with no shadow fields and an unmappable status is refused; `retry_after_ms` on
pending and busy refusals; pipelined calls; the scrubbed environment and
attribution reaching children; and shipped models. `--list` prints every check
id.

Run the same checks from your own `cargo test`, which fails with the gap list:

```rust,ignore
// tests/doctor.rs in your plugin package
#[test]
fn the_plugin_doctor_finds_no_gaps() {
    let binary = std::path::Path::new(env!("CARGO_BIN_EXE_bboxy450-term-data_source-mine"));
    let options = bbt_plugin_sdk::doctor::Options::package(env!("CARGO_MANIFEST_DIR"));
    bbt_plugin_sdk::testkit::doctor(binary, &options);
}
```

A plugin that is an example has no `CARGO_BIN_EXE_*`; build it with
`testkit::example(package_dir, name)` first, as every example here does.

## Using the result in the app

`bboxy450-singularity ctl plugin trust <path>` copies and pins the binary,
`ctl plugin check <candidate>` runs conformance, `ctl plugin setup
<candidate>` runs its login, `ctl plugin enable <candidate>` activates it
(Settings › Plugins does the same).

### Change a running plugin

Read `candidate.id` and `activation.generation` from `ctl plugin list`.
Run `ctl plugin reload <candidate> <generation>` to retire that connection.
The next call starts the same checked native executable in a new process.
Singularity stays open. Keep durable state outside the plugin process.
If the generation moved, inspect the new entry before deciding to reload.
A disabled plugin stays disabled.

For a new build, publish the target-specific binary and its SHA-256 through
your signed release channel. On each chosen host, verify the release and
use `ctl plugin trust <local-path> --sha256 <digest>` with the grants for
that host, then check and enable as above. Keep the previous signed artifact
for rollback. Reload never adopts a file edited in place. Wormhole access
to a seat grants no plugin installation rights.

### Follow a signed plugin channel

Run `make follow-plugin` from the Singularity checkout on each receiving host.
It checks now and every five minutes until Ctrl-C. Use `make sync-plugin` for one check.
Both read these environment variables from the operator's environment.

- `PLUGIN_CHANNEL` is the HTTPS release directory for this platform.
- `PLUGIN_NAME` is one exact plugin filename, such as `bboxy450-term-repo_graph-example`.
- `PLUGIN_KEYRING` is an absolute path to a dedicated GPG public keyring containing only the approved release signer. Provision it independently of the channel.

Publish that file, a standard lowercase `SHA256SUMS` listing and its detached
`SHA256SUMS.asc` signature in the same directory. Use direct URLs without
redirects. The receiver uses Python 3.11+, curl and gpgv. It verifies the
signature and exact filename, then stages verified bytes read-only at
`~/.bboxy-plugin-inbox/<sha256>/<filename>`. A repeated pin reuses the
existing file. A bad update leaves earlier versions alone. A signed old
release may still be staged. The inbox has no automatic "latest" selection.

Review the digest before installing a selected build into the local plugin
directory and using the trust, check and enable steps above. The follower
never writes the executable directory or forwards content. Stopping it
leaves local approvals unchanged. Remove unwanted inbox versions to free space.

Project-owned contributions use the [bboxy450 Software License 1.0-Draft](LICENSE);
see [ATTRIBUTION.md](ATTRIBUTION.md) and [NOTICE](NOTICE).

Transport parameters are declared with `Manifest::transport_field(name, label, default)`.
Version 1 uses text fields (`kind: "text"`); omitting kind defaults to text for
existing declarations. Other kinds refuse with `invalid_transport_fields`.
The trusted shape supplies defaults and field names; unknown or missing fields
are refused before `wrap`. Return literal argv, never a shell-expanded field.
Settings > Machines lists discovered transports, and enabled transports appear
as `plugin:<provider>` Via choices. The built-in machines are ssh hosts and Fly.io apps.

Knowledge-provider guidance is published through the existing `Manifest` skills.
The host's `knowledge_orient` inlines the selected provider's pinned skill text
with the host workflow and document dictionary. Give your provider a concise
skill covering its document conventions and workflow; instructions do not grant
authority. `skill_list`/`skill_read` remain available for additional guidance.
