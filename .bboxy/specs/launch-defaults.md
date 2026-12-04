---
authorship:
  kind: seat
  process_generation: '1'
  public_key: MwykaPRLkmf4XHdfEKnRv5PrB5myF9f5kX9+zdYMqKQ=
  signer: seat:01M8ZQN5Q56F1M8GV4VJE4DTWK
created: 2026-10-27T03:38:09Z
created_by: seat:01M79HGAW321GYNK8468FYN4K9
id: 01M5XPZNF7E38KE7Q5V1GAAPQA
number: 363
type: spec
updated: 2026-12-04T06:39:30.910Z
updated_by: seat:01M8ZQN5Q56F1M8GV4VJE4DTWK
provenance:
  digest: sha256:0bf8851b803f1e89307349e43aa75d0735f96a55793f6873410d0b3fbfaf7d88
  frontmatter_digest: sha256:db54a74b76d1fc15b6d811bc66fe707fce1b098743238f9ccee9ee1ada1a3b1a
  signer: seat:01M8ZQN5Q56F1M8GV4VJE4DTWK
  sig: rNJm0SZKB7Vk7mCMNGhiWiApCwQyIdqJQp4ejsWP2O0r8V6GPTHrEvDZ/9zC4BoO6BYMnshlQ5oKi4jlYEYeDw==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/2837
  event:
    id: 01M8ZWF26617NNRWQ9JSCYA977
    sequence: 2837
    hash: 44e2f3dc739eb9ee55ed2420a1d80f056e7595f1c0bd9f5f3b3981cd2589b7eb
---
# Spawn parameters — ↵ launches as is, → shows them, every row prefilled

2026-10-26 · Vesper Greywind <ORACLE> · decided with the operator ([[d364-launch-defaults]]).

[[ux-prototype]] §5.4 · [[ux-flow]] · [[gui-components]] · [[c1-live-seats]] · [[plugins]] · [[networking]] · [[cloud-and-mosh]]

## 0. The operator's process, verbatim

> "i open new shell, cd ....., codex, or open new shell, ssh bla bla; cd bla bla; codex, and sometimes ssh is different maybe new network, or maybe i want to use mosh or something"

> "split -> codex -> defaults if i just press enter, or i can press -> (right arrow) and edit defaults, that can be part of cmd+T dialog, can be editable things!"

> "we should also have defaults per swarm, so each swarm has default pwd that can be changed for example"

> "we can just select or change defaults or they just go as is"

> "here i shoud see role -> select (prefilled with default from settings), pwd -> select (prefilled with last choice)" · "thats the model of harness spawn customization"

## 1. A launch is the manual sequence, written down

```
via (local | ssh | fly | a transport plugin) → connect (route, port, key) → cd (directory) → command (harness, role, arguments, environment)
```

Every launch from ⌘T resolves to this chain, and the launcher never hides it: under the parameters it shows **the configured command line** (`ssh -t -i ~/.ssh/id_ed25519 feral@rig.local 'cd ~/src && codex --sandbox workspace-write'`), updated as a parameter changes. What the operator would have typed is what runs. The operator clarified on 2026-10-27: "Show configured command as in web preview". Runs includes the configured executable, user arguments, directory and environment; generated per-seat MCP and hook flags added by the harness adapter are not displayed.

## 2. The model: one more level of the existing launcher

The launcher keeps its nesting (`Split right ›`, `SSH › rig ›`, `Codex › Split right`). On a row that would launch:

- **↵ launches it as is**, with every parameter at its prefilled value. The common path stays one key.
- **→ opens its spawn parameters**, one row each, every row prefilled, in the same list style as every other level (crumb `Split right › Claude ›`):

| Parameter | Prefilled with | → offers |
|---|---|---|
| Role | the harness's default **from Settings** (Claude: oracle; Codex and others: executor, fixed, decision #262) | the role list, each with its one-line purpose |
| Via (remote) | the last choice for the machine | `ssh`, `fly` (a Fly.io app), transport plugins (§4). A machine hosts bboxy450-harness seats only ([[d1794292861628138-remote-seats-ssh-and-fly-over-the-link]]) |
| Connect (remote) | the last route used for the machine | the machine's routes, one per network (`feral@rig.local`, `feral@rig.tail`); typing a new one takes it |
| Port, Key (remote) | the last choice for the machine | typed in place |
| Directory | **the last choice**: the swarm's working folder locally (`set_swarm_workdir`), the machine's last directory remotely | recent directories, most recent first; typing a path takes it |
| Command, Arguments | the last choice for the harness | typed in place |
| Environment | the last choice for the swarm | typed in place (`KEY=value …`) |

- **↵ on any parameter row launches** with all of them as shown. **→ or a click** changes one; ↵ in a value list takes the value and returns; esc keeps the old value; ← goes back.
- Placement presets (⌘D, ⌘⇧D) drop the placement sublist, so `Split right › codex` is itself the launch row; Claude's role is a parameter, not a separate level.

## 3. Last choice, remembered on launch

There is no save key. A launch remembers what it used, each parameter at its **home**: Directory and Environment on the **swarm** (the existing swarm working folder, plus a short recent list), Command and Arguments on the **harness** (Settings › Harnesses), Via, Connect, Port, Key and the remote Directory on the **machine** (Settings › Machines; a new route joins its routes). The **Role is not remembered**: its default is a setting, changed in Settings. Settings shows and edits the same records; the launcher never keeps a copy.

## 4. Transports are the extension point

A transport turns `(fields, inner command)` into argv. `ssh` and `fly` are built in (mosh and et were removed 2026-12-03: they carry terminals, never a harness seat); anything else is a plugin fulfilling a new **`transport` contract** ([[plugins]] §1): its shape declares its fields (name, label, kind, default) and a `wrap` method returning argv. It is named `bboxy450-term-transport-<name>` (decision 362). A transport plugin never sees credentials it did not declare.

## 5. The spawn carries what the form resolved

`SpawnSpec` ([[c1-live-seats]]) gains, additively and `#[serde(default)]`: `args: Vec<String>`, `env: Vec<(String, String)>`, `via: Option<TransportSpec>` (`kind`, `route`, `port`, `key`, plugin fields). `cwd` keeps its meaning (the directory after `cd`, local or remote). Resolution happens once, at the pick, in the GUI; logic receives the resolved chain and runs it, never re-resolving from layers that may have changed since.

## 6. Verification

| Requirement | Evidence |
|---|---|
| ↵ launches as is; → opens the parameters; → on a parameter changes it; ↵ on a parameter launches; last choices are remembered at their homes, the role is not | e2e row in [[e2e-acceptance]] (launcher group), driven by `ctl ui key`; unit tests on the resolver |
| The shown command line matches the configured launch | test: compose(fields) equals the directory, environment, executable and user argv supplied to the harness adapter; generated MCP/hook flags are verified separately |
| Prefill sources and homes | resolver unit test over a table of (harness, local or remote, swarm, machine) cases |
| Old spawns still decode | `SpawnSpec` without the new fields round-trips (serde default) |
| Preview | `lab/web` picker: → on a launch row (components.js `launchFields`, `composeLaunch`); scripted flow ⌘D → claude → → → Role › Architect → Directory typed → ↵ |

## Remote cut 2 implementation — 2026-10-30

`SpawnSpec.via` carries the resolved ssh or fly transport (absent for old/local
spawns). These are local PTY clients owned by the existing local supervisor;
`cwd` remains the remote directory and the client's local cwd is its private
launch home. Settings `[machines."ssh:<host>"]` owns Via, Connect, SSH bootstrap
Port, Key, remote Directory, routes and recent remote directories. Native
Settings and the launcher edit the same records; a successful spawn remembers
the captured values. A remote launch never replaces the swarm's local folder.
Remote `~` is expanded by the remote shell. Key paths expand on the local host.

The pure composer is shared by Runs and logic. SSH uses `-t`; a Fly app is `fly ssh console -a APP --pty -C`.
Remote harnesses receive the configured command/arguments/environment, without
local-only MCP sockets, app-server companions or generated local hook paths.
Transport plugins (cut 3), remote MCP installation and real-server validation
remain outside this cut. `make test-remote-launch` uses private fake executables
and the real Settings store without networking or operator input. The
TransportCapture model and broken control cover capture/remember/restart safety;
exact CLI bytes remain implementation-tested.

Saved machine records also supply the native Machines and launcher catalogues
when no remote provider snapshot exists. Add a machine accepts a host or
user@host route; availability still filters its launcher row. No connected
provider state is fabricated or required before attempting the local client.

## Transport cut 3 implementation — 2026-11-01

`transport` 1.0 supplies host-only `wrap` and bounded declared launcher fields.
Version 1 accepts text fields (`kind: text`); omitted kind defaults to text and
unsupported kinds refuse with `invalid_transport_fields`. Settings Machines and
the launcher retain those declared names/defaults as `plugin:<provider>` Via
parameters. Logic captures fields and the quoted cwd/environment/command once,
then admits a wrap outside the owner loop. Its two-second RPC admission budget
includes worker queue time. Completion rechecks root and activation authority;
a busy host state refuses promptly. Explicit restart replays retained wrapped
argv, with the same configured remote-command semantics as the builtins.

`PluginTransportLaunch` and `PluginTransportProgress`, with broken controls,
map the owner fence and eventual terminal admission. Private SDK/runtime tests
cover literal fields to argv, status during a held call, stale activation,
worker saturation, late completion and a busy mutex. They require no network or
external account. Real-server behavior and local-only MCP/hook installation on
remote hosts retain the separate scope recorded in cut 2.
