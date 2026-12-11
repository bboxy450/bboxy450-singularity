# bboxy450-wasm

Run a wasm artifact ("cartridge") in a sandbox, one frame at a time. It draws, reads input and
talks over the ports its host grants; the host owns its state bytes.

- **Play in a native artifact pane.** Store a cartridge as `application/wasm` and open it
  with `bboxy450-singularity ctl ui open artifact <id> tab`. The focused pane passes keys
  and pointer input to the cartridge. Documents and canvas images use still frames.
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
  multisampled) into a window, a texture or an RGBA picture. `render::still` runs an artifact
  with no ports for a few frames and returns its picture: an `application/wasm` artifact in a
  bboxy document shows as that still.
- **Everywhere.** On macOS wasmtime compiles the artifact to machine code with Cranelift. On iOS,
  where apps may not make memory executable, it compiles to Pulley bytecode and interprets it.

The ABI is the table at the top of `src/lib.rs`. A Rust cartridge depends on this crate with
`default-features = false`, builds for `wasm32-unknown-unknown`, and uses `bboxy450_wasm::guest`.
`cargo nextest run -p bboxy450-wasm` runs the host against hand-written WAT cartridges;
`--features render` adds the renderer's pixel checks (they say SKIPPED on a machine with no GPU).
