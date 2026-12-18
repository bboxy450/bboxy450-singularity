# Mermaid fixture provenance

`docs/` (20 files) and `state/` (20 files) contain examples copied from the
Mermaid documentation. The original fixture import revision and exact per-file
source URLs were not recorded; they remain unknown. No origin revision is
inferred from the license retrieval below. The `.mmd` bytes are retained.

The accompanying `LICENSE-MIT` is the exact upstream license text retrieved on
2026-10-28 using `gh api repos/mermaid-js/mermaid/license`. It identifies
Copyright (c) 2014-2022 Knut Sveidqvist. Its API Git blob SHA is
`2e5daebd2ad0fb200080a27d98aec5f04902acdd`.
Exact blob: <https://api.github.com/repos/mermaid-js/mermaid/git/blobs/2e5daebd2ad0fb200080a27d98aec5f04902acdd>.
Upstream project: <https://github.com/mermaid-js/mermaid>.
This retained current notice documents the upstream grant; it does not establish
which historical documentation revision supplied these fixtures.

The project's own diagrams are read straight from the `.bboxy` records by the
test (`bboxy()` in `fixtures.rs`); they are no longer copied here.
`regressions/c1-live-seats-2.mmd` is one of them, copied from
[.bboxy/specs/c1-live-seats.md](https://github.com/bboxy450/bboxy450-singularity/blob/main/.bboxy/specs/c1-live-seats.md)
and pinned because a layout regression test names it. This directory is a mixed
provenance test corpus, not a blanket claim that the Mermaid examples are
bboxy450-owned code. Upstream notices and prior grants remain in force.

Project source: <https://github.com/bboxy450/bboxy450-singularity>.
Accurately credit copied, adapted or translated reuse; independent inspiration
credit is requested. Policy:
<https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md>.

`cards/RemoteDelivery.mmd` is generated from `RemoteDelivery` by
`bboxy450-term-remote/tests/delivery_card.rs`; the fixture test compares it with
the card and runs the same parse/layout checks as the rest of this corpus.
