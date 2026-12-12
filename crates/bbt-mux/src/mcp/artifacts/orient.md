# Native artifacts

Use `bboxy.artifact_store` in Python to store content in the current admitted workspace. Use `content` for JSON or UTF-8 text and `source_path` for a regular file staged under the workspace root. The returned `id`, `revision`, and `digest` identify what the host accepted.

Read the current version with `bboxy.artifact_read(id=saved['id'])`. Pass `revision=` for an exact version. Binary and large reads return a resource link. For supported display media, paste the returned `reference` in ordinary reply or document Markdown. `snapshot_reference` pins that revision.

Update SVG or WASM with `bboxy.artifact_update(id=saved['id'], expected_revision=saved['revision'], source_path=path)`. Supply the full list of exact input pins when the artifact depends on other revisions. On `artifact_conflict`, read the current revision and reconcile. On an unknown outcome, inspect `operation_status` with the original operation ID before retrying.

Put a playable link on its own line in a reply or the body of a task. Use `[Play](artifact:ID:REVISION)` to keep a task demo reproducible. The corner-arrow icon zooms an artifact to fill the panel. The arrow leaving a square floats it in a window with Singularity chrome. Dock returns it inline. The cartridge keeps its running state as it moves. Raster and vector artifact previews use the same desktop icons. Call `artifact_wasm_orient` for the storage and playback example. A WASM artifact is a servitor: one named job, embedded where people read or sent to a machine we can use; that guide says how to design one.
