# The WASM plugin runtime

A plugin that answers a contract (`data_source`, `event_sink`, any other) is the same
program whether it is built as a native executable or as WASM: it speaks the plugin protocol
on stdio and is discovered, trusted by digest, checked, budgeted and measured by the same
host. Three layers, kept apart:

| Layer | Where | Knows |
|---|---|---|
| Runtime | this crate, started as `bboxy450-term-wasm run FILE.wasm` | how to host a `wasm32-wasip1` module: WASI for files, clock, environment and stdio, and one import, `bboxy.call`, for what WASI lacks |
| Shims | `bboxy450-term-plugin-sdk`, module `os` | which runtime the plugin is on; the only `cfg(target…)` |
| Plugin | for example `plugins/gitkb` | its contract; it calls `os::run`, `os::canonicalize`, `os::MetadataExt` and builds for both |

The host finds `bboxy450-term-<contract>-<name>.wasm` beside native plugins and starts it
inside the runtime, which ships beside the app (`BBOXY_WASM_RUNTIME` names another).

## Native code, compiled ahead of the start

A plugin runs as machine code; nothing is interpreted and no start compiles.

```text
bboxy450-term-wasm compile FILE.wasm DIR                              # DIR/<sha256>.cwasm
bboxy450-term-wasm run [--native DIR] [--dir PATH]... FILE.wasm [ARGS]
```

When the operator trusts a WASM plugin, the host pins its bytes and runs `compile` once:
Cranelift turns the module into machine code for this processor, kept in `plugins/native/`
beside the pinned copies, private to the user and named by the digest the operator trusted.
Each start maps that file. A start that finds none (a new app version changes the engine)
compiles it once and keeps it. Compiling also removes code nothing has started for 30 days.

## What a plugin can reach

| Thing | A WASM plugin gets |
|---|---|
| Files | its working directory (its data directory), `TMPDIR`, each `--dir` (the host passes the project of the root it binds), and read-only the directory of each program in `bboxy:run` |
| Memory | at most 2 GiB |
| Network | none |
| Processes | only the programs in its `bboxy:run` section, through `process.run` |
| Storage | its own SQLite database, `state.sqlite` in its data directory, through `sql.exec` and `sql.batch`. The runtime opens it; the plugin links no SQLite. At most 1 GiB. No other file can be attached |
| Time | the host's deadline for each call; a data-source call that overruns ends its process, and the next call starts a new one |

What a WASM plugin can do that WASI does not give it goes through `bboxy.call`: the host
hands over each low-level resource.

Everything one event writes with `os::sql` is one transaction. The SDK commits it when the
event's handler returns a result and rolls it back on a refusal; a plugin that traps or is
killed first leaves nothing. An answer larger than the plugin's buffer is kept by the
runtime and fetched with the call `answer`, so no statement runs twice.

`process.run` is the other resource: the runtime starts only the programs the module names in its own
`bboxy:run` section (`bbt_plugin_sdk::may_run!(PATH)`), so what a plugin may start is
readable from its file and covered by the digest the operator trusts:

The plugins' source, CI builds and releases live in
[bboxy450-plugins](https://github.com/bboxy450/bboxy450-plugins). From this repository:

```sh
make build-gitkb-wasm          # target/plugins/bboxy450-term-data_source-gitkb.wasm
```

What carried over from the native plugin system, and what did not:

| From the native system | In a WASM plugin |
|---|---|
| Contracts, shape, skills, host API, hooks, trace spans | the same code: the SDK serves them |
| Discovery, trust by digest, pinned copy, conformance check, budgets, Plugins page | the same host path; the digest is the `.wasm` file's |
| Any syscall, any child process, the network, the whole filesystem | WASI files in its own directories only, no network, child processes only from `bboxy:run` |
| One worker thread plus a reader: a cancellation interrupts a call | one thread: a call ends at its deadline, not at a cancellation |
| Background threads (GitKB's index build) | no threads: GitKB answers from the backend path |
| Device, inode and change time in file identity | size and modification time |
| `O_NOFOLLOW`, file modes | not available; the plugin's own link checks remain |

