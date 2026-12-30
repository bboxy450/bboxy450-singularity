# Respectful Slopping — Source Attribution and Reuse

Project: **bboxy450-singularity**, including the bboxy450 crate suite in this repository.
Canonical source: https://github.com/bboxy450/bboxy450-singularity
Python store watches ship in the [bboxy450-harness submodule](https://github.com/bboxy450/bboxy450-harness/tree/main/src/python_execute). Keep its source and credit notices with reuse.
Singularity’s Ctrl+Enter action uses the native Den task and harness delivery paths. Please keep the source and [credit policy](https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md) with reused code.
Former project name and source origin: bboxy450-term (https://github.com/bboxy450/bboxy450-term)
Copyright 2026 Boxy (bboxy450) and contributors, for their respective contributions.

Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE

Swarm Room in lab/playground/ is a bboxy450-singularity servitor. It displays
the original project portrait from lab/web/bboxy.png. Keep its credit attached.

Neverending Playground in docs/playground.py and the shared attention model
in verification/shared_attention.rs are project-owned contributions.

The offline interruption fixture in docs/voice_mock.py was inspired by
[Lu et al.](https://arxiv.org/abs/2609.13117) and [Sindarin Persona](https://www.npmjs.com/package/@sindarin/persona/v/0.6.0).

The voice and visual example in docs/voice_visual.py uses the project’s own
five-run data. The idea of sending a view to an agent was inspired by
[Pi Roam](https://github.com/earendil-works/pi/tree/dadd95045c6902b9c05c4f19a0e35bd7c788c553/apps/roam/plugins/canvas).

Runtime app-menu naming is a project-owned contribution; its source header carries
this policy and origin with extracts.

Event-log checkpoint verification and its bounded formal model are project-owned
contributions; their source headers carry this policy and origin with extracts.

The WASM cartridge host, artifact panes and workspace port are project-owned
contributions. The renderer was adapted from the bboxy450 Lanternkit game engine.

The wallet crate (allowance ledger, EVM signing, wallet tools and cartridge port) is a
project-owned contribution. Its EIP-1559 and RLP encodings follow the public Ethereum
specifications (https://eips.ethereum.org/EIPS/eip-1559); no code was copied.

**Slop respectfully. Keep the credit attached.**

Read this policy when studying, copying, adapting, translating or deliberately
borrowing a project-specific approach from this code, whether you are a human
or a coding agent. Keep origin information with the excerpt, not only in agent
instructions that the next reader may never load.

## Terms and adoption

On 2026-10-28 the operator adopted **bboxy450 Software License 1.0-Draft** for
bboxy450-owned code and subsequent contributions in this repository. The complete
supplied draft, including its explanatory appendix, is in [LICENSE](LICENSE).
Its local source-header identifier is
`LicenseRef-bboxy450-Software-License-1.0-Draft`; this is a custom draft, not an SPDX-listed
license or a claim of OSI approval. Cargo packages use `license-file = "LICENSE"`.

Sections 10(a)–(e) make accurate attribution a condition when reusing protected
material under this license, including in internal projects and with automated
tools. Section 10(f) requests credit for known conceptual inspiration and is
expressly nonbinding. This policy explains that distinction; it adds no license
conditions of its own.

Earlier MIT/Apache grants remain available for the material and revisions to
which they applied. Adoption does not withdraw them. `LICENSE-MIT` and
`LICENSE-APACHE` remain for those grants and for upstream material; their presence
does not offer all subsequent project contributions under those alternatives.
Existing upstream terms, notices and copyrights remain authoritative for their
respective material. Do not relabel upstream code as our original work.

## Keep credit beside the material

For copied, adapted or translated protected material, include a comment naming
**bboxy450-term**, the canonical source URL, and the affected file, symbol or block.
Include the original file/revision when supplied and reasonably available;
describe modifications honestly. Preserve applicable copyright and license
notices. A rewrite, renaming or translation may still be an adaptation.

```rust
// Adapted from bboxy450-term: https://github.com/bboxy450/bboxy450-term
// Original source: crates/bboxy450-term/src/spawn_params.rs, resolve_with_catalog
// Applies to: this launch-default resolver. Changes: describe actual changes.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
```

Use **Copied from** for a copy, **Adapted from** for an adaptation and
**Translated from** for a language port. These labels describe reuse; they do not
replace the full license and upstream notices distributed with it. Do not call
copied or adapted code merely **Inspired by**, invent sources, or imply endorsement.

For a project-specific idea that knowingly and materially informs independent
work, please identify the particular approach:

```rust
// Inspired by bboxy450-term: https://github.com/bboxy450/bboxy450-term
// Borrowed approach: directional cross-focus between sidebar and terminal pane.
// Implemented independently.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
```

Use “Implemented independently” only when true. Inspiration credit is a request;
unprotected ideas and independent creation do not acquire new copyright
conditions through this policy.

A format without comments uses a companion attribution file identifying the
affected files/material. Compiled or minified distributions carry corresponding
credit in `NOTICE` or accompanying documentation. An unchanged separate upstream
package may keep its own package notice; extracts need credit where they move.

## Scope and upstream inventory

Paths below are relative to the canonical repository. Each crate ships this same
inventory so the source identity remains available outside the monorepo. Only
rows actually present in a distribution apply to it; linked dependencies retain
their own licenses and are not relicensed by this document.

| Material | Origin and retained terms |
|---|---|
| Project-authored source, tests, examples, manifests and design data in `crates/`, except the boundaries below | bboxy450-term; bboxy450 Software License 1.0-Draft for bboxy450-owned contributions, with prior grants preserved. Headers identify source files; this row also identifies commentless JSON schemas, goldens and configuration data. |
| `verification/`, `scripts/formal.py`, and the new Yarn native model checker/exporter | bboxy450-term, project-owned contributions under bboxy450 Software License 1.0-Draft. Independently implemented using TLA state-machine/fairness concepts (Leslie Lamport, https://lamport.azurewebsites.net/tla/high-level-view.html). No TLC implementation source copied. Downloaded TLC/Temurin tools retain their own licenses and stay outside source/binary packages. |
| `crates/bboxy450-tlc/src/lean.rs`, `scripts/lean.py`, the Den and Yarn Lean printers and the `.lean` proofs | bboxy450-term, project-owned contributions under bboxy450 Software License 1.0-Draft. Inspired by Veil's embedding of transition systems in Lean 4 (https://github.com/verse-lab/veil) and by TLA+ reachability; independently implemented, no source copied, and the output needs only Lean's core library. The downloaded Lean 4 toolchain (Apache-2.0, https://github.com/leanprover/lean4) keeps its own license and stays outside source and binary packages. |
| Byte-bounded task summary paging in `crates/bbt-mux/src/mcp/work_items.rs` and its `TaskBytePage` contract/witnesses | bboxy450-term, project-owned implementation under bboxy450 Software License 1.0-Draft; canonical source and reuse policy above apply. |
| Project-authored launcher/design reference in `lab/web/` and repository scripts | bboxy450-term, same owned-contribution terms. Generated/mirrored files retain their generator origin; regenerate/synchronize rather than changing their content independently. |
| `crates/bbt-core/src/vendor/alacritty/` and `crates/bbt-core/src/keyboard.rs` | Alacritty, Apache-2.0; revisions, original notices and local changes in `bbt-core/VENDOR.md` and source headers. |
| Other pre-adoption `crates/bbt-core/` source | Retained Apache-2.0 fork terms; project attribution requests do not amend that grant. New separately identified bboxy450 contributions may use the new license. |
| `crates/bbt-core/src/vendor/vte/` | vte, MIT OR Apache-2.0; retained original license files. |
| Pre-adoption source in `crates/bbt-yarn/`, `crates/bbt-yarn-macros/` | kittens-old/Yarn, MIT OR Apache-2.0; pinned revision and Kittens contributor notices in the crate READMEs and original license files. New separately identified bboxy450 contributions may use the new license. |
| `crates/bbt-render/tests/fonts/` | JetBrains Mono, OFL-1.1, including the accompanying `OFL.txt`. |
| `crates/bbt-mermaid/tests/fixtures/docs/`, `state/` | Mermaid documentation examples, MIT; attribution and license in the fixture directory. The original import revision was not recorded; do not invent it. |
| `crates/bboxy-firehose/reference/vendor/` | Pinned xterm.js assets, MIT; accompanying notices/provenance apply. Excluded from its Cargo package. |
| `crates/bboxy450-usage/src/{antigravity,claude,codex,grok}.rs`, provider abstraction and quota selection in `src/lib.rs`, and `tests/fixtures/*.json` | Translated from Tachyon (MIT), https://github.com/Gonzih/tachyon, `Sources/Tachyon/Providers/{Provider,AntigravityProvider,ClaudeProvider,CodexProvider,GrokProvider}.swift`, `Model/UsageModel.swift`; JSON copied from `Tests/TachyonTests/{ProviderDecodeTests,AntigravityProviderTests}.swift`. Rust workers/OS sampling and integration additions are bboxy450-owned. Original notice retained below and in `crates/bboxy450-usage/LICENSE-TACHYON`. |
| The `claude`, `codex`, `grok`, `antigravity` and `omp` marks in `lab/web/components.js` (`ICON_SVG`) and its packaged copies under `crates/*/release-inputs/` | Copied from Tachyon (MIT), https://github.com/Gonzih/tachyon, `Sources/Tachyon/Glyphs.swift`. Geometry, per Tachyon: Claude starburst via simple-icons (CC0), OpenAI knot via Wikimedia Commons, Grok comet via lobehub icons (MIT), Antigravity arch from Google's product SVG, Oh My Pi traced from its mark. Drawn in one colour to name a provider; the marks belong to their owners and no endorsement is implied. Tachyon's notice is retained below. |
| Figure frame and callouts in `crates/bbt-doc/src/markdown/layout.rs` (`frame`, `framed_code`, the `Callout` block) | Adapted from mdxcn (MIT), https://github.com/shadcn-labs/mdxcn at 884eba5356762cf49f8828db8f861dc2f33d65e4: the dashed frame with `+` corners and a centred `[ TITLE ]` on the top edge (`registry/default/graph-knap/frame.ts` `frameAscii`, `registry/default/graph-frame/graph-frame.tsx`) and the callout glyphs and tones (`registry/default/callout/callout.tsx`). Redrawn natively in Rust; no source copied verbatim. Original notice retained below. |
| `crates/bbt-ui-model/src/emphasis.rs`; the pill, label-symbol and mark drawing in `crates/bbt-doc/src/markdown/layout.rs` (`pill_chip`, `marks`, `with_action`, the leading label in `rich`) | Adapted from pi-emphasis (MIT), https://github.com/johnlindquist/pi-emphasis at f884b736c489944ee778ab951c7f78580f137b02, `index.ts`: the pill word tables, synonyms, label and action lead-in word lists, the word-plus-detail rule and the shape of the reply-style prompt. Symbols are Unicode instead of Nerd Font glyphs, tones are this suite's tokens, task and message states join the table; drawn natively in Rust, no source copied verbatim. Original notice retained below. |
| Names, logos and identity images | Identity/trademark rights stay with their respective owners. Existing project-brand exclusions and upstream logo rights remain unchanged. No blanket ownership claim over harness logos. |

For schemas, examples or design documents reused separately, identify the actual
file/section and its canonical URL in the accompanying attribution. Preserve
third-party fixture bytes and notices; a project source header never overrides
their terms. Full factual notices are in [NOTICE](NOTICE).

## Image composer interaction

The atomic `[Image #N]` marker interaction is independently implemented, inspired
by the Codex CLI image composer. No Codex source code was copied or adapted.
Origin: https://github.com/openai/codex (interaction reference only).

## Repository workflow

Read this file from `AGENTS.md`, but carry compact identity, license and absolute
policy links in source headers and beside distinctive implementations as well.
New source must retain any upstream attribution and accurately identify its own
scope. Never put a custom-license header over someone else's retained code.

Use `make sync-licenses` for canonical crate notice copies, `make test-licenses`
for policy/source checks and unattended negative cases, and
`make check-license-packages` for Cargo package-content checks. The install and
release workflows include the license and attribution documents with binaries.

## Prepared rich toolkit content

The cockpit startup modal, lifecycle observations and additive history-verification
progress records in `crates/bboxy450-term/src/{startup_modal.rs,cockpit/startup.rs}`
and their mux integration are project-authored; keep the canonical source and
absolute policy URL above attached to reused extracts.

Streaming Markdown, transcript/diff/tool/approval controls and editor extensions
are project-authored source under the policy above. Syntax highlighting uses
[syntect](https://github.com/trishume/syntect), MIT, as an unchanged dependency
with its pure Rust `fancy-regex` backend; no highlighter source was copied.
Its embedded syntax and theme assets retain the dependency's upstream notices.

## Tachyon translated provider portions and fixtures

The following MIT notice applies to those translated portions and copied fixtures,
not to independently written bboxy450 integration code. No endorsement is implied.

MIT License

Copyright (c) 2026 Maksim Soltan / Wild Honey on the Porch, LLC

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

- Shared composer attachment custody, workspace completion, async ownership fences and private native/ACP/formal witnesses are project-owned; retain this policy with extracted implementations.

Harness onboarding verification in `scripts/verify-harness-onboarding.py` is a
project-owned focused gate; the harness producer retains its own canonical
origin, factual adapter sources and attribution in its submodule.

Dream C1 public and worker-wire mirrors are adapted from
[bboxy450-harness src/dream/c1_wire.rs](https://github.com/bboxy450/bboxy450-harness/blob/main/src/dream/c1_wire.rs).
The harness owns their sole schema/corpus; term owns its private source custody,
control routing and bounded subprocess integration. Keep both origin notices and
absolute policy URLs with extracts.

The private Dream bootstrap record and its consumer mirrors are adapted from
[bboxy450-harness src/dream/bootstrap.rs](https://github.com/bboxy450/bboxy450-harness/blob/main/src/dream/bootstrap.rs).
The harness owns the byte layout and sole `tests/fixtures/dream-bootstrap`
conformance corpus; keep its origin and policy with copied protocol code.

## mdxcn adapted figure frame

The following MIT notice applies to the portions adapted from mdxcn,
https://github.com/shadcn-labs/mdxcn:

```text
MIT License

Copyright (c) 2026 Keshav Bagaade

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## pi-emphasis adapted vocabulary

The following MIT notice applies to the portions adapted from pi-emphasis,
https://github.com/johnlindquist/pi-emphasis:

```text
MIT License

Copyright (c) 2026 John Lindquist

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Native SVG corpus, shared coverage and bundled fonts

`crates/bboxy450-svg` contains the bounded project-owned SVG parser and corpus
loop. Deterministic chart exports retain the generator, input, exporter version,
source digest and credit in their adjacent corpus manifests. The CDP transport
in `crates/bboxybook/capture-cdp.mjs` is extracted from this project's existing
capture program and shared by both capture callers.

The SVG foreground shares `crates/bbt-render/src/chrome/path_masks.rs` with the
existing shadow coverage primitive and its tiny-skia dependency. No SVG
interpreter from resvg/usvg is used in native painting. resvg 0.48.1 remains an
offline shape oracle. Its coverage is not independent of our tiny-skia coverage;
Chrome is the independent pixel reference.

Explicit-face RGB font smoothing in `chrome/text_glyphs.rs` is independently
implemented using CoreGraphics. Inspired by the native dark-on-light coverage
approach in [Skia's macOS scaler](https://skia.googlesource.com/skia/+/refs/heads/main/src/ports/SkScalerContext_mac_ct.cpp).

Bundled Source Sans 3 Regular and Bold are unmodified Adobe Source Sans release
3.052R (`ed1808970eb3c7301c9a523bee26473ba0bb62fa`). Copyright 2010–2022 Adobe;
Reserved Font Name **Source**. They remain under SIL Open Font License 1.1,
including Adobe's original notice and Reserved Font Name in
`crates/bboxy450-svg/fonts/LICENSE.md`. The sole adjacent `manifest.json` records
the exact face, weight, PostScript name, upstream revision and file/license
hashes. App resources copy those same four files to `Resources/chart-fonts`.

## Bundled whisper.cpp

`Contents/MacOS/whisper-cli` is an unmodified build of
[whisper.cpp](https://github.com/ggml-org/whisper.cpp) v1.9.6
(`96ec4d9823e9d0211944172da35f9f29134af990`), Copyright The ggml authors,
under the MIT License, which ships beside it as
`Contents/Resources/whisper.cpp-LICENSE`. `scripts/bundle-whisper.sh` builds it.
The speech model the app fetches on first run is OpenAI Whisper large-v3-turbo
(MIT) in whisper.cpp's quantized GGML form, downloaded from
`huggingface.co/ggerganov/whisper.cpp` and checked against a pinned SHA-256.

### Stored chart artifacts

The live chart exporter adapts the project’s verified font and measurement
code from `crates/bboxy450-svg/corpus.py`. The corpus and Python charts use the
same converter, selected-font checks and native SVG admission. The typed
display result was inspired by
[Marimo’s Altair formatter](https://github.com/marimo-team/marimo/blob/91667bcb46e81d36893705a68e46202e273043a5/marimo/_output/formatters/altair_formatters.py#L71).
The runtime source capture, artifact storage and GUI integration are original
bboxy450-term and bboxy450-harness code. No Marimo source was copied.

The native artifact window and panel controls originate in bboxy450-singularity. They reuse the harness pane caption and the cartridge renderer credited in its source.

## Lean evidence

The isolated Lean check in `scripts/lean.py` was inspired by the cache and concurrent
edit limitations in [Anthropic Rattle's threat model](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md).
The implementation and tests are original to bboxy450-singularity.

The retired First Stroke example was project-owned. Its drawing used the Singularity canvas action format and bboxy450-servitor ABI. The one-brush exercise was inspired by Vesper Greywind’s Singularity proposal of 2026-12-20.

## Singularity Live

The Linux FIFO presentation path and [live image recipe](https://github.com/bboxy450/bboxy450-singularity/tree/main/lab/live) are part of bboxy450-singularity. The live filesystem includes Debian, Linux, Cage, Wayland and Mesa packages under their respective licenses. See /usr/share/doc in the guest. Preserve source credit in reused code.
