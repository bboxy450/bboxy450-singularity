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
| after a call | `{"event":"result","method":…,"id":…,"result":…}` or `…"error":…` | zero or more actions |

An action is JSON. `{"call": METHOD, "params": {…}, "id": …}` calls the host
(`events.publish`, `messages.send`, `records.search`, `records.fetch`). The answer, or the
refusal, comes back into the port with the same `id`. One event gives a cartridge at most
four rounds of answers. Anything else is ignored.

## What a cartridge may call

Two grants, both required: the operator's grant to the runner (Settings, Plugins), and the
cartridge's own grant, `NAME.grant` beside `NAME.wasm`:

```json
{"sha256": "<SHA-256 of NAME.wasm>", "calls": ["records.search"]}
```

A cartridge with no grant, or with a grant that names other bytes, still runs: it gets
every event and may log, and each call it makes is answered `not_granted`. Replacing the
file therefore drops its calls until the grant names the new bytes.

## Add, replace, remove while running

Seats do it with the runner's methods in `python_execute`, which write the file and its grant together:

| Method | Who | Does |
|---|---|---|
| `plugins.wasm.cartridge_add(path=, name=, calls=)` | Oracle | copies an absolute `.wasm` in and grants it `calls` (none by default) |
| `plugins.wasm.cartridge_list()` | every seat | name, SHA-256, granted calls, running or set aside |
| `plugins.wasm.cartridge_remove(name=)` | Oracle | removes the file and its grant |

By hand: copy a `.wasm` into `cartridges/`, overwrite it, or delete it. The directory is
read at every event, so the change holds from the next event on. A cartridge that traps or
runs too long is set aside until its file changes.

## Watching and debugging

Settings, Plugins shows the runner like any plugin: calls in the last minute, p50, max,
failures and a timeline. Each cartridge is a span inside the delivery it ran in, so a slow
cartridge shows as its own bar. What a cartridge logs (`bboxy.log`), and why one was set
aside, goes to the runner's log, prefixed with the cartridge's name.

## Contract plugins

A plugin that answers a whole contract (`data_source`, `event_sink`, any other) is not a
cartridge: it is the plugin program itself built for `wasm32-wasip1`, hosted by the WASM
plugin runtime, [bboxy450-term-wasm](../../crates/bboxy450-term-wasm/README.md).
