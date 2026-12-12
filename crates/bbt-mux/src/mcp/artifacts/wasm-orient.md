# Play a native WASM cartridge inline

Stage the cartridge under the workspace that owns the reply or document. Run this in Bboxy Python with the path of your staged file.

```python
saved = bboxy.artifact_store(media_type='application/wasm', source_path='lanterndelve2.wasm')
print(f"[Play LanternDelve 2](artifact:{saved['id']})")
```

Place the resulting Markdown on its own line in the assistant reply or document, outside a code fence. The native Markdown renderer creates the player there. Click the frame to focus keyboard input. In LanternDelve 2, press Enter for the hero picker, 1 to enter the keep, and D to move right. Verify input changes the game in each view.

Use `[Play](artifact:ID:REVISION)` to pin a version. A link with just the ID follows updates. Use the real ID from that workspace's successful store receipt. For a task demo, place the pinned link on its own line in the task brief. The task and the cartridge must belong to the same workspace.

The outward corner arrows (**Zoom**) fill the current transcript panel or document viewport. The inward arrows (**Restore**) return the artifact to its inline size. The arrow leaving a square (**Float**) opens a movable, resizable Singularity window. Drag its title bar to move it or an edge to resize it. The title bar uses the same treatment as the main window. A transcript window carries its source pane title and a document window carries its document path.

The returning arrow (**Dock**) brings the artifact back inline. Closing the floating window also docks it. Use the stacked-window icon (**Show**) to raise a floating artifact from its source. Zoom, Float and Dock keep the same WASM player running. A floating player stays open when its source view closes; the stored cartridge remains available by ID. On iPhone the corner arrows enter or leave fullscreen. Tap the game to reveal them after they fade.

On a paired iPhone, tap the task in **Tasks** to read the document and run the embedded cartridge. Tap the game to direct touch and hardware keyboard input to it. **Done** returns to the list. The paired Mac supplies both the task body and the requested artifact revision.

The guest exports `frame(dt: f32)` and can export `init()`. It imports the Bboxy guest ABI for drawing, keyboard and pointer input. Inline players run with no granted ports. A cartridge using unsupported imports is refused. On `artifact_image_refused`, read the returned import or trap message and check the installed host against the cartridge ABI. For revision conflicts and reads, use `artifact_orient`.

## A cartridge is a servitor

A servitor is a WASM artifact with one named job that keeps working after its maker leaves. Build one for exactly two reasons:

- **Embed something interactive** in a reply or a document: a game, a control, a live view, an editor.
- **Use an outside resource**: a remote machine, a cloud, hardware we can reach.

When you make one, state three things beside its link: its job in one line, how to watch it work, and how to dismiss it. Keep its whole world in the state block (`state()`, `state_size()`): those bytes are what lets the host rewind it, swap its code while it runs, and move it to another machine. Reach outside only through granted ports. The import table is all the operating system a servitor needs, so the same file runs in a pane, in a process, and as a bootable image with no OS under it (`make test-servitor` boots one and checks its world against the native run). Deploying to a remote machine is being built in `tasks/2026-12-11-bootable-wasm-servitors`; until its tools appear in your catalogue, a servitor runs where it is shown.
