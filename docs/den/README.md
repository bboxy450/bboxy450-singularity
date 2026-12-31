# Den atlas evidence

Run `python3 -B docs/den/verify_history.py` after `make sync-den`. The check
rebuilds the pinned map and ZIP with two hash seeds and compares their bytes.

Each Rust ledger's sixth field matches `parts[key].history[path]` in map.json.
Rows retain kind, title, pinned URL and via. A known event has an ISO date and
a dateBasis of commit, created, filename (dated task), or decision (D8).
Unknown events sort last by URL with null date and snapshot basis.
snapshotDate always gives the pinned KB capture date.

For each file, omitted counts additional distinct sources of the same kind
after filtering. Read it once per kind. The endpoints sample exact-path
commits. Up to two trailer tasks take precedence over a single file task.
Other kinds show one source each. D8 takes priority, then file mentions,
component mentions and one hop from visible tasks, in record path order
within a tier. A sample does not settle disagreements between records.

Local `target/den-citations.json` counts distinct wiki targets per source
in the eligible KB text. Missing means zero matches in the filtered index,
ambiguous means multiple matches, and absent counts records with no parsed
reference. Only singletons resolve. Up to ten examples per failure reason
give source, first line (one-based) and match count. Diagnostics stay out
of the public map and package.

The original edges triples remain. Each part's relations retain each
outgoing compiler edge in order. The from, request and to fields are exact
ZIP filenames including .den. The one-based line names the link or tagged
include (mode link or den). Only the bound root loses its temporary directory.
The verifier checks all packaged declarations, edge multiplicity and
acyclicity of the combined pinned graph. Den expands includes and leaves
links inert. This check makes no acyclicity claim for arbitrary links or
the KB citation graph.
