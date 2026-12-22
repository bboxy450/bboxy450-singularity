---
id: 01M5MSBWYSH6HK73HKZ8E9ZYV4
number: 151
type: spec
title: licensing — which crate carries which license, and why
status: decided
links:
- to: '[[d8-open-source]]'
  rel: decision
- to: '[[d34-licensing]]'
  rel: decision
- to: '[[d36-apache-code-placement]]'
  rel: decision
- to: '[[d50-licence-when-mit-when-apache]]'
  rel: decision
- to: '[[d51-frontmatter-is-the-gui-kit]]'
  rel: decision
- to: '[[d52-brand-and-face]]'
  rel: decision
- to: '[[open-source]]'
  rel: constrains
- to: '[[terminal-core]]'
  rel: spec
- to: '[[yarn]]'
  rel: spec
- to: '[[2026-10-22-architecture-round-1]]'
  rel: decisions
created: 2026-10-23T16:26:37Z
intent: bboxy450-owned contributions carry the bboxy450 Software License 1.0-Draft, upstream licenses and prior grants stay intact, and reused protected material keeps accurate source attribution.
updated: 2026-11-16T19:44:56.342Z
created_by: seat:01M79HGAW321GYNK8468FYN4K9
updated_by: seat:01M79HGAW321GYNK8468FYN4K9
authorship:
  signer: seat:01M79HGAW321GYNK8468FYN4K9
  kind: seat
  public_key: O/GLv3wEDMQc2X2CJwZN8QH5avRWsmx3x4SdZZC6lKU=
  process_generation: '1'
provenance:
  digest: sha256:34ba96adb2da825bfb5bf789b958d305c911cac280eb65c59b452feeea96b64c
  frontmatter_digest: sha256:90c246a9eb174c3bc3aaf3140199d2ab9cf1daa0f19c69aa4b24a5f9df7aaeb5
  signer: seat:01M79HGAW321GYNK8468FYN4K9
  sig: bCPsq6m2wLJKhRdwQTzlxSFf+h2ZvJQSiDv0zOPYqdBnw5fjkNjSj+f01eLEZeYQBejmwpRodXD2fawu/G4tAA==
  log: bboxy://activity/index-93ad8c65834c983167272adcebd708d5016d7d1135673e1090720e78289f698a/151734
  event:
    id: 01M7JY894DEFJPJGY3ZCGG9BJ7
    sequence: 151734
    hash: 02997bd421a623da205935a61a10df14e36f0ad3a6764b831c147e32e94ae8f6
---
# Licensing

## Current adoption — operator, 2026-10-28

The operator supplied **bboxy450 Software License 1.0-Draft** and directed:
“integrate this everywhere in our crates!” The complete supplied text is root
`LICENSE`, including the appendix. This replaces the default for bboxy450-owned
contributions. The earlier dual-license decisions remain historical records;
this adoption does not withdraw prior grants or relicense upstream material.
Project identity is **bboxy450-term**, canonical URL
https://github.com/bboxy450/bboxy450-term. Root `ATTRIBUTION.md` describes the
scope and provides downstream examples; `NOTICE` carries factual notices.

Copied, adapted or translated protected material under the new license carries
accurate source attribution under Section 10(a)–(e), even for internal reuse and
automated tools. Section 10(f)'s independent-inspiration credit remains an
explicitly nonbinding community request. Do not claim SPDX listing, OSI approval,
blanket ownership of upstream code, or that changing a header revokes old grants.

## The map

All workspace crates carry local `license-file = "LICENSE"`, because the custom
license is not an SPDX-listed expression. Each local copy has the complete
license; companion `NOTICE` and `ATTRIBUTION.md` identify mixed material and
prior grants. The package's own source headers and upstream notices control
the scope within that package.

| Crate | Publishes as | License | Why | Vendored or third-party code |
|---|---|---|---|---|
| `bbt-core` | `bboxy450-term-core` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | Custom terms for separately identified bboxy450-owned additions; pre-adoption fork stays Apache-2.0; vte retains its dual terms | `vendor/alacritty/*` (Apache-2.0, alacritty authors), `vendor/vte` (MIT OR Apache-2.0, vte authors), and `src/keyboard.rs`, an adaptation of alacritty `input/keyboard.rs build_sequence` at 5421470 (Apache-2.0, upstream header kept plus a "modified by bboxy450" line; decision [[d36-apache-code-placement\|#36]]); their notices stay verbatim |
| `bbt-rt` | `bboxy450-rt` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bboxy450-usage` | `bboxy450-usage` | bboxy450 Software License 1.0-Draft for Rust integration additions; upstream terms and prior grants retained, translated portions retain MIT | Generic read-only account/machine usage sampling | Translated from Tachyon (MIT), https://github.com/Gonzih/tachyon; provider protocol/decoders and synthetic fixtures; complete notice in LICENSE-TACHYON and root ATTRIBUTION.md |
| `bboxy450-tlc` | `bboxy450-tlc` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | Independent native finite-state checker; no upstream TLC source copied. |
| `bboxy450-den` | `bboxy450-den` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | Parser and soundness checker for the Den knowledge-graph language; set and domain lowering adapted from this project's `bboxy450-yarn-macros` `protocol.rs`; no third-party source copied. |
| `bbt-yarn`, `bbt-yarn-macros` | `bboxy450-yarn`, `bboxy450-yarn-macros` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | Custom terms for separately identified bboxy450-owned additions; pinned kittens-old/Yarn remains MIT OR Apache-2.0 | from `Gonzih/kittens-old` 293e134, the operator's code; upstream README and license files kept as provenance |
| `bboxy450-canvas` | `bboxy450-canvas` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bboxy450-code` | `bboxy450-code` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bboxy450-audio` | `bboxy450-audio` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none; whisper.cpp is run as an installed process, never vendored |
| `bboxy450-kitty-graphics` | `bboxy450-kitty-graphics` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | Independent implementation of the public Kitty graphics protocol specification (https://sw.kovidgoyal.net/kitty/graphics-protocol/); no kitty source copied | none |
| `bboxy450-cef` | `bboxy450-cef` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | Project-owned defaults, CDP client and CEF glue; links tauri-apps/cef-rs (Apache-2.0 OR MIT, https://github.com/tauri-apps/cef-rs) and, with feature `engine`, the CEF distribution (BSD-3-Clause, https://github.com/chromiumembedded/cef) with Chromium's own notices; no source copied | none |
| `bbt-mermaid` | `bboxy450-mermaid` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | Mermaid MIT documentation fixtures, with attribution and license in tests/fixtures; original import revision unknown |
| `bbt-ui-model` | `bboxy450-ui-core` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bbt-render` | `bboxy450-render` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | JetBrains Mono test font under OFL-1.1; tests/fonts/OFL.txt retained |
| `bboxy450-svg` | `bboxy450-svg` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | Bounded native SVG interpretation and corpus/reference loop, reusing bboxy450-render path coverage, compositor and glyphs | Source Sans 3 3.052R Regular/Bold and LICENSE.md under OFL-1.1, with Adobe Reserved Font Name notice; internal capture-loop adaptations and generated Altair/Matplotlib fixtures keep their accurate origin entries in ATTRIBUTION.md. Dependencies retain their own terms. |
| `bboxy450-wasm` | `bboxy450-wasm` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | Sandboxed wasm artifacts run frame by frame: a renderer-neutral draw list, input, host-granted byte ports, and state bytes the host holds for rewind and hot swap | Project-owned; wasmtime (Apache-2.0 WITH LLVM-exception) and other dependencies retain their own terms. |
| `bboxy450-servitor` | `bboxy450-servitor` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | The guest side of a WASM cartridge: draw, input and port calls, the state block macro and the host import table, in one no_std file | Project-owned; moved out of `bboxy450-wasm`. |
| `bboxy450-servitor-kit` | `bboxy450-servitor-kit` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | Start, build and check a servitor: templates for a game, a phone screen, a simulation, a CAD part and a worker | Project-owned; a new crate carries a copy of `bboxy450-servitor` with its license. |
| `bboxy450-wallet` | `bboxy450-wallet` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | Wallets a swarm spends from inside a delegated allowance: EVM (Base, Ethereum) signing, an append-only ledger, keys in file custody | Project-owned; k256, sha3, ureq and other dependencies retain their own terms. |
| `bbt-ui` | `bboxy450-ui`, and with `bbt-ui-model` and `bbt-render` as the umbrella **`bboxy450-frontmatter`** ([[d51-frontmatter-is-the-gui-kit]]) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bbt-doc` | `bboxy450-doc` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bboxybook` | `bboxy450-book` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bbt-supervisor` | `bboxy450-harness-host` ([[harness-kits]] §3) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bboxy450-harness-wake-up` | itself (`crates/bboxy450-harness-wake-up`, [[harness-kits]] §2; extracted from `bbt-mux/src/adapters`) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bbt-plugin` | `bboxy450-plugin` ([[plugins]] §1, the shape and contract schemas, tiers, ceilings, the trust-record type) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bbt-plugin-sdk` | `bboxy450-term-plugin-sdk` ([[plugins]], the Rust plugin runtime) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bbt-plugin-fixture` | `bboxy450-term-plugin-fixture` ([[plugins]], private host test fixture plugins; `publish = false`) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none; translated from this project's former Python fixtures |
| `gitkb` (`plugins/gitkb`) | `bboxy450-term-data_source-gitkb` ([[plugins]], the GitKB data_source plugin) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none copied; invokes the separately installed, hash-pinned GitKB CLI (MIT), credited in NOTICE |
| `wasm` (`plugins/wasm`) | `bboxy450-term-event_sink-wasm` ([[plugins]], the WASM plugin runner) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none copied; runs cartridges through `bboxy450-wasm` (wasmtime, Apache-2.0 WITH LLVM-exception) |
| `bboxy450-term-wasm` | itself (`crates/bboxy450-term-wasm`, [[plugins]], the WASM plugin runtime) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none copied; hosts plugins on wasmtime and wasmtime-wasi (Apache-2.0 WITH LLVM-exception) |
| `bbt-proto` | `bboxy450-term-proto` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bbt-mux` | `bboxy450-term-mux` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bboxy450-term-remote` | `bboxy450-term-remote` | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | Remote supervisor link: frames, exactly-once delivery model and runtime; bboxy450-owned | none |
| `bboxy-firehose` | `bboxy450-term-firehose` (was `bboxy-firehose` 0.1.0, to be yanked) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | xterm.js MIT reference assets in reference/vendor, excluded from Cargo package |
| `bboxy450-seat-keys` | itself ([[seat-keys]]) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | Offline public-key authority verification | none |
| `bboxy450-keychain`, `bboxy450-keychain-macos`, `bboxy450-keychain-linux`, `bboxy450-keychain-windows`, `bboxy450-keychain-file` | themselves ([[id1-seat-chain]] §5, decision #281) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bboxy450-term-desktop-core` | itself ([[d362-crate-names-app-then-package]], [[d46-cross-os-facades]]) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned platform-free desktop actions, menus and stop ports use LICENSE; retained upstream material keeps its own terms | none |
| `bboxy450-term-desktop-macos` | itself ([[d362-crate-names-app-then-package]], [[d46-cross-os-facades]]) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned AppKit adapter and native probe use LICENSE; retained upstream material keeps its own terms | none |
| `bboxy450-term-desktop` | itself ([[d362-crate-names-app-then-package]], [[d46-cross-os-facades]]) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned OS-agnostic facade over desktop-core and per-OS adapters uses LICENSE; retained upstream material keeps its own terms | none |
| `bboxy450-desktop-notifications`, `bboxy450-desktop-notifications-macos`, `bboxy450-desktop-notifications-windows`, `bboxy450-desktop-notifications-linux` | themselves ([[desktop-notifications]]) | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; retained upstream material keeps its own terms | none |
| `bboxy450-term` (the app) | the distributed binary | bboxy450 Software License 1.0-Draft; upstream terms and prior grants retained | bboxy450-owned contributions use LICENSE; linked code retains its own terms | Linked upstream notices ship in the bundle; identity and logos retain their respective rights |

## Decision 362 package inventory — 2026-10-30

All 31 current workspace packages were checked against [[d362-crate-names-app-then-package]].
The app segment is an explicit classification, not inferred by a script.

| Scope | Current Cargo package names | Reason |
|---|---|---|
| Terminal app | `bboxy450-term`, `bboxy450-term-core`, `bboxy450-term-mux`, `bboxy450-term-remote`, `bboxy450-term-proto`, `bboxy450-term-firehose`, `bboxy450-term-desktop-core`, `bboxy450-term-desktop-macos`, `bboxy450-term-desktop`, `bboxy450-term-plugin-sdk`, `bboxy450-term-plugin-fixture`, `bboxy450-term-data_source-gitkb`, `bboxy450-term-event_sink-wasm` | App, terminal engine, seat orchestration/wire, terminal load generator, and terminal desktop integration. |
| Generic | `bboxy450-seat-keys`, `bboxy450-canvas`, `bboxy450-code`, `bboxy450-audio`, `bboxy450-kitty-graphics`, `bboxy450-cef`, `bboxy450-usage`, `bboxy450-rt`, `bboxy450-tlc`, `bboxy450-den`, `bboxy450-yarn`, `bboxy450-yarn-macros`, `bboxy450-mermaid`, `bboxy450-ui-core`, `bboxy450-render`, `bboxy450-ui`, `bboxy450-doc`, `bboxy450-plugin` | Reusable identity, runtime, verification, UI, document and plugin tools. Book independently consumes the renderer. |
| Generic harness kits | `bboxy450-harness-host`, `bboxy450-harness-wake-up` | Caller-configured harness execution and wake adapters, without terminal app policy. |
| Generic platform kits | `bboxy450-keychain`, `bboxy450-keychain-macos`, `bboxy450-keychain-windows`, `bboxy450-keychain-file`, `bboxy450-desktop-notifications`, `bboxy450-desktop-notifications-macos`, `bboxy450-desktop-notifications-windows`, `bboxy450-desktop-notifications-linux` | Reusable custody and notification facades/backends. |
| Separate app | `bboxy450-book` | Standalone component gallery and parity consumer; binary is also `bboxy450-book`. |

`bboxy450-keychain-macos` provides bounded read-only provider credential queries;
the identity custody facade still selects explicit file storage.
`bboxy450-keychain-linux` remains proposed and absent from this workspace.
`bboxy450-frontmatter` remains a proposed
umbrella, not an extra workspace package. Rust library names and source
directories remain stable. This inventory changes source/package metadata only;
publication, version bumps and yanking retired names belong to release issue #69.

## Files, extracts and distributions

- Root and every member carry regular, byte-identical copies of `LICENSE`,
  `NOTICE`, and `ATTRIBUTION.md`. Original `LICENSE-MIT` / `LICENSE-APACHE` files
  remain byte-for-byte intact; core and Yarn have distinct upstream copies.
- Project-authored source headers carry identity, canonical source, custom
  license and an absolute attribution-policy link. Retained core/Yarn fork
  source receives only accurately scoped project integration credit; its
  original license/copyright headers remain intact. Vendor assets, golden
  data and upstream fixture contents are never overwritten by blanket headers.
- Distinctive implementation/design comments carry compact origin references
  so a copied function can retain credit without its file header. Formats
  without comments use the path/material map in `ATTRIBUTION.md` or a companion
  attribution file.
- Mirrors under `release-inputs/` come from canonical sources through Make.
  Generated sources retain their generator origin. Change generators rather
  than editing generated files independently.
- App install/release bundles include `LICENSE`, `NOTICE`, `ATTRIBUTION.md`
  and the retained MIT/Apache texts. Cargo source packages include the same
  files plus any actual upstream assets and accompanying licenses. No ordinary
  user-interface advertising attribution is required by the new license.

## Gates

Use `make sync-licenses` to refresh only the canonical custom license/policy/
notice copies. It must not overwrite retained upstream license texts.
`make test-licenses` checks declarations, copies, source notices and negative
fixtures without operator input. `make check-license-packages` verifies actual
Cargo package file lists for every member and required upstream content.
`make package-crate` checks licensing before packaging/signing; application
bundle recipes check and copy the documents. The fast `licenses-present`
invariant checks the declared map and required files. `make test` on the exact
signed source and `scripts/land.sh` remain required before landing.

## Known provenance limits

The Mermaid crate README identifies forty fixtures as copied documentation
examples, but their original import revision was not recorded. Keep their MIT
license and companion attribution, name that gap, and never invent a revision.
Pre-existing harness logos do not acquire bboxy450 ownership through these
headers. Third-party dependency licensing remains governed by each dependency;
the existing dependency gate is separate from this project's custom license.
