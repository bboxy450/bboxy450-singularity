# bboxy450-wasm

Run a wasm artifact ("cartridge") in a sandbox, one frame at a time. It draws, reads input and
talks over the ports its host grants; the host owns its state bytes.

- **A cartridge is a servitor.** One named job that keeps working after its maker leaves:
  an interactive element embedded in a reply or document, or a worker on an outside machine.
  Its operating system is the import table, so one file runs in a pane, a process, or a
  bootable image (`make test-servitor`, `lab/servitor/`).
- **Runs elsewhere, shown at home.** `servitor::Body` steps a cartridge on another machine,
  watched or not; `bboxy450-servitor` is that body as a process (`ssh host bboxy450-servitor`,
  or `--listen ADDR`). It sends its world, never its picture: home holds the same artifact as
  a `servitor::Replica` and draws the world it is sent. Every load carries a generation, so a
  world has one writer and moving a servitor is `Take` there and `Load` here.
- **Machine code on every body.** Cranelift compiles the cartridge to native code wherever a
  servitor runs, and `make test-servitor` proves each body computes the same world:

  | Body | How it gets executable code | Witness |
  |---|---|---|
  | Linux process (the stable one) | `bboxy450-servitor`, one static musl binary; the kernel maps the code | `lab/servitor/linux/`: PID 1 of a Linux VM, checked over TCP |
  | macOS helper | the same binary under the hardened runtime, signed with `packaging/macos/servitor.entitlements` | `lab/servitor/macos-helper.sh` |
  | UEFI image, no OS | code precompiled at home for `aarch64-unknown-uefi`; firmware memory is already executable, so loading is one cache flush (`wasmtime::CustomCodeMemory`) | `lab/servitor/uefi/`, booted in QEMU |

  Pulley, wasmtime's interpreter, stays as the body that needs nothing: iOS, the signed
  app's own process, and the same UEFI image. LanternDelve 2 takes 1.9 ms a frame as UEFI
  machine code and 35 ms interpreted.
- **A pane's cartridge plays in the helper.** The signed macOS app may not run machine code
  itself, so `stage::Stage` plays each pane's cartridge in `bboxy450-servitor --stage`, the
  helper beside the app's executable: one frame for each request, the draw list back over
  the helper’s stdio. Closing a pane interrupts a blocked request and reaps its child.
  A missing helper, a failed startup probe or a ten-second timeout switches playback to
  Pulley. Each displayed frame carries the accepted cartridge’s exported world up to
  4 MiB. Larger worlds and cartridges without exported state restart from init on failure.
  A refused replacement leaves the preceding cartridge and its world playing.
- **Play in Markdown.** Store the cartridge in the reply's workspace and print the returned
  playable link as ordinary Markdown. The harness and document viewer share the resolver and
  the native player. See the [artifact guide](../bbt-mux/src/mcp/artifacts/orient.md) and
  [WASM guide with the LanternDelve 2 example](../bbt-mux/src/mcp/artifacts/wasm-orient.md).
  The MCP tools `artifact_orient` and `artifact_wasm_orient` serve those same files.
- **Draws data, not pixels.** A frame returns a list of [`Draw`]s (boxes in a lit world,
  rectangles and text on the screen, a camera, a sky). Any renderer can draw it: a game engine
  on wgpu, a block in the bboxy harness transcript.
- **Ports are the only way out.** `send`/`recv` carry byte messages on named ports, and a
  cartridge has exactly the ports its host granted. The host plumbs them: ACP to another
  harness, a network socket, a file. Nothing else reaches the outside.
- **The world is bytes the host can hold.** A cartridge keeps its world in one pointer-free
  block (`state()`, `state_size()`). The host copies it to rewind, to remember a block, and to
  swap new code under a running world.
- **Bounded.** Memory is capped, and a call that runs too long is stopped (epoch deadline); the
  host stays responsive.
- **One picture everywhere.** Feature `render` adds `render::Renderer`: wgpu draws a frame's
  `Draw`s in one pass (lit, fogged boxes with depth; rectangles and 5x7 text on top; 4x
  multisampled) into a window, a texture or an RGBA picture. Inline players prepare one frame
  to establish their size. Static canvas exports sample half a second of frames.

The ABI is the table at the top of `src/lib.rs`. A Rust cartridge depends on this crate with
`default-features = false`, builds for `wasm32-unknown-unknown`, and uses `bboxy450_wasm::guest`.
`cargo nextest run -p bboxy450-wasm` runs the host against hand-written WAT cartridges;
`--features render` adds the renderer's pixel checks (they say SKIPPED on a machine with no GPU).

## What LanternDelve 2 required

- **Guest ABI.** LanternKit imports `bboxy.look`. The host and renderer now carry the
  game's lighting and post-processing instructions through to the displayed frame.
  Missing imports surface at artifact admission.
- **One native input path.** Both Markdown hosts resolve an artifact against their
  workspace and revision, fit its frame in the text column, and route focused keys to
  that player. Printing a playable link in an assistant reply exercises the same code
  as storing it in a document.
- **Bounded preparation.** A game can spend longer on its first frame or a scene
  transition than on an ordinary tick. Its worker checks elapsed time on epoch wakes.
  A looping guest times out and healthy siblings can still paint. Document open
  waits for the prepared frame or fallback.
- **Unattended verification.** `make test-wasm-artifacts` sends a real assistant reply
  through a scripted harness in a private account, then exercises a document. It checks
  press and release by pixels, live and pinned revisions, failed cartridges and canvas
  export. The separate LanternDelve 2 run checked the title, hero picker, gameplay
  and movement in both views, with zero separate artifact panes.
