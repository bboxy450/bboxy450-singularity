# ReviewedRevision

A bracket kept its filename after its geometry changed. The CAD review and
grimoire supply the observations. An author wrote the proposed rule in
`candidate.json`. Its scope lets a video editor ask the same question about
a rendered cut. Approval of an editable project falls outside that scope.

From the repository root, build the Den CLI with `make check-den` (requires
the principle keyword). Keep this directory together when copying the example.
The CLI uses `target/debug/bboxy450-den` or the build under `TARGET_DIR`.

```sh
cd docs/den/principles
den=../../../target/debug/bboxy450-den
"$den" evidence --root . --hash cad.md --hash grimoire.json
python3 -B ../../../scripts/distill.py candidate.json | diff - ReviewedRevision.den
"$den" graph ReviewedRevision.den
"$den" evidence --check --root . ReviewedRevision.den
python3 -B ../../../scripts/test-distill.py
```

Supply reviewed, snapshot-relative UTF-8 files and their Den digests in
source order. Den hashes LF-joined lines, ignoring the final newline, and
retains twelve SHA-256 hex digits. Review any drift before changing a pin.
Distillation writes only to stdout. It cannot establish authorship or promote
a candidate.

Keep the candidate and emitted record as the reference pair. Pass both to
`rehydrate` with the snapshot directory, exact target scope and the result
of checking the counterexample. Only an explicit `False` permits reuse.
The caller evaluates the witness. In `test_transfer`, the editor compares
the delivered Y4M bytes with the reviewed bytes. One changed pixel at the
same path invalidates approval. No prose is executed.

## Solve et Coagula

Run `make test-grimoire-graph` from the Singularity checkout. Den resolves
the principle through an explicit binding and orders ReviewCut before Deliver.
The witness accepts the reviewed cut and rejects changed bytes under the same
revision. The host supplies both handlers and checks.

In Python with the trusted checkout on the import path, use the graph returned
by `knowledge_fetch(locator=path, compile=True)`. Bind the include to its KB
path when copying the example into the knowledge base.

```python
from scripts.grimoire import Grimoire

steps = next(node["steps"] for node in graph["nodes"] if node["id"] == graph["root"])
book = Grimoire(steps, handlers, checks)
for name in book.ready():
    book.run(name)
print(book.receipts)
```

Call ready again after each wave. Pass artifact IDs, revisions and digests
through ports. A message can wake the host. Only a checked result makes a
consumer ready. Invalidate a changed producer to retire dependent results.
Receipts live in memory. The host must persist evidence in its log and
reconcile any unknown physical effect before retrying.
