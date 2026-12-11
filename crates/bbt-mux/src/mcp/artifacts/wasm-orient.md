# Play a native WASM cartridge inline

Stage the cartridge under the workspace that owns the reply or document. Run this in Bboxy Python with the path of your staged file.

```python
saved = bboxy.artifact_store(media_type='application/wasm', source_path='lanterndelve2.wasm')
print(f"[Play LanternDelve 2](artifact:{saved['id']})")
```

Place the resulting Markdown on its own line in the assistant reply or document, outside a code fence. The native Markdown renderer creates the player there. Click the frame to focus keyboard input. In LanternDelve 2, press Enter for the hero picker, 1 to enter the keep, and D to move right. Verify input changes the game in each view.

Use `[Play](artifact:ID:REVISION)` to pin a version. A link with just the ID follows updates. Use the real ID from that workspace's successful store receipt. For a task demo, place the pinned link on its own line in the task brief. The task and the cartridge must belong to the same workspace.

Choose **Zoom** on the player to fill the current transcript panel or document viewport. **Restore** returns the game to its inline size. **Float** moves the running player into a movable, resizable native window. The transcript window carries its source pane title. A document window carries the document path. Use **Show** on the inline frame to raise its window. Choose **Dock** in the source or close the floating window to resume inline when the source is visible. A floating player stays open when its source view closes. The stored cartridge remains available by ID.

On a paired iPhone, tap the task in **Tasks** to read the document and run the embedded cartridge. Tap the game to direct touch and hardware keyboard input to it. **Done** returns to the list. The paired Mac supplies both the task body and the requested artifact revision.

The guest exports `frame(dt: f32)` and can export `init()`. It imports the Bboxy guest ABI for drawing, keyboard and pointer input. Inline players run with no granted ports. A cartridge using unsupported imports is refused. On `artifact_image_refused`, read the returned import or trap message and check the installed host against the cartridge ABI. For revision conflicts and reads, use `artifact_orient`.
