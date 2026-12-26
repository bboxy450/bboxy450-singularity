# Servitors: build anything interactive or remote as one WASM file

A servitor is a WASM program (a "cartridge") with one named job. It keeps working after its maker leaves. Build one for exactly two reasons:

- **Embed something interactive** in a reply or a document: a game, a phone screen, a control, a live view, a simulation, a CAD part.
- **Use an outside resource**: a worker on a remote machine or a cloud, hardware we can reach.

The same file runs in a pane, on a paired iPhone, in a process on another machine and as a bootable image with no operating system. Its imports are all the operating system it needs.

## Make one: new, build, place

In Bboxy Python, three lines take you from nothing to a playing servitor:

```python
path = servitor.new("clock", kit="game")      # writes ./clock from a template; never overwrites
built = servitor.build(path)                  # compiles, stores the artifact, returns id and revision
print(built.play)                             # [Play clock](artifact:ID:REVISION)
```

Then edit `clock/src/lib.rs` and call `servitor.build(path, update=built)`: the same artifact moves to its next revision, and a build that fails leaves the last working revision playable.

Without Python: call `servitor_new {name, kit}`, write each returned file where it says (refuse to overwrite), run the returned `build` command in that directory, and store `target/wasm32-unknown-unknown/release/NAME.wasm` with `artifact_store {media_type: "application/wasm", source_path}`.

| Kit | Starts you with |
|---|---|
| `game` | steer with arrows, WASD or a held pointer to collect coins in 3D |
| `screen` | a phone screen: title bar, tappable list, a button, laid out from the reported size |
| `sim` | a fixed-step simulation: the same inputs give the same world bytes |
| `cad` | a parametric part: the design is a few numbers, sent out on a port |
| `worker` | no picture: takes jobs on one port, answers on another |

## Try phone sizes in Singularity

Click a running servitor in a reply, document, pane or floating window. Use **Page Down** or **Page Up** (Fn + Down or Up on a Mac laptop) to cycle through the declared size, 320×568, 568×320, 390×844 and 844×390. Each player keeps its own choice through Zoom, Float and Dock. Try opening a pinned version beside a live link, then edit and rebuild the live version to compare them. The `screen` template displays the logical size and reflows its list. Click to tap or hold to steer. Coordinates start at the top left.

Use `built.follow` to follow revisions and `built = servitor.build(path, update=built)` after each edit. Keep the state layout compatible to preserve the selection and count. Close the pane to stop. This previews WASM layout and a single pointer. Check system keyboards, safe areas and multi-touch separately on mobile.

## What you write against

One `no_std` crate, `bboxy450-servitor`, copied into every new servitor as a single file you can read: `bboxy450-servitor/src/lib.rs`.

- **Run:** export `frame(dt: f32)`; `init()` is optional.
- **Draw:** `sky`, `camera`, `box3`, `box_yaw`, `light`, `look`, `rect`, `text`. A frame is a list of things to draw, not pixels.
- **Input:** `input()` gives time, view size, pointer position, `down` and `tap`; `key(code)` gives held keys. A touch is the pointer.
- **Ports:** `send(port, bytes)` and `recv(port, buf)` are the only way out. Name the ports you want in `meta!`; the owner grants them or not, and the servitor must run either way. Importing `send`/`recv` never grants a port; an owner grants ports at launch, per instance, and inline players run with none. `send` returns `false` when the port is denied, full or the message is too big; `recv` returns `Ok(None)` when nothing is waiting.
- **World:** keep everything that must survive in one plain struct and hand it over with `state!(WORLD)`. No pointers inside. Those bytes are what the host rewinds, keeps under a code swap and moves to another machine.
- **Say what it is:** `meta!` holds `title`, `w`, `h`, `ports`, and `job`, `watch`, `dismiss`.

`IMPORTS` in that file is the whole list of what a host provides. A cartridge that imports anything else (WASI included) is refused, and the refusal names the import. On `artifact_image_refused`, read the returned import or trap message.

## Place it

Place the resulting Markdown on its own line in the assistant reply or document, outside a code fence. The native Markdown renderer creates the player there. Click the frame to focus keyboard input. Verify input changes the game in each view.

Use `[Play](artifact:ID:REVISION)` to pin a version. A link with just the ID follows updates. Use the real ID from that workspace's successful store receipt. For a task demo, place the pinned link on its own line in the task brief. The task and the cartridge must belong to the same workspace.

The outward corner arrows (**Zoom**) fill the current transcript panel or document viewport. The inward arrows (**Restore**) return the artifact to its inline size. The arrow leaving a square (**Float**) opens a movable, resizable Singularity window. Drag its title bar to move it or an edge to resize it. The title bar uses the same treatment as the main window. A transcript window carries its source pane title and a document window carries its document path.

The returning arrow (**Dock**) brings the artifact back inline. Closing the floating window also docks it. Use the stacked-window icon (**Show**) to raise a floating artifact from its source. Zoom, Float and Dock keep the same WASM player running. A floating player stays open when its source view closes; the stored cartridge remains available by ID. On iPhone the corner arrows enter or leave fullscreen. Tap the game to reveal them after they fade.

On a paired iPhone, tap the task in **Tasks** to read the document and run the embedded cartridge. Tap the game to direct touch and hardware keyboard input to it. **Done** returns to the list. The paired Mac supplies both the task body and the requested artifact revision.

## Say three things beside its link

Its job in one line, how to watch it work, and how to dismiss it.

## Where it runs

The servitor body check (`make test-servitor`) plays every cartridge in one fixed loop on each body: it hashes the draws, ignores `log`, presses no keys, denies every `send`, and answers `recv` once with a boot message. Write a servitor that still runs under those rules.

Today a servitor runs where it is shown: a pane, a floating window, a paired iPhone. Running one on another machine, listing, watching, moving and dismissing running servitors are being built in `tasks/2026-12-11-bootable-wasm-servitors`; they appear as `servitor_start`, `servitor_list`, `servitor_watch`, `servitor_move` and `servitor_dismiss` when they exist. Until those names are in your catalogue, do not promise them.

For revision conflicts and reads, use `artifact_orient`.
