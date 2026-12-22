# WASM plugins for Singularity

A plugin is a `.wasm` cartridge. It taps events and calls internal functions; it has no
files, network or environment of its own.

This is one Singularity plugin (`bboxy450-term-event_sink-wasm`) that runs every cartridge
in its `cartridges/` directory. Singularity's plugin host keeps its job: discovery, trust,
budgets and measurements apply to the runner, and so to every cartridge in it.

## Protocol

The same one the harness uses for its turn-end plugins: the bboxy450-wasm port ABI
(`bboxy.send`, `bboxy.recv`, `bboxy.log`, exports `memory` and `frame(f32)`), one port.

| step | host to cartridge (port `event`) | cartridge to host |
|---|---|---|
| an event | `{"event":"bus","subject":…,"envelope":…}` | zero or more actions |

An action is JSON. `{"call": METHOD, "params": {…}}` calls the host (`events.publish`,
`messages.send`, `records.search`, `records.fetch`), within what the operator granted the
runner. Anything else is ignored.

## Add, replace, remove while running

Copy a `.wasm` into `cartridges/`, overwrite it, or delete it. The directory is read at
every event, so the change holds from the next event on. A cartridge that traps or runs too
long is set aside until its file changes.

## Watching and debugging

Settings, Plugins shows the runner like any plugin: calls in the last minute, p50, max,
failures and a timeline. Each cartridge is a span inside the delivery it ran in, so a slow
cartridge shows as its own bar. What a cartridge logs (`bboxy.log`), and why one was set
aside, goes to the runner's log, prefixed with the cartridge's name.

## Contract plugins

A plugin that answers a contract (`data_source`, `event_sink`, any other) is the same
program whether it is built as a native executable or as WASM: it speaks the plugin protocol
on stdio and is discovered, trusted by digest, checked, budgeted and measured by the same
host. Three layers, kept apart:

| Layer | Where | Knows |
|---|---|---|
| Runtime | `src/wasi.rs`, started as `bboxy450-term-event_sink-wasm run FILE.wasm` | how to host a `wasm32-wasip1` module: WASI for files, clock, environment and stdio, and one import, `bboxy.call`, for what WASI lacks |
| Shims | `bboxy450-term-plugin-sdk`, module `os` | which runtime the plugin is on; the only `cfg(target…)` |
| Plugin | for example `plugins/gitkb` | its contract; it calls `os::run`, `os::canonicalize`, `os::MetadataExt` and builds for both |

The host finds `bboxy450-term-<contract>-<name>.wasm` beside native plugins and starts it
inside the runtime, which ships beside the app (`BBOXY_WASM_RUNTIME` names another). The
first start compiles the module and keeps the result under
`~/Library/Caches/bboxy450-wasm/<sha256>.cwasm`; later starts load it in milliseconds.

What a WASM plugin can do that WASI does not give it goes through `bboxy.call`. Today that
is `process.run`, and the runtime starts only the programs the module names in its own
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
| Any syscall, any child process, the network | WASI files only, no network, child processes only from `bboxy:run` |
| One worker thread plus a reader: a cancellation interrupts a call | one thread: a call ends at its deadline, not at a cancellation |
| Background threads (GitKB's index build) | no threads: GitKB answers from the backend path |
| Device, inode and change time in file identity | size and modification time |
| `O_NOFOLLOW`, file modes | not available; the plugin's own link checks remain |

The runtime gives a plugin the whole filesystem, as the native process had. Narrowing that
to the plugin's root and data directory needs the root before the module starts.
