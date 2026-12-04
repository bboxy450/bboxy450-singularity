---
authorship:
  kind: seat
  process_generation: '1'
  public_key: MwykaPRLkmf4XHdfEKnRv5PrB5myF9f5kX9+zdYMqKQ=
  signer: seat:01M8ZQN5Q56F1M8GV4VJE4DTWK
created_by: seat:01M70FBP1RV5AWZ5AE3ZZWKNHB
id: 01M70W8XWKZ31TRJ3PK9YZZ39K
number: 93377961366486
type: interface
updated: 2026-12-04T06:05:11.991Z
updated_by: seat:01M8ZQN5Q56F1M8GV4VJE4DTWK
provenance:
  digest: sha256:646952b9fd916855a194e258ad7f9eba5719bb9fe0e4e5aaef5ffa54dcc5526e
  frontmatter_digest: sha256:d0e9eac5179f64780e9881da9c3b4a865286e6a980a95e151c26452c27fbae0b
  signer: seat:01M8ZQN5Q56F1M8GV4VJE4DTWK
  sig: AuEtg460Gn8gS5u8wyEVuq1zP2PrqZYO6SrbIH3ha76mC1BWou+zR5KICl8hAcF747eR2s+sZLa002fL+os0CA==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/2825
  event:
    id: 01M8ZTG7J7HSKKYAHQ1M2DKN0P
    sequence: 2825
    hash: 7a3cdc5c32c242e2fc48077a9acb50fba30e101349c3a03c748e2a9fedd0e729
---
# ICD: local mux ↔ remote supervisor

| | |
|---|---|
| Side A | a local seat: `bboxy450-harness` on the `remote` profile, whose agent is `bboxy450-term-remote attach`. Mux builds that command from a machine in Settings (`[machines.<id>]`, an ssh host or a Fly.io app); an Oracle seat picks one with `machine_list` and `seat_spawn {machine}` |
| Side B | `bboxy450-term-remote daemon`, one per remote state directory, on a cloud VM or SSH host, running the real `bboxy450-harness acp` per seat |
| The agreement | operator, 2026-11-09: a whole swarm runs on one cloud or SSH host; the remote hosts **only the embedded bboxy450-harness, over ACP**; KISS, less is more |
| Crate | `crates/bboxy450-term-remote` (landed through 38728611e). Mux is unchanged: the harness profile is the seam. Network and SSH stay out of mux ([[invariants/local-first]]) |
| Formal | `RemoteDelivery` and `RemoteResume`, each with a broken control, checked by native Rust TLC and Java TLC (identical state counts: 52 and 30) |
| Inspired by | herdr-core (Apache-2.0, https://github.com/herdrdev/herdr-core, read at a9298a2): any-stdio carrier, banner-tolerant handshake, pinned identity, redial and backoff, liveness from received bytes, uname-matched install. No code copied. |

## 1. Architecture

```
local harness (remote profile) ⇄ attach ──(ssh -T | fly APP | via CMD | local)── serve ── link.sock ── daemon ⇄ bboxy450-harness acp (per seat)
                                     └── local MCP servers ⇠ relay ⇠ remote `mcp` processes ┘
```

Commands:

| Command | Runs where | Job |
|---|---|---|
| `profile` | here | Prints the harness profile. Save it as `~/.bboxy450-harness/profiles/<name>.md` and spawn seats with `harness_profile <name>`. The session defaults to `BBOXY_SEAT_ID`. |
| `install` | here → remote | Streams `bboxy450-term-remote` and `bboxy450-harness` for the remote's `uname -sm` into its `~/.local/bin`: this build when the remote is like this machine, else the payload from `make build-remote-linux` (`remote/Linux-<cpu>/` beside the executable, `Resources/remote/` in the app). `attach` runs it by itself, once, when no banner answers. A Fly app is first brought up (`fly.rs`: app created, machine created or started), said on stderr. |
| `attach` | here | The ACP agent command: stdio ACP ↔ the remote session. |
| `serve` | remote | A stdio↔socket byte pump. It writes the handshake line and starts the daemon in its own process group. |
| `daemon` | remote | Owns sessions, the durable applied journal, agent stderr logs and MCP channels. |
| `mcp` | remote | A relayed MCP server, started by the remote harness. |
| `stop` | remote | Ends the daemon and its harnesses (the whole process group). |

## 2. Link

1. **Connect:** the carrier runs `sh -c 'PATH=~/.local/bin:$PATH exec bboxy450-term-remote serve --state DIR --build VERSION'`. The `sh -c` makes one argument that works both through ssh (a shell) and through `fly ssh console -C` (split and exec). `serve` exits 4 with no banner when `VERSION` is not its own, so a changed app version reinstalls.
2. **Banner:** `serve` writes `bboxy450-remote 1\n` first. The client skips up to 64 KiB of MOTD or banner before it.
3. **Frames:** a u32 big-endian length plus JSON, at most 1 MiB. The protocol is additive-only, and an unknown type is skipped.
4. **Handshake:** `hello{version}` → `welcome{version, supervisor}`. `supervisor` is the persistent `state/supervisor.id`. The client pins it; a daemon restart keeps it, while a cloned disk or different host is refused.
5. **Frame types:**
   - `spawn{session, profile, cwd}` (`profile` is the seat's harness profile; the daemon runs `bboxy450-harness acp --profile NAME`, and first `npm install -g` that profile's ACP adapter when it is missing and npm is there), `op{message_id, envelope}`, `applied`, `refused` (agent failed to start or exited, with its last stderr line);
   - `event{epoch, seq, envelope}`, `resume`, `reset{from_seq}`, `close`;
   - `ping`;
   - `mcp_open`, `mcp_data`, `mcp_close`.
6. **Payload:** ACP lines, as exact text.

## 3. Guarantees

- **Ops are applied exactly once.**
  - The outbox resends unacked ops on reconnect.
  - The daemon journals each id (fsync) before writing it to the harness, and answers duplicates with `applied` only.
  - A crash between journal and write loses that op (unknown). It is never doubled.
- **Events resume in order.**
  - Each session keeps a 4096-event tail and is read by cursor.
  - A gap or unknown epoch gets `reset` plus the tail.
  - A new `attach` starts "from now" (`after_seq = MAX`), so old replies are never replayed into a fresh harness.
  - A second reset in one `attach` (the daemon restarted) exits 3, "session lost". The harness then reports that the agent is gone.
- **Only `session/new` is rewritten:**
  - `cwd` becomes the remote directory;
  - each local-socket MCP server (`nc -U`) becomes a remote `mcp` relay, and the original local command runs here per channel.
  - Everything else passes byte for byte, and `attach` answers nothing itself.

## 4. Liveness

- **Pings:** the daemon pings every 15 s after `welcome`.
- **Dead line:** the client declares a line dead after 45 s without any bytes. It does not use per-call timeouts.
- **Redial:** immediately, then backing off from 250 ms, doubling up to 30 s.
- **MCP channels** end with the link and are not queued.

## 5. Deliberately not done (KISS)

- No holder split: a daemon restart ends its harnesses, and the next `attach` sees a new epoch.
- No queued keystrokes or MCP traffic across a drop.
- No API authentication beyond 0700/0600 modes and SSH.
- No remote KB or database.
- No downloaded releases: payloads travel with the app. A remote with no payload for its `uname` is refused by name.
- No credential transport: the agent on the machine is signed in there (its own login, or files the operator put there).
- A running daemon is not replaced by an install; the new build serves from the daemon's next start.
- Mux holds no link code: it reads the machine from Settings and builds the `attach` command (`adapters/launch.rs remote_agent`).

## 6. Next

2. Cross-supervisor routing: each hop is an outbox/journal pair, modelled before it is built.
3. A holder split if daemon updates need to keep seats alive.

## 7. Verification

- **Real machine:** `make test-remote-machine VIA='fly ssh console -q -a APP -C' PROFILE=codex` runs one real turn with exit codes. Observed 2026-12-03 on a Fly machine (node:22-bookworm, bare disk): codex `end_turn` in 97.7 s including install and adapter, claude in 44.6 s.
- **Tests:** `cargo nextest run -p bboxy450-term-remote` runs 25 tests unattended (self-install through an exec-style carrier, build refusal, payload choice, adapter install, Fly bring-up against a scripted `fly`, and):
  - codec;
  - both model checks with broken controls;
  - the relay over a Unix socket;
  - the daemon across a dropped link, with identity pinning (restart accepted, changed id refused; broken control included);
  - the attach rewrite;
  - install into a private HOME;
  - dead-line detection with SIGSTOP;
  - profile output;
  - the MCP relay end to end.
- **Live:** `make test-remote-live` also builds the harness with `acp` and runs a real `bboxy450-harness acp` turn across the link: initialize, session/new, then session/prompt → `end_turn` with streamed updates. It uses the scripted provider: no network, no tokens, no operator.
- **Formal:** `make test-formal` runs both remote models through native and Java TLC.
