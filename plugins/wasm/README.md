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
