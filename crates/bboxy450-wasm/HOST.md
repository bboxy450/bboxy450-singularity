# Singularity cartridge host

A cartridge is a stored WASM artifact. Open the artifact by ID to follow its latest
revision, or by ID and revision to keep a fixed build. The same open command can
place it in a new tab, a right split, or a lower split. A pane is a view owned by
the Singularity window. A cartridge can supply a CAD editor, game, harness, coding
agent, or another interactive system through the same host interfaces.

## Artifact lifetime

Reuse the existing split tree and scoped artifact resolver. The pane records its
artifact address, workspace scope and selected grants. Opening records the source
once. Read the signed descriptor and its stored bytes through the artifact door.
A watcher consumes committed revision events by matching root and artifact ID.
A debugger or harness compiles a cartridge and calls `artifact_update` with the
same ID and expected revision. The pane updates in place. A pinned pane continues
to show its selected revision.

Each visible pane owns one worker, latest input and latest prepared frame. An
artifact event raises the desired revision. At most one candidate per pane loads
at a time. Every completion carries the pane's instance, scope and revision;
the pane admits it only while all three still match. Recreating the pane assigns
a new instance even if it opens the same artifact. Closing or hiding the pane
stops frame demand and retires its work. Tabs retain source and explicit grants.
State checkpoints include the schema tag and source identity.

Validate and initialize a candidate on the worker. Prepare its first frame
before replacing the running frame. Use `Cart::swap` to carry the world when
state tag and length match. A changed layout starts with the new world's initial
state. An unsuccessful load, initialization, frame, or shader preparation leaves
the previous picture running and gives the pane the failed revision and reason.
Resolve late replies against the grant and runtime generation that issued them.

## Built-in ports and host tools

The `bboxy` module provides drawing, input, logging, and named message ports.
A port is granted by the host for this pane, revision lineage and workspace.
The cartridge metadata lists requested ports. Metadata is an input to admission.
The pane's explicit grant sets the operation, resource, rate, byte limits and
expiry. The host creates opaque handles scoped to the issuing pane. A guest
receives a versioned catalog of its granted methods and the schema for each.
Calls and replies carry a request ID and bounded payload. Handle generations
prevent a replacement cartridge from inheriting an old resource accidentally.

| Port | Host operations | Resource scope |
| --- | --- | --- |
| workspace | List, stat, read, write and watch; atomic replacement and change notifications | Operator-selected directory handles with read/write rights. Resolve children relative to the handle and preserve the native workspace fence. |
| network | HTTP exchange and bidirectional streams | Exact endpoint/origin rules, connection and byte budgets, host-owned TLS and DNS. Apply the grant to resolution, redirects and each opened stream. |
| process | Start an approved executable profile, attach bounded terminal streams, interrupt and close | Profile, workspace, argument schema, environment allowlist and lifetime tied to a specific grant. |
| harness | ACP sessions and the existing seat tool catalog | Assigned workspace, seat role and explicit tool names. Backend admission owns authentication and side-effect receipts. |
| data | Durable key/value, clipboard, file picker, artifact read and publish | Pane namespace or an explicit user resource. System UI owns user selection. |
| graphics | Upload meshes and textures, create pipelines, encode supported compute and render passes | Pane-owned GPU handles, allowed formats and features, resource and command budgets. |
| input, clock, log | Focused keyboard/pointer/touch, frame time, bounded diagnostics | This pane and its display clock. |

Service IO runs on the existing blocking or async owners. A cartridge never has to
hold up its next frame while a service accepts work. A full queue gives backpressure.
Unknown effect receipts retain the operation ID; the next revision can inspect the
result through host custody. Per-pane queues and budgets prevent a held network
request, tool call or cartridge step from blocking other panes. Grant revocation
closes resources and prevents late replies from changing the pane.

## Rendering

Keep the renderer on Singularity's wgpu device and compose each completed pane
texture in the ordinary GPU frame. The simple draw list is available directly.
For CAD and advanced games, the graphics port accepts typed command lists and
WGSL into resources created on the same device. Validate sizes, buffers,
bind-group layouts, shader stages, handle ownership, texture usage, and configured
draw and dispatch limits before encoding. Resource creation and shader preparation
run outside the window thread. Begin with one offscreen target per visible pane,
reused across frames. Incorporate the last complete texture into the app frame
even if the guest misses the next deadline.

Use the existing display link. At 120 Hz a frame interval is about 8.33 ms.
Advance visible cartridges toward the display cadence, coalesce obsolete work,
and measure CPU preparation, GPU encoding, presentation age and misses separately.
Allocate budgets from the app's measured frame intervals before raising workloads.
Inactive panes stop stepping. Offscreen tests can drive the same frame clock and
capture either the pane texture or the entire split.

## Implementation order and evidence

1. Open a live artifact address and a pinned address in real tabs and splits.
   Publish A, B and A again through the existing artifact API. Assert the same
   pane and split retain focus and dimensions, the live pixels follow, and the
   pinned pixels remain associated with their original revision.
2. Drive a WASM frame worker from pane visibility and input. Present through the
   app GPU encoder. Observe deterministic input, compatible and incompatible swap,
   failed candidate rollback, and cancellation after close.
3. Add the versioned host tool catalog and one scoped workspace read service.
   Verify denied resources, bounded messages, payloads and replies, and stale
   completion fencing. Add write, network, process and ACP independently against
   the same grants and receipts.
4. Add a typed GPU resource and pass API. Start with one WGSL render pipeline and
   a known textured model. Measure native presentation on a 120 Hz display
   alongside a real terminal split, then expand the supported commands.

The lifecycle model bounds two panes, two workspace grants, three revisions
including repeated bytes, and at most one outstanding load per pane. Model
registration, display admission, close, reopen, revoke, and out-of-order
completion as separate actions. Check that only the current instance and grant
can present, that a failed candidate leaves the earlier frame, and that the
latest admitted build becomes visible under weak fairness of preparation and
presentation when the pane and grant stay live. Remove the revision and instance
checks independently as broken controls. Use private real-app tests for storage,
permissions, GPU pixels, state and timing.
