# Canonical build/test/install/release interface. See `make help`.
# Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
# Retain accurate source credit on reuse:
# https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
export BBOXY_QOS ?= off
SHELL = $(if $(filter off,$(BBOXY_QOS)),/bin/sh,/bin/sh scripts/qos.sh make-$@)
.DEFAULT_GOAL := help

.PHONY: test-qos
build-qos-probe:
	@set -eu; . scripts/cache-env.sh; mkdir -p '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-mux --lib --no-run --target-dir '$(TARGET_DIR)' --message-format=json >'$(TARGET_DIR)/qos-probe-build.jsonl'

.PHONY: build-qos-probe
test-qos: test-qos-app
	@python3 -I scripts/test-landing.py QosTests CostTests
	@python3 -I scripts/qos-probe.py --check --target '$(abspath $(TARGET_DIR))'
	@set -eu; code=0; python3 -I scripts/qos-probe.py --check --samples 20 --control default-qos --target '$(abspath $(TARGET_DIR))' >'$(TARGET_DIR)/qos-control-default.json' || code=$$?; test "$$code" -eq 1; \
	python3 -I -c 'import json,sys; r=json.load(open(sys.argv[1])); assert r["control"]=="default-qos" and not r["qos_ok"],r' '$(TARGET_DIR)/qos-control-default.json'
	@set -eu; code=0; python3 -I scripts/qos-probe.py --check --samples 20 --control delayed-reply --target '$(abspath $(TARGET_DIR))' >'$(TARGET_DIR)/qos-control-delay.json' || code=$$?; test "$$code" -eq 1; \
	python3 -I -c 'import json,sys; r=json.load(open(sys.argv[1])); assert r["control"]=="delayed-reply" and r["qos_ok"] and not r["latency_ok"],r' '$(TARGET_DIR)/qos-control-delay.json'

.PHONY: test-qos-app
test-qos-app:
	@set -eu; . scripts/cache-env.sh; \
	cargo build --locked -p $(APP_PACKAGE) --bin $(APP) --target-dir '$(TARGET_DIR)'; \
	cargo nextest run --locked -p bboxy450-rt --lib -E 'test(qos::)' --target-dir '$(TARGET_DIR)'; \
	cargo nextest run --locked -p $(APP_PACKAGE) --bin $(APP) -E 'test(qos::tests::)' --target-dir '$(TARGET_DIR)'; \
	python3 -I -c 'import json,subprocess,sys; expected={"supervisor":25,"logic":25,"mcp":25,"desktop":33,"ui":33}; rows=[json.loads(subprocess.check_output([sys.argv[1],"--qos-witness",role],text=True)) for role in expected]; assert all(r["requested_class"]==(expected[r["role"]] if sys.platform=="darwin" else 0) for r in rows),rows; print(json.dumps(rows))' '$(abspath $(TARGET_DIR))/debug/$(APP)'

.PHONY: test-dream-c1-integration
test-dream-c1-qos:
	@set -eu; . scripts/cache-env.sh; mkdir -p '$(TARGET_DIR)'; \
	python3 -I -c 'import runpy; p=runpy.run_path("scripts/qos-policy.py"); print("\n".join(sorted(p["C1_TIMED_TESTS"]-p["C1_DEFERRED_TESTS"].keys())))' >'$(TARGET_DIR)/qos-c1-selection.txt'; \
	python3 -I -c 'import runpy; p=runpy.run_path("scripts/qos-policy.py"); [print("QOS_C1_DEFERRED",name,task) for name,task in sorted(p["C1_DEFERRED_TESTS"].items())]'; \
	qos_status=0; while read -r qos_test; do \
	printf 'QOS_C1_CASE %s\n' "$$qos_test"; \
	python3 -I -c 'import json,os,time; print(json.dumps(dict(time=time.time(),logical_cpus=os.cpu_count(),load=os.getloadavg())))'; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-term-mux -p bboxy450-harness-wake-up --lib --test it --test dream_c1 --target-dir '$(TARGET_DIR)' -E "(not binary(it)|test(/^dream_c1::/))&test(/(^|::)$${qos_test}$$/)" || qos_status=1; \
	done <'$(TARGET_DIR)/qos-c1-selection.txt'; exit $$qos_status

.PHONY: test-loop
test-loop: init-submodules
	@set -eu; . scripts/cache-env.sh; \
	$(MAKE) -C crates/bboxy450-harness $@ TARGET_DIR='$(abspath $(TARGET_DIR))'

.PHONY: test-dream-c1-qos
test-dream-c1-integration:
	@set -eu; . scripts/cache-env.sh; \
	BBOXY_QOS_TIMED_GATE=dream-c1 $(MAKE) -C crates/bboxy450-harness $@ TARGET_DIR='$(abspath $(TARGET_DIR))'

APP := bboxy450-singularity
APP_PACKAGE := bboxy450-term
PROFILE ?= release
BROWSER ?= auto
browser_enabled = $(if $(filter 1,$(BROWSER)),1,$(if $(and $(filter auto,$(BROWSER)),$(filter release,$(PROFILE))),1,0))
installed_app = sh scripts/app-bundle.sh installed
app_executable = sh scripts/app-bundle.sh executable
NOTIFICATION_BIN ?= $(shell bundle=$$($(installed_app) '$(INSTALL_DIR)'); $(app_executable) "$$bundle")
TARGET_DIR ?= target
# Make's abspath treats whitespace as a path-list separator.
absolute_path = $(if $(filter /%,$(firstword $(1))),$(1),$(CURDIR)/$(1))
TARGET_ABS = $(call absolute_path,$(TARGET_DIR))

# Cranelift embeds OUT_DIR in the worker. Use the same uncached build path
# per harness revision for staging, verification and packaging across checkouts.
dream_worker_env = revision=$$(git -C crates/bboxy450-harness rev-parse HEAD); \
    export BBOXY_CACHE_MODE=off CARGO_BUILD_BUILD_DIR="$$HOME/Library/Caches/bboxy450-term/dream-worker/$$revision"; . ./scripts/cache-env.sh

# Exact-source native pixels, geometry, fonts, resource ceilings and causal controls.
.PHONY: svg-loop
svg-loop: svg-reference svg-exporters svg-native
	@PYTHONDONTWRITEBYTECODE=1 '$(TARGET_DIR)/svg-loop/venv/bin/python' -m unittest discover -s crates/bboxy450-svg -p 'test_corpus.py'
	@PYTHONDONTWRITEBYTECODE=1 CORPUS_ONLY='$(CORPUS_ONLY)' UPDATE_CORPUS='$(UPDATE_CORPUS)' CASES='$(CASES)' UPDATE_REFERENCES='$(UPDATE_REFERENCES)' '$(TARGET_DIR)/svg-loop/venv/bin/python' crates/bboxy450-svg/corpus.py --out '$(TARGET_DIR)/svg-loop'

.PHONY: playground-room test-native-playground
playground-room: svg-exporters
	@mkdir -p '$(TARGET_DIR)/room'
	@'$(TARGET_DIR)/svg-loop/venv/bin/python' -I -c 'from PIL import Image; import sys; open(sys.argv[1], "wb").write(Image.open("lab/web/bboxy.png").convert("RGBA").resize((64,64)).tobytes())' '$(TARGET_DIR)/room/fox.rgba'
	rustc --edition=2024 --target wasm32-unknown-unknown --crate-name bboxy450_servitor --crate-type rlib -O crates/bboxy450-servitor/src/lib.rs -o '$(TARGET_DIR)/room/libbboxy450_servitor.rlib'
	@python3 -B lab/playground/voice.py --write-rehearsal '$(TARGET_DIR)/room/replay.bin'
	ROOM_REPLAY='$(abspath $(TARGET_DIR))/room/replay.bin' ROOM_FOX='$(abspath $(TARGET_DIR))/room/fox.rgba' rustc --edition=2024 --target wasm32-unknown-unknown --crate-type cdylib -O -C panic=abort --extern 'bboxy450_servitor=$(TARGET_DIR)/room/libbboxy450_servitor.rlib' lab/playground/room.rs -o '$(TARGET_DIR)/room/room.wasm'

test-native-playground: playground-room test-playground
	@python3 -B lab/playground/test_room.py '$(TARGET_DIR)/room'
	@set -eu; . ./scripts/cache-env.sh; \
	ROOM_DIR='$(abspath $(TARGET_DIR))/room' cargo test --locked -p bboxy450-wasm --features render --test playground --target-dir '$(TARGET_DIR)' -- --ignored --exact native_room

.PHONY: test-playground test-playground-formal
test-playground: test-voice-visual test-playground-formal

test-playground-formal:
	@set -eu; . ./scripts/cache-env.sh; \
	out='$(TARGET_ABS)/playground'; mkdir -p "$$out/models"; : > "$$out/models/manifest.tsv"; \
	cargo run --locked -p bboxy450-yarn --features model --example verify --target-dir '$(TARGET_DIR)' -- "$$out/models"; \
	python3 -I -B scripts/test-playground.py "$$out" '$(FORMAL_DIR)'

.PHONY: test-voice-visual
test-voice-visual: svg-exporters
	@PYTHONPATH=crates/bboxy450-svg PYTHONDONTWRITEBYTECODE=1 '$(TARGET_DIR)/svg-loop/venv/bin/python' docs/test_voice_visual.py

.PHONY: svg-exporters
svg-exporters:
	@python3 -I -c 'import platform,sys; sys.exit(0 if sys.platform == "darwin" and platform.machine() == "arm64" else "chart export unavailable: macOS arm64 required")'
	@test -x '$(TARGET_DIR)/svg-loop/venv/bin/python' || uv venv --python python3.12 '$(TARGET_DIR)/svg-loop/venv'
	@uv pip sync --python '$(TARGET_DIR)/svg-loop/venv/bin/python' --require-hashes crates/bboxy450-svg/requirements.lock

.PHONY: test-servitor
# Servitors off the home machine, each on Cranelift machine code. The process body:
# bboxy450-servitor runs the cartridge over stdio and home's replica must hold the body's
# exact world. The macOS helper: the same binary under the hardened runtime with one
# entitlement. The Linux body: the same binary, static, as PID 1 of a Linux VM, over TCP.
# The bootable body: the cartridge in a UEFI image with no OS, as Cranelift code and as
# Pulley bytecode, must compute the same world as both native bodies. Needs qemu, clang,
# llvm-ar and network for three pinned Alpine packages; SERVITOR_CART picks the cartridge.
SERVITOR_CART ?= $(HOME)/mydev/bboxy450-games/lanternkit/docs/carts/lanterndelve2.wasm
test-servitor:
	@set -eu; . scripts/cache-env.sh; \
	SERVITOR_CART='$(SERVITOR_CART)' sh scripts/quarantine-test.sh --locked -p bboxy450-wasm --target-dir '$(TARGET_DIR)' -E 'binary(servitor) | test(servitor::) | test(stage::)'
	@sh lab/servitor/macos-helper.sh '$(SERVITOR_CART)' '$(TARGET_DIR)/debug/bboxy450-servitor' '$(TARGET_DIR)/servitor-macos' '$(TARGET_DIR)'
	@TARGET_DIR='$(TARGET_DIR)' sh lab/servitor/linux/run.sh '$(SERVITOR_CART)' '$(TARGET_DIR)/servitor-linux'
	@sh lab/servitor/run.sh '$(SERVITOR_CART)' '$(TARGET_DIR)/servitor'

# The servitor toolkit: the guest crate, every kit template built for wasm32 and played on the
# real host, refusals by name, the import table against the host's linker, and the MCP path
# from `orient` to a stored servitor. Needs the wasm32-unknown-unknown target.
.PHONY: test-servitor-toolkit
test-servitor-toolkit:
	@set -eu; . scripts/cache-env.sh; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-servitor -p bboxy450-servitor-kit --target-dir '$(TARGET_DIR)'; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)' -E 'test(servitor) | test(mcp_hint_graph)'
	@set -eu; . ./scripts/cache-env.sh; \
	cargo build --locked -p bboxy450-term --example python_execute_fixture --target-dir '$(TARGET_DIR)'; \
	BBOXY_PYTHON_EXECUTE_FIXTURE='$(TARGET_ABS)/debug/examples/python_execute_fixture' \
	  cargo nextest run --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' \
	    -E 'test(servitor_live_python_revisions)' --run-ignored only --retries 0 --no-capture

.PHONY: test-svg-policy
test-svg-policy:
	@set -eu; . scripts/cache-env.sh; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-book -p bboxy450-render --lib --target-dir '$(TARGET_DIR)' -E 'test(parity::tests::) | test(chrome::diff::tests::)'

.PHONY: test-svg-admission
test-svg-admission: svg-native
	@PYTHONDONTWRITEBYTECODE=1 '$(TARGET_DIR)/svg-loop/venv/bin/python' -c 'import json,sys; from pathlib import Path; sys.path.insert(0,"crates/bboxy450-svg"); from native import admission; out=Path("$(TARGET_DIR)/svg-loop").resolve(); result=admission(out,out.parent/"debug/examples/svg-loop-native"); print(json.dumps({"checks":len(result["rows"]),"passed":result["passed"]})); sys.exit(0 if result["passed"] else 1)'

.PHONY: svg-native-check
svg-native-check: svg-native
	@PYTHONDONTWRITEBYTECODE=1 CASES='$(CASES)' UPDATE_REFERENCES='$(UPDATE_REFERENCES)' '$(TARGET_DIR)/svg-loop/venv/bin/python' crates/bboxy450-svg/native.py '$(TARGET_DIR)/svg-loop'

.PHONY: test-svg svg-lock svg-native
svg-native:
	@set -eu; . scripts/cache-env.sh; cargo build --locked -p bboxy450-svg --example svg-loop-native --target-dir '$(TARGET_DIR)'

# Lockfile refresh is explicit for new workspace membership; subsequent checks are locked.
svg-lock:
	@set -eu; . scripts/cache-env.sh; cargo metadata --offline --format-version 1 > /dev/null

test-svg:
	@set -eu; . scripts/cache-env.sh; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-svg --lib --target-dir '$(TARGET_DIR)'

.PHONY: check-svg
check-svg:
	@set -eu; . scripts/cache-env.sh; cargo clippy --locked -p bboxy450-svg -p bboxy450-render -p bboxy450-ui-core --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-svg-primitives
test-svg-primitives:
	@set -eu; . scripts/cache-env.sh; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-ui-core -p bboxy450-render --lib --target-dir '$(TARGET_DIR)' -E 'test(close_) | test(bounded_png_) | test(chrome::paths::tests::) | test(chrome::group::) | test(svg_) | test(minified_bitmap_) | test(colored_text_) | test(cropped_glyph_)'

.PHONY: svg-review
svg-review:
	@PYTHONDONTWRITEBYTECODE=1 '$(TARGET_DIR)/svg-loop/venv/bin/python' crates/bboxy450-svg/review.py '$(TARGET_DIR)/svg-loop'

.PHONY: svg-reference
svg-reference:
	@python3 -I crates/bboxy450-svg/reference_browser.py '$(TARGET_DIR)/svg-loop'
	@python3 -I crates/bboxy450-svg/reference_setup.py '$(TARGET_DIR)/svg-loop'
	@set -eu; export CARGO_BUILD_BUILD_DIR='$(abspath $(TARGET_DIR))/svg-loop/oracle-build'; . scripts/cache-env.sh; \
	test -f '$(TARGET_DIR)/svg-loop/oracle-source/Cargo.lock' || cargo generate-lockfile --offline --manifest-path '$(TARGET_DIR)/svg-loop/oracle-source/Cargo.toml'; \
	cargo build --locked --offline --manifest-path '$(TARGET_DIR)/svg-loop/oracle-source/Cargo.toml' --target-dir '$(TARGET_DIR)/svg-loop/oracle-build'

GITKB_BIN ?= $(shell command -v git-kb)
GITKB_CRATE := bboxy450-term-data_source-gitkb
GITKB_PLUGIN :=$(TARGET_DIR)/plugins/bboxy450-term-data_source-gitkb
GITKB_CHECK_PLUGIN ?= $(abspath $(GITKB_PLUGIN))
# Each fixture owns real app/PTY/provider processes. Leave fixed provider deadlines
# for its own scenario rather than unrelated GUI fixture startup.
SWARM_TEST_THREADS ?= 2
export RUST_TEST_THREADS ?= 2
# A seat's live identity must not reach tests: code under test would try the real
# seat instead of its fixture. Builds and tests run the same in a seat and a shell.
# The same list as SEAT_CONTEXT in scripts/quarantine.py, which covers test runs outside
# Make; scripts/test-landing.py holds the two equal.
unexport BBOXY_CAPABILITY BBOXY_CAPABILITY_FILE BBOXY_GENERATION BBOXY_HOOK_SOCKET_ONLY BBOXY_PROCESS_GENERATION BBOXY_ROLE BBOXY_RUN_DIR BBOXY_SEAT_ID BBOXY_SOCK BBOXY_USER_ZDOTDIR
INSTALL_DIR ?= $(HOME)/Applications
UNSIGNED_INSTALL_DIR ?= $(TARGET_DIR)/install-unsigned
unsigned_chart_home = $(abspath $(UNSIGNED_INSTALL_DIR))/home
chart_runtime = $(1)/Library/Application Support/bboxy450-term/chart-runtime
install_chart_runtime = python3 -I crates/bboxy450-svg/install_chart_runtime.py '$(call chart_runtime,$(1))' --optional
BUNDLE ?= $(TARGET_DIR)/$(PROFILE)/Singularity.app
DIST_DIR ?= $(TARGET_DIR)/dist
RELEASE_REPO := bboxy450/releases
PUSH_IDENTITY ?= bboxy450
CODEX_BIN ?= codex
# Found in this machine's keychain at signing time (scripts/signing-identity.sh);
# set SIGNING_IDENTITY to choose one. Never a hardcoded default.
SIGNING_IDENTITY ?=
TEAM := UQB3368A84
GPG_KEY := 9B07E849480C68328CA20684844ECC0587DE7AB0
REQUIREMENT := identifier "com.bboxy450.term" and anchor apple generic and certificate leaf[subject.OU] = "$(TEAM)"
APP_VERSION = $(shell python3 -c 'import tomllib; a=tomllib.load(open("crates/bboxy450-term/Cargo.toml","rb"))["package"]["version"]; print(a if isinstance(a,str) else tomllib.load(open("Cargo.toml","rb"))["workspace"]["package"]["version"])')
ARCHIVE = $(DIST_DIR)/$(APP)-$(APP_VERSION)-macos-$(shell uname -m).zip
CI_LOG ?= $(TARGET_ABS)/ci-local.log
LAND_GATE_LOG ?=
FORMAL_DIR ?= $(TARGET_ABS)/formal
CI_ARGS ?=
CRATES_PUBLISHER_RECEIPT ?= $(HOME)/.local/state/bboxy450-term/crates-publisher.json
export CARGO_PROFILE_DEV_DEBUG ?= 0
export CARGO_PROFILE_TEST_DEBUG ?= 0
export CARGO_PROFILE_DEV_OPT_LEVEL ?= 1
export CARGO_PROFILE_TEST_OPT_LEVEL ?= 1

.PHONY: help tools build build-release build-node test-node test-linux test-linux-inside compile lock test test-parity parity-swarm check test-boundaries test-swarm smoke bundle-files bundle bundle-unsigned install install-unsigned release package-crate publish-release push

.PHONY: tool-usage test-tool-usage tool-analysis
tool-analysis:
	@python3 -I scripts/tool-analysis.py --days '$(or $(DAYS),7)' $(if $(END_MS),--end-ms '$(END_MS)') $(if $(filter 1,$(JSON)),--json)

test-tool-usage:
	@python3 -I scripts/test-tool-usage.py

tool-usage:
	@python3 -I scripts/tool-usage.py --days '$(or $(DAYS),0)' $(if $(CATALOG),--catalog '$(CATALOG)') $(if $(filter 1,$(JSON)),--json)

# What each role on each harness produced, from the task records' produced_by stamp.
.PHONY: role-outcomes
role-outcomes:
	@python3 -I scripts/role-outcomes.py $(if $(SINCE),--since '$(SINCE)') .bboxy/tasks

help:
	@printf '%s\n' \
	  'make svg-loop                   Pinned SVG corpus and native renderer verification' \
	  'make test-servitor [SERVITOR_CART=x.wasm] Run a cartridge on Cranelift in a process, a hardened macOS helper, a Linux VM and a UEFI image; worlds must match' \
	  'make tool-analysis [DAYS=7]     ACP session statistics (END_MS, JSON=1)' \
	  'make test-tool-usage            Test local usage reports' \
	  'make tool-usage [DAYS=n]        Shell counts and MCP adoption, failures, cull review (CATALOG, JSON=1)' \
	  'make role-outcomes [SINCE=date] Tasks accepted, finished by another, rejected and live per role and harness' \
	  'make test-python-execute         Real CPython/MCP/command, cancellation and recovery checks' \
	  'make test-chart-artifacts        Private installed chart runtime, artifact pins and native painting' \
	  'make test-servitor-toolkit       Guest API, playable kits, discovery and live Python artifact revisions' \
	  'make test-wasm-artifacts         Private headless WASM previews, splits and panes' \
	  'make build / build-release       Build the app (debug / optimized)' \
	  'make build-node                  Build the headless node into TARGET_DIR/node/debug' \
	  'make test-wormhole-e2e           Test private nodes and clients (WH_COUNT=2 or 20)' \
	  'make test-wormhole-fly           Run paid disposable Fly machines using Linux exports' \
	  'make test-node                   Build and smoke-test the host node' \
	  'make test-linux-inside           Run the same gate as root in a disposable Rust 1.100.0 Bookworm builder' \
	  'make test-linux                  Smoke-test Linux and build x86-64 in Dory (2 CPUs, 4 GB)' \
	  'make privacy-1password          Open persistent macOS access settings for the signed installed app' \
	  'make parity-startup             Boxybook startup checklist web/native preview and geometry comparison' \
	  'make preview-startup-web        Capture startup design states in an isolated web preview' \
	  'make test-startup-modal         Focused startup checklist layout and observation tests' \
	  'make check-den                  Check repository Den specs (excluding broken controls)' \
	  'make render-den [DEN_OUT=dir]   Mirror tracked Den specs to Markdown beside them, or under DEN_OUT' \
	  'make convert-kb KIND=dir [ROOT=.bboxy] [DRY_RUN=1]  Markdown records of one kind to Den, same metadata/body/signature' \
	  'make lock                       Refresh workspace lock metadata offline' \
	  'make lock-online                Resolve added dependencies with the registry' \
	  'make .bboxy                    Clone the independent Den main branch' \
	  'make sync-den                  Clone or fast-forward Den before writes' \
	  'make link-den DEN=/path/to/clone  Share a separate Den repository with this project' \
	  'make bump-harness [REV=sha]      Stage the harness pin and lock change; builds nothing' \
	  'make stage-dream-worker         Rebuild the Dream worker at the staged harness pin and stage its tuple' \
	  'make tools                      Install the Rust workflow tools (cargo-nextest, kache) once per machine' \
	  'make land / make push           Diff-scoped gate (affected crates + dependents, nextest), then push' \
	  'make land-full                  Full signed gate (make test in a warm, queued gate slot)' \
	  'make verify-clean-start        Private Codex defaults, CLI/seat, native GUI and Bridge checks' \
	  'make verify-harness-onboarding  Private discovery, setup, installer and user Markdown checks' \
	  'make verify-harness-attachments  Focused private composer, clipboard, ACP and ownership checks' \
	  'make test                       Full local CI; no operator input' \
	  'make push-branch                Push the current signed, tested branch for PR review' \
	  'make test-toolkit               Document append, rich widgets, editor and headless stories' \
	  'make test-toolkit-models        Toolkit model/code witnesses and broken controls' \
	  'make list-toolkit-package       UI package list; refuses bundled reports' \
	  'make stories-toolkit            Headless native rich widget PNG captures' \
	  'make test-formal                Native Yarn checker + Java TLC graph/verdict parity' \
	  'make test-formal-infrastructure Formal gate inventory, receipt and refusal self-tests' \
	  'make prepare-dream-c1           Build/probe pinned production worker and separate optimized private seat' \
	  'make prepare-dream-c1-worker    Prepare the ordinary sibling with canonical Make/cache build settings' \
	  'make admit-dream-c1-file DREAM_C1_ADMIT_FILE=path  Admit one exact reviewed private copy; no Dream run' \
	  'make prepare-dream-c1-seat      Build private optimized seat only; execute no worker' \
	  'make diagnose-dream-c1-launch   One decision65882 instrumented source-free launch; diagnostic only' \
	  'make prepare-dream-c1-development DREAM_C1_DEVELOPMENT_SOURCE=path DREAM_C1_DEVELOPMENT_WORKER=path  Private signed-worker bootstrap check' \
	  'make test-dream-c1              Pinned C1 wire, actual sibling Hello, own-seat MCP/ctl and private native routing' \
	  'make test-dream-c1-profile      Private numeric native/debt receipt controls (no worker execution)' \
	  'make check-formal-evidence      Verify the source-bound formal landing receipt' \
	  'make prune-formal-evidence      Archive cold receipts (KEEP=10 DRY_RUN=1)' \
	  'make test-formal-contracts      Project contracts and real API witnesses (native)' \
	  'make test-lean                  Den and Yarn theorems proved for every domain size (pinned Lean 4)' \
	  'make test-anneal                Prove the remote frame length guard with Anneal on x86-64 Linux' \
	  'make test-native-playground     Build and replay the fox room, voice scenarios and formal controls' \
	  'make test-playground            Voice and visual SDK, Yarn/TLC and Python transition replay' \
	  'make test-yarn-model            Native checker, exporter and strict Rust lint' \
	  'make build-remote               Build the remote supervisor CLI' \
	  'make build-remote-linux         Linux payloads a machine seat installs (container build; the bundle carries them)' \
	  'make test-remote-machine VIA=..|FLY=app PROFILE=..  One real agent turn on a real machine (network, signed-in agent)' \
	  'make test-remote-live           Remote supervisor link with the real harness ACP server' \
	  'make test-yarn-concurrency      Bounded Loom primitives/controls + seeded Shuttle reactors' \
	  'make test-yarn-kani             Pinned repo-local Kani proofs of generated protocol reducers' \
	  'make publish-tlc-crate          Publish native crate as verified bboxy450 (authorization required)' \
	  'make publish-crates             Publish workspace crates in dependency order (authorization required)' \
	  'make prepare-tlc                Export signed standalone bboxy450-tlc source' \
	  'make test-tlc-standalone        Verify the public standalone source, native + TLC' \
	  'make publish-tlc-github         Publish verified signed TLC source/artifacts (authorization required)' \
	  'make test-data-migrations        Versioned schemas, retained JSON signatures and shell restart' \
	  'make test-data-migration-models  Focused native/TLC migration and checkpoint parity' \
	  'make test-task-migration        Private authenticated lifecycle/import and independent 250-record audit' \
	  'make test-task-import-observer   Native migration with active observer and staging exclusion' \
	  'make check-task-import-observer  Strict all-target import/mux/app Clippy' \
	  'make test-signatures             Pinned public-only history and signature refusal fixtures' \
	  'make test-landing                Private author-landing fixtures; no operator key' \
	  'make test-landing-extended       Moving-main and recovery fixtures with formal receipts' \
	  'make test-task-import-transport  Focused authenticated import transport and original-operation diagnostics' \
	  'make test-clipboard-isolation   Concurrent explicitly owned private pasteboards; no general clipboard' \
	  'make check-clipboard-isolation  Strict all-target lint for the private pasteboard fixtures' \
	  'make check-ui-targets            Check the UI kit for the five macOS/iOS/Android/Linux targets' \
	  'make test-parity                Full local CI including visual parity' \
	  'make parity-gallery             Full UI gallery parity and lab checks, without full CI' \
	  'make parity-baseline SOURCE=... Build a read-only source export for native gallery comparison' \
	  'make test-boundaries             Explicit shell/lifecycle process regressions' \
	  'make test-error-journal          Private fixture journals, optional probes and strict lint' \
	  'make test-error-journal-control  Remove bootstrap isolation; require failure and restored pass' \
	  'make build-recovery-test         Retain the exact-HEAD recovery test executable' \
	  'make test-recovery-built         Run the retained recovery test after source/hash checks' \
	  'make test-recovery-disk          Bounded disk usage, sparse growth control and private 4/50-seat recovery' \
	  'make test-lean-ignored           Verified ignored-only suites; empty filters and failures remain errors' \
	  'make test-gui-events             Durable GUI restart and event socket regressions' \
	  'make test-chat-backlog           Exact direct subjects and retained no-effect wake receipt bounds' \
	  'make test-scene-template         Live/fallback scene paint, pane and scoped-row equivalence' \
	  'make test-scene-template-phase   Owned synthetic64/50 functional phase packet; no speedup claim' \
	  'make test-make-isolation         Private signing fixtures ignore outer Make target overrides' \
	  'make test-signed-mentions        Signed names, receiver admission, replay and composer boundaries' \
	  'make test-fifty-seat-startup     Real fifty-seat startup and bounded failure diagnostics' \
	  'make diagnose-fifty-seat-pty     Bounded Darwin syscall probe; nonzero if an allocation fails' \
	  'make test-decision-graph         Typed decision edges in the private native Graph' \
	  'make parity-decision-graph       Existing native Graph/reference parity gate' \
	  'make test-keyboard-input         Headless normalized native Kitty input and navigation' \
	  'make test-startup-input-regressions Single key adapter, attached cursors and cold/failure input gates' \
	  'make test-documents-night        Full native D1/D2/D3/D4 private document assertions' \
	  'make test-documents-activation   Independent document wire refresh with retained native sessions' \
	  'make parity-documents           Existing strict document gallery geometry gate' \
	  'make test-document-provenance   Collapsed task evidence, retained clicks and source preservation' \
	  'make test-mermaid-fullscreen     Focused chart expansion, zoom/pan and modal input checks' \
	  'make test-harness-startup        Launch identity, shell configuration and shared wake regressions' \
	  'make sync-plugin / follow-plugin  Stage a signed plugin once or every five minutes (PLUGIN_CHANNEL, PLUGIN_NAME, PLUGIN_KEYRING)' \
	  'make test-plugin-sync            Private TLS and signing fixture for plugin staging' \
	  'make test-plugin-transports      SDK transport fields, native wrap/launch fences and Settings proof' \
	  'make test-plugin-fixtures       Private compiled-knob fixture library, carriers and variants' \
	  'make check-plugin-fixtures       Strict all-target Clippy for private SDK fixtures' \
	  'make test-harmony-pages          Private SDK Harmony paging/status probe; no backend account' \
	  'make test-plugin-skills          Canonical MCP instructions, descriptors and selected-provider fences' \
	  'make test-knowledge-types        Focused MCP document dictionary, concern writes and discovery tests' \
	  'make test-reactive-gaps          Bus cursors, phone claims, graph paging and operator event waits' \
	  'make test-event-wait-formal      Check event wait authority and the broken control against TLC' \
	  'make test-event-orient           Check event wake discovery and MCP hint routing' \
	  'make test-mcp-hints              Focused MCP hint graph, corrective calls and prefix refusal tests' \
	  'make test-sudo                   Sudo role, socket round trips and private-app ctl dispatch' \
	  'make test-mcp-recovery           Strict report locators, reserved task custody and orphan-close regressions' \
	  'make check-plugin-skills         Strict plugin, mux and app all-target Clippy' \
	  'make test-adapter-startup        Retained real-zsh startup and prompt/command boundary diagnostics' \
	  'make build-harness               Build the in-suite seat binary; add target/debug to PATH' \
	  'make test-harness-branding       All harness menu/row labels, marks and omission control' \
	  'make test-harness-native         Scripted harness seat, socket delivery, rich face and bounded cleanup' \
	  'make run-movement                Open the native read-only Movement window' \
	  'make test-queued-attention      Ctrl+Enter, draft preservation and signed task assignment' \
	  'make test-movement               Native Movement rows and offscreen captures' \
	  'make test-inbox                  Answer a real harness question and capture the offscreen inbox' \
	  'make test-question-answer-formal Check first-answer models with native Yarn/TLC and Java TLC' \
	  'make test-real-sessions          Every machine-local harness session log through the face parsers; skips when none exist' \
	  'make test-harness-source         The whole harness suite built from this workspace source (never crates.io releases)' \
	  'make test-loop                   The keep-or-discard loop in python_execute: verdicts, restart, lock, worker proposer' \
	  'make test-rich-pane              Private rich keyboard/IME, layout persistence and offscreen parity' \
	  'make bench-budgets               Four-view actual drain/composition p99; load and heap UNMEASURED' \
	  'make install-reopen              Oracle: signed install, GUI-only replace, rendered source receipt/rollback' \
	  'make reopen-prepared             Oracle: reuse an existing signed BUNDLE for the same GUI-only handoff' \
	  'make install-unsigned-reopen     Private headless activation; requires GUI_TEST_ACCOUNT' \
	  'make check-rich-host             Strict all-target lint for the rich host boundary' \
	  'make verify-rich-delivery        Focused compile, corpus and changed-input App delivery checks' \
	  'make test-harness-status-control Quiet-tool cadence mutation must fail, then restored pass' \
	  'make test-rich-app-detach         Real App detach/reopen during a native harness turn' \
	  'make test-rich-app-input          Real App composer, approval, wheel and focus routing' \
	  'make test-rich-launch-context     Real private launch children and admitted MCP context' \
	  'make test-rich-gui-handoff        Private unsigned GUI install/replace, schema refresh and rollback' \
	  'make test-capability-native      Capability file and real Codex shared-daemon environment scans' \
	  'make init-submodules             Initialize and verify the pinned harness unattended' \
	  'Fresh clone: git clone --recurse-submodules https://github.com/bboxy450/bboxy450-singularity' \
	  'make test-harness-proxy          Codex proxy hook composition, seat policy and large catalogs' \
	  'make test-wake-causes            Typed wake causes, legacy replay, MCP refusal and retained-logic refresh' \
	  'make test-harness-fixture        Run an optional local executable HARNESS_FIXTURE against a private build' \
	  'make test-codex-rendering        Large catalog relay, idle frames and resized logic recovery' \
	  'make test-terminal-replies       Live query responses, quiet replay and bounded models' \
	  'make test-terminal-streaming     Private Metal streaming/resize and injected strip controls' \
	  'make test-codex-streaming        Real private Codex local stream, resizes and source-grid samples' \
	  'make test-native-strip           Real-window Codex/replay frame bands and GPU strip mutants' \
	  'make test-checkpoint-resize      Both terminal screens survive bounded resize checkpoints' \
	  'make test-terminal-replay        Busy idle saves, bounded replay recovery and real ctl input' \
	  'make profile-ingestion           Bounded real-PTY headless probe and endpoint/cursor report' \
	  'make test-ingestion-report        Native probe-cut and evidence refusal controls' \
	  'make test-seat-ingestion          Independent seat read/parse/history and socket regressions' \
	  'make build-perf-acceptance        Prebuild the P2 gate executable; no compilation in the night' \
	  'make test-perf-p2                 1000-recipient bus and 400-PTY peak-memory assertions' \
	  'make build-perf-p1                Optimized P1 companion with private-custody guards' \
	  'make test-perf-p1                 Private 1000-row/50-history P1 and hitch negative control' \
	  'make test-history-gap             Real torn-ring replay plus captured S2 cells/marker pixels' \
	  'make test-history-admission       Core heap admission and private S4 night assertions' \
	  'make test-input-backend          Admission wake, watched echo latency and replay safety' \
	  'make test-input-ui               Wheel bursts, pointer motion, selection and sidebar regressions' \
	  'make profile-input-ui            Repeatable CPU host-layout profile (no GPU latency claim)' \
	  'make profile-render-input        Layout and cached chrome text CPU profiles' \
	  'make test-gui-idle               Private six-seat CPU/redraw, attention and occlusion gates' \
	  'make profile-gui-idle            Private waiting-seat samples and logic memory breakdown' \
	  'make test-power                  Outbox and namespace idle-query bounds, migration and delivery' \
	  'make profile-power               Before/after aged-ledger CPU/query-work profiles' \
	  'make test-render-input           Native glyph-plan, memory, worker and cancellation checks' \
	  'make check-terminal-replay       Strict all-target Clippy for mux and app' \
	  'make test-landing-phases         CI smoke fixtures use private account flags' \
	  'make check-harness-startup       Strict all-target Clippy for the changed harness path' \
	  'make test-swarm                  Swarm folder, persistence and quit regressions' \
	  'make test-swarm-switch           Empty swarm reads, inactive UI and real PTY dimming' \
	  'make test-remote-launch          Private ssh/mosh/et argv, machine defaults and strict lint' \
	  'make test-navigation             Native clicks, Go to, split chords and launcher parameters' \
	  'make test-terminal-selection     Terminal drag selection, private clipboard and native Copy' \
	  'make test-terminal-paste         Focused terminal Cmd-V, bracketed PTY bytes and private clipboard' \
	  'make test-terminal-font          Global terminal font chords, native menu and retained PTY geometry' \
	  'make test-terminal-colors        Private PTY/login-shell color defaults and explicit opt-outs' \
	  'make test-terminal-colors-native Real private Codex shared-daemon TUI colors under NO_COLOR' \
	  'make test-color-emoji            Native chrome/terminal color glyphs and Unicode clusters' \
	  'make test-color-emoji-swarm      Private Unicode swarm rename, storage and UI restart' \
	  'make check-color-emoji-all       Strict Clippy for color rendering and its dependents' \
	  'make check-color-emoji           Strict all-target Clippy for shared color rendering' \
	  'make check-terminal-font         Strict all-target Clippy for terminal font paths' \
	  'make test-close-shortcut         Cmd+W focused-seat close, retained PTYs and undo' \
	  'make test-seat-mute              Seat buttons, Cmd+M, muted swarm isolation and operator control' \
	  'make test-chat-mute-notices      Mute/unmute chat text, retained signed history and native frames' \
	  'make test-live-feed              Scoped dock channels and exactly one arrival wake, no poll timer' \
	  'make test-swarm-metadata         Persistent swarm names/cwd, legacy import and operator admission' \
	  'make test-workspace-boundary     Scoped wire, root-bound replay and read-completion fences' \
	  'make test-ctl-workspaces         Bounded same-op workspace preparation and real operator CLI' \
	  'make verify-workspace-ready      Focused activity-churn API, watch, model/control parity and strict compile' \
	  'make verify-view-switch          Pane titlebar view label, geometry, native hit/action and strict compile' \
	  'make verify-ui-status            Bounded native status, readonly handoff diagnostics and strict compile' \
	  'make verify-rich-text-safety     Bounded native long-line and inline-code expansion/paint checks' \
	  'make verify-harness-theme        Native independent palettes, parent propagation and system appearance' \
	  'make test-workspace-roots        Canonical cwd mounts, scoped records and stale-root fences' \
	  'make test-cursors                Shared cursor intent, enabled controls and native overlay/resize routing' \
	  'make test-role-identity          ROLE-first seat, pane and message identity; check-role-identity / parity-role-identity' \
	  'make test-app-overlays           Native/ctl menus, dialog input and persistent swarm rename' \
	  'make test-seat-actions           Captured seat menus, scoped task assignment and exact-child kill' \
	  'make test-kb-reports             Native immutable reports and committed-tree provenance gates' \
	  'make check-kb-reports            Strict all-target lint for report paths' \
	  'make test-task-contract          Exact native task catalogue and plugin schema alignment' \
	  'make test-task-pages             Byte-bounded KB/task reads, body continuation and GUI/capture paging' \
	  'make check-task-pages            Strict mux/app all-target Clippy' \
	  'make test-scoped-workspaces      Captured native docs/tasks/graph and cross-project ctl fences' \
	  'make test-overlay-captures       Private headless light/dark menu and dialog evidence' \
	  'make test-ui-overlays            Pure context-menu/dialog interactions and strict shared UI Clippy' \
	  'make test-desktop               Portable actions and real native macOS menu/window probe' \
	  'make test-desktop-app           Private desktop admission, titlebar gestures and strict lint' \
	  'make test-desktop-lifecycle     Owned daemon/UI detach and same-harness reopen boundary' \
	  'make test-image-paste             Private clipboard, atomic markers, custody and local recipient restart' \
	  'make check-image-paste            Strict all-target Clippy for image-paste crates and dependents' \
	  'make test-chat-ux                Chat controls, local times, quiet status and saved vertical splits' \
	  'make test-chat-sections          Independent Chat/Tasks, incoming tail follow and expiring notices' \
	  'make test-cross-focus             Directional focus glow and frozen-clock GPU regression' \
	  'make test-sidebar-resize          Sidebar drag, width bounds and retained session/restart' \
	  'make test-sidebar-accordions      Swarm/SSH/cloud collapse, focus independence and restart' \
	  'make test-sidebar-panels          Tasks/Chat card geometry and saved fold state' \
	  'make test-sidebar-panels-e2e      Private collapse, draft, scroll and restart regressions' \
	  'make test-oracle-control         Seat MCP grants, spawn/split, focus and detached reattach' \
	  'make test-settings-role-picker-ui Pure Settings pointer release and retained picker regressions' \
	  'make test-settings-plugins        Private G3 SDK hook warnings, skips and Settings proof' \
	  'make test-settings-night          Private full R2/G1/G2 Settings proofs and negative controls' \
	  'make test-notification-copy       Actual native request fields, real waiting/mute and copy mutations' \
	  'make test-attention-notifications Question hooks, notification retries and read-only native diagnostics' \
	  'make check-attention-notifications Strict all-target notification/harness Clippy' \
	  'make notification-status         Read installed macOS alert settings without a permission prompt' \
	  'make test-settings-role-picker   Private complete-click Settings default role and launch regression' \
	  'make check-settings-role-picker  Strict all-target Clippy for Settings picker crates and dependents' \
	  'make build-gitkb-plugin          Build the Rust GitKB provider, pin the installed CLI' \
	  'make build-gitkb-wasm            Build the GitKB provider as one WASM file for the plugin runtime' \
	  'make check-gitkb-wasm            Run that WASM file in the runtime: its shape, and the plugin doctor when git-kb is installed' \
	  'make check-gitkb-plugin          Unattended real GitKB private-fixture conformance, then plugin-doctor' \
	  'make plugin-doctor PLUGIN=path   Offline smoke test of a plugin binary or package: lists gaps (JSON=1 for CI)' \
	  'make plugin-doctor-test          Doctor red/green fixtures, SDK example doctor tests, model parser' \
	  'make probe-gitkb-harmony         Read-only Harmony resolution and paging timings' \
	  'make test-harmony-host           Focused plugin, knowledge and Harmony host checks' \
	  'make test-harmony-host-integration  Focused host integration without mux library suite' \
	  'make test-harmony-host-gitkb     Real private GitKB host lifecycle integration' \
	  'make test-task-reservation      GitKB allocation, shared-root admission and recovery' \
	  'make install-gitkb-plugin-local  Install into the explicitly selected workspace' \
	  'make parity-swarm                Existing swarm/sidebar visual parity cases' \
	  'make test-browser               Private unsigned CEF bundle and seat MCP browser' \
	  'make smoke                      Unsigned private install + headless smoke' \
	  'make smoke-installed             Private smoke of the installed signed app' \
	  'make install                    Release app, Apple identity signed, ~/Applications' \
	  'make restart-recover            Hard restart (window, logic, supervisor) resuming every running seat' \
	  'make restart                    Hard clean restart: stop everything, open the installed app, resume no seat' \
	  'make install-unsigned            Debug app, ad-hoc only, target/install-unsigned' \
	  'make release                    Notarized Developer ID app ZIP, SHA256 and detached GPG signature' \
	  'make package-crate CRATE=name    Package and GPG-sign one crate, without publishing' \
	  'make sync-release-inputs         Refresh packaged copies of canonical build inputs' \
	  'make sync-tokens                 Regenerate canonical web design tokens and release inputs' \
	  'make sync-licenses               Refresh local crate LICENSE/NOTICE/ATTRIBUTION copies' \
	  'make sync-source-notices         Attach scoped source comments; preserve upstream files' \
	  'make test-licenses               License metadata, copies and unattended negative fixtures' \
	  'make check-license-packages      Inspect all crate package lists; no compilation' \
	  'make publish-release            Signed tag + GitHub app release (authorization required)' \
	  'make test-workspace-provisioning Native workspace MCP, Git/process lifecycle and model checks' \
	  'make test-app-branding           Check app metadata and upgrade path selection' \
	  'Overrides: BBOXY_QOS=on BBOXY_CARGO_JOBS=N (all online CPUs by default) PROFILE=debug|release BROWSER=0 (release without Chromium) TARGET_DIR=... INSTALL_DIR=... UNSIGNED_INSTALL_DIR=... CI_LOG=... LAND_GATE_LOG=... BBOXY_CACHE_MODE=auto|off CODEX_BIN=... PUSH_IDENTITY=... SWARM_TEST_THREADS=2 RUST_TEST_THREADS=2' \
	  'GitKB: GITKB_BIN=... PLUGIN_WORKSPACE=/explicit/local/project'

# The Rust workflow every entry point uses: nextest runs tests, kache shares
# compiled outputs between worktrees, rust-toolchain.toml pins the compiler.
# Build, test and land targets bootstrap these once on a new machine.
tools:
	@command -v cargo-nextest >/dev/null || sh scripts/qos.sh background cargo install --locked cargo-nextest
	@command -v kache >/dev/null || sh scripts/qos.sh background cargo install --locked kache --version 2.1.1

build:
	@$(MAKE) compile PROFILE=debug

.PHONY: test-release-parallelism print-build-policy
print-build-policy:
	@set -eu; . ./scripts/cache-env.sh; echo "$$BBOXY_QOS $$CARGO_BUILD_JOBS"

test-release-parallelism:
	@set -eu; unset BBOXY_CARGO_JOBS CARGO_BUILD_JOBS BBOXY_QOS; n=$$(getconf _NPROCESSORS_ONLN); \
	test "$$($(MAKE) -s print-build-policy PROFILE=release)" = "off $$n"; \
	test "$$($(MAKE) -s print-build-policy PROFILE=debug)" = "off $$n"; \
	test "$$($(MAKE) -s print-build-policy PROFILE=release BBOXY_CARGO_JOBS=3 BBOXY_QOS=on)" = "on 3"; \
	echo "release $$n jobs, debug $$n, overrides honored"

build-release:
	@$(MAKE) compile PROFILE=release

build-node:
	@set -eu; BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))/node'; export BBOXY_CARGO_TARGET_DIR; \
	. ./scripts/cache-env.sh; \
	cargo build --locked --no-default-features -p $(APP_PACKAGE) --bin $(APP) --target-dir "$$BBOXY_CARGO_TARGET_DIR"; \
	cargo build --locked -p bboxy450-harness --bin bboxy450-harness --target-dir "$$BBOXY_CARGO_TARGET_DIR"

test-node: build-node
	@python3 -I scripts/test-node.py '$(abspath $(TARGET_DIR))/node/debug/$(APP)'

ifeq ($(BBOXY_LINUX_INSIDE),1)
test-linux: test-linux-inside
else
test-linux:
	@sh scripts/test-linux.sh
endif

test-linux-inside:
	@sh scripts/test-linux.sh --inside '$(TARGET_DIR)/linux-amd64'

lock:
	@set -eu; . ./scripts/cache-env.sh; cargo update --offline --workspace

.PHONY: lock-online
lock-online:
	@set -eu; . ./scripts/cache-env.sh; cargo update --workspace

DEN_REMOTE ?= $(shell git config --local --get bboxy.denRemote || echo https://github.com/bboxy450/.bboxy-bboxy450-singularity.git)
.PHONY: .bboxy sync-den link-den test-shared-den
.bboxy:
	@test -e .bboxy/.git || GIT_TERMINAL_PROMPT=0 git clone --branch main --single-branch --config bboxy.sync=true -- "$(DEN_REMOTE)" .bboxy

sync-den: .bboxy
	@test "$$(git -C .bboxy branch --show-current)" = main || { echo 'Den: switch to main after preserving local work' >&2; exit 1; }
	@GIT_TERMINAL_PROMPT=0 git -C .bboxy pull --no-rebase --ff-only --no-autostash origin main

link-den:
	@python3 -I scripts/link-den.py "$$DEN"

test-shared-den:
	@python3 -I scripts/test-shared-den.py

# Moving the pin builds nothing. The Dream worker tuple names the harness commit
# it was measured at, so it goes stale on a bump: stage-dream-worker rebuilds the
# worker without the cache and stages the new tuple. Only the Dream C1 gate
# (make test, a release) reads the tuple; run it before one of those.
.PHONY: bump-harness
bump-harness:
	@set -eu; . ./scripts/cache-env.sh; python3 -I scripts/bump-harness.py '$(REV)'; \
	echo 'bump-harness: Dream worker tuple not re-measured; make stage-dream-worker does it before make test or a release' >&2

.PHONY: stage-dream-worker
stage-dream-worker:
	@set -eu; $(dream_worker_env); \
	BBOXY_DREAM_BUILD_ENTRY=bump-harness CARGO_BUILD_JOBS=2 python3 -I scripts/test-dream-c1.py --target '$(TARGET_DIR)' --stage-worker-build

# The harness builds alone: built with the app in one invocation, Cargo unifies
# its ACP dependency's serde_json/preserve_order into the app, whose record
# signatures then hash headers in insertion order (472 KB records, 2026-11-16).
# `embedded` is named explicitly: it reached the shipped harness only through
# that unification, and the native rich actor needs it.
# Release builds carry Chromium (feature `browser`, crates/bboxy450-cef) unless
# BROWSER=0; BROWSER=1 also enables debug builds. The distribution is shared per machine
# through CEF_PATH (scripts/cache-env.sh); its wrapper needs cmake and ninja.
profile_flag = $(if $(filter release,$(PROFILE)),--release)
.PHONY: compile-app
# The cartridge helper is built by its own cargo run: built together with the app, feature
# unification would give it the app's interpreter (bbt-mux turns on bboxy450-wasm/pulley).
compile-app: tools
	@set -eu; case '$(PROFILE)' in debug|release) ;; *) echo 'PROFILE must be debug or release' >&2; exit 2 ;; esac; \
	features=''; if [ '$(browser_enabled)' = 1 ]; then features='--features browser'; \
	  for tool in cmake ninja; do command -v $$tool >/dev/null || { echo "browser build needs $$tool: brew install cmake ninja (or BROWSER=0)" >&2; exit 2; }; done; fi; \
	. ./scripts/cache-env.sh; \
	cargo build --locked -p $(APP_PACKAGE) -p bboxy450-term-remote --target-dir '$(TARGET_DIR)' $(profile_flag) $$features; \
	cargo build --locked -p bboxy450-wasm --bin bboxy450-servitor --target-dir '$(TARGET_DIR)' $(profile_flag); \
	cargo build --locked -p bboxy450-term-event_sink-wasm -p bboxy450-term-wasm --target-dir '$(TARGET_DIR)' $(profile_flag)

compile: compile-app
	@set -eu; . ./scripts/cache-env.sh; \
	cargo build --locked -p bboxy450-harness --features embedded --target-dir '$(TARGET_DIR)' $(profile_flag)

test check: tools test-signatures test-yarn-concurrency
	@set -eu; mkdir -p "$$(dirname '$(CI_LOG)')"; \
	SIGNED_RANGE= BBOXY_GATE_SLOT=none BBOXY_CARGO_TARGET_DIR='$(TARGET_ABS)' sh scripts/ci-local.sh $(CI_ARGS) >'$(CI_LOG)' 2>&1 || { code=$$?; tail -60 '$(CI_LOG)'; exit $$code; }; \
	tail -12 '$(CI_LOG)'; printf 'Full gate log: %s\n' '$(CI_LOG)'

.PHONY: check-ui-targets
check-ui-targets:
	@set -eu; . ./scripts/cache-env.sh; sh scripts/check-ui-targets.sh '$(TARGET_DIR)'

test-parity:
	@$(MAKE) test CI_ARGS=--parity

.PHONY: parity-gallery
parity-gallery:
	@set -eu; unset CARGO_TARGET_DIR BBOXYBOOK_GALLERY GALLERY; \
	export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))'; \
	. ./scripts/cache-env.sh; \
	PARITY_OUT="$${PARITY_OUT:-$(TARGET_DIR)/parity}" sh scripts/parity.sh

# SOURCE is an exact Git archive fixture; all Cargo outputs remain outside it.
.PHONY: parity-baseline
parity-baseline:
	@test -n '$(SOURCE)' || { echo 'parity-baseline: SOURCE must name an exact source export' >&2; exit 2; }
	@set -eu; unset CARGO_TARGET_DIR BBOXYBOOK_GALLERY GALLERY; \
	export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))' CARGO_BUILD_BUILD_DIR='$(abspath $(TARGET_DIR))'; \
	. ./scripts/cache-env.sh; \
	cargo build --locked --manifest-path '$(abspath $(SOURCE))/Cargo.toml' \
	    --target-dir '$(abspath $(TARGET_DIR))' -p bboxy450-book

.PHONY: test-task-migration
test-task-migration:
	@set -eu; . ./scripts/cache-env.sh; \
	python3 scripts/test-task-migration.py prepare '$(abspath $(TARGET_DIR))'; \
	export BBOXY_TASK_MIGRATION_INPUT='$(abspath $(TARGET_DIR))/task-migration/input'; \
	export BBOXY_TASK_MIGRATION_OUTPUT='$(abspath $(TARGET_DIR))/task-migration'; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib migration -- --nocapture; \
	cargo nextest run -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it task_migration -- --nocapture; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib task_contract_properties_derive_from_the_current_native_tool_catalogue; \
	cargo nextest run -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it mcp_channel_tools_keep_worker_links_and_recheck_revoked_reads_before_cached_results; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)' --test messaging; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib task_migration_verbs; \
	cargo nextest run -E 'binary(it)&test(/^(swarm_workdir)::/)' --test-threads=1 --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it task_migration_catalogue_upgrade -- --ignored --nocapture ; \
	python3 scripts/test-task-migration.py verify '$(abspath $(TARGET_DIR))'

.PHONY: test-signatures test-landing
test-signatures:
	@python3 -I scripts/test-verify-signatures.py

test-landing:
	@python3 -I scripts/test-landing.py

.PHONY: test-landing-extended
test-landing-extended:
	@python3 -I scripts/test-landing.py --all
.PHONY: test-task-import-transport
TASK_IMPORT_FILTER ?= task_migration
test-task-import-transport:
	@set -eu; . ./scripts/cache-env.sh; \
	python3 scripts/test-task-migration.py prepare '$(abspath $(TARGET_DIR))'; \
	export BBOXY_TASK_MIGRATION_INPUT='$(abspath $(TARGET_DIR))/task-migration/input'; \
	export BBOXY_TASK_MIGRATION_OUTPUT='$(abspath $(TARGET_DIR))/task-migration'; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib $(TASK_IMPORT_FILTER) -- --nocapture; \
	cargo nextest run -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it $(TASK_IMPORT_FILTER) -- --nocapture; \
	python3 scripts/test-task-migration.py verify '$(abspath $(TARGET_DIR))'

.PHONY: test-clipboard-isolation check-clipboard-isolation
CLIPBOARD_TEST_FILTER ?= clipboard::tests
test-clipboard-isolation:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-desktop-macos --target-dir '$(TARGET_DIR)' --lib $(CLIPBOARD_TEST_FILTER) -- --nocapture

check-clipboard-isolation:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-term-desktop-macos --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-role-identity check-role-identity parity-role-identity
test-role-identity:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP); \
	cargo test --locked -p bboxy450-book --target-dir '$(TARGET_DIR)' --test fixtures

check-role-identity:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked --all-targets -p bboxy450-ui -p bboxy450-book -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' -- -D warnings

parity-role-identity:
	@set -eu; . ./scripts/cache-env.sh; \
	export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))'; \
	cargo build --locked -p bboxy450-book --target-dir '$(TARGET_DIR)'; \
	identity_out='$(TARGET_DIR)/parity-role-identity'; \
	if [ -n '$(ROLE_IDENTITY_CASES_FILE)' ]; then \
	  identity_cases=$$(cat '$(ROLE_IDENTITY_CASES_FILE)'); identity_out="$$identity_out-recheck"; \
	else \
	  identity_cases=$$('$(TARGET_DIR)/debug/bboxy450-book' manifest | python3 -c 'import json,sys; xs=json.load(sys.stdin); selected=["{component}/{slug}-{density}-{theme}.png".format(**row) for row in xs if row["component"] in ("seat-row","title-strip","sidebar","message-row","stream")]; assert selected; print(json.dumps(selected))'); \
	fi; \
	PARITY_OUT="$$identity_out" sh scripts/parity.sh --cases "$$identity_cases"

.PHONY: test-cursors
test-cursors:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) pointer_cursor

.PHONY: test-task-panel test-chat-recent test-chat-sections test-chat-sections-e2e test-chat-notices check-chat-sections test-chat-ux parity-chat
.PHONY: test-task-panel-formal
test-task-panel-formal:
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_TASK_PANEL_FORMAL_OUTPUT='$(abspath $(TARGET_DIR))/task-panel-formal/models' cargo nextest run -E 'binary(it)&test(=formal_contracts::selected_task_panel_retry)' --locked --release -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --nocapture; \
	sh scripts/qos.sh utility python3 -B -c 'import pathlib,sys; sys.path.insert(0,"scripts"); import formal; target=pathlib.Path(sys.argv[1]).resolve(); root=target/"models"; java,jar,pins=formal.tools(pathlib.Path(sys.argv[2]).resolve()); rows=[r.split("\t") for r in (root/"manifest.tsv").read_text().splitlines()]; assert {r[0]:r[1] for r in rows} == {"TaskPanelRetry":"pass","BrokenTaskPanelRetry":"safety","TaskRetryTimerLifetime":"pass","BrokenTaskRetryTimerLifetime":"liveness"}; [formal.check_model(root,row,set(),java,jar,pins,target) for row in rows]' '$(abspath $(TARGET_DIR))/task-panel-formal' '$(FORMAL_DIR)'

.PHONY: test-task-glow
test-task-glow:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked --release -p bboxy450-ui --target-dir '$(TARGET_DIR)' --test task_panel; \
	cargo check --locked --release -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP)

test-task-panel:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked --release -p bboxy450-ui --target-dir '$(TARGET_DIR)' --test task_panel; \
	cargo nextest run -E 'binary(it)&test(/^(messaging_ui)::/)' --locked --release -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it; \
	cargo nextest run --locked --release -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) -E 'test(retired_task_retry_timer_cannot_wake_the_ui)'; \
	cargo check --locked --release -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP)

test-chat-recent:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)' --test gui_wire_golden; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib recent; \
	cargo nextest run -E 'binary(it)&test(=gui_events::retained_message_and_receipt_pages_hydrate_rows_without_replaying_seat_state)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it ; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib quiet_history_tests; \
	cargo nextest run -E 'binary(it)&test(/^(messaging_ui)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it

test-chat-sections-e2e:
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_CHAT_SECTIONS_EVIDENCE='$(abspath $(TARGET_DIR))/chat-sections' cargo nextest run -E 'binary(it)&test(/^(chat_sections|chat_notices)::/)' --test-threads=$(SWARM_TEST_THREADS) --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

test-chat-notices:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(chat_notices)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

test-chat-sections:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)' --test gui_wire_golden --test ui_sidebar_sections; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP); \
	cargo nextest run -E 'binary(it)&test(/^(ctl)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it; \
	$(MAKE) test-chat-sections-e2e

check-chat-sections:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-ui -p bboxy450-term-proto -p bboxy450-doc -p bboxy450-term-mux -p bboxy450-book -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

test-chat-ux:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib local_time; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib quiet_history; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib sidebar_split_preferences; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) composer_host_tests; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) composer_storage_success; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) pointer_cursor; \
	cargo nextest run -E 'binary(it)&test(/^(messaging_ui)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it; \
	BBOXY_VERTICAL_EVIDENCE='$(abspath $(TARGET_DIR))/sidebar-vertical' cargo nextest run -E 'binary(it)&test(=swarm_workdir::sidebar_vertical_splits_resize_save_and_restore_without_restarting_harnesses)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

parity-chat:
	@set -eu; . ./scripts/cache-env.sh; \
	export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))'; \
	cargo build --locked -p bboxy450-book --target-dir '$(TARGET_DIR)'; \
	chat_cases=$$('$(TARGET_DIR)/debug/bboxy450-book' manifest | python3 -c 'import json,sys; xs=json.load(sys.stdin); selected=["{component}/{slug}-{density}-{theme}.png".format(**row) for row in xs if row["component"] in ("compose","stream","message-row")]; assert selected; print(json.dumps(selected))'); \
	PARITY_OUT='$(TARGET_DIR)/parity-chat' sh scripts/parity.sh --cases "$$chat_cases"

.PHONY: test-settings-window
test-settings-window:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) settings_; \
	BBOXY_SETTINGS_WINDOW_EVIDENCE='$(abspath $(TARGET_DIR))/settings-window' cargo nextest run -E 'binary(it)&test(=swarm_workdir::settings_uses_full_window_height_after_resizes)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

.PHONY: parity-settings
parity-settings:
	@set -eu; . ./scripts/cache-env.sh; \
	export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))'; \
	cargo build --locked -p bboxy450-book --target-dir '$(TARGET_DIR)'; \
	settings_cases=$$('$(TARGET_DIR)/debug/bboxy450-book' manifest | python3 -c 'import json,sys; xs=json.load(sys.stdin); selected=["{component}/{slug}-{density}-{theme}.png".format(**row) for row in xs if row["component"] in ("settings","harness-icon","launcher")]; assert selected; print(json.dumps(selected))'); \
	sh scripts/parity.sh --cases "$$settings_cases"

parity-swarm:
	@set -eu; . ./scripts/cache-env.sh; \
	export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))'; \
	cargo build --locked -p bboxy450-book --target-dir '$(TARGET_DIR)'; \
	swarm_cases=$$('$(TARGET_DIR)/debug/bboxy450-book' manifest | python3 -c 'import json,sys; cases=json.load(sys.stdin); selected=["{component}/{slug}-{density}-{theme}.png".format(**row) for row in cases if (row.get("fixture") or {}).get("layer")=="swarms"]; assert selected; print(json.dumps(selected))'); \
	sh scripts/parity.sh --cases "$$swarm_cases"

test-swarm:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib every_verb_maps_to_exactly_one_window_action; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP) swarm_workdir; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib window_state; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) quit_and_hard_quit; \
	cargo nextest run -E 'binary(it)&test(/^(swarm_workdir)::/)' --test-threads=$(SWARM_TEST_THREADS) --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --skip settings_codex_service_fixture ; \
	$(MAKE) test-chat-sections-e2e

.PHONY: test-make-isolation
test-make-isolation:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(native_signing)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it

.PHONY: test-signed-mentions
test-signed-mentions:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-proto --tests --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-mux --lib mentions --target-dir '$(TARGET_DIR)' -- --nocapture; \
	cargo test --locked -p bboxy450-term-mux --lib first_held_operator_delivers_an_authorless_intent_but_cannot_mute --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(identity|identity_local|identity_io)::/)' --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(messaging|mcp)::/)' --locked -p bboxy450-term-mux --test it mention --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(attention_policy)::/)' --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(messaging_flow)::/)' --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(swarm_workdir)::/)' --locked -p $(APP_PACKAGE) --test it signed_mentions_refresh_retains_sessions_and_shell_state --target-dir '$(TARGET_DIR)' -- --ignored --nocapture; \
	cargo clippy --locked -p bboxy450-term-proto -p bboxy450-term-mux -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-gui-events
.PHONY: test-document-protocol
test-document-protocol:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-proto --test ui_document_geometry --test gui_wire_golden --target-dir '$(TARGET_DIR)'

.PHONY: test-decision-graph
test-decision-graph: build
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui --test graphs --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(knowledge_e2e)::/)' --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)'; \
	'$(abspath $(TARGET_DIR))/debug/$(APP)' e2e night --group records --scripts '$(CURDIR)/scripts/e2e' > '$(TARGET_DIR)/decision-night.jsonl' || true; \
	cat '$(TARGET_DIR)/decision-night.jsonl'; \
	python3 -I -B scripts/e2e/decisions.py --check-night '$(TARGET_DIR)/decision-night.jsonl'

.PHONY: parity-decision-graph
parity-decision-graph:
	@set -eu; . ./scripts/cache-env.sh; \
	export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))'; \
	cargo build --locked -p bboxy450-book --target-dir '$(TARGET_DIR)'; \
	graph_cases=$$('$(TARGET_DIR)/debug/bboxy450-book' manifest | python3 -c 'import json,sys; cases=json.load(sys.stdin); selected=["{component}/{slug}-{density}-{theme}.png".format(**row) for row in cases if (row.get("fixture") or {}).get("layer")=="graphs"]; assert selected; print(json.dumps(selected))'); \
	PARITY_OUT='$(TARGET_DIR)/parity-decision-graph' sh scripts/parity.sh --cases "$$graph_cases"

.PHONY: test-keyboard-input
.PHONY: test-startup-input-regressions
test-startup-input-regressions: tools
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP) \
	  -E 'test(keyboard_adapter_uses_neutral_core_and_live_modes) | test(arbitrary_dialog_traps_keys_and_resolves_only_its_control_cursors) | test(pointer_cursor_follows_real_controls_overlay_order_resize_and_layout_changes) | test(selection_pointer_owns_mouse_mode_and_command_link_uses_displayed_frame) | test(startup_modal_tracks_progress_failure_retry_and_reattach) | test(startup_modal_owns_normalized_keys_and_cursors_until_attachment)'

test-keyboard-input: build
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib keyboard; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib terminal_selection; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) key; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) scroll_input_tests; \
	'$(abspath $(TARGET_DIR))/debug/$(APP)' e2e night --group keyboard --scripts '$(CURDIR)/scripts/e2e' > '$(TARGET_DIR)/keyboard-night.jsonl'; \
	cat '$(TARGET_DIR)/keyboard-night.jsonl'; \
	python3 -I -c 'import json,sys; rows=[json.loads(s) for s in open(sys.argv[1]) if s.startswith("{")]; k=next(r for r in rows if r.get("kind")=="e2e" and r.get("function")=="K1"); assert k["exit"]==0 and k["verdict"]=="pass" and k["coverage"]=="full" and not k["missing"],k' '$(TARGET_DIR)/keyboard-night.jsonl'

.PHONY: test-documents-night
.PHONY: test-documents-activation
test-documents-activation:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-mux --lib private_document_identity_tests --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(=swarm_workdir::document_observations_refresh_independent_markers_and_retain_native_sessions)' --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)' -- --ignored --nocapture

test-documents-night:
	@set -eu; . ./scripts/cache-env.sh; \
	export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_OPT_LEVEL=1 CARGO_PROFILE_TEST_OPT_LEVEL=1 CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=true CARGO_PROFILE_TEST_DEBUG_ASSERTIONS=true; \
	cargo build --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-proto --test ui_document_geometry --test gui_wire_golden --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-doc --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-book --test documents --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(knowledge)::/)' --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-render --lib dynamic_bitmaps --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-ui --test documents --test document_host --test flow --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(documents|documents_observation)::/)' --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p $(APP_PACKAGE) --bin $(APP) document --target-dir '$(TARGET_DIR)'; \
	python3 -I -B scripts/e2e/documents_night.py --bin '$(abspath $(TARGET_DIR))/debug/$(APP)' --source '$(CURDIR)' --out '$(abspath $(TARGET_DIR))/documents-runs/'$$(date -u +%Y%m%dT%H%M%SZ); \
	$(MAKE) check-documents

.PHONY: check-documents
.PHONY: test-document-provenance
test-document-provenance:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-doc --target-dir '$(TARGET_DIR)' --test layout --test record_host; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' --test document_host --test documents; \
	cargo test --locked -p bboxy450-book --target-dir '$(TARGET_DIR)' --test documents; \
	cargo nextest run -E 'binary(it)&test(/^(documents)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it; \
	cargo nextest run -E 'binary(it)&test(=swarm_workdir::document_provenance_disclosure_is_quiet_clickable_and_preserves_evidence)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

check-documents:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-doc -p bboxy450-ui -p bboxy450-render -p bboxy450-term-proto -p bboxy450-term-mux -p bboxy450-book -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: parity-documents
parity-documents:
	@set -eu; . ./scripts/cache-env.sh; \
	export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))' BBOXYBOOK_GALLERY=documents; \
	node scripts/e2e/test_document_headings.mjs '$(TARGET_DIR)/document-heading-reference'; \
	python3 -I -B scripts/release-inputs.py; \
	PARITY_OUT='$(TARGET_DIR)/parity-documents' sh scripts/parity.sh

.PHONY: test-documents-controls
test-documents-controls:
	@python3 -I -B scripts/e2e/documents_negative.py --target '$(TARGET_DIR)' --out '$(TARGET_DIR)/document-controls/'$$(date -u +%Y%m%dT%H%M%SZ)

.PHONY: test-chat-backlog test-chat-backlog-component test-chat-backlog-frame test-chat-reconciliation test-scene-template test-scene-template-phase
test-scene-template:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) scene::depth_tests::live_swarm_template -- --nocapture

test-scene-template-phase: build
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_SCENE_TEMPLATE_BINARY='$(abspath $(TARGET_DIR))/debug/$(APP)' cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) -- --ignored --exact scene::depth_tests::live_swarm_template_functional_phase_packet --nocapture --test-threads=1

test-chat-backlog-component:
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_GUI_EVENTS_EVIDENCE=/tmp cargo nextest run -E 'binary(it)&test(=gui_events::component_receipt_backlog_keeps_fresh_composer_and_terminal_live)' --test-threads=1 --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture
	$(MAKE) test-chat-reconciliation

test-chat-reconciliation:
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_GUI_EVENTS_EVIDENCE=/tmp cargo nextest run -E 'binary(it)&test(=gui_events::canonical_recent_reconciles_real_event_once)' --test-threads=1 --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

test-chat-backlog-frame:
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_GUI_EVENTS_EVIDENCE=/tmp cargo nextest run -E 'binary(it)&test(=gui_events::retained_receipt_backlog_keeps_fresh_composer_and_terminal_live)' --test-threads=1 --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

test-chat-backlog:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib messaging::service::reference_tests -- --nocapture; \
	cargo nextest run -E 'binary(it)&test(/^(messaging_flow)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it wake_receipts -- --nocapture; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib quiet_history_tests -- --nocapture; \
	cargo nextest run -E 'binary(it)&test(/^(messaging_ui)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --nocapture

test-gui-events:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib bus::gui_tests -- --nocapture; \
	BBOXY_GUI_EVENTS_EVIDENCE=/tmp cargo nextest run -E 'binary(it)&test(/^(gui_events)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -- --nocapture; \
	BBOXY_GUI_EVENTS_EVIDENCE=/tmp cargo nextest run -E 'binary(it)&test(=gui_events::retained_membership_over_64_keeps_events_chat_and_tasks_live)' --test-threads=1 --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture
	$(MAKE) test-chat-backlog test-chat-backlog-component test-chat-backlog-frame

test-boundaries:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(seat_wiring)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it; \
	cargo nextest run -E 'binary(it)&test(/^(ctl|native_signing)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it ; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib login_shell_exec -- --include-ignored; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib cockpit::shell_path::tests -- --include-ignored; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib refresh_replaces_a_confirmed_failed_process -- --include-ignored; \
	cargo nextest run -E 'binary(it)&test(/^(cockpit)::/)' --test-threads=1 --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored

.PHONY: test-error-journal test-error-journal-bootstrap test-error-journal-control
test-error-journal-bootstrap:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(=diagnostics::private_backend_bootstrap_owns_its_journal_before_reporting_failure)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --nocapture

test-error-journal-control:
	@JOURNAL_CONTROL_TARGET='$(abspath $(TARGET_DIR))' python3 -I scripts/test-error-journal-control.py

test-error-journal:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(diagnostics)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --include-ignored --nocapture; \
	cargo clippy --locked -p bboxy450-term-mux -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-fifty-seat-startup
test-fifty-seat-startup: build-fifty-seat-probe
	@set -eu; . ./scripts/cache-env.sh; \
	'$(TARGET_DIR)/night-fifty-seat-startup/pty-syscall-probe' --check-accounting; \
	cargo test --locked -p bboxy450-harness-host --target-dir '$(TARGET_DIR)' --test supervisor spawn_errors_name_the_failed_paths_without_arguments_or_environment -- --ignored --exact --nocapture; \
	cargo test --locked -p bboxy450-harness-host --target-dir '$(TARGET_DIR)' --test supervisor fifty_seats_share_one_supervisor_poller -- --ignored --exact --nocapture

.PHONY: build-fifty-seat-probe diagnose-fifty-seat-pty
build-fifty-seat-probe:
	@set -eu; test "$$(uname -s)" = Darwin; mkdir -p '$(TARGET_DIR)/night-fifty-seat-startup'; \
	xcrun clang -std=c11 -O2 -Wall -Wextra -Werror -pthread crates/bbt-supervisor/tests/fixtures/pty_syscall_probe.c -o '$(TARGET_DIR)/night-fifty-seat-startup/pty-syscall-probe'

diagnose-fifty-seat-pty: build-fifty-seat-probe
	@set -eu; \
	python3 -c 'import subprocess,sys; sys.exit(subprocess.run([sys.argv[1]], timeout=30).returncode)' '$(TARGET_DIR)/night-fifty-seat-startup/pty-syscall-probe'

.PHONY: test-svg-fonts
test-svg-fonts: bundle-svg-fonts svg-native
	@'$(TARGET_DIR)/debug/examples/svg-loop-native' prepare crates/bboxy450-svg/fixtures/isolation/text.svg '$(BUNDLE)/Contents/Resources/chart-fonts'

.PHONY: bundle-svg-fonts
bundle-svg-fonts:
	@mkdir -p '$(BUNDLE)/Contents/Resources/chart-fonts'
	@cp crates/bboxy450-svg/fonts/manifest.json crates/bboxy450-svg/fonts/SourceSans3-Regular.ttf crates/bboxy450-svg/fonts/SourceSans3-Bold.ttf crates/bboxy450-svg/fonts/LICENSE.md '$(BUNDLE)/Contents/Resources/chart-fonts/'
	@cp crates/bboxy450-svg/chart_export.py '$(BUNDLE)/Contents/Resources/'

# The browser fixture stages the same executable, plist, notices and CEF
# children. Its scripted shell seats need no optional Dream or chart assets.
.PHONY: bundle-core bundle-browser-test
bundle-core: check-licenses compile-app
	@set -eu; test "$$(uname -s)" = Darwin || { echo 'macOS is required' >&2; exit 2; }; \
	case '$(BUNDLE)' in *.app) ;; *) echo 'BUNDLE must end in .app' >&2; exit 2 ;; esac; \
	. ./scripts/cache-env.sh; \
	mkdir -p '$(BUNDLE)/Contents/MacOS' '$(BUNDLE)/Contents/Resources'; \
	cp packaging/macos/Info.plist '$(BUNDLE)/Contents/Info.plist'; \
	cp '$(TARGET_DIR)/$(PROFILE)/$(APP)' '$(BUNDLE)/Contents/MacOS/$(APP)'; \
	cp '$(TARGET_DIR)/$(PROFILE)/bboxy450-servitor' '$(BUNDLE)/Contents/MacOS/bboxy450-servitor'; \
	test "$$('$(BUNDLE)/Contents/MacOS/bboxy450-servitor' --engine)" = cranelift || { echo 'bundle: the cartridge helper must run Cranelift code, and this build interprets' >&2; exit 1; }; \
	ln -sfn '$(APP)' '$(BUNDLE)/Contents/MacOS/$(APP_PACKAGE)'; \
	cp LICENSE NOTICE ATTRIBUTION.md LICENSE-MIT LICENSE-APACHE packaging/macos/bboxy.icns '$(BUNDLE)/Contents/Resources/'; \
	plutil -replace CFBundleShortVersionString -string '$(APP_VERSION)' '$(BUNDLE)/Contents/Info.plist'; \
	plutil -replace CFBundleVersion -string "$$(git rev-list --count HEAD)" '$(BUNDLE)/Contents/Info.plist'; \
	revision=$$(git rev-parse HEAD); git diff --quiet HEAD -- || revision="$$revision-dirty"; \
	plutil -insert BBOXYSourceRevision -string "$$revision" '$(BUNDLE)/Contents/Info.plist'; \
	plutil -insert BBOXYHarnessRevision -string "$$(git -C crates/bboxy450-harness rev-parse HEAD)" '$(BUNDLE)/Contents/Info.plist'; \
	plutil -lint '$(BUNDLE)/Contents/Info.plist'; \
	if [ '$(browser_enabled)' = 1 ]; then sh scripts/bundle-browser.sh copy '$(BUNDLE)'; \
	else sh scripts/bundle-browser.sh remove '$(BUNDLE)'; fi

# The Dream C1 gate admits only its pinned build inputs: ci-local's debug-assertion
# overrides are for test builds, not for the packaged worker, so they are cleared for it.
# Keep the bundle probe and its GUI control parent outside inherited QoS clamps.
bundle-files test-rich-gui-handoff-control: SHELL = $(if $(filter off,$(BBOXY_QOS)),/bin/sh,/bin/sh scripts/qos.sh default /bin/sh)
bundle-files: bundle-core compile bundle-svg-fonts
	@set -eu; $(dream_worker_env); \
	env -u CARGO_PROFILE_DEV_DEBUG_ASSERTIONS -u CARGO_PROFILE_TEST_DEBUG_ASSERTIONS \
	  BBOXY_DREAM_BUILD_ENTRY=bundle-files python3 -I scripts/test-dream-c1.py --target '$(TARGET_ABS)' --worker-only; \
	cp '$(TARGET_DIR)/release/bboxy450-harness' '$(BUNDLE)/Contents/MacOS/bboxy450-harness'; \
	cp '$(TARGET_DIR)/$(PROFILE)/bboxy450-term-remote' '$(BUNDLE)/Contents/MacOS/bboxy450-term-remote'; \
	cp '$(TARGET_DIR)/$(PROFILE)/bboxy450-term-event_sink-wasm' '$(BUNDLE)/Contents/MacOS/bboxy450-term-event_sink-wasm'; \
	cp '$(TARGET_DIR)/$(PROFILE)/bboxy450-term-wasm' '$(BUNDLE)/Contents/MacOS/bboxy450-term-wasm'; \
	sh scripts/bundle-mail.sh copy '$(BUNDLE)'; sh scripts/bundle-mail.sh check '$(BUNDLE)'; \
	sh scripts/bundle-whisper.sh copy '$(BUNDLE)'; \
	rm -rf '$(BUNDLE)/Contents/Resources/remote'; \
	if test -d '$(TARGET_DIR)/remote'; then cp -R '$(TARGET_DIR)/remote' '$(BUNDLE)/Contents/Resources/remote'; else echo 'bundle: no Linux payloads (make build-remote-linux); Linux machines will be refused' >&2; fi; \
	rm -f '$(BUNDLE)/Contents/MacOS/bboxy450-harness.dream-c1.json'; \
	if test -f '$(TARGET_DIR)/release/bboxy450-harness.dream-c1.json'; then cp '$(TARGET_DIR)/release/bboxy450-harness.dream-c1.json' '$(BUNDLE)/Contents/Resources/bboxy450-harness.dream-c1.json'; else rm -f '$(BUNDLE)/Contents/Resources/bboxy450-harness.dream-c1.json'; fi

bundle: bundle-files
	@set -eu; identity='$(SIGNING_IDENTITY)'; [ -n "$$identity" ] || identity=$$(sh scripts/signing-identity.sh '$(TEAM)') || exit 2; \
	security find-identity -v -p codesigning | grep -qF "$$identity" || { echo "signing identity $$identity is not in the keychain" >&2; exit 2; }; \
	echo "signing with $$identity"; \
	if [ '$(browser_enabled)' = 1 ]; then sh scripts/bundle-browser.sh sign '$(BUNDLE)' "$$identity"; fi; \
	codesign --force --sign "$$identity" --options runtime --timestamp=none --entitlements packaging/macos/servitor.entitlements '$(BUNDLE)/Contents/MacOS/bboxy450-servitor'; \
	codesign --force --sign "$$identity" --options runtime --timestamp=none '$(BUNDLE)/Contents/MacOS/bboxy-mail'; \
	codesign --force --sign "$$identity" --options runtime --timestamp=none '$(BUNDLE)/Contents/MacOS/whisper-cli'; \
	codesign --force --sign "$$identity" --options runtime --timestamp=none '$(BUNDLE)/Contents/MacOS/bboxy450-harness'; \
	codesign --force --sign "$$identity" --options runtime --timestamp=none '$(BUNDLE)/Contents/MacOS/bboxy450-term-remote'; \
	codesign --force --sign "$$identity" --options runtime --timestamp=none --entitlements packaging/macos/servitor.entitlements '$(BUNDLE)/Contents/MacOS/bboxy450-term-event_sink-wasm'; \
	codesign --force --sign "$$identity" --options runtime --timestamp=none --entitlements packaging/macos/servitor.entitlements '$(BUNDLE)/Contents/MacOS/bboxy450-term-wasm'; \
	codesign --force --sign "$$identity" --requirements '=designated => $(REQUIREMENT)' --options runtime --timestamp=none --entitlements packaging/macos/voice.entitlements '$(BUNDLE)'; \
	codesign --verify --strict --verbose=2 '$(BUNDLE)'; printf '%s\n' '$(BUNDLE)'

define sign_unsigned_bundle
set -eu; if [ '$(browser_enabled)' = 1 ]; then sh scripts/bundle-browser.sh sign '$(BUNDLE)' -; fi; \
	codesign --force --sign - --timestamp=none '$(BUNDLE)'; \
	codesign --verify --strict '$(BUNDLE)'; \
	printf '%s\n' 'Test bundle: ad-hoc signature only; no Apple identity or Keychain access.'
endef

bundle-unsigned: PROFILE=debug
bundle-unsigned: bundle-files
	@$(sign_unsigned_bundle)

bundle-browser-test: bundle-core
	@$(sign_unsigned_bundle)

# Keep the outer .app inode (Dock/Finder aliases) and the old mapped executable.
# Previous Contents are retained in the printed private staging directory.
define install_bundle
set -eu; $(call install_chart_runtime,$(2)); mkdir -p '$(1)'; \
stage=$$(mktemp -d '$(1)/.$(APP)-install.XXXXXX'); \
ditto '$(BUNDLE)' "$$stage/new.app"; codesign --verify --strict "$$stage/new.app"; \
destination=$$($(installed_app) '$(1)'); mkdir -p "$$destination"; \
printf 'Previous contents, if any: %s\n' "$$stage/previous-Contents"; \
if [ -d "$$destination/Contents" ]; then mv "$$destination/Contents" "$$stage/previous-Contents"; fi; \
if ! mv "$$stage/new.app/Contents" "$$destination/Contents"; then \
  if [ -d "$$stage/previous-Contents" ]; then mv "$$stage/previous-Contents" "$$destination/Contents"; fi; exit 1; \
fi; \
if ! codesign --verify --strict --verbose=2 "$$destination"; then \
  mv "$$destination/Contents" "$$stage/failed-Contents"; \
  if [ -d "$$stage/previous-Contents" ]; then mv "$$stage/previous-Contents" "$$destination/Contents"; fi; exit 1; \
fi; \
if [ "$$destination" != '$(1)/Singularity.app' ] && [ ! -e '$(1)/Singularity.app' ]; then \
  mv "$$destination" '$(1)/Singularity.app'; destination='$(1)/Singularity.app'; \
fi; \
printf 'Installed: %s\n' "$$destination"
endef

install: bundle
	@$(call install_bundle,$(INSTALL_DIR),$(HOME))

# Hard restart of window, logic and supervisor that resumes every running seat
# with its id, role, swarm, tasks and native session (scripts/restart-recover.sh).
.PHONY: restart-recover
restart-recover:
	@INSTALL_DIR='$(INSTALL_DIR)' sh scripts/restart-recover.sh

# Hard clean restart: everything stops, the installed app opens, no seat is resumed.
.PHONY: restart
restart:
	@INSTALL_DIR='$(INSTALL_DIR)' sh scripts/restart-clean.sh

.PHONY: privacy-1password
privacy-1password:
	@set -eu; bundle=$$($(installed_app) '$(INSTALL_DIR)'); \
	codesign --verify --strict -R '= $(REQUIREMENT)' "$$bundle"; open -R "$$bundle"
	@open 'x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles'
	@printf '%s\n' 'Add the selected Singularity.app to Full Disk Access and enable it once.' \
	  'This macOS grant persists across app restarts and identity-signed updates.' \
	  'Restart Singularity and any existing harness backend after enabling it.'

.PHONY: parity-startup test-startup-modal preview-startup-web
preview-startup-web:
	@node crates/bboxybook/preview-startup.mjs '$(TARGET_DIR)/startup-web'

parity-startup: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	sh scripts/lab-check.sh startup.html; \
	cargo build --locked -p bboxy450-book --target-dir '$(TARGET_DIR)'; \
	mkdir -p '$(TARGET_DIR)/startup-preview'; \
	BBOXYBOOK_GALLERY=startup '$(TARGET_DIR)/debug/bboxy450-book' manifest > '$(TARGET_DIR)/startup-preview/requested.json'; \
	node crates/bboxybook/capture.mjs '$(TARGET_DIR)/startup-preview' '$(TARGET_DIR)/startup-preview/requested.json'; \
	'$(TARGET_DIR)/debug/bboxy450-book' render --all --out '$(TARGET_DIR)/startup-preview/native' --manifest '$(TARGET_DIR)/startup-preview/cases.json'; \
	'$(TARGET_DIR)/debug/bboxy450-book' compare --strict-geometry --out '$(TARGET_DIR)/startup-preview' --manifest '$(TARGET_DIR)/startup-preview/cases.json'

test-startup-modal: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -p bboxy450-book --test startup --target-dir '$(TARGET_DIR)'; \
	cargo nextest run --locked -p $(APP_PACKAGE) --bin $(APP) --lib --target-dir '$(TARGET_DIR)' -E 'test(startup_modal)'

install-unsigned: PROFILE=debug
install-unsigned: bundle-unsigned
	@$(call install_bundle,$(UNSIGNED_INSTALL_DIR),$(unsigned_chart_home))

define smoke_binary
set -eu; run=$$(mktemp -d "$${TMPDIR:-/tmp}/bboxy-make-smoke.XXXXXX"); \
	mkdir "$$run/repository" "$$run/home"; \
if test -d '$(2)'; then \
  mkdir -p "$$run/home/Library/Application Support/bboxy450-term"; \
  ln -s '$(2)' "$$run/home/Library/Application Support/bboxy450-term/chart-runtime"; \
fi; \
	if env -i PATH="$$PATH" TERM="$${TERM:-xterm-256color}" LANG="$${LANG:-en_US.UTF-8}" TMPDIR="$${TMPDIR:-/tmp}" \
	  HOME="$$run/home" CODEX_HOME="$$run/home/.codex" CLAUDE_CONFIG_DIR="$$run/home/.claude" ZDOTDIR="$$run/home" \
	  "$(1)" \
	  --headless --smoke --ctl --unattended --test-account "$$run/account" --run-dir "$$run/run" --repository "$$run/repository" </dev/null; then \
	  rm -r -- "$$run"; \
	else code=$$?; printf 'Smoke failed; private evidence retained at %s\n' "$$run" >&2; exit $$code; fi
endef

.PHONY: test-app-branding
test-app-branding:
	@python3 -I scripts/test-app-branding.py

smoke: PROFILE=debug
smoke: install-unsigned
	@set -eu; bundle=$$($(installed_app) '$(abspath $(UNSIGNED_INSTALL_DIR))'); \
	binary=$$($(app_executable) "$$bundle"); \
	$(call smoke_binary,$$binary,$(call chart_runtime,$(unsigned_chart_home)))

# Build and sign into a disposable private install. The app and all seats use
# another private run namespace, with no inherited seat or Keychain identity.
.PHONY: test-browser-video
test-browser-video:
	@python3 -I scripts/test-browser-video.py

.PHONY: test-browser
test-browser: init-submodules
	@set -eu; test "$$(uname -s)" = Darwin; \
	browser_install=$$(mktemp -d "$${TMPDIR:-/tmp}/bboxy-browser-install.XXXXXX"); \
	trap 'rm -rf -- "$$browser_install"' EXIT; \
	$(MAKE) bundle-browser-test PROFILE=debug BROWSER=1 BUNDLE="$$browser_install/$(APP).app"; \
	python3 -I scripts/test-browser.py "$$browser_install/$(APP).app"

.PHONY: smoke-installed
smoke-installed:
	@set -eu; bundle=$$($(installed_app) '$(INSTALL_DIR)'); codesign --verify --strict "$$bundle"; \
	binary=$$($(app_executable) "$$bundle"); \
	$(call smoke_binary,$$binary,$(call chart_runtime,$(HOME)))

release: bundle
	@set -eu; mkdir -p '$(DIST_DIR)'; \
	sh scripts/notarize.sh '$(BUNDLE)' '$(TEAM)' '$(APP_VERSION)' '$(REQUIREMENT)'; \
	ditto -c -k --sequesterRsrc --keepParent '$(BUNDLE)' '$(ARCHIVE)'; \
	(cd '$(DIST_DIR)' && shasum -a 256 '$(notdir $(ARCHIVE))' >'$(notdir $(ARCHIVE)).sha256'); \
	gpg --batch --yes --local-user '$(GPG_KEY)' --armor --detach-sign '$(ARCHIVE)'; \
	gpg --verify '$(ARCHIVE).asc' '$(ARCHIVE)'; printf 'Signed release artifacts: %s{,.sha256,.asc}\n' '$(ARCHIVE)'

.PHONY: sync-release-inputs
sync-release-inputs:
	@python3 -I scripts/release-inputs.py --sync

.PHONY: sync-tokens
sync-tokens:
	@python3 -I lab/web/gen-tokens.py
	@$(MAKE) sync-release-inputs

.PHONY: sync-licenses sync-source-notices check-licenses test-licenses test-licenses-fixtures test-license-integration check-license-packages
sync-licenses:
	@python3 -I scripts/license-packages.py --sync

sync-source-notices:
	@python3 -I scripts/source-notices.py --sync

check-licenses:
	@sh scripts/licenses.sh

test-licenses-fixtures:
	@python3 -I scripts/test-licenses.py

test-licenses: test-licenses-fixtures check-licenses
	@python3 -I scripts/test-source-notices.py

test-license-integration:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-doc --target-dir '$(TARGET_DIR)' --test corpus; \
	cargo nextest run -E 'binary(it)&test(/^(native_signing)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it

check-license-packages:
	@python3 -I scripts/license-packages.py --packages

package-crate: check-licenses
	@set -eu; test -n '$(CRATE)' || { echo 'Usage: make package-crate CRATE=package-name' >&2; exit 2; }; \
	python3 -I scripts/license-packages.py --packages --package '$(CRATE)'; \
	. ./scripts/cache-env.sh; cargo package --locked -p '$(CRATE)' --target-dir '$(TARGET_DIR)'; \
	version=$$(cargo pkgid -p '$(CRATE)' --locked | sed 's/.*[@#]//'); \
	file='$(TARGET_DIR)/package/$(CRATE)-'"$$version"'.crate'; \
	gpg --batch --yes --local-user '$(GPG_KEY)' --armor --detach-sign "$$file"; gpg --verify "$$file.asc" "$$file"

publish-release: release
	@set -eu; test "$$(gh api user --jq .login)" = bboxy450; test -z "$$(git status --porcelain)"; \
	grep -E "^ci-local: result $$(git rev-parse HEAD) (normal|extended) 0$$" '$(CI_LOG)' >/dev/null; \
	tag='v$(APP_VERSION)'; if git rev-parse -q --verify "refs/tags/$$tag" >/dev/null; then \
	  test "$$(git rev-list -1 "$$tag")" = "$$(git rev-parse HEAD)"; git verify-tag "$$tag"; \
	else git tag -s "$$tag" -m '$(APP) $(APP_VERSION)'; fi; \
	export GIT_TERMINAL_PROMPT=0; \
	git fetch origin main; \
	if git merge-base --is-ancestor HEAD origin/main; then \
	  git push origin "refs/tags/$$tag"; \
	else git push --atomic origin HEAD:main "refs/tags/$$tag"; fi; \
	public_tag="singularity-$$tag"; \
	gh release create "$$public_tag" --repo '$(RELEASE_REPO)' --target main '$(ARCHIVE)' '$(ARCHIVE).sha256' '$(ARCHIVE).asc' --title 'Singularity $(APP_VERSION)' --notes "Signed source tag: https://github.com/bboxy450/bboxy450-singularity/releases/tag/$$tag · https://github.com/bboxy450/bboxy450-singularity/commit/$$(git rev-parse HEAD)"

# One push path: `make push` is `make land`, the diff-scoped gate on the rebased
# candidate. It never reruns the full suite; `make land-full` does, on request.
push: land

# Landing (LAND.md). `make land` is the fast path: rebase, clippy and nextest for
# the changed crates and their dependents, push (scripts/land-fast.sh), reusing the
# worktree's own warm target. `make land-full` is the full signed gate.
.PHONY: land land-full land-gate
land: tools
	@BBOXY_CARGO_TARGET_DIR='$(TARGET_ABS)' sh scripts/land-fast.sh
	@python3 -I -B scripts/formal.py --prune-background || true

land-full:
	@$(MAKE) land-gate LAND_ARGS=--full


land-gate: tools
	@set -u; mkdir -p '$(abspath $(TARGET_DIR))'; \
	for attempt in 1 2 3; do \
	  log='$(abspath $(TARGET_DIR))'/land-attempt-$$attempt.log; \
	  sh scripts/land.sh $(LAND_ARGS) $(if $(LAND_GATE_LOG),--gate-log '$(abspath $(LAND_GATE_LOG))',) > "$$log" 2>&1; rc=$$?; tail -n 3 "$$log"; \
	  if [ $$rc -eq 0 ]; then exit 0; fi; \
	  if tail -n 60 "$$log" | grep -qiE "$(LAND_TRANSIENT)"; then \
	    printf 'land: transient failure (attempt %s, exit %s); retrying in 60 s\n' "$$attempt" "$$rc"; sleep 60; continue; \
	  fi; \
	  printf 'land: exit %s; see %s\n' "$$rc" "$$log"; exit $$rc; \
	done; exit $$rc
LAND_TRANSIENT := connection reset|network is unreachable|Resolving timed out|Could not resolve|TLS handshake|timed out after [0-9]+ milliseconds|unable to access 'https://github.com|TLC tool failure \(exit 150\)

.PHONY: test-spawn-unit test-spawn check-spawn parity-launcher
test-spawn-unit:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' --test launchers; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib spawn_params

check-spawn:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked --all-targets -p bboxy450-mermaid -p bboxy450-term-proto -p bboxy450-ui-core -p bboxy450-ui -p bboxy450-term-mux -p bboxy450-term -p bboxy450-book --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-adapter-startup test-harness-startup check-harness-startup fmt-harness-startup
ADAPTER_STARTUP_TEST ?= adapters_real_zsh_overlay_reports_prompt_133_b_and_command_boundary
test-adapter-startup:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-harness-wake-up --target-dir '$(TARGET_DIR)' --lib process_start_ -- --nocapture; \
	cargo nextest run -E 'binary(it)&test(/^(adapters)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it adapters_zsh_startup_ -- --nocapture; \
	cargo nextest run -E '(binary(it)&test(/^(adapters)::/))&(test(=adapters::$(ADAPTER_STARTUP_TEST)))' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -- --nocapture

fmt-harness-startup:
	@rustfmt --edition 2024 --config skip_children=true crates/bboxy450-harness-wake-up/src/launch.rs crates/bboxy450-harness-wake-up/src/lib.rs crates/bboxy450-harness-wake-up/src/native.rs crates/bboxy450-harness-wake-up/tests/adapters.rs crates/bboxy450-harness-wake-up/tests/ready_exec.rs crates/bboxy450-harness-wake-up/tests/codex_proxy.rs crates/bbt-mux/src/adapters/launch.rs crates/bbt-mux/src/adapters/mapping.rs crates/bbt-mux/src/logic.rs crates/bbt-mux/src/logic/ring_batch_tests.rs

test-harness-startup:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-harness-wake-up --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(adapters)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib login_shell_exec -- --include-ignored

.PHONY: sync-plugin follow-plugin test-plugin-sync
sync-plugin follow-plugin:
	@python3 -I -B scripts/plugin-sync.py $(if $(filter follow-plugin,$@),--follow)

test-plugin-sync:
	@python3 -I -B scripts/test-plugin-sync.py

.PHONY: test-plugin-transports
test-plugin-transports:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-plugin -p bboxy450-term-plugin-sdk --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-ui --test launchers --test settings_destinations --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-mux --lib logic::plugin_transport::deadline_tests --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-mux --lib transport_owner_tests --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(plugin_transport)::/)' --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(remote_launch)::/)' --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)'; \
	cargo run --locked -p bboxy450-term-plugin-fixture --example transport --target-dir '$(TARGET_DIR)' -- '$(abspath $(TARGET_DIR))/transport-plugins/bboxy450-term-transport-example'
	@BBOXY_TRANSPORT_PLUGIN='$(abspath $(TARGET_DIR))/transport-plugins/bboxy450-term-transport-example' $(MAKE) test-settings-plugins

.PHONY: test-sudo test-mcp-hints test-mcp-recovery
test-sudo: tools
	@set -eu; . ./scripts/cache-env.sh; \
	export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))'; \
	cargo nextest run --locked -p bboxy450-term-mux --test it -E 'test(sudo) | test(mcp_orphan_close_) | test(dead_seat_close_)'; \
	cargo nextest run --locked -p bboxy450-term-proto --lib -E 'test(gui::roles::)'; \
	cargo nextest run --locked -p $(APP_PACKAGE) --test it -E 'test(sudo_ctl_round_trip_drives_the_private_app)'

test-mcp-recovery:
	@set -eu; . ./scripts/cache-env.sh; \
	export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))'; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-term-mux --lib wiki_report_links; \
	sh scripts/quarantine-test.sh -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --test it mcp_task_reservation_; \
	sh scripts/quarantine-test.sh -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --test it mcp_orphan_close_

.PHONY: test-event-orient
test-event-orient: test-mcp-hints

.PHONY: test-reactive-gaps
test-reactive-gaps:
	@set -eu; . ./scripts/cache-env.sh; \
	export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))'; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-term-mux --lib -E 'test(execution_edge) | test(reactive_) | test(waiting_page_tests) | test(mcp::hints::tests)'; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-term-mux --test it -E 'binary(it)&test(/^mcp::(reactive_|mcp_minted_read_ids_)/)'; \
	sh scripts/quarantine-test.sh --locked -p $(APP_PACKAGE) --lib -E 'test(ctl::wait_contract_tests::reactive_) | test(ctl::tests::every_verb_maps_to_exactly_one_window_action)'

test-mcp-hints:
	@set -eu; . ./scripts/cache-env.sh; \
	export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))'; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-term-mux --lib mcp::hints::tests; \
	sh scripts/quarantine-test.sh -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --test it mcp_hint_graph; \
	sh scripts/quarantine-test.sh -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --test it mcp_four_methods_

.PHONY: test-knowledge-types
test-knowledge-types:
	@set -eu; . ./scripts/cache-env.sh; \
	export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))'; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-term-mux --lib mcp::knowledge::tests; \
	sh scripts/quarantine-test.sh -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --test it mcp_knowledge_types; \
	sh scripts/quarantine-test.sh -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --test it mcp_four_methods_

.PHONY: test-plugin-skills check-plugin-skills
test-plugin-skills:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-plugin --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it mcp_skills_ -- --nocapture; \
	cargo nextest run -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it mcp_four_methods_ -- --nocapture; \
	cargo nextest run -E 'binary(it)&test(=mcp::mcp_channel_tools_keep_worker_links_and_recheck_revoked_reads_before_cached_results)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -- --nocapture; \
	cargo nextest run -E 'binary(it)&test(/^(knowledge_provider)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -- --nocapture; \
	cargo nextest run -E 'binary(it)&test(/^(adapters)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it

check-plugin-skills:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-plugin -p bboxy450-term-mux -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-terminal-colors test-terminal-colors-native
test-terminal-colors:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(adapters)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it terminal_colors_ -- --nocapture

test-terminal-colors-native: build
	@python3 -I -B scripts/e2e/shared_codex.py '$(TARGET_DIR)/debug/$(APP)' --codex '$(CODEX_BIN)' --color-check

check-harness-startup:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked --all-targets -p bboxy450-harness-wake-up -p bboxy450-term-mux -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-cli-error-isolation
test-cli-error-isolation:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib diagnostic; \
	cargo nextest run -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it mcp_seat_diagnostics; \
	cargo nextest run -E 'binary(it)&test(/^(diagnostics|ctl|ctl_report)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it ; \
	cargo nextest run -E 'binary(it)&test(=headless::notification_recording_requires_a_test_account_before_startup)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it

.PHONY: test-capability-native
.PHONY: test-shared-codex-cleanup
test-shared-codex-cleanup:
	@python3 -I -B scripts/test-shared-codex-cleanup.py

test-capability-native: build test-capability-file test-capability-scan
	@python3 -I -B scripts/e2e/shared_codex.py '$(TARGET_DIR)/debug/$(APP)' --codex '$(CODEX_BIN)'
	@python3 -I -B scripts/e2e/shared_codex.py '$(TARGET_DIR)/debug/$(APP)' --codex '$(CODEX_BIN)' --cold --shim

.PHONY: test-harness-fixture
test-harness-fixture: build
	@set -eu; test -n '$(HARNESS_FIXTURE)' && test -x '$(HARNESS_FIXTURE)' || { echo 'Set HARNESS_FIXTURE to a local executable driver' >&2; exit 2; }; \
	'$(HARNESS_FIXTURE)' '$(abspath $(TARGET_DIR))/debug/$(APP)'

.PHONY: test-harness-proxy fmt-harness-proxy
fmt-harness-proxy:
	@rustfmt --edition 2024 --config skip_children=true crates/bboxy450-harness-wake-up/src/launch.rs crates/bboxy450-harness-wake-up/src/native.rs crates/bboxy450-harness-wake-up/tests/adapters.rs crates/bboxy450-harness-wake-up/tests/codex_proxy.rs

test-harness-proxy:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-harness-wake-up --target-dir '$(TARGET_DIR)' --lib codex_proxy_relay_tests; \
	cargo test --locked -p bboxy450-harness-wake-up --target-dir '$(TARGET_DIR)' --test codex_proxy

.PHONY: test-wake-causes test-wake-journal-failure
test-wake-journal-failure:
	@set -eu; . ./scripts/cache-env.sh; cargo nextest run -E 'binary(it)&test(=adapters::wake_causes_failed_result_journal_fences_same_id_native_and_pty)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it

test-wake-causes:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-harness-wake-up --target-dir '$(TARGET_DIR)' --lib --test adapters; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib adapters::; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib wake_causes_; \
	cargo nextest run -E 'binary(it)&test(/^(adapters)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it; \
	cargo nextest run -E 'binary(it)&test(/^(messaging)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it wake_causes_; \
	cargo nextest run -E 'binary(it)&test(=mcp::mcp_seat_controls_enforce_catalogue_scope_generation_and_strict_arguments)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it ; \
	cargo nextest run -E 'binary(it)&test(=swarm_workdir::task_migration_catalogue_upgrade_retains_all_seats_and_shell_state)' --test-threads=1 --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture ; \
	cargo clippy --locked -p bboxy450-harness-wake-up -p bboxy450-term-mux -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --all-targets -- -D warnings

.PHONY: test-codex-rendering
test-codex-rendering: build test-harness-proxy
	@python3 -I -B scripts/e2e/shared_codex.py '$(TARGET_DIR)/debug/$(APP)' --render-check

.PHONY: test-codex-streaming
test-codex-streaming: build test-harness-proxy
	@python3 -I -B scripts/e2e/shared_codex.py '$(TARGET_DIR)/debug/$(APP)' --render-check --stream-check

.PHONY: test-native-strip
test-native-strip: install-unsigned
	@python3 -I -B scripts/e2e/native_strip.py --binary '$(UNSIGNED_INSTALL_DIR)/Singularity.app/Contents/MacOS/$(APP)' --night

.PHONY: test-terminal-replies
test-terminal-replies:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-harness-host --target-dir '$(TARGET_DIR)' --test terminal_replies; \
	cargo nextest run -E 'binary(it)&test(/^(ring)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it; \
	cargo nextest run -E 'binary(it)&test(/^(formal_contracts)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it project_contracts_and_broken_controls; \
	cargo clippy --locked -p bboxy450-harness-host -p bboxy450-term-mux -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --all-targets -- -D warnings

.PHONY: test-terminal-streaming
test-terminal-streaming:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) gpu::streaming_tests:: -- --nocapture; \
	cargo clippy --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --all-targets -- -D warnings

.PHONY: test-checkpoint-resize
test-checkpoint-resize:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-core --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-harness-host --target-dir '$(TARGET_DIR)' --test checkpoint_resize

.PHONY: test-input-latency test-input-backend test-input-ui test-input-layout profile-input-ui check-input test-terminal-replay check-terminal-replay
test-input-latency:
	@set -eu; . ./scripts/cache-env.sh; cargo nextest run -E 'binary(it)&test(/^(input_latency)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -- --nocapture

test-input-backend:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib logic::idle_command_tests; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib seat_socket::input_check_tests; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib seat_socket::gui_tests::busy_gui_poll_and_locked_cursor_keep_the_session_and_queued_events -- --exact
	$(MAKE) test-input-latency test-terminal-replay

test-input-ui:
	$(MAKE) test-cursors test-terminal-selection test-sidebar-resize test-chat-sections
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib chat_scroll::tests; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) sidebar_chat::tests
	$(MAKE) test-input-layout

test-input-layout:
	@set -eu; . ./scripts/cache-env.sh; cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) conversation_cache::tests -- --nocapture

check-input:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked --all-targets -p bboxy450-harness-wake-up -p bboxy450-ui -p bboxy450-term-mux -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' -- -D warnings

profile-input-ui:
	@set -eu; . ./scripts/cache-env.sh; BBOXY_INPUT_PROFILE=1 cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) lazy_projection_tests::input_frame_cpu_profile -- --exact --nocapture

.PHONY: profile-render-input
.PHONY: test-gui-idle test-gui-cpu profile-gui-idle
test-gui-cpu:
	@set -eu; . ./scripts/cache-env.sh; cargo nextest run -p bboxy450-term -p bboxy450-ui -E 'test(/idle|frame|redraw/)'
	@$(MAKE) test-formal-contracts

test-gui-idle:
	@set -eu; . ./scripts/cache-env.sh; cargo nextest run --locked -p $(APP_PACKAGE) --test it -E 'binary(it)&test(/^idle_cpu::/)' --run-ignored all --test-threads 1 --target-dir '$(TARGET_DIR)'

GUI_IDLE_PROFILE_ARGS ?=
profile-gui-idle: build
	@python3 -I -B crates/bboxy450-term/tests/idle_cpu.py '$(abspath $(TARGET_DIR))/debug/$(APP)' --mode native --waiting --profile $(GUI_IDLE_PROFILE_ARGS)

profile-render-input: profile-input-ui
	@set -eu; . ./scripts/cache-env.sh; BBOXY_RENDER_PROFILE=1 cargo test --locked -p bboxy450-render --target-dir '$(TARGET_DIR)' --lib repeated_text_frame_cpu_profile -- --nocapture

.PHONY: fmt-power test-power check-power profile-power
fmt-power:
	@rustfmt --edition 2024 --config skip_children=true crates/bbt-mux/src/messaging/tree.rs crates/bbt-mux/src/messaging/ledger.rs crates/bbt-mux/src/messaging/ledger/power_tests.rs crates/bbt-mux/src/store/sqlite.rs crates/bbt-mux/src/store/sqlite/power_tests.rs

test-power:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib power_tests -- --nocapture; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib identity::; \
	cargo nextest run -E 'binary(it)&test(/^(messaging|messaging_flow)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it

check-power:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked --all-targets -p bboxy450-term-mux -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' -- -D warnings

profile-power:
	@set -eu; . ./scripts/cache-env.sh; cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib cpu_profile -- --ignored --nocapture --test-threads=1

.PHONY: test-render-input check-render-input
test-render-input:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-render --target-dir '$(TARGET_DIR)' --lib; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' --lib text_selection; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) conversation_cache; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) gpu_cpu_preparation

.PHONY: fmt-render-input
fmt-render-input:
	@rustfmt --edition 2024 --config skip_children=true crates/bbt-render/src/chrome/text_cache.rs crates/bbt-render/src/chrome/mod.rs crates/bboxy450-term/src/gpu.rs crates/bboxy450-term/tests/formal_contracts/models.rs

check-render-input:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked --all-targets -p bboxy450-render -p bboxy450-ui -p bboxy450-term-mux -p $(APP_PACKAGE) -p bboxy450-book --target-dir '$(TARGET_DIR)' -- -D warnings

test-terminal-replay:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(checkpoint_scheduling)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -- --nocapture; \
	R5G_SEATS=4 cargo nextest run -E 'binary(it)&test(=recovery::checkpoint_bounded_recovery)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -- --nocapture; \
	cargo nextest run -E 'binary(it)&test(=ctl::ctl_screen_input_and_wait_drive_a_seat)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --nocapture

check-terminal-replay:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked --all-targets -p bboxy450-term-mux -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-landing-phases
test-landing-phases:
	@python3 -I scripts/test-landing-recovery.py CiPhaseTests

.PHONY: preview-launcher
preview-launcher:
	@node crates/bboxybook/capture-launch-params.mjs '$(TARGET_DIR)/launch-preview'

test-spawn: test-spawn-unit
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)' legacy_spawn_without_arguments_and_environment_round_trips; \
	cargo nextest run -E 'binary(it)&test(/^(swarm_workdir)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it spawn_parameters_ctl_flow -- --ignored --nocapture

parity-launcher:
	@set -eu; . ./scripts/cache-env.sh; \
	export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))'; \
	cargo build --locked -p bboxy450-book --target-dir '$(TARGET_DIR)'; \
	launcher_cases=$$('$(TARGET_DIR)/debug/bboxy450-book' manifest | python3 -c 'import json,sys; cases=json.load(sys.stdin); selected=["{component}/{slug}-{density}-{theme}.png".format(**row) for row in cases if (row.get("fixture") or {}).get("layer")=="launchers"]; assert selected; print(json.dumps(selected))'); \
	sh scripts/parity.sh --cases "$$launcher_cases"

.PHONY: fmt-spawn test-spawn-dependents
fmt-spawn:
	@set -eu; . ./scripts/cache-env.sh; { git diff HEAD --name-only --diff-filter=AM -- '*.rs'; git ls-files --others --exclude-standard -- '*.rs'; } | sort -u | while IFS= read -r source; do rustfmt --edition 2024 --config skip_children=true "$$source"; done

test-spawn-dependents:
	@set -eu; . ./scripts/cache-env.sh; cargo test --locked -p bboxy450-mermaid -p bboxy450-ui-core -p bboxy450-term-proto -p bboxy450-ui -p bboxy450-term-mux -p bboxy450-term -p bboxy450-book --target-dir '$(TARGET_DIR)'

.PHONY: test-spawn-e2e
test-spawn-e2e:
	@set -eu; . ./scripts/cache-env.sh; cargo nextest run -E 'binary(it)&test(/^(swarm_workdir)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it spawn_parameters_ctl_flow -- --ignored --nocapture

.PHONY: test-spawn-wire
.PHONY: test-swarm-metadata check-swarm-metadata format-swarm-metadata
test-swarm-metadata:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib window_journal; \
	cargo nextest run -E 'binary(it)&test(/^(swarm_metadata|storage_bus_index)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it ; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP); \
	cargo nextest run -E 'binary(it)&test(=swarm_workdir::oracle_mcp_splits_focuses_and_reattaches_without_restarting_harnesses)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

check-swarm-metadata:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-term-proto -p bboxy450-term-mux -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --all-targets -- -D warnings

format-swarm-metadata:
	@rustfmt --edition 2024 --config skip_children=true crates/bbt-proto/src/registry.rs crates/bbt-proto/src/gui/swarm.rs crates/bbt-proto/src/gui/mod.rs crates/bbt-mux/src/registry.rs crates/bbt-mux/src/window_journal.rs crates/bbt-mux/src/logic.rs crates/bbt-mux/src/seat_socket.rs crates/bbt-mux/tests/swarm_metadata.rs crates/bboxy450-term/src/live.rs crates/bboxy450-term/src/cockpit.rs crates/bboxy450-term/tests/swarm_workdir.rs

test-spawn-wire:
	@set -eu; . ./scripts/cache-env.sh; cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) launch_parameters_wire -- --nocapture

.PHONY: test-navigation check-navigation
.PHONY: test-new-swarm format-new-swarm
.PHONY: test-swarm-switch check-swarm-switch
.PHONY: test-sidebar-accordions check-sidebar-accordions
.PHONY: test-settings-role-picker-ui test-settings-role-picker check-settings-role-picker
.PHONY: test-settings-night test-settings-plugins

test-settings-plugins:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib hook_budget; \
	cargo nextest run -E 'binary(it)&test(=plugin_host::slow_hooks_warn_then_skip_with_one_account_control_alert)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it ; \
	cargo test --locked -p bboxy450-term-plugin-fixture --test variants --target-dir '$(TARGET_DIR)' concurrent_installs_to_one_destination_keep_complete_fixture_bytes -- --exact; \
	cargo run --locked -p bboxy450-term-plugin-fixture --example g3 --target-dir '$(TARGET_DIR)' -- '$(abspath $(TARGET_DIR))/g3-plugins'
	@$(MAKE) compile PROFILE=debug
	@BBOXY_G3_FIXTURE='$(abspath $(TARGET_DIR))/g3-plugins' python3 -I -B scripts/e2e/settings_night.py --binary '$(TARGET_DIR)/debug/$(APP)' --out '$(TARGET_DIR)/night-settings-plugins' --only G3
	@$(MAKE) test-settings-plugins-native

.PHONY: test-settings-plugins-native
test-settings-plugins-native:
	@'$(abspath $(TARGET_DIR))/debug/$(APP)' e2e night --group settings --only G3 --scripts scripts/e2e > '$(TARGET_DIR)/g3-night.jsonl'
	@python3 -I -c 'import json,sys; rows=[json.loads(s) for s in open(sys.argv[1]) if s.startswith("{")]; rows=[r for r in rows if r.get("kind")=="e2e" and r.get("function")=="G3"]; assert len(rows)==1 and rows[0]["verdict"]=="pass" and rows[0]["coverage"]=="full",rows; print("G3 native night: full pass")' '$(TARGET_DIR)/g3-night.jsonl'

.PHONY: test-notification-copy
notification-status:
	@'$(NOTIFICATION_BIN)' ctl debug notifications native

.PHONY: notification-status test-attention-notifications check-attention-notifications
test-attention-observer:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)' --test gui_wire_golden; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)' --test notification_episode; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib attention_observer; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib seat_socket::attention_tests

.PHONY: test-attention-observer
test-attention-notifications:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-desktop-notifications -p bboxy450-desktop-notifications-macos --lib --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-harness-wake-up --test adapters --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(adapters|attention_policy)::/)' --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-mux --lib attention_observer --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p $(APP_PACKAGE) --lib notifications::tests --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p $(APP_PACKAGE) --lib attention::tests --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p $(APP_PACKAGE) --lib ctl::debug::tests --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p $(APP_PACKAGE) --lib cockpit::desktop::attention::tests --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p $(APP_PACKAGE) --bin $(APP) notification_ --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(=ctl::native_notification_diagnostic_does_not_need_a_running_frontend)' --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)'

check-attention-notifications:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-desktop-notifications -p bboxy450-desktop-notifications-macos -p bboxy450-harness-wake-up -p bboxy450-term-proto -p bboxy450-term-mux -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

test-notification-copy:
	@$(MAKE) compile PROFILE=debug
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-desktop-notifications-macos --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings; \
	python3 -I -B scripts/e2e/notification_copy_night.py --binary '$(TARGET_DIR)/debug/$(APP)' --target-dir '$(TARGET_DIR)' --out '$(TARGET_DIR)/night-notification-copy'

test-settings-night:
	@$(MAKE) compile PROFILE=debug
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)' --test ui_notification_foreground; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib ctl::tests::every_verb_maps_to_exactly_one_window_action -- --exact; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) notification_foreground_tests; \
	python3 -I -B scripts/e2e/settings_night.py --binary '$(TARGET_DIR)/debug/$(APP)' --out '$(TARGET_DIR)/night-settings-acceptance/verdicts'

.PHONY: test-task-pages test-task-pages-gui test-task-pages-history check-task-pages
test-task-pages:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib work_items; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib read_pages; \
	cargo nextest run -E 'binary(it)&test(/^(knowledge)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it native_read_byte_pages; \
	cargo nextest run -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it mcp_read_byte_pages; \
	cargo nextest run -E 'binary(it)&test(=mcp::mcp_task_accept_requires_matching_zero_verification_and_declared_criteria_only)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it ; \
	cargo nextest run -E 'binary(it)&test(/^(messaging_ui)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it; \
	cargo nextest run -E 'binary(it)&test(/^(formal_contracts)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it
	@$(MAKE) test-task-pages-gui
	@$(MAKE) test-task-pages-history

test-task-pages-gui:
	@set -eu; . ./scripts/cache-env.sh; cargo nextest run -E 'binary(it)&test(=messaging_flow::task_list_large_board_renders_through_the_real_gui_socket)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

test-task-pages-history:
	@set -eu; . ./scripts/cache-env.sh; cargo nextest run -E 'binary(it)&test(=mcp::mcp_history_byte_pages_reconstruct_two_mib)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -- --ignored

check-task-pages:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-term-mux -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

test-settings-role-picker-ui:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' --test settings_roles; \
	cargo clippy --locked -p bboxy450-ui --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

test-settings-role-picker: test-settings-role-picker-ui
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(=swarm_workdir::settings_harness_default_role_survives_complete_clicks_and_model_publication)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

check-settings-role-picker:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-ui -p bboxy450-doc -p bboxy450-book -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-settings-roles check-settings-roles test-settings-roles-e2e
.PHONY: test-settings-role-runtime
test-settings-role-runtime:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib role_catalog; \
	cargo nextest run -E 'binary(it)&test(/^(mcp|knowledge_provider)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it

test-settings-roles:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib role_catalog; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' --test settings --test settings_roles --test settings_destinations --test provider_settings --test cursor; \
	cargo nextest run -E 'not binary(it)|test(/^(settings)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP) --test it

check-settings-roles:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-term-proto -p bboxy450-term-mux -p bboxy450-ui -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

test-settings-roles-e2e:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(=provider_gui::gui_spawn_roles_follow_the_catalog_and_default_shells_to_worker)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture; \
	BBOXY_SETTINGS_EVIDENCE='$(abspath $(TARGET_DIR))/settings-roles' cargo nextest run -E 'binary(it)&test(=swarm_workdir::settings_roles_and_harness_policies_persist_and_reach_native_launches)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

test-sidebar-accordions:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib window_journal; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP); \
	BBOXY_ACCORDION_EVIDENCE='$(abspath $(TARGET_DIR))/sidebar-accordions' cargo nextest run -E 'binary(it)&test(=swarm_workdir::sidebar_accordions_toggle_without_focus_changes_and_survive_ui_restart)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

check-sidebar-accordions:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-term-proto -p bboxy450-term-mux -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

test-swarm-switch:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' --test swarms --test seat_rows; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP); \
	BBOXY_SWITCH_EVIDENCE='$(abspath $(TARGET_DIR))/swarm-switch' cargo nextest run -E 'binary(it)&test(=swarm_workdir::swarm_switches_wait_for_membership_and_dim_real_inactive_seats)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

check-swarm-switch:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-ui -p bboxy450-book -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-sidebar-resize check-sidebar-resize
test-sidebar-resize:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui-core --target-dir '$(TARGET_DIR)' --lib input::sidebar; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' --test composer sidebar; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP) sidebar; \
	BBOXY_SIDEBAR_EVIDENCE='$(abspath $(TARGET_DIR))/sidebar-resize' cargo nextest run -E 'binary(it)&test(=swarm_workdir::sidebar_drag_reflows_and_persists_without_restarting_harnesses)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored

check-sidebar-resize:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-ui-core -p bboxy450-ui -p bboxy450-term-proto -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-cross-focus format-cross-focus check-cross-focus
format-cross-focus: fmt-spawn

test-cross-focus:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui-core --target-dir '$(TARGET_DIR)' --test input; \
	cargo nextest run -E 'not binary(it)|test(/^(documents)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP) --test it; \
	BBOXY_FOCUS_EVIDENCE='$(abspath $(TARGET_DIR))/cross-focus' cargo nextest run -E 'binary(it)&test(=headless::test_account_ui_clock_freezes_pixels_steps_focus_and_resumes_live_time)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored
	@node --check lab/web/showcase.js

check-cross-focus:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-ui-core -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

test-new-swarm:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) new_swarm_workdir; \
	cargo nextest run -E 'binary(it)&test(/^(swarm_workdir)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it new_swarm_cwd -- --ignored

format-new-swarm:
	@rustfmt --edition 2024 --config skip_children=true crates/bboxy450-term/src/main.rs crates/bboxy450-term/src/navigation.rs crates/bboxy450-term/src/scene.rs crates/bboxy450-term/src/swarm_folder.rs crates/bboxy450-term/tests/swarm_workdir.rs

.PHONY: test-seat-mute test-chat-mute-notices
test-chat-mute-notices:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib -E 'test(mute_notice_rows_show_action_live_and_after_reopen_without_rewriting_envelopes)'; \
	BBOXY_SWARM_EVIDENCE='$(abspath $(TARGET_DIR))/chat-mute-notices' cargo nextest run --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it --run-ignored only -E '(binary(it)&test(/^(swarm_workdir)::/))&(test(seat_mute_buttons_and_shortcut_keep_operator_control_and_survive_ui_restart))'

test-seat-mute:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' --test seat_rows; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP); \
	cargo nextest run -E 'binary(it)&test(/^(messaging)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it mute; \
	BBOXY_SWARM_EVIDENCE='$(abspath $(TARGET_DIR))/seat-mute' cargo nextest run -E 'binary(it)&test(=swarm_workdir::seat_mute_buttons_and_shortcut_keep_operator_control_and_survive_ui_restart)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

.PHONY: test-close-shortcut
.PHONY: test-workspace-roots
test-workspace-roots:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(workspace_roots|knowledge|knowledge_provider)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it ; \
	cargo clippy --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --all-targets -- -D warnings

test-close-shortcut:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP); \
	cargo nextest run -E 'binary(it)&test(=swarm_workdir::command_w_closes_only_the_focused_seat_and_undo_keeps_the_same_process)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

test-navigation:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin bboxy450-singularity; \
	cargo nextest run -E 'binary(it)&test(/^(swarm_workdir)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

check-navigation:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-ui -p bboxy450-term-proto -p bboxy450-term-mux -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-oracle-control test-oracle-ui check-oracle-control format-oracle-control
test-oracle-control:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-proto -p bboxy450-term-mux --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it mcp_oracle -- --include-ignored --nocapture; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP); \
	$(MAKE) test-oracle-ui

test-oracle-ui:
	@set -eu; . ./scripts/cache-env.sh; cargo nextest run -E 'binary(it)&test(/^(swarm_workdir)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it oracle_mcp -- --ignored --nocapture

check-oracle-control:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-ui -p bboxy450-term-proto -p bboxy450-term-mux -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

format-oracle-control:
	@set -eu; . ./scripts/cache-env.sh; rustfmt --edition 2024 --config skip_children=true crates/bbt-mux/src/logic.rs crates/bbt-mux/src/mcp/seats.rs crates/bbt-mux/src/mcp/bridge.rs crates/bbt-mux/src/window_journal.rs crates/bbt-proto/src/registry.rs crates/bboxy450-term/src/model.rs crates/bboxy450-term/src/cockpit.rs crates/bboxy450-term/src/live.rs crates/bbt-mux/tests/mcp.rs crates/bboxy450-term/tests/swarm_workdir.rs

.PHONY: test-large-gui-frame format-large-gui-frame
test-large-gui-frame:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib gui_reply_budget_accepts_large_frames -- --nocapture; \
	cargo nextest run -E 'binary(it)&test(/^(swarm_workdir)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it large_terminal_snapshot -- --ignored --nocapture

format-large-gui-frame:
	@rustfmt --edition 2024 --config skip_children=true crates/bbt-proto/src/gui/mod.rs crates/bbt-mux/src/seat_socket.rs crates/bboxy450-term/src/cockpit.rs crates/bboxy450-term/src/ctl.rs crates/bboxy450-term/tests/swarm_workdir.rs

.PHONY: test-desktop
test-desktop:
	@set -eu; . ./scripts/cache-env.sh; \
	sh scripts/layering.sh; \
	sh scripts/cross-os.sh; \
	cargo test --locked -p bboxy450-term-desktop-core -p bboxy450-term-desktop-macos -p bboxy450-term-desktop --target-dir '$(TARGET_DIR)'; \
	cargo clippy --locked -p bboxy450-term-desktop-core -p bboxy450-term-desktop-macos -p bboxy450-term-desktop --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings; \
	if [ "$$(uname -s)" = Darwin ]; then cargo run --locked -p bboxy450-term-desktop-macos --example native_probe --target-dir '$(TARGET_DIR)'; fi

.PHONY: test-desktop-app
test-desktop-app:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib cockpit::desktop; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) desktop_window; \
	cargo clippy --locked -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-desktop-lifecycle
test-desktop-lifecycle:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(=desktop::daemon_survives_ui_detach_and_reopens_the_same_running_harness)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

.PHONY: test-ui-overlays
test-ui-overlays:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' --test overlays_interaction; \
	cargo clippy --locked -p bboxy450-ui --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-app-overlays
test-app-overlays:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)' --test ui_layout_text; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP); \
	cargo nextest run -E 'binary(it)&test(=swarm_workdir::context_menu_rename_is_trapped_validated_and_persistent)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture; \
	cargo clippy --locked -p bboxy450-term-proto -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-seat-actions test-seat-actions-backend test-seat-actions-reconnect check-seat-actions check-seat-actions-backend test-task-contract
test-task-contract:
	@set -eu; . ./scripts/cache-env.sh; cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib plugins::check::tests::task_contract_properties_derive_from_the_current_native_tool_catalogue -- --exact

test-seat-actions-backend: test-task-contract
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-plugin --target-dir '$(TARGET_DIR)' --test data_source; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib task_role_tests; \
	cargo nextest run -E 'binary(it)&test(=provider_gui::seat_controls_fence_generations_scope_and_kill_only_the_target_child)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib seat_socket::gui_tests::seat_control_role_snapshot_precedes_receipt_without_events -- --ignored --exact --nocapture

test-seat-actions-reconnect:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) live::tests::disconnected_mutations_wait_for_explicit_retry_while_pane_controls_survive -- --exact; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) live::tests::mute_snapshot_preserves_its_receipt_and_the_next_operation -- --exact

test-seat-actions: test-seat-actions-backend test-seat-actions-reconnect
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) app_overlays; \
	cargo nextest run -E 'binary(it)&test(/^(swarm_workdir)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it seat_context_actions_ -- --ignored --nocapture

check-seat-actions:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-plugin -p bboxy450-term-proto -p bboxy450-term-mux -p $(APP_PACKAGE) -p bboxy450-book --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

check-seat-actions-backend:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-plugin -p bboxy450-term-proto -p bboxy450-term-mux --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-workspace-boundary check-workspace-boundary format-workspace-boundary
test-workspace-boundary:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib mcp::journal; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib knowledge::seat_reads; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib knowledge::responsiveness_tests; \
	cargo nextest run -E 'binary(it)&test(/^(mcp|knowledge|knowledge_provider)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it ; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP); \
	cargo nextest run -E 'binary(it)&test(/^(knowledge_e2e|documents|ctl_records|messaging_flow)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it ; \
	cargo nextest run -E 'binary(it)&test(=swarm_workdir::oracle_mcp_splits_focuses_and_reattaches_without_restarting_harnesses)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

check-workspace-boundary:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-term-proto -p bboxy450-term-mux -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --all-targets -- -D warnings

format-workspace-boundary:
	@rustfmt --edition 2024 --config skip_children=true crates/bbt-proto/src/gui/swarm.rs crates/bbt-proto/src/gui/mod.rs crates/bbt-proto/src/gui/record.rs crates/bbt-proto/src/gui/task.rs crates/bbt-proto/tests/gui_wire_golden.rs crates/bbt-mux/src/mcp/journal.rs crates/bbt-mux/src/knowledge/seat_reads.rs crates/bbt-mux/src/knowledge/responsiveness_tests.rs crates/bbt-mux/src/logic.rs crates/bbt-mux/src/seat_socket.rs crates/bbt-mux/tests/mcp.rs crates/bboxy450-term/src/cockpit.rs crates/bboxy450-term/src/ctl.rs crates/bboxy450-term/src/documents.rs crates/bboxy450-term/src/knowledge.rs crates/bboxy450-term/src/live.rs crates/bboxy450-term/tests/knowledge_e2e.rs crates/bboxy450-term/tests/messaging_flow.rs crates/bboxy450-term/tests/swarm_workdir.rs

.PHONY: test-workspace-routing
# Private cwd roots, stale completions/replays, provider responsiveness and scoped wakes.
test-workspace-routing:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib workspace_; \
	cargo nextest run -E 'binary(it)&test(/^(workspace_roots|knowledge|knowledge_provider|mcp|messaging_suppression|recovery|logic|provenance)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it ; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib knowledge_responsiveness_tests; \
	cargo clippy --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --all-targets -- -D warnings

.PHONY: test-scoped-workspace-frontend
# Pure frontend checks do not require a running app or provider.
test-scoped-workspace-frontend:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP); \
	cargo nextest run -E 'binary(it)&test(/^(documents|messaging_ui|knowledge_e2e)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it ; \
	cargo clippy --locked -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: check-scoped-workspace-frontend
check-scoped-workspace-frontend:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-scoped-workspaces test-overlay-captures
test-scoped-workspaces: test-scoped-workspace-frontend
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(=swarm_workdir::native_documents_capture_swarm_roots_and_drop_a_held_reply_after_cwd_change)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

test-overlay-captures:
	@set -eu; . ./scripts/cache-env.sh; \
	for theme in light dark; do \
	 BBOXY_UI_OVERLAY_THEME="$$theme" BBOXY_UI_OVERLAY_EVIDENCE='$(abspath $(TARGET_DIR))/overlay-evidence/'"$$theme" cargo nextest run -E 'binary(it)&test(=swarm_workdir::context_menu_rename_is_trapped_validated_and_persistent)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture; \
	done

.PHONY: test-ctl-workspaces
test-ctl-workspaces:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib ctl::workspace; \
	cargo nextest run -E 'binary(it)&test(/^(ctl)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it; \
	cargo clippy --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --all-targets -- -D warnings

.PHONY: verify-workspace-ready update-workspace-ready-models format-workspace-ready
format-workspace-ready:
	@rustfmt --edition 2024 crates/bbt-mux/src/index.rs crates/bbt-mux/src/knowledge/responsiveness_tests.rs crates/bbt-mux/src/models/workspace_ready.rs

update-workspace-ready-models: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_UPDATE_MODELS=1 cargo test --locked -p bboxy450-term-mux --features model --target-dir '$(TARGET_DIR)' --lib models::workspace_ready::tests::workspace_ready_model_and_broken_control -- --exact --nocapture

verify-workspace-ready: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_WORKSPACE_READY_MODELS='$(abspath $(TARGET_DIR))/workspace-ready/models' cargo test --locked -p bboxy450-term-mux --features model --target-dir '$(TARGET_DIR)' --lib workspace_ready -- --nocapture; \
	cargo test --locked -p bboxy450-term-mux --features model --target-dir '$(TARGET_DIR)' --lib logic::knowledge_responsiveness_tests::workspace_held_scan_keeps_input_chat_and_other_root_live_and_excludes_writes -- --exact --nocapture; \
	cargo clippy --locked -p bboxy450-term-mux --features model --target-dir '$(TARGET_DIR)' --lib --tests -- -D warnings; \
	sh scripts/qos.sh utility python3 -B -c 'import pathlib,sys; sys.path.insert(0,"scripts"); import formal; target=pathlib.Path(sys.argv[1]).resolve(); root=target/"models"; java,jar,pins=formal.tools(target); rows=[line.split("\t") for line in (root/"manifest.tsv").read_text().splitlines()]; assert {r[0]:r[1] for r in rows} == {"WorkspaceReady":"pass","BrokenWorkspaceReady":"liveness"}; [formal.check_model(root,row,set(),java,jar,pins,target) for row in rows]' '$(abspath $(TARGET_DIR))/workspace-ready'

.PHONY: verify-workspace-ready-restart
verify-workspace-ready-restart: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(=test_account::logic_restart_keeps_the_test_root_device_pty_and_operator_spawn_authority)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

.PHONY: test-terminal-font check-terminal-font format-terminal-font
format-terminal-font: fmt-spawn

test-terminal-font:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-desktop-core --target-dir '$(TARGET_DIR)' terminal_font; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib terminal_font; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) terminal_font; \
	BBOXY_FONT_EVIDENCE='$(abspath $(TARGET_DIR))/terminal-font' cargo nextest run -E 'binary(it)&test(/^(swarm_workdir)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it terminal_font_ -- --ignored --nocapture; \
	if [ "$$(uname -s)" = Darwin ]; then cargo run --locked -p bboxy450-term-desktop-macos --example native_probe --target-dir '$(TARGET_DIR)'; fi

check-terminal-font:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-term-proto -p bboxy450-ui -p bboxy450-term-desktop-core -p bboxy450-term-desktop-macos -p bboxy450-term-desktop -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-image-paste test-image-paste-wire test-image-paste-desktop test-image-paste-ui test-image-paste-app test-image-paste-e2e check-image-paste check-image-paste-wire
test-image-paste: test-image-paste-wire test-image-paste-desktop test-image-paste-ui test-image-paste-app test-image-paste-e2e

test-image-paste-wire:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)' --test ui_image_paste --test gui_wire_golden

check-image-paste-wire:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-term-proto --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

test-image-paste-desktop:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-desktop-core --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-desktop-macos --target-dir '$(TARGET_DIR)' clipboard_

test-image-paste-ui:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' --test composer image_markers

test-image-paste-app:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib composer_images; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib ctl::ui::tests::image_paste; \
	cargo nextest run -E 'binary(it)&test(/^(messaging_ui)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it image_attachment; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) image_paste

test-image-paste-e2e:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(=swarm_workdir::image_paste_ctl_owns_atomic_marker_and_recipient_png_survives_ui_and_logic_restart)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

check-image-paste:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-term-proto -p bboxy450-term-mux -p bboxy450-term-desktop-core -p bboxy450-term-desktop-macos -p bboxy450-term-desktop -p bboxy450-ui -p bboxy450-doc -p bboxy450-book -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-color-emoji check-color-emoji
test-color-emoji:
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_EMOJI_EVIDENCE='$(abspath $(TARGET_DIR))/emoji-evidence' cargo test --locked -p bboxy450-render --target-dir '$(TARGET_DIR)'

check-color-emoji:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-render --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-color-emoji-swarm check-color-emoji-all
test-color-emoji-swarm:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(swarm_metadata)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it; \
	BBOXY_UI_OVERLAY_EVIDENCE='$(abspath $(TARGET_DIR))/emoji-evidence/app' cargo nextest run -E 'binary(it)&test(=swarm_workdir::context_menu_rename_is_trapped_validated_and_persistent)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

check-color-emoji-all:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-render -p bboxy450-ui-core -p bboxy450-ui -p bboxy450-term-mux -p bboxy450-term -p bboxy450-book --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings
.PHONY: test-terminal-selection test-terminal-paste check-terminal-selection
test-terminal-paste:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) paste_shortcut; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) terminal_font_and_selection_native_menu; \
	cargo nextest run -E 'binary(it)&test(=swarm_workdir::terminal_selection_copies_actual_displayed_unicode_lines_without_operator_clipboard)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

test-terminal-selection:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-desktop-core --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-desktop-macos --target-dir '$(TARGET_DIR)' clipboard_; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib terminal_selection; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib keyboard_adapter_uses_neutral_core_and_live_modes; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib every_verb_maps_to_exactly_one_window_action; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) selection; \
	cargo nextest run -E 'binary(it)&test(/^(swarm_workdir)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it terminal_selection_ -- --ignored --nocapture

check-terminal-selection:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-term-proto -p bboxy450-term-desktop-core -p bboxy450-term-desktop-macos -p bboxy450-term-desktop -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-harness-vocabulary
test-harness-vocabulary:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-harness-host --target-dir '$(TARGET_DIR)' --test vocabulary

.PHONY: build-gitkb-plugin check-gitkb-plugin install-gitkb-plugin-local bench-gitkb-index
bench-gitkb-index:
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_GITKB_BIN='$(GITKB_BIN)' cargo test --locked --release -p $(GITKB_CRATE) --target-dir '$(TARGET_DIR)' --bin $(GITKB_CRATE) index::tests::catalog_map_workload -- --ignored --exact --nocapture

build-gitkb-plugin:
	@set -eu; case '$(PROFILE)' in debug) flag='' ;; release) flag='--release' ;; *) echo 'PROFILE must be debug or release' >&2; exit 2 ;; esac; \
	test -n '$(GITKB_BIN)' || { echo 'GITKB_BIN is required: git-kb is not on PATH' >&2; exit 2; }; \
	. ./scripts/cache-env.sh; \
	BBOXY_GITKB_BIN='$(GITKB_BIN)' cargo build --locked -p $(GITKB_CRATE) --bin $(GITKB_CRATE) --target-dir '$(TARGET_DIR)' $$flag; \
	mkdir -p '$(dir $(GITKB_PLUGIN))'; \
	cp '$(TARGET_DIR)/$(PROFILE)/$(GITKB_CRATE)' '$(GITKB_PLUGIN).tmp'; chmod 0755 '$(GITKB_PLUGIN).tmp'; \
	mv -f '$(GITKB_PLUGIN).tmp' '$(GITKB_PLUGIN)'; \
	{ shasum -a 256 '$(GITKB_PLUGIN)' 2>/dev/null || sha256sum '$(GITKB_PLUGIN)'; }

# The same provider as one WASM file, run by the plugin runtime (plugins/wasm, "Contract plugins").
.PHONY: build-gitkb-wasm
build-gitkb-wasm:
	@set -eu; test -n '$(GITKB_BIN)' || echo 'git-kb is not on PATH: the plugin pins no backend and refuses initialize' >&2; \
	. ./scripts/cache-env.sh; \
	BBOXY_GITKB_BIN='$(GITKB_BIN)' cargo build --locked --release -p $(GITKB_CRATE) --bin $(GITKB_CRATE) --target wasm32-wasip1 --target-dir '$(TARGET_DIR)'; \
	mkdir -p '$(dir $(GITKB_PLUGIN))'; \
	cp '$(TARGET_DIR)/wasm32-wasip1/release/$(GITKB_CRATE).wasm' '$(GITKB_PLUGIN).wasm.tmp'; chmod 0755 '$(GITKB_PLUGIN).wasm.tmp'; \
	mv -f '$(GITKB_PLUGIN).wasm.tmp' '$(GITKB_PLUGIN).wasm'; \
	{ shasum -a 256 '$(GITKB_PLUGIN).wasm' 2>/dev/null || sha256sum '$(GITKB_PLUGIN).wasm'; }

# The WASM build runs: the runtime hosts it as compiled machine code and it answers its shape
# with the data_source contract. With git-kb installed the plugin doctor also serves it.
.PHONY: check-gitkb-wasm
check-gitkb-wasm: build-gitkb-wasm
	@set -eu; . ./scripts/cache-env.sh; \
	cargo build --locked -p bboxy450-term-wasm --target-dir '$(TARGET_DIR)'; \
	runtime='$(abspath $(TARGET_DIR))/debug/bboxy450-term-wasm'; wasm='$(abspath $(GITKB_PLUGIN)).wasm'; \
	native='$(abspath $(TARGET_DIR))/plugins/native'; \
	"$$runtime" compile "$$wasm" "$$native" >/dev/null; \
	"$$runtime" run --native "$$native" "$$wasm" --shape </dev/null \
	  | python3 -I -c 'import json,sys; s=json.load(sys.stdin); c=[x["contract"] for x in s["systems"]]; assert c==["data_source"], c; print("check-gitkb-wasm: shape", c)'; \
	if [ -n '$(GITKB_BIN)' ]; then \
	  wrapper='$(abspath $(TARGET_DIR))/plugins/wasm-run/$(GITKB_CRATE)'; mkdir -p "$$(dirname "$$wrapper")"; \
	  printf '#!/bin/sh\nexec "%s" run --native "%s" "%s" "$$@"\n' "$$runtime" "$$native" "$$wasm" > "$$wrapper"; chmod 0755 "$$wrapper"; \
	  $(MAKE) plugin-doctor PLUGIN="$$wrapper" DOCTOR_ARGS='--package plugins/gitkb --child git-kb'; \
	else echo 'check-gitkb-wasm: git-kb is not installed; the plugin doctor was not run' >&2; fi

check-gitkb-plugin: build-gitkb-plugin
	@set -eu; . ./scripts/cache-env.sh; \
	gitkb_profile=''; if [ '$(PROFILE)' = release ]; then gitkb_profile=--release; fi; \
	BBOXY_GITKB_BIN='$(GITKB_BIN)' cargo test --locked $$gitkb_profile -p $(GITKB_CRATE) --target-dir '$(TARGET_DIR)' --bin $(GITKB_CRATE); \
	BBOXY_GITKB_BIN='$(GITKB_BIN)' cargo build --locked $$gitkb_profile -p $(GITKB_CRATE) --example install-gitkb-plugin --target-dir '$(TARGET_DIR)'; \
	BBOXY_GITKB_BIN='$(GITKB_BIN)' BBOXY_GITKB_PLUGIN='$(GITKB_CHECK_PLUGIN)' \
	BBOXY_GITKB_INSTALLER='$(abspath $(TARGET_DIR))/$(PROFILE)/examples/install-gitkb-plugin' \
	BBOXY_GITKB_EVIDENCE='$(abspath $(TARGET_DIR))/gitkb-plugin-check.json' \
	BBOXY_GITKB_TRACE_TARGET='$(abspath $(TARGET_DIR))/gitkb-traced' \
	cargo test --locked $$gitkb_profile -p $(GITKB_CRATE) --target-dir '$(TARGET_DIR)' --test conformance -- --ignored --exact conformance --nocapture
	@$(MAKE) plugin-doctor PLUGIN='$(GITKB_PLUGIN)' DOCTOR_ARGS='--package plugins/gitkb --child git-kb'

.PHONY: probe-gitkb-harmony
probe-gitkb-harmony: build-gitkb-plugin
	@test -n '$(PLUGIN_WORKSPACE)' || { echo 'PLUGIN_WORKSPACE is required (explicit local project)' >&2; exit 2; }
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_GITKB_PLUGIN='$(abspath $(GITKB_PLUGIN))' PLUGIN_WORKSPACE='$(PLUGIN_WORKSPACE)' \
	BBOXY_GITKB_EVIDENCE='$(abspath $(TARGET_DIR))/gitkb-harmony-readonly.json' \
	cargo test --locked -p $(GITKB_CRATE) --target-dir '$(TARGET_DIR)' --test harmony_probe -- --ignored --exact harmony_probe --nocapture

install-gitkb-plugin-local: check-gitkb-plugin
	@$(MAKE) install-gitkb-plugin-prepared

.PHONY: install-gitkb-plugin-prepared
install-gitkb-plugin-prepared:
	@test -n '$(PLUGIN_WORKSPACE)' || { echo 'PLUGIN_WORKSPACE is required (explicit local project)' >&2; exit 2; }
	@test -x '$(GITKB_PLUGIN)' || { echo 'Run make build-gitkb-plugin first' >&2; exit 2; }
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_GITKB_BIN='$(GITKB_BIN)' cargo run --locked --release -p $(GITKB_CRATE) --example install-gitkb-plugin --target-dir '$(TARGET_DIR)' -- '$(abspath $(GITKB_PLUGIN))' --workspace '$(PLUGIN_WORKSPACE)'

.PHONY: test-harmony-host
test-harmony-host:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-plugin --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(plugin_registry|knowledge_provider|harmony_host)::/)' --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)'

.PHONY: test-harmony-host-integration test-harmony-host-gitkb
test-harmony-host-integration:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(harmony_host|plugin_registry|knowledge_provider|knowledge_views)::/)' --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)'

.PHONY: test-harmony-host-ui
test-harmony-host-ui:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p $(APP_PACKAGE) --lib --target-dir '$(TARGET_DIR)' settings::registry; \
	cargo test --locked -p $(APP_PACKAGE) --lib --target-dir '$(TARGET_DIR)' ctl::; \
	cargo test --locked -p $(APP_PACKAGE) --bin $(APP) --target-dir '$(TARGET_DIR)' live::tests

test-harmony-host-gitkb: build-gitkb-plugin
	@set -eu; . ./scripts/cache-env.sh; \
	harmony_target=$$(rustc -vV | sed -n 's/^host: //p' | tr '[:lower:]-' '[:upper:]_'); \
	env "CARGO_TARGET_$${harmony_target}_RUNNER=$(CURDIR)/scripts/run-private-gitkb-host.sh" \
	BBOXY_GITKB_ADAPTER='$(abspath $(GITKB_PLUGIN))' BBOXY_GITKB_BIN='$(GITKB_BIN)' \
	cargo nextest run -E 'binary(it)&test(=harmony_host::real_gitkb_host_lifecycle)' --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' -- --ignored --nocapture

.PHONY: test-task-reservation
test-task-reservation: PROFILE=debug
test-task-reservation: test-harmony-host-gitkb
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' -E 'test(mcp_task_reservation_)'; \
	cargo nextest run --locked -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)' -E 'test(original_operation_lookup_is_fresh_read_only_root_scoped_and_restart_safe)'

.PHONY: build-recovery-test test-recovery-built test-recovery-disk test-lean-ignored
test-lean-ignored:
	@python3 -I scripts/test-landing.py ConsolidatedIntegrationTests IgnoredIntegrationTests QuarantineTests
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))' BBOXY_TEST_RUNNER=nextest sh scripts/quarantine-test.sh -E 'binary(it)&test(/^(swarm_workdir)::/)' --allow-ignored-only --locked -p $(APP_PACKAGE) --test it; \
	if BBOXY_TEST_RUNNER=nextest sh scripts/quarantine-test.sh --allow-ignored-only --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)' -E '(binary(it)&test(/^(swarm_workdir)::/))&(test(lean_missing_test_control))'; then exit 1; else code=$$?; test "$$code" -eq 4; fi; \
	if BBOXY_TEST_RUNNER=nextest sh scripts/quarantine-test.sh --allow-ignored-only --locked -p $(APP_PACKAGE) --test lean_missing_target_control --target-dir '$(TARGET_DIR)'; then exit 1; fi
	$(MAKE) test-rich-app-input TARGET_DIR='$(TARGET_DIR)'

test-recovery-disk:
	@set -eu; . ./scripts/cache-env.sh; \
	R5G_SEATS=4 cargo nextest run -E 'binary(it)&test(/^(recovery)::/)' --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' --no-capture; \
	R5G_SEATS=50 cargo nextest run --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' -E '(binary(it)&test(/^(recovery)::/))&(test(checkpoint_bounded_recovery))' --no-capture

build-recovery-test:
	@set -eu; . ./scripts/cache-env.sh; \
	test -z "$$(git status --porcelain)"; recovery_source=$$(git rev-parse HEAD); \
	mkdir -p '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-mux --test it --no-run --message-format=json --target-dir '$(TARGET_DIR)' >'$(TARGET_DIR)/recovery-build.jsonl'; \
	recovery_binary=$$(python3 -c 'import json,sys; print(next(r["executable"] for line in sys.stdin if (r := json.loads(line)).get("reason") == "compiler-artifact" and r["target"]["name"] == "it" and r.get("executable")))' <'$(TARGET_DIR)/recovery-build.jsonl'); \
	cp "$$recovery_binary" '$(TARGET_DIR)/recovery-test'; \
	test "$$recovery_source" = "$$(git rev-parse HEAD)"; test -z "$$(git status --porcelain)"; \
	printf '%s\n' "$$recovery_source" >'$(TARGET_DIR)/recovery-test.source'; \
	shasum -a 256 '$(TARGET_DIR)/recovery-test' >'$(TARGET_DIR)/recovery-test.sha256'

test-recovery-built:
	@set -eu; test -z "$$(git status --porcelain)"; \
	test "$$(cat '$(TARGET_DIR)/recovery-test.source')" = "$$(git rev-parse HEAD)"; \
	shasum -a 256 -c '$(TARGET_DIR)/recovery-test.sha256'; \
	'$(abspath $(TARGET_DIR))/recovery-test' --exact recovery::checkpoint_bounded_recovery --nocapture

.PHONY: test-formal test-yarn-model test-formal-contracts format-formal-contracts check-formal-evidence prune-formal-evidence
.PHONY: test-yarn-concurrency
test-yarn-concurrency: tools init-submodules
	@set -eu; . ./scripts/cache-env.sh; python3 -I crates/bbt-yarn/tests/concurrency/run.py '$(TARGET_DIR)'

prune-formal-evidence:
	@KEEP='$(or $(KEEP),10)' DRY_RUN='$(DRY_RUN)' python3 -I -B scripts/formal.py --prune-evidence

check-formal-evidence:
	@python3 -I -B scripts/formal.py --target '$(TARGET_ABS)/formal' --verify-evidence

test-yarn-model:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-tlc --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-yarn --features model --target-dir '$(TARGET_DIR)'; \
	cargo check --locked -p bboxy450-yarn --no-default-features --target-dir '$(TARGET_DIR)'; \
	cargo check --locked -p bboxy450-yarn --no-default-features --features model --target-dir '$(TARGET_DIR)'; \
	cargo clippy --locked -p bboxy450-tlc -p bboxy450-yarn -p bboxy450-yarn-macros --features bboxy450-yarn/model --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

test-wake-circuit-breaker: tools init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -p bboxy450-term-mux --lib -E 'test(circuit_)' --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(messaging_flow|messaging_suppression|attention_policy)::/)' --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)'

.PHONY: test-wake-circuit-breaker

.PHONY: build-remote
build-remote:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo build --locked -p bboxy450-term-remote --target-dir '$(TARGET_DIR)'

# What a Linux machine needs to host seats, for both CPUs, into
# $(TARGET_DIR)/remote/Linux-<cpu>/; bundle-files copies it into the app.
build-remote-linux: init-submodules
	@sh scripts/build-remote-linux.sh '$(TARGET_DIR)/remote'

# One real turn on a real machine: VIA is a carrier ("ssh -T host",
# "fly ssh console -q -a APP -C"), PROFILE the agent signed in there.
test-remote-machine: build-remote
	@BBOXY450_REMOTE_PAYLOADS='$(abspath $(TARGET_DIR))/remote' python3 -I scripts/test-remote-machine.py \
	  '$(abspath $(TARGET_DIR))/debug/bboxy450-term-remote' $(if $(FLY),--fly '$(FLY)',--via '$(VIA)') --profile '$(PROFILE)'

.PHONY: build-remote-linux test-remote-machine

# Remote supervisor link with the real bboxy450-harness ACP server (scripted
# provider: no network, no tokens, no operator). Builds the harness with `acp`.
test-remote-live: tools init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	cargo build --locked -p bboxy450-harness --features acp --bin bboxy450-harness --target-dir '$(TARGET_DIR)'; \
	BBOXY450_REMOTE_LIVE_HARNESS='$(abspath $(TARGET_DIR))/debug/bboxy450-harness' \
	BBOXY450_REMOTE_LIVE_SSE='$(abspath crates/bboxy450-harness/tests/fixtures/sse/text.sse)' \
	cargo nextest run --locked -p bboxy450-term-remote --target-dir '$(TARGET_DIR)'

.PHONY: test-remote-live

test-formal-contracts:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(formal_contracts)::/)' --locked -p bboxy450-term --test it --target-dir '$(TARGET_DIR)'; \
	cargo clippy --locked -p bboxy450-term --test it --target-dir '$(TARGET_DIR)' -- -D warnings
	@$(MAKE) test-qos TARGET_DIR='$(TARGET_DIR)'

format-formal-contracts:
	@set -eu; . ./scripts/cache-env.sh; rustfmt --edition 2024 crates/bboxy450-term/tests/formal_contracts.rs crates/bboxy450-term/tests/formal_contracts/models.rs crates/bboxy450-term/tests/formal_contracts/witnesses.rs

FORMAL_REUSE ?= 0
.PHONY: test-formal-infrastructure
test-formal-infrastructure:
	@python3 -I scripts/test-formal.py

test-formal:
	@python3 -I scripts/formal-stage.py initialization -- $(MAKE) init-submodules TARGET_DIR='$(TARGET_DIR)'
	@python3 -I scripts/formal-stage.py export -- $(MAKE) test-yarn-model TARGET_DIR='$(TARGET_DIR)'
	@python3 -I scripts/formal-stage.py protocol-contracts -- $(MAKE) check-protocol-contracts TARGET_DIR='$(TARGET_DIR)'
	@python3 -I scripts/formal-stage.py harness-check -- sh scripts/qos.sh utility python3 -I scripts/test-harness-submodule.py
	@python3 -I scripts/formal-stage.py self-tests -- $(MAKE) test-formal-infrastructure TARGET_DIR='$(TARGET_DIR)'
	@set -eu; . ./scripts/cache-env.sh; \
	python3 -I scripts/formal-stage.py tlc-verify -- cargo run --locked -p bboxy450-tlc --example verify --target-dir '$(TARGET_DIR)' -- '$(TARGET_ABS)/formal/models'; \
	python3 -I scripts/formal-stage.py yarn-verify -- cargo run --locked -p bboxy450-yarn --features model --example verify --target-dir '$(TARGET_DIR)' -- '$(TARGET_ABS)/formal/models'; \
	python3 -I scripts/formal-stage.py den-verify -- cargo run --locked -p bboxy450-den --example den_corpus --target-dir '$(TARGET_DIR)' -- '$(TARGET_ABS)/formal/models'; \
	BBOXY_FORMAL_OUTPUT='$(TARGET_ABS)/formal/models' python3 -I scripts/formal-stage.py contracts -- cargo nextest run -E 'binary(it)&test(/^(formal_contracts)::/)' --locked -p bboxy450-term --test it --target-dir '$(TARGET_DIR)'; \
	FORMAL_OUT='$(TARGET_ABS)/formal/harness' python3 -I scripts/formal-stage.py harness-native -- cargo test --locked -p bboxy450-harness --test formal_models --test formal_nonvacuity --test reactor_projection --target-dir '$(TARGET_DIR)'; \
	python3 -I scripts/formal-stage.py harness-export -- python3 -I scripts/harness-submodule.py --models '$(TARGET_ABS)/formal/harness' --target '$(TARGET_ABS)/formal/models'; \
	python3 -I scripts/formal-stage.py lean -- $(MAKE) test-lean TARGET_DIR='$(TARGET_DIR)'; \
	python3 -I scripts/formal-stage.py java-parity -- sh scripts/qos.sh utility python3 -I -B scripts/formal.py --target '$(TARGET_ABS)/formal' $(if $(filter 1,$(FORMAL_REUSE)),--reuse,)

# Run just the two first-answer models through the same exporter and reference checker.
.PHONY: test-question-answer-formal
test-question-answer-formal:
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_QUESTION_ANSWER_MODELS='$(abspath $(TARGET_DIR))/question-answer/models' cargo nextest run --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)' -E 'test(=formal_contracts::selected_question_answer_models)'; \
	sh scripts/qos.sh utility python3 -B -c 'import pathlib,sys; sys.path.insert(0,"scripts"); import formal; target=pathlib.Path(sys.argv[1]); root=target/"models"; java,jar,pins=formal.tools(pathlib.Path(sys.argv[2])); rows=[line.split("\t") for line in (root/"manifest.tsv").read_text().splitlines()]; assert {r[0]:r[1] for r in rows} == {"QuestionAnswer":"pass","BrokenQuestionAnswer":"safety"}; [formal.check_model(root,row,set(),java,jar,pins,target) for row in rows]' '$(abspath $(TARGET_DIR))/question-answer' '$(FORMAL_DIR)'

.PHONY: test-event-wait-formal
test-event-wait-formal:
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_EVENT_WAIT_MODELS='$(abspath $(TARGET_DIR))/event-wait/models' cargo nextest run --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)' -E 'test(=formal_contracts::selected_event_wait_models)'; \
	sh scripts/qos.sh utility python3 -B -c 'import pathlib,sys; sys.path.insert(0,"scripts"); import formal; target=pathlib.Path(sys.argv[1]); root=target/"models"; java,jar,pins=formal.tools(pathlib.Path(sys.argv[2])); rows=[line.split("\t") for line in (root/"manifest.tsv").read_text().splitlines()]; assert {r[0]:r[1] for r in rows} == {"PythonNativeContext":"pass","BrokenPythonNativeContext":"safety"}; [formal.check_model(root,row,set(),java,jar,pins,target) for row in rows]' '$(abspath $(TARGET_DIR))/event-wait' '$(FORMAL_DIR)'

# Unbounded proofs: Den `theorem`s and Yarn `#[invariant(.., theorem)]`s exported
# to Lean 4 and checked by the pinned kernel (trimmed toolchain in a shared
# machine cache; no operator, no global install). Every set has its own module
# namespace; the `controls` sets must be refused.
.PHONY: test-lean
test-lean:
	@python3 -I scripts/test-lean-evidence.py
	@set -eu; . ./scripts/cache-env.sh; out='$(TARGET_ABS)/lean'; rm -rf "$$out"; \
	den() { cargo run --locked -q -p bboxy450-den --target-dir '$(TARGET_DIR)' -- lean "$$@"; }; \
	den --out "$$out/specs" .bboxy/specs; \
	den --out "$$out/fixtures" crates/bboxy450-den/tests/sound; \
	den --expect-fail --out "$$out/controls" crates/bboxy450-den/tests/unproved; \
	cargo run --locked -q -p bboxy450-yarn --features model --example yarn_lean --target-dir '$(TARGET_DIR)' -- "$$out/yarn" "$$out/yarn-controls"; \
	for set in specs fixtures controls yarn yarn-controls; do python3 -I scripts/lean.py --check "$$out/$$set"; done

.PHONY: test-anneal
ANNEAL ?= cargo-anneal
ANNEAL_EXTERNAL_CONTAINMENT ?= 0
test-anneal:
	@python3 -I scripts/test-anneal.py --anneal '$(ANNEAL)' --out '$(TARGET_ABS)/anneal' \
	  $(if $(filter 1,$(ANNEAL_EXTERNAL_CONTAINMENT)),--external-containment)

.PHONY: test-yarn-kani
test-yarn-kani:
	@python3 -I scripts/test-yarn-kani-controls.py
	@python3 -I scripts/test-yarn-kani.py --target '$(abspath $(TARGET_DIR))'

.PHONY: format-yarn-model

.PHONY: check-protocol-contracts test-protocol-contracts
check-protocol-contracts:
	@set -eu; . ./scripts/cache-env.sh; mkdir -p '$(TARGET_DIR)'; \
	cargo run --locked -p bboxy450-yarn --features model --example protocol_contracts --target-dir '$(TARGET_DIR)' > '$(TARGET_DIR)/protocol-contracts.json'; \
	python3 -I scripts/check-protocol-contracts.py --current '$(TARGET_DIR)/protocol-contracts.json' --golden verification/golden/latest-result.json; \
	python3 -I scripts/test-protocol-contracts.py

test-protocol-contracts:
	@python3 -I scripts/test-protocol-contracts.py

format-yarn-model:
	@set -eu; . ./scripts/cache-env.sh; rustfmt --edition 2024 crates/bbt-yarn/src/model.rs crates/bbt-yarn/examples/verify.rs crates/bboxy450-tlc/tests/model_checker.rs crates/bboxy450-tlc/src/lib.rs crates/bboxy450-tlc/examples/verify.rs crates/bbt-yarn/tests/model_projection.rs crates/bbt-yarn-macros/src/lib.rs crates/bbt-yarn/src/lib.rs

.PHONY: prepare-tlc test-tlc-standalone publish-tlc-github
prepare-tlc:
	@python3 -I scripts/prepare-tlc.py --target '$(abspath $(TARGET_DIR))'

test-tlc-standalone:
	@set -eu; mirror=$$(cat '$(TARGET_DIR)/tlc-public.path'); $(MAKE) -C "$$mirror" test; \
	git -C "$$mirror" rev-parse HEAD > '$(TARGET_DIR)/tlc-standalone.passed'

publish-tlc-github:
	@set -eu; test "$$(gh api user --jq .login)" = bboxy450; test -z "$$(git status --porcelain)"; \
	grep -E "^ci-local: result $$(git rev-parse HEAD) (normal|extended) 0$$" '$(CI_LOG)' >/dev/null; \
	mirror=$$(cat '$(TARGET_DIR)/tlc-public.path'); version='$(APP_VERSION)'; \
	test "$$(cat '$(TARGET_DIR)/tlc-standalone.passed')" = "$$(git -C "$$mirror" rev-parse HEAD)"; \
	git -C "$$mirror" verify-commit HEAD; test -z "$$(git -C "$$mirror" status --porcelain)"; \
	python3 -c 'import json,subprocess,sys; d=json.load(open(sys.argv[1]+"/SOURCE.json")); assert d["revision"]==subprocess.check_output(["git","rev-parse","HEAD"],text=True).strip()' "$$mirror"; \
	file='$(abspath $(TARGET_DIR))/package/bboxy450-tlc-'"$$version"'.crate'; \
	gpg --verify "$$file.asc" "$$file"; \
	if git -C "$$mirror" rev-parse -q --verify "refs/tags/v$$version" >/dev/null; then git -C "$$mirror" verify-tag "v$$version"; else git -C "$$mirror" tag -s "v$$version" -m "bboxy450-tlc $$version"; fi; \
	gh repo create bboxy450/bboxy450-tlc --public --description 'Experimental pure Rust model checker, checked side by side with TLA+/TLC' --source "$$mirror" --remote origin --push; \
	git -C "$$mirror" push origin --follow-tags; \
	gh release create "v$$version" --repo bboxy450/bboxy450-tlc "$$file" "$$file.asc" --title "bboxy450-tlc $$version" --notes 'Experimental finite expression/action subset. Native and upstream Java TLC run side by side; complete TLC compatibility is not claimed. Signed source provenance is recorded in SOURCE.json.'

.PHONY: publish-crates publish-tlc-crate
publish-crates:
	@set -eu; test "$$(gh api user --jq .login)" = bboxy450; test -z "$$(git status --porcelain)"; \
	grep -Fx "ci-local: result $$(git rev-parse HEAD) normal 0" '$(CI_LOG)' >/dev/null; \
	. ./scripts/cache-env.sh; \
	python3 -I scripts/crates-publisher.py --receipt '$(CRATES_PUBLISHER_RECEIPT)' --target '$(abspath $(TARGET_DIR))' --workspace

publish-tlc-crate:
	@set -eu; test "$$(gh api user --jq .login)" = bboxy450; test -z "$$(git status --porcelain)"; \
	grep -E "^ci-local: result $$(git rev-parse HEAD) (normal|extended) 0$$" '$(CI_LOG)' >/dev/null; \
	mirror=$$(cat '$(TARGET_DIR)/tlc-public.path'); version='$(APP_VERSION)'; \
	test "$$(cat '$(TARGET_DIR)/tlc-standalone.passed')" = "$$(git -C "$$mirror" rev-parse HEAD)"; \
	file='$(abspath $(TARGET_DIR))/package/bboxy450-tlc-'"$$version"'.crate'; gpg --verify "$$file.asc" "$$file"; \
	if git -C "$$mirror" rev-parse -q --verify "refs/tags/v$$version" >/dev/null; then git -C "$$mirror" verify-tag "v$$version"; else git -C "$$mirror" tag -s "v$$version" -m "bboxy450-tlc $$version"; fi; \
	. ./scripts/cache-env.sh; \
	python3 -I scripts/crates-publisher.py --receipt '$(CRATES_PUBLISHER_RECEIPT)' --target '$(abspath $(TARGET_DIR))' --package bboxy450-tlc; \
	gpg --verify "$$file.asc" "$$file"

.PHONY: test-text-selection check-text-selection
test-text-selection:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' --lib text_selection; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib terminal_selection; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) selection

check-text-selection:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-ui -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-text-selection-e2e
test-text-selection-e2e:
	@set -eu; . ./scripts/cache-env.sh; cargo nextest run -E 'binary(it)&test(/^(swarm_workdir)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it selection_ -- --ignored --nocapture

.PHONY: test-sidebar-panels check-sidebar-panels
test-sidebar-panels:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui-core --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' --test sidebar_tasks --test swarms; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib window_journal; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) conversation_cache

check-sidebar-panels:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-ui-core -p bboxy450-ui -p bboxy450-term-proto -p bboxy450-term-mux -p bboxy450-book -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-sidebar-panels-e2e
test-sidebar-panels-e2e:
	@set -eu; . ./scripts/cache-env.sh; BBOXY_CHAT_SECTIONS_EVIDENCE='$(abspath $(TARGET_DIR))/sidebar-panels' cargo nextest run -E 'binary(it)&test(/^(chat_sections)::/)' --test-threads=1 --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

.PHONY: test-sidebar-panels-regressions
test-sidebar-panels-regressions:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui -p bboxy450-term-proto -p bboxy450-doc -p bboxy450-book --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'not binary(it)|test(/^(ctl)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP) --test it

.PHONY: test-cache-env
test-cache-env:
	@python3 -I scripts/test-resource-ledger.py CacheEnvTests

.PHONY: fmt-task-sidebar test-task-sidebar check-task-sidebar
fmt-task-sidebar:
	@rustfmt --edition 2024 --config skip_children=true crates/bbt-mux/src/mcp/work_items.rs crates/bbt-mux/src/mcp/work_items_inventory_tests.rs crates/bbt-ui/src/modules/accordion.rs crates/bbt-ui/src/modules/sidebar.rs crates/bbt-ui/src/modules/composer/conversation.rs crates/bboxy450-term/src/scene.rs crates/bboxy450-term/src/sidebar.rs crates/bboxy450-term/src/conversation_cache.rs crates/bbt-ui/tests/sidebar_tasks.rs crates/bboxy450-term/tests/chat_sections.rs crates/bboxy450-term/tests/formal_contracts/models.rs crates/bboxy450-harness-wake-up/src/hook.rs

test-task-sidebar:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib task_inventory; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' --lib accordion_reveal; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) conversation_cache; \
	cargo test --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' --test sidebar_tasks; \
	cargo test --locked -p bboxy450-harness-wake-up --target-dir '$(TARGET_DIR)' --lib large_hook_fields

check-task-sidebar:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked --all-targets -p bboxy450-term-proto -p bboxy450-harness-wake-up -p bboxy450-ui -p bboxy450-term-mux -p $(APP_PACKAGE) -p bboxy450-book --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-live-feed
test-live-feed:
	@set -eu; . ./scripts/cache-env.sh; mkdir -p '$(TARGET_DIR)'; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP) live::tests::live_feed_one_swarm_channels_and_one_delivery_wake_without_polling -- --exact --nocapture >'$(TARGET_DIR)/live-feed.log' 2>&1 || { code=$$?; cat '$(TARGET_DIR)/live-feed.log'; exit $$code; }; \
	cat '$(TARGET_DIR)/live-feed.log'; \
	grep -F 'test result: ok. 1 passed; 0 failed;' '$(TARGET_DIR)/live-feed.log' >/dev/null

.PHONY: test-jsonl-recovery
test-jsonl-recovery:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib -E 'test(provenance::projection)'; \
	cargo nextest run -E 'binary(it)&test(=formal_contracts::models::provenance_models::jsonl_repair_yields_and_publishes)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it

.PHONY: test-capture-storage-pressure test-capture-storage-model test-retained-seat-recovery test-watcher-burst test-watcher-claims test-watcher-models profile-watcher-burst profile-rebase-watcher
test-capture-storage-pressure:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -p bboxy450-harness-host --target-dir '$(TARGET_DIR)' --lib -E 'test(ring::writer::tests::) | test(ring::journal::)'

test-capture-storage-model:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(formal_contracts)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it models::capture_storage_model::

test-retained-seat-recovery:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib -E 'test(logic::seat_recovery::tests::)'; \
	cargo nextest run --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it --run-ignored only -E '(binary(it)&test(/^(provider_gui)::/))&(test(operator_spawn_replays_across_connections_logic_and_supervisor_restart_without_relaunch))'

test-watcher-claims:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -E '(binary(it)&test(/^(provenance)::/))&(test(live_detection_claim_hook_rename_delete_and_restart_preserve_evidence))'

test-watcher-models:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(formal_contracts)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it models::watcher_model::

test-watcher-burst:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib -E 'test(provenance::detector) | test(knowledge_watch_ignores_) | test(index::watch::tests) | test(incremental_scan_) | test(deferred_scan_) | test(deferred_publication_)'; \
	cargo nextest run --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -E '(binary(it)&test(/^(provenance)::/))&(test(twenty_commit_rebase_keeps_control_requests_responsive))'

profile-watcher-burst:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib provenance::detector::tests::twenty_commit_checkout_burst_coalesces_without_losing_reported_hints -- --exact --nocapture

profile-rebase-watcher:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(=provenance::twenty_commit_rebase_keeps_control_requests_responsive)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -- --nocapture

.PHONY: test-research-lineage
test-research-lineage:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(research_lineage)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it; \
	cargo nextest run --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -E '(binary(it)&test(/^(mcp)::/))&(test(mcp_knowledge266_class_rows_use_actual_signers_and_cannot_relabel_protected_types))'

.PHONY: test-task-import-observer check-task-import-observer
test-task-import-observer: test-task-migration
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib import_staging_is_excluded -- --nocapture; \
	cargo nextest run -E 'binary(it)&test(/^(provenance)::/)' --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -- --nocapture

check-task-import-observer:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-term-mux -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

# #71 cut 2: no network, private transport argv and Settings witnesses.
.PHONY: test-remote-launch
test-remote-launch:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-ui-core --target-dir '$(TARGET_DIR)' --lib transport::; \
	cargo test --locked -p bboxy450-term-proto --target-dir '$(TARGET_DIR)' --lib seat_state::placement_tests; \
	cargo nextest run -E 'binary(it)&test(/^(remote_launch)::/)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib spawn_params::; \
	cargo test --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP); \
	cargo clippy --locked -p bboxy450-ui-core -p bboxy450-ui -p bboxy450-term-proto -p bboxy450-term-mux -p bboxy450-render -p bboxy450-doc -p bboxy450-book -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-history-admission
test-history-admission:
	@set -eu; . scripts/cache-env.sh; \
	cargo test --locked --target-dir '$(TARGET_DIR)' -p $(APP_PACKAGE) --lib allocated_core_viewport; \
	cargo nextest run --locked --target-dir '$(TARGET_DIR)' -p $(APP_PACKAGE) --test scrollback; \
	cargo build --locked --target-dir '$(TARGET_DIR)' -p $(APP_PACKAGE); \
	BBT='$(abspath $(TARGET_DIR))/debug/$(APP)' sh scripts/e2e-night.sh scrollback >'$(TARGET_DIR)/history-night.jsonl'; \
	python3 -I -c 'import json,sys; rows=[json.loads(s) for s in open(sys.argv[1]) if s.startswith("{")]; s4=[r for r in rows if r.get("function")=="S4" and r.get("kind")=="e2e"]; assert len(s4)==1 and s4[0]["verdict"]=="pass" and s4[0]["coverage"]=="full",s4; print(s4[0])' '$(TARGET_DIR)/history-night.jsonl'

.PHONY: test-history-gap
test-history-gap:
	@set -eu; . scripts/cache-env.sh; \
	cargo test --locked --target-dir '$(TARGET_DIR)' -p bboxy450-term-mux --lib torn_ring_suffix_projects_one_gap_at_the_boundary_row; \
	cargo build --locked --target-dir '$(TARGET_DIR)' -p $(APP_PACKAGE); \
	'$(abspath $(TARGET_DIR))/debug/$(APP)' e2e night --group scrollback --only S2 --scripts scripts/e2e > '$(TARGET_DIR)/s2-night.jsonl'; \
	python3 -I -c 'import json,sys; r=[json.loads(s) for s in open(sys.argv[1]) if s.startswith("{")]; r=[v for v in r if v.get("function")=="S2" and v.get("kind")=="e2e"]; assert len(r)==1 and r[0]["verdict"]=="pass" and r[0]["coverage"]=="full",r; print(r[0])' '$(TARGET_DIR)/s2-night.jsonl'

.PHONY: build-perf-p1 test-perf-p1
build-perf-p1:
	@set -eu; . scripts/cache-env.sh; \
	CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true cargo build --release --locked --target-dir '$(TARGET_DIR)' -p $(APP_PACKAGE); \
	mkdir -p '$(TARGET_DIR)/debug'; \
	cp '$(TARGET_DIR)/release/$(APP)' '$(TARGET_DIR)/debug/bboxy450-perf-p1'; \
	cp '$(TARGET_DIR)/release/$(APP)' '$(TARGET_DIR)/release/bboxy450-perf-p1'

test-perf-p1: build-perf-p1
	@set -eu; \
	'$(abspath $(TARGET_DIR))/release/$(APP)' e2e night --group performance --only P1 --scripts scripts/e2e > '$(TARGET_DIR)/p1-night.jsonl'; \
	python3 -I -c 'import json,sys; rows=[json.loads(s) for s in open(sys.argv[1]) if s.startswith("{")]; r=[r for r in rows if r.get("function")=="P1" and r.get("kind")=="e2e"]; assert len(r)==1 and r[0]["verdict"]=="pass" and r[0]["coverage"]=="full",r; print(r[0])' '$(TARGET_DIR)/p1-night.jsonl'

.PHONY: build-perf-acceptance test-perf-p2
build-perf-acceptance: build-perf-p1
	@set -eu; . scripts/cache-env.sh; \
	CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true cargo test --release --locked --target-dir '$(TARGET_DIR)' -p bboxy450-term-mux --test it --no-run --message-format=json > '$(TARGET_DIR)/perf-gates-build.jsonl'; \
	python3 -I -c 'import json,sys,shutil; from pathlib import Path; rows=[json.loads(s) for s in open(sys.argv[1]) if s.startswith("{")]; paths=[r["executable"] for r in rows if r.get("reason")=="compiler-artifact" and r.get("target",{}).get("name")=="it" and r.get("executable")]; assert len(paths)==1,paths; p=Path(sys.argv[2]); shutil.copy2(paths[0],p); p.chmod(0o700)' '$(TARGET_DIR)/perf-gates-build.jsonl' '$(TARGET_DIR)/debug/bboxy450-perf-gates'; \
	cp '$(TARGET_DIR)/debug/bboxy450-perf-gates' '$(TARGET_DIR)/release/bboxy450-perf-gates'

test-perf-p2: build-perf-acceptance
	@set -eu; . scripts/cache-env.sh; \
	cargo build --locked --target-dir '$(TARGET_DIR)' -p $(APP_PACKAGE); \
	'$(abspath $(TARGET_DIR))/debug/$(APP)' e2e night --group performance --only P2 --scripts scripts/e2e > '$(TARGET_DIR)/p2-night.jsonl'; \
	python3 -I -c 'import json,sys; rows=[json.loads(s) for s in open(sys.argv[1]) if s.startswith("{")]; r=[r for r in rows if r.get("function")=="P2" and r.get("kind")=="e2e"]; assert len(r)==1 and r[0]["verdict"]=="pass" and r[0]["coverage"]=="full",r; print(r[0])' '$(TARGET_DIR)/p2-night.jsonl'

.PHONY: test-ingestion-report profile-ingestion
test-ingestion-report:
	@python3 -I -B scripts/test-ingestion-report.py
	@set -eu; . scripts/cache-env.sh; \
	cargo test --locked --target-dir '$(TARGET_DIR)' -p $(APP_PACKAGE) --bin $(APP) probe_capture_waits_for_the_read_endpoint_and_freezes_once; \
	cargo test --locked --target-dir '$(TARGET_DIR)' -p $(APP_PACKAGE) --bin $(APP) observer_preserves_independent_capture_admission

profile-ingestion: build-perf-p1
	@set -eu; \
	run=$$(mktemp -d '$(abspath $(TARGET_DIR))/ingestion.XXXXXX'); \
	echo "ingestion artifacts: $$run"; result=0; \
	git rev-parse HEAD > "$$run/source.head"; git diff HEAD --binary > "$$run/source.patch"; \
	shasum -a 256 '$(abspath $(TARGET_DIR))/release/$(APP)' > "$$run/binary.sha256"; \
	BBOXY_TEST_CUSTODY=memory '$(abspath $(TARGET_DIR))/release/$(APP)' --stall-test --stall-headless --stall-real --stall-frame-gate --stall-seats "$${INGEST_SEATS:-967}" --stall-watched 50 --stall-seconds 10 --stall-idle 10 --stall-run-dir "$$run/run" --stall-report "$$run/report.json" > "$$run/stdout.log" 2> "$$run/stderr.log" || result=$$?; \
	python3 -I -B scripts/analyze-ingestion.py "$$run/report.json" --seats "$${INGEST_SEATS:-967}" > "$$run/ingestion.json" || result=$$?; \
	cat "$$run/ingestion.json"; exit "$$result"

.PHONY: test-seat-ingestion check-seat-ingestion
test-seat-ingestion:
	@set -eu; . scripts/cache-env.sh; \
	cargo test --locked --target-dir '$(TARGET_DIR)' -p bboxy450-harness-host --lib client::tests; \
	cargo test --locked --target-dir '$(TARGET_DIR)' -p bboxy450-harness-host --lib transport::tests; \
	cargo test --locked --target-dir '$(TARGET_DIR)' -p bboxy450-term-mux --lib logic::ring_batch_tests; \
	$(MAKE) --no-print-directory test-watched-replay-priority; \
	cargo nextest run -E 'binary(it)&test(/^(capture_fairness)::/)' --locked --target-dir '$(TARGET_DIR)' -p bboxy450-term-mux --test it

.PHONY: test-watched-replay-priority
test-watched-replay-priority:
	@set -eu; . scripts/cache-env.sh; \
	cargo test --locked --target-dir '$(TARGET_DIR)' -p bboxy450-term-mux --lib logic::pending_tests; \
	cargo nextest run -E 'binary(it)&test(=logic::watched_replay_tail_finishes_within_a_fixed_page_budget)' --locked --target-dir '$(TARGET_DIR)' -p bboxy450-term-mux --test it

check-seat-ingestion:
	@set -eu; . scripts/cache-env.sh; \
	cargo clippy --locked --target-dir '$(TARGET_DIR)' -p bboxy450-harness-host -p bboxy450-term-mux -p $(APP_PACKAGE) --all-targets -- -D warnings

.PHONY: format-seat-ingestion
format-seat-ingestion:
	@rustfmt --edition 2024 --config skip_children=true crates/bbt-supervisor/src/client.rs crates/bbt-supervisor/src/client/wire.rs crates/bbt-supervisor/src/client/tests.rs crates/bbt-supervisor/src/supervisor.rs crates/bbt-supervisor/src/transport.rs crates/bbt-mux/src/provider/fake.rs crates/bbt-mux/src/provider/shared.rs crates/bbt-mux/src/logic.rs crates/bbt-mux/src/logic/ingestion.rs crates/bbt-mux/src/logic/history.rs crates/bbt-mux/src/logic/ring_batch_tests.rs crates/bbt-mux/tests/logic.rs crates/bbt-mux/tests/common/capture_priority.rs crates/bboxy450-term/src/stall/load.rs crates/bboxy450-term/tests/formal_contracts/models.rs

.PHONY: test-toolkit check-toolkit stories-toolkit test-toolkit-rework test-toolkit-models list-toolkit-package format-toolkit
format-toolkit:
	@rustfmt --edition 2024 --config skip_children=true crates/bbt-doc/src/markdown/streaming.rs crates/bbt-doc/src/highlight.rs crates/bbt-doc/tests/streaming.rs crates/bbt-ui/src/modules/diff.rs crates/bbt-ui/src/modules/transcript.rs crates/bbt-ui/tests/toolkit.rs crates/bboxybook/tests/toolkit.rs crates/bboxy450-term/tests/formal_contracts/toolkit_models.rs

test-toolkit-rework:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked --no-fail-fast -p bboxy450-doc --test streaming -p bboxy450-ui --test toolkit --target-dir '$(TARGET_DIR)' -- --nocapture

test-toolkit-models:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(formal_contracts)::/)' --locked -p bboxy450-term --test it rework_witnesses --target-dir '$(TARGET_DIR)' -- --nocapture

list-toolkit-package:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo package --list --allow-dirty --locked -p bboxy450-ui --target-dir '$(TARGET_DIR)' > '$(TARGET_DIR)/toolkit-package-list.txt'; \
	if rg '^reports/' '$(TARGET_DIR)/toolkit-package-list.txt'; then exit 1; fi; \
	cat '$(TARGET_DIR)/toolkit-package-list.txt'

test-toolkit:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-doc -p bboxy450-ui --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-book --test toolkit --target-dir '$(TARGET_DIR)'

check-toolkit:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-doc -p bboxy450-ui -p bboxy450-book --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

stories-toolkit:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo run --locked -p bboxy450-book --target-dir '$(TARGET_DIR)' -- toolkit --out '$(TARGET_DIR)/bboxybook/toolkit'

# A review branch handoff uses the same exact-source evidence as main, without
# author landing or merging. The assigned branch is the only destination.
.PHONY: push-branch
push-branch:
	@set -eu; test "$$(gh api user --jq .login)" = '$(PUSH_IDENTITY)'; \
	test -z "$$(git status --porcelain)"; \
	push_branch=$$(git symbolic-ref --short HEAD); test "$$push_branch" != main; \
	git check-ref-format "refs/heads/$$push_branch"; \
	python3 -I scripts/verify-signatures.py origin/main..HEAD; \
	python3 -I -B scripts/formal.py --target '$(FORMAL_DIR)' --verify-evidence; \
	grep -E "^ci-local: result $$(git rev-parse HEAD) (normal|extended) 0$$" '$(CI_LOG)' >/dev/null; \
	GIT_TERMINAL_PROMPT=0 git push --set-upstream origin "HEAD:refs/heads/$$push_branch"

.PHONY: test-kb-reports check-kb-reports
.PHONY: test-kb-paths
test-kb-paths:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked --release -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)' document_type_prefix; \
	cargo nextest run -E 'binary(it)&test(/^(knowledge)::/)' --locked --release -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' document_type_prefix; \
	cargo check --locked --release -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --bin $(APP)

test-kb-reports:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-doc --test corpus --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' report_document_; \
	cargo nextest run -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' task_accept_requires_linked_report_; \
	cargo test --locked -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)' knowledge::effects::report_tests::publication_rechecks_assigned_task_and_linked_report -- --exact; \
	cargo test --locked -p $(APP_PACKAGE) --lib --target-dir '$(TARGET_DIR)' ctl::tests::task_verbs_parse_typed_evidence_and_require_their_own_flags -- --exact

check-kb-reports:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-plugin -p bboxy450-doc -p bboxy450-term-proto -p bboxy450-term-mux -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: format-kb-reports
format-kb-reports:
	rustfmt --edition 2024 --config skip_children=true crates/bbt-plugin/src/task_system.rs crates/bbt-plugin/tests/contract_dtos.rs crates/bbt-doc/src/reports.rs crates/bbt-doc/tests/corpus/reports.rs crates/bboxy450-term/src/ctl/task.rs crates/bboxy450-term/tests/formal_contracts/report_models.rs crates/bbt-doc/tests/corpus.rs crates/bbt-mux/src/index.rs crates/bbt-mux/src/knowledge/effects.rs crates/bbt-mux/src/mcp/knowledge.rs crates/bbt-mux/src/mcp/work_items.rs crates/bbt-mux/tests/mcp.rs crates/bbt-proto/src/messaging.rs crates/bboxy450-term/src/ctl.rs crates/bboxy450-term/src/knowledge.rs crates/bboxy450-term/tests/formal_contracts/models.rs
# The plugin doctor (crates/bbt-plugin-sdk/src/doctor): offline, no app.
# PLUGIN is an executable or a package directory; DOCTOR_ARGS passes
# --root/--scratch/--child/--models. Java TLC runs when `make test-formal`
# has fetched its pinned tools into FORMAL_DIR.
PLUGIN ?=
JSON ?=
DOCTOR_ARGS ?=
DOCTOR = $(TARGET_DIR)/$(PROFILE)/examples/bboxy450-term-plugin-doctor
DOCTOR_ENV = BBOXY450_JAVA='$(firstword $(wildcard $(FORMAL_DIR)/tools/java-*/Contents/Home/bin/java $(FORMAL_DIR)/tools/java-*/bin/java))' BBOXY450_TLC_JAR='$(wildcard $(FORMAL_DIR)/tools/tla2tools.jar)'
.PHONY: plugin-doctor plugin-doctor-test
plugin-doctor:
	@test -n '$(PLUGIN)' || { echo 'PLUGIN is required: a plugin executable or package directory' >&2; exit 2; }
	@set -eu; . ./scripts/cache-env.sh; \
	doctor_profile=''; if [ '$(PROFILE)' = release ]; then doctor_profile=--release; fi; \
	cargo build --locked $$doctor_profile --quiet -p bboxy450-term-plugin-sdk --example bboxy450-term-plugin-doctor --target-dir '$(TARGET_DIR)'; \
	$(DOCTOR_ENV) '$(DOCTOR)' '$(abspath $(PLUGIN))' $(if $(JSON),--json) $(DOCTOR_ARGS)

plugin-doctor-test:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-tlc --lib parse --target-dir '$(TARGET_DIR)'; \
	$(DOCTOR_ENV) cargo test --locked -p bboxy450-term-plugin-sdk --lib --examples --target-dir '$(TARGET_DIR)'; \
	cargo test --locked -p bboxy450-term-plugin-sdk --doc --target-dir '$(TARGET_DIR)'; \
	$(DOCTOR_ENV) cargo test --locked -p bboxy450-term-plugin-fixture --test doctor --target-dir '$(TARGET_DIR)'

.PHONY: test-plugin-fixtures check-plugin-fixtures
test-plugin-fixtures:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-plugin-fixture --all-targets --target-dir '$(TARGET_DIR)'

check-plugin-fixtures:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-term-plugin-fixture --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-harmony-pages
test-harmony-pages:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term-plugin-fixture --target-dir '$(TARGET_DIR)' --test harmony_pages -- --nocapture


.PHONY: init-submodules
init-submodules:
	@python3 -I scripts/harness-submodule.py

# Every completed tool call in this machine's harness session logs goes through
# the face parsers (spec CodexReply): no transport envelope rendered, no Python
# card without a status, blob-backed replies read back. Logs stay local; a
# machine without any skips with a line saying so.
SESSIONS_DIR ?= $(HOME)/.bboxy450-harness/sessions
.PHONY: test-real-sessions
test-real-sessions: init-submodules
	@set -eu; if ! ls '$(SESSIONS_DIR)'/*.jsonl >/dev/null 2>&1; then echo "test-real-sessions: no session logs in $(SESSIONS_DIR); skipped"; exit 0; fi; \
	. ./scripts/cache-env.sh; \
	BBOXY_SMOKE_SESSIONS='$(SESSIONS_DIR)' cargo nextest run --locked -p bboxy450-harness --features acp-agent,embedded --lib --target-dir '$(TARGET_DIR)' -E 'test(real_session_smoke)' --no-capture

# The harness is tested from this workspace's source, as it ships: its own
# manifest pins crates.io releases, and on 2026-11-18 a bbt-doc change that
# passed against bboxy450-doc 0.2.0 panicked every code card in the app.
# Nothing is tested against a published release.
# Both Dream suites use the producer's frozen read fixture after the term
# gate admits that exact ordinary worker. Run those process measurements in
# the producer's release test profile and CI timed group, after ordinary tests.
# Leave their parent unclamped so the existing per-test QoS policy can apply.
.PHONY: test-harness-source
test-harness-source: SHELL = $(if $(filter off,$(BBOXY_QOS)),/bin/sh,/bin/sh scripts/qos.sh default /bin/sh)
test-harness-source: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-harness --features acp-agent,acp,embedded,test-fixtures --lib --tests --target-dir '$(TARGET_DIR)' -E 'not test(dream::) & not (binary(=dream_c1) | binary(=dream_read))'; \
	target=$$(cd '$(TARGET_DIR)' && pwd -P); worker="$$target/dream-read-native-profile/worker"; \
	($(dream_worker_env); env -u CARGO_PROFILE_DEV_DEBUG_ASSERTIONS -u CARGO_PROFILE_TEST_DEBUG_ASSERTIONS \
	  $(MAKE) -C crates/bboxy450-harness prepare-dream-read-worker TARGET_DIR="$$target"); \
	env -u CARGO_PROFILE_DEV_DEBUG_ASSERTIONS -u CARGO_PROFILE_TEST_DEBUG_ASSERTIONS \
	  $(MAKE) admit-dream-c1-file TARGET_DIR="$$target" DREAM_C1_ADMIT_FILE="$$worker"; \
	DREAM_C1_RUNNER="$$worker" DREAM_READ_RUNNER="$$worker" \
	NEXTEST_PROFILE=gate NEXTEST_TEST_THREADS="$${NEXTEST_TEST_THREADS:-2}" \
	sh scripts/quarantine-test.sh --locked --release -p bboxy450-harness --features test-fixtures --test dream_c1 --test dream_read --target-dir '$(TARGET_DIR)' -E 'not test(dream::)' --no-tests=fail

.PHONY: test-harness-native format-harness-embed
test-harness-native: init-submodules
	@sh scripts/qos.sh utility python3 -I scripts/harness-submodule.py --check-resolution
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-harness-wake-up --test rich_socket --test harness_status --target-dir '$(TARGET_DIR)'; \
	cargo build --locked -p bboxy450-harness --features test-fixtures --target-dir '$(TARGET_DIR)'; \
	BBOXY_HARNESS_TEST_BIN='$(TARGET_ABS)/debug/bboxy450-harness' cargo nextest run -E 'binary(it)&test(/^(mcp)::/)' --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' mcp_harness_seat_ -- --ignored --nocapture; \
	cargo test --locked -p bboxy450-harness --test seat_process --target-dir '$(TARGET_DIR)' non_pty_spawn_does_not_keep_a_sibling_master_alive -- --exact; \
	$(MAKE) test-rich-controls test-rich-cancel-control test-rich-pane bench-budgets test-rich-app-detach TARGET_DIR='$(TARGET_DIR)'
	$(MAKE) test-rich-app-input test-rich-launch-context-control test-rich-gui-handoff-control TARGET_DIR='$(TARGET_DIR)'

.PHONY: run-movement
run-movement:
	@set -eu; . ./scripts/cache-env.sh; \
	  cargo build --locked -p $(APP_PACKAGE) --bin $(APP) --target-dir '$(TARGET_DIR)'; \
	  exec '$(TARGET_DIR)/debug/$(APP)' --movement

.PHONY: test-queued-attention
test-queued-attention: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	  cargo nextest run --locked -p bboxy450-term-mux -p bboxy450-term \
	    --lib --bin bboxy450-singularity --test it -E 'test(queued_attention) | test(cancel_requires_complete_ready_nonretired_identity)' --retries 0 --no-tests=fail

.PHONY: test-movement
test-movement:
	@set -eu; . ./scripts/cache-env.sh; \
	  MOVEMENT_CAPTURE="$(abspath $(TARGET_DIR))/movement" cargo nextest run \
	    -p bboxy450-term-mux -p bboxy450-term-proto -p bboxy450-term \
	    --lib --bin bboxy450-singularity --test gui_wire_golden -E 'test(movement_) | binary(gui_wire_golden)' --retries 0; \
	  cargo run --locked -p $(APP_PACKAGE) --bin $(APP) --target-dir '$(TARGET_DIR)' -- --movement-check

.PHONY: test-inbox
test-inbox: build-harness
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_INBOX_CAPTURE='$(abspath $(TARGET_DIR))/desktop-inbox.png' \
	cargo nextest run --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)' --run-ignored only -E 'test(desktop_inbox_renders_and_answers_a_harness_question)' --no-capture

format-harness-embed:
	@rustfmt --edition 2024 crates/bboxy450-harness-wake-up/src/launch.rs crates/bbt-mux/src/adapters/mod.rs crates/bbt-mux/src/mcp/seats.rs crates/bbt-mux/tests/mcp.rs crates/bboxy450-term/src/settings/roles.rs crates/bbt-proto/src/gui/roles.rs

.PHONY: fetch-harness check-harness-embed test-harness-standalone
fetch-harness:
	@set -eu; . ./scripts/cache-env.sh; cargo fetch --locked

check-harness-embed:
	@sh scripts/layering.sh
	@sh scripts/brand.sh
	@python3 -I scripts/license-packages.py --packages --package bboxy450-harness
	@sh scripts/deps-licences.sh
	@python3 -I scripts/test-harness-submodule.py
	@python3 -I scripts/test-formal.py

test-harness-standalone: init-submodules fetch-harness
	@set -eu; . ./scripts/cache-env.sh; \
	CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))/harness-standalone' python3 -I scripts/harness-submodule.py --standalone --target '$(abspath $(TARGET_DIR))/harness-standalone-artifacts'

.PHONY: test-harness-launch
test-harness-launch:
	@set -eu; . ./scripts/cache-env.sh; cargo test --locked -p bboxy450-harness-wake-up --lib launch::embed_tests --target-dir '$(TARGET_DIR)'

.PHONY: check-harness-default
check-harness-default:
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --locked -p bboxy450-harness --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-harness-protocol
test-harness-protocol:
	@set -eu; . ./scripts/cache-env.sh; cargo test --locked -p bboxy450-harness --test protocol_golden --target-dir '$(TARGET_DIR)'

.PHONY: format-harness-protocol
format-harness-protocol:
	@rustfmt --edition 2024 crates/bboxy450-harness/src/protocol/mod.rs crates/bboxy450-harness/src/frontends/headless.rs crates/bboxy450-harness/tests/protocol_golden.rs

.PHONY: test-harness-json-isolation
test-harness-json-isolation:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --workspace --locked --target-dir '$(TARGET_DIR)' ctl_noun_verb_grammar_replies_and_errors; \
	cargo test --workspace --locked --target-dir '$(TARGET_DIR)' mcp_mutation_argument_ids_are_visible_retryable_and_cannot_spoof_authority

.PHONY: fmt-capability-file test-capability-file
fmt-capability-file:
	@rustfmt --edition 2024 --config skip_children=true crates/bboxy450-harness-wake-up/src/capability.rs crates/bboxy450-harness-wake-up/src/lib.rs crates/bboxy450-harness-wake-up/src/launch.rs crates/bboxy450-harness-wake-up/tests/ready_exec.rs crates/bboxy450-harness-wake-up/tests/seat_wiring.rs crates/bbt-mux/src/adapters/mod.rs crates/bbt-mux/src/adapters/hook.rs crates/bbt-mux/src/mcp/bridge.rs crates/bbt-mux/tests/hook_gate.rs crates/bbt-mux/tests/mcp.rs crates/bbt-supervisor/src/supervisor.rs crates/bbt-supervisor/src/supervisor/companion.rs crates/bboxy450-term/tests/capability_file.rs crates/bboxy450-term/tests/formal_contracts/models.rs crates/bboxy450-term/tests/formal_contracts/capability_models.rs crates/bboxy450-term/tests/diagnostics.rs crates/bboxy450-term/tests/swarm_workdir.rs

test-capability-file:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-harness-wake-up --test seat_wiring --test ready_exec --target-dir '$(TARGET_DIR)'; \
	cargo nextest run -E 'binary(it)&test(/^(capability_file)::/)' --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)' -- --nocapture

.PHONY: test-capability-control
test-capability-control:
	@set -eu; . ./scripts/cache-env.sh; python3 -I -B scripts/test-capability-control.py '$(TARGET_ABS)'

.PHONY: test-capability-scan
test-capability-scan:
	@python3 -I -B scripts/test-capability-scan.py

.PHONY: check-capability-file
check-capability-file:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-harness-wake-up -p $(APP_PACKAGE) --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: build-harness test-harness-branding capture-harness-branding format-harness-branding
build-harness: init-submodules
	@set -eu; . ./scripts/cache-env.sh; cargo build --locked -p bboxy450-harness --target-dir '$(TARGET_DIR)'

test-harness-branding: init-submodules
	@set -eu; . ./scripts/cache-env.sh; cargo test --locked -p $(APP_PACKAGE) --bin $(APP) --target-dir '$(TARGET_DIR)' harness_branding -- --nocapture; \
	cargo test --locked -p $(APP_PACKAGE) --lib --target-dir '$(TARGET_DIR)' harness_branding -- --nocapture; \
	cargo test --locked -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)' harness_branding -- --nocapture

capture-harness-branding: init-submodules
	@set -eu; . ./scripts/cache-env.sh; BBOXY_BRANDING_CAPTURE='$(abspath $(TARGET_DIR))/harness-branding.png' cargo test --locked -p $(APP_PACKAGE) --bin $(APP) --target-dir '$(TARGET_DIR)' harness_branding_tests::harness_branding_headless_menu -- --exact --nocapture

format-harness-branding:
	@rustfmt --edition 2024 --config skip_children=true crates/bbt-ui/src/modules/harness.rs crates/bbt-ui/src/modules/mod.rs crates/bbt-ui/src/modules/seat_row.rs crates/bbt-ui/src/modules/launcher.rs crates/bbt-ui/src/modules/settings.rs crates/bbt-ui/src/modules/settings/controller.rs crates/bbt-ui/src/modules/strip.rs crates/bbt-ui/src/modules/closed_strip.rs crates/bbt-ui/src/modules/swarm_card.rs crates/bbt-ui/src/modules/graph_tab.rs crates/bboxy450-term/src/settings.rs crates/bboxy450-term/src/settings/roles.rs crates/bboxy450-term/src/attention.rs crates/bboxy450-term/src/harness_branding_tests.rs crates/bbt-mux/src/adapters/mod.rs crates/bbt-mux/src/adapters/launch.rs

.PHONY: test-harness-branding-control
test-harness-branding-control: init-submodules
	@set -eu; . ./scripts/cache-env.sh; mkdir -p '$(TARGET_DIR)'; \
	status=0; cargo test --locked -p $(APP_PACKAGE) --bin $(APP) --target-dir '$(TARGET_DIR)' harness_branding_tests::harness_branding_broken_picker -- --ignored --exact --nocapture >'$(TARGET_DIR)/harness-branding-control.log' 2>&1 || status=$$?; \
	cat '$(TARGET_DIR)/harness-branding-control.log'; test "$$status" = 101; \
	grep -F 'broken picker omits bboxy450-harness' '$(TARGET_DIR)/harness-branding-control.log'; \
	printf '%s\n' 'branding omission control: expected red 101'

.PHONY: test-rich-pane
test-rich-polish:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked --release -p bboxy450-harness --features embedded --lib --target-dir '$(TARGET_DIR)' json_tool_results_keep_literal_source_and_error_fields -- --exact frontends::gui::rich::tests::json_tool_results_keep_literal_source_and_error_fields; \
	cargo test --locked --release -p bboxy450-harness --features embedded --lib --target-dir '$(TARGET_DIR)' acp_terminal_metadata_survives_completion_and_duplicate_replay; \
	cargo test --locked --release -p bboxy450-harness --features embedded --lib --target-dir '$(TARGET_DIR)' header_dropdowns_fit_narrow_panes_and_keep_revision_fences; \
	cargo test --locked --release -p bboxy450-harness --features embedded --lib --target-dir '$(TARGET_DIR)' tool_header_and_reasoning_text_share_alignment; \
	cargo test --locked --release -p bboxy450-harness --features embedded --lib --target-dir '$(TARGET_DIR)' transcript_fills_wide_and_three_column_panes

.PHONY: test-rich-polish
test-kb-write-fixes:
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_GITKB_BIN='$(GITKB_BIN)' cargo test --locked --release -p $(GITKB_CRATE) --bin $(GITKB_CRATE) --target-dir '$(TARGET_DIR)' workspace_tags_do_not_merge_committed_graph_tags; \
	BBOXY_GITKB_BIN='$(GITKB_BIN)' cargo test --locked --release -p $(GITKB_CRATE) --bin $(GITKB_CRATE) --target-dir '$(TARGET_DIR)' manifest_passes_the_host_validator

.PHONY: test-kb-write-fixes
test-rich-links:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked --release -p bboxy450-doc --test inline_code --target-dir '$(TARGET_DIR)' markdown_links_keep_targets_through_emphasis_code_and_wrapping

.PHONY: test-rich-links
test-rich-scroll:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked --release -p bboxy450-harness --features embedded --lib --target-dir '$(TARGET_DIR)' spring_; \
	cargo test --locked --release -p bboxy450-harness --features embedded --test gui_scroll --target-dir '$(TARGET_DIR)'

.PHONY: test-rich-scroll
test-rich-scroll-formal:
	@set -eu; . ./scripts/cache-env.sh; \
	SCROLL_FORMAL_OUT='$(abspath $(TARGET_DIR))/scroll/formal' cargo test --locked --release -p bboxy450-harness --test formal_models --target-dir '$(TARGET_DIR)' scroll_native; \
	TARGET_DIR='$(abspath $(TARGET_DIR))' python3 -I crates/bboxy450-harness/scripts/check-scroll-models.py

.PHONY: test-rich-scroll-formal
test-acp-steering:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked --release -p bboxy450-harness --features acp-agent --test acp_agent --target-dir '$(TARGET_DIR)' steering_ -- --test-threads=2

.PHONY: test-acp-steering
test-acp-steering-formal:
	@set -eu; . ./scripts/cache-env.sh; \
	ACP_STEERING_FORMAL_OUT='$(abspath $(TARGET_DIR))/acp-steering/formal' cargo test --locked --release -p bboxy450-harness --test formal_models --target-dir '$(TARGET_DIR)' acp_steering_native; \
	TARGET_DIR='$(abspath $(TARGET_DIR))' python3 -I crates/bboxy450-harness/scripts/check-acp-steering-models.py

.PHONY: test-acp-steering-formal
test-rich-pane: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked -p bboxy450-term --lib --target-dir '$(TARGET_DIR)' rich_pane::tests; \
	cargo nextest run -E 'binary(it)&test(/^(rich_client)::/)' --test-threads=1 --locked -p bboxy450-term --test it --target-dir '$(TARGET_DIR)' -- --nocapture ; \
	cargo test --locked -p bboxy450-term --bin bboxy450-singularity --target-dir '$(TARGET_DIR)' rich_faces::verification:: -- --include-ignored --nocapture

.PHONY: test-rich-controls
test-rich-controls:
	@set -eu; . ./scripts/cache-env.sh; \
	python3 -I scripts/rich-host-controls.py --target '$(TARGET_ABS)'

.PHONY: check-rich-host
check-rich-host: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-harness-wake-up -p bboxy450-term-mux -p bboxy450-term-proto -p bboxy450-ui-core -p bboxy450-ui -p bboxy450-term --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

# Focused operator-authorized delivery gate; broader prior evidence stays dated.
# Upstream changed GUI/backend ownership and launch inputs, so retain these real
# App witnesses along with the two record cases that failed on the prior cut.
.PHONY: verify-rich-delivery
verify-rich-delivery: check-rich-host
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -p bboxy450-doc --test corpus --target-dir '$(TARGET_DIR)' -E 'test(=real_bboxy_frontmatter_parses) | test(=real_corpus_links_numeric_handles_and_legacy_ledger_anchors_resolve)'
	$(MAKE) prepare-rich-native-fixture TARGET_DIR='$(TARGET_DIR)'
	$(MAKE) test-rich-gui-handoff TARGET_DIR='$(TARGET_DIR)'
	$(MAKE) test-rich-app-detach TARGET_DIR='$(TARGET_DIR)'
	$(MAKE) test-rich-launch-context TARGET_DIR='$(TARGET_DIR)'

.PHONY: test-rich-cancel-control
test-rich-cancel-control: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	python3 -I scripts/rich-cancel-control.py --target '$(TARGET_ABS)'

.PHONY: bench-budgets
bench-budgets: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_RICH_BUDGET_OUT='$(TARGET_ABS)/rich-budgets' cargo test --locked -p bboxy450-term --bin bboxy450-singularity --target-dir '$(TARGET_DIR)' rich_faces::budget_verification::rich_four_view_aggregate_budget -- --ignored --exact --nocapture --test-threads=1

.PHONY: test-harness-status-control test-rich-app-detach test-rich-gui-handoff test-rich-launch-context test-rich-app-input
test-harness-status-control: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	cargo build --locked -p bboxy450-harness --features test-fixtures --target-dir '$(TARGET_DIR)'; \
	python3 -I scripts/test-harness-status-control.py '$(abspath $(TARGET_DIR))'

test-rich-app-detach: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_HARNESS_TEST_BIN='$(TARGET_ABS)/debug/bboxy450-harness' cargo nextest run -E 'binary(it)&test(=swarm_workdir::rich_detach::rich_app_detach_during_native_turn_retains_owner_and_replays)' --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)' -- --ignored --nocapture

test-rich-gui-handoff: PROFILE=debug
test-rich-gui-handoff: bundle-unsigned
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_PREPARED_GUI_BUNDLE='$(call absolute_path,$(BUNDLE))' BBOXY_HARNESS_TEST_BIN='$(TARGET_ABS)/debug/bboxy450-harness' cargo nextest run -E 'binary(it)&test(=swarm_workdir::rich_detach::rich_gui_handoff_preserves_turn_and_rolls_back_failed_activation)' --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)' -- --ignored --nocapture

.PHONY: prepare-rich-native-fixture
prepare-rich-native-fixture: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	cargo build --locked -p bboxy450-harness --features test-fixtures --target-dir '$(TARGET_DIR)'

test-rich-launch-context: prepare-rich-native-fixture
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_HARNESS_TEST_BIN='$(TARGET_ABS)/debug/bboxy450-harness' cargo nextest run -E 'binary(it)&test(=swarm_workdir::launch_context::launch_children_receive_workflow_and_call_their_own_admitted_mcp)' --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)' -- --ignored --nocapture

test-rich-app-input: prepare-rich-native-fixture
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_HARNESS_TEST_BIN='$(TARGET_ABS)/debug/bboxy450-harness' cargo nextest run -E 'test(=swarm_workdir::rich_detach::rich_app_routes_composer_approval_scroll_and_focus)' --no-tests=fail --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)' -- --ignored --nocapture

.PHONY: test-rich-gui-handoff-control
test-rich-gui-handoff-control:
	@python3 -I scripts/rich-gui-handoff-control.py --target '$(TARGET_ABS)'

.PHONY: test-rich-launch-context-control
test-rich-launch-context-control:
	@python3 -I scripts/rich-launch-context-control.py --target '$(TARGET_ABS)'

# Reuse the same atomic installer after a caller has prepared and verified a bundle.
.PHONY: install-prepared install-prepared-unsigned install-reopen reopen-prepared install-unsigned-reopen
.PHONY: check-prepared check-prepared-unsigned
check-prepared:
	@codesign --verify --strict -R '= $(REQUIREMENT)' '$(BUNDLE)'

check-prepared-unsigned:
	@codesign --verify --strict '$(BUNDLE)'

install-prepared: check-prepared
	@$(call install_bundle,$(INSTALL_DIR),$(HOME))

install-prepared-unsigned: check-prepared-unsigned
	@$(call install_bundle,$(UNSIGNED_INSTALL_DIR),$(unsigned_chart_home))

GUI_RUN_DIR ?=
GUI_REPOSITORY ?=
GUI_TEST_ACCOUNT ?=
GUI_CTL ?=
GUI_PYTHON ?= python3
GUI_OPTIONS = $(if $(GUI_RUN_DIR),--run-dir '$(GUI_RUN_DIR)') $(if $(GUI_REPOSITORY),--repository '$(GUI_REPOSITORY)') $(if $(GUI_CTL),--ctl)
install-reopen: bundle
	$(MAKE) reopen-prepared BUNDLE='$(BUNDLE)'

reopen-prepared:
	@'$(GUI_PYTHON)' -I scripts/reopen-gui.py --prepared '$(BUNDLE)' --destination '$(INSTALL_DIR)' $(GUI_OPTIONS)

install-unsigned-reopen: PROFILE=debug
install-unsigned-reopen: bundle-unsigned
	@test -n '$(GUI_TEST_ACCOUNT)' || { echo 'GUI_TEST_ACCOUNT is required for private headless activation'; exit 2; }
	@python3 -I scripts/reopen-gui.py --private --headless --test-account '$(GUI_TEST_ACCOUNT)' --prepared '$(abspath $(BUNDLE))' --destination '$(UNSIGNED_INSTALL_DIR)' $(GUI_OPTIONS)

.PHONY: verify-ui-only-reopen check-ui-only-reopen format-ui-only-reopen
format-ui-only-reopen:
	@rustfmt --edition 2024 --config skip_children=true crates/bboxy450-term/src/cockpit.rs crates/bboxy450-term/src/cockpit/gui_handoff.rs crates/bboxy450-term/src/cockpit/owners.rs crates/bboxy450-term/tests/test_account.rs crates/bboxy450-term/tests/swarm_workdir/rich_detach.rs crates/bboxy450-term/tests/formal_contracts/gui_replacement.rs crates/bboxy450-term/tests/formal_contracts.rs

check-ui-only-reopen: init-submodules
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --no-deps --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --lib --bin $(APP) --test it   -- -D warnings

verify-ui-only-reopen: PROFILE=debug
verify-ui-only-reopen: bundle-unsigned prepare-rich-native-fixture
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_PREPARED_GUI_BUNDLE='$(abspath $(BUNDLE))' cargo nextest run -E 'binary(it)&test(/^(test_account)::/)' --test-threads=1 --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it ui_only_reopen -- --ignored --nocapture ; \
	BBOXY_PREPARED_GUI_BUNDLE='$(abspath $(BUNDLE))' BBOXY_HARNESS_TEST_BIN='$(abspath $(TARGET_DIR))/debug/bboxy450-harness' cargo nextest run -E 'binary(it)&test(=swarm_workdir::rich_detach::rich_gui_handoff_preserves_turn_and_rolls_back_failed_activation)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture; \
	mkdir -p '$(abspath $(TARGET_DIR))/ui-only-reopen/models'; \
	BBOXY_GUI_BACKEND_FORMAL_OUTPUT='$(abspath $(TARGET_DIR))/ui-only-reopen/models' cargo nextest run -E 'binary(it)&test(=formal_contracts::selected_gui_backend_preservation)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --nocapture; \
	sh scripts/qos.sh utility python3 -B -c 'import pathlib,sys; sys.path.insert(0,"scripts"); import formal; target=pathlib.Path(sys.argv[1]).resolve(); root=target/"models"; java,jar,pins=formal.tools(target); rows=[r.split("\t") for r in (root/"manifest.tsv").read_text().splitlines()]; assert {r[0]:r[1] for r in rows} == {"GuiBackendPreservation":"pass","BrokenGuiBackendPreservation":"safety"}; [formal.check_model(root,row,set(),java,jar,pins,target) for row in rows]' '$(abspath $(TARGET_DIR))/ui-only-reopen'

# Only a throwaway signed fixture may remove this static rollback capability.
.PHONY: fixture-ui-only-legacy
fixture-ui-only-legacy:
	@python3 -I -c 'import os,pathlib,stat,sys; root=pathlib.Path(sys.argv[1]).resolve(strict=True); bundle=pathlib.Path(sys.argv[2]).resolve(strict=True); assert root.parent == pathlib.Path("/tmp").resolve() and root.name.startswith("ui-only-"); assert root.stat().st_uid == os.getuid() and not (stat.S_IMODE(root.stat().st_mode) & 0o022); assert bundle == root/"installed/Singularity.app" and (root/"bootstrap.json").is_file()' '$(UI_ONLY_TEST_ROOT)' '$(BUNDLE)'
	@plutil -remove BBOXYPreserveBackend '$(BUNDLE)/Contents/Info.plist'
	@codesign --force --sign - --timestamp=none '$(BUNDLE)'
	@codesign --verify --strict '$(BUNDLE)'

.PHONY: test-ui-only-reopen-guards
test-ui-only-reopen-guards: init-submodules
	@set -eu; . ./scripts/cache-env.sh; cargo nextest run -E 'binary(it)&test(=test_account::ui_only_reopen_guard_refuses_refresh_and_failed_attach)' --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- --ignored --nocapture

.PHONY: verify-view-switch check-view-switch format-view-switch
format-view-switch:
	@rustfmt --edition 2024 --config skip_children=true crates/bbt-ui/src/modules/strip.rs crates/bboxy450-term/src/rich_faces.rs crates/bboxy450-term/src/scene.rs crates/bboxy450-term/src/scene/navigation.rs

check-view-switch: init-submodules
	@set -eu; . ./scripts/cache-env.sh; cargo clippy --no-deps --locked -p bboxy450-ui --lib -p $(APP_PACKAGE) --bin $(APP) --target-dir '$(TARGET_DIR)' -- -D warnings

verify-view-switch: init-submodules
	@set -eu; . ./scripts/cache-env.sh; mkdir -p '$(TARGET_DIR)/view-switch'; \
	BBOXY_VIEW_SWITCH_GEOMETRY='$(abspath $(TARGET_DIR))/view-switch/geometry.json' cargo test --locked -p $(APP_PACKAGE) --bin $(APP) --target-dir '$(TARGET_DIR)' view_switch_ -- --nocapture --test-threads=1; \
	cargo test --locked -p $(APP_PACKAGE) --bin $(APP) --target-dir '$(TARGET_DIR)' rich_faces::verification::rich_keys_and_face_preference_do_not_reach_the_pty -- --exact --nocapture

.PHONY: verify-ui-status
verify-ui-status:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -p bboxy450-harness-wake-up --test harness_status --target-dir '$(TARGET_DIR)'; \
	cargo nextest run --locked -p $(APP_PACKAGE) --lib --bin $(APP) --test it --target-dir '$(TARGET_DIR)' -E '(not binary(it)|test(/^(ui_status_probe)::/))&(test(ui_status_) or test(view_switch_header_geometry_and_hits))'; \
	cargo clippy --no-deps --locked -p bboxy450-harness-wake-up -p bboxy450-ui -p $(APP_PACKAGE) --lib --bin $(APP) --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: verify-rich-text-safety
verify-rich-text-safety:
	@set -eu; . ./scripts/cache-env.sh; \
	mkdir -p '$(TARGET_DIR)/rich-text-safety'; \
	BBOXY_RICH_TEXT_OUT='$(abspath $(TARGET_DIR))/rich-text-safety' cargo nextest run -E 'binary(it)&test(/^(rich_text_safety)::/)' --run-ignored all --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)' --no-capture; \
	cargo nextest run --locked -p bboxy450-render --test chrome_long_lines --target-dir '$(TARGET_DIR)'; \
	cargo nextest run --locked -p bboxy450-render --lib --target-dir '$(TARGET_DIR)' -E 'test(rich_text_safety_) or test(cropped_glyph_components_reproduce_native_line_masks) or test(cached_fallback_font_variations_and_phases_preserve_native_coverage) or test(resolved_text_baseline_places_actual_ink_and_shadow_at_both_device_scales) or test(emoji_sequences_shape_as_one_native_glyph_and_truncate_only_between_clusters)'; \
	cargo nextest run --locked -p bboxy450-doc --test inline_code --target-dir '$(TARGET_DIR)'; \
	cargo clippy --no-deps --locked -p bboxy450-render --lib --test chrome_long_lines --target-dir '$(TARGET_DIR)' -- -D warnings; \
	cargo clippy --no-deps --locked -p bboxy450-doc --lib --test inline_code --target-dir '$(TARGET_DIR)' -- -D warnings; \
	cargo clippy --no-deps --locked -p $(APP_PACKAGE) --lib --bin $(APP) --test it --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: verify-harness-theme
verify-harness-theme:
	@set -eu; . ./scripts/cache-env.sh; \
	mkdir -p '$(TARGET_DIR)/harness-theme'; \
	BBOXY_HARNESS_THEME_OUT='$(abspath $(TARGET_DIR))/harness-theme' cargo nextest run --locked -p bboxy450-harness --features standalone --test gui_theme --target-dir '$(TARGET_DIR)' --no-capture; \
	cargo nextest run --locked -p bboxy450-harness --features standalone --lib --target-dir '$(TARGET_DIR)' -E 'test(quiet_code_python_uses_shared_markdown_highlight_spans)'; \
	cargo nextest run --locked -p $(APP_PACKAGE) --bin $(APP) --test it --target-dir '$(TARGET_DIR)' -E '(not binary(it)|test(/^(harness_theme)::/))&(test(harness_theme_))' --run-ignored all --no-capture; \
	cargo clippy --no-deps --locked -p bboxy450-harness --features standalone --lib --test gui_theme --target-dir '$(TARGET_DIR)' -- -D warnings; \
	cargo clippy --no-deps --locked -p $(APP_PACKAGE) --lib --bin $(APP) --test it --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: verify-harness-attachments
verify-harness-attachments:
	TARGET_DIR='$(abspath $(TARGET_DIR))' python3 -I scripts/verify-harness-attachments.py

.PHONY: verify-harness-onboarding
verify-harness-onboarding:
	TARGET_DIR='$(abspath $(TARGET_DIR))' python3 -I scripts/verify-harness-onboarding.py

.PHONY: verify-clean-start
verify-clean-start:
	TARGET_DIR='$(abspath $(TARGET_DIR))' $(MAKE) -C crates/bboxy450-harness verify-clean-start
	@$(MAKE) check-licenses

# Scoped operator delivery: real ACP spill, independent wheel axes and draft handoff.
.PHONY: test-pane-recovery
test-pane-recovery:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked --release -p bboxy450-harness --features embedded,acp-agent --test acp_agent --target-dir '$(TARGET_DIR)' oversized_json_result; \
	cargo test --locked --release -p bboxy450-harness --features embedded --test gui_scroll --target-dir '$(TARGET_DIR)'; \
	cargo test --locked --release -p bboxy450-term --lib --target-dir '$(TARGET_DIR)' rich_pane::tests -- --test-threads=1

.PHONY: test-pane-recovery-formal
test-pane-recovery-formal:
	@set -eu; . ./scripts/cache-env.sh; \
	PANE_FORMAL_OUT='$(abspath $(TARGET_DIR))/pane/formal' cargo test --locked --release -p bboxy450-harness --features embedded,acp-agent --test formal_models --target-dir '$(TARGET_DIR)' pane_recovery_native; \
	TARGET_DIR='$(abspath $(TARGET_DIR))' python3 -I crates/bboxy450-harness/scripts/check-pane-models.py

.PHONY: test-acp-unrestricted
test-acp-unrestricted:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo test --locked --release -p bboxy450-harness --features embedded,acp-agent --lib --target-dir '$(TARGET_DIR)' backend::acp_permissions::tests:: -- --test-threads=2; \
	cargo test --locked --release -p bboxy450-harness --features embedded,acp-agent --test acp_agent --target-dir '$(TARGET_DIR)' -- --test-threads=1; \
	cargo test --locked --release -p bboxy450-harness --features embedded,acp-agent --test harness_onboarding --target-dir '$(TARGET_DIR)' private_discovery_later_addition_and_profile_bytes -- --exact --test-threads=1

.PHONY: check-pane-recovery
check-pane-recovery:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo check --locked --release -p bboxy450-term --bin bboxy450-singularity --target-dir '$(TARGET_DIR)'

# Scoped knowledge-orientation delivery; no workspace-wide CI.
.PHONY: test-knowledge-orientation check-knowledge-orientation
test-knowledge-orientation:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(mcp)::/)' --test-threads=1 --locked --release -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' knowledge_orientation_ ; \
	cargo nextest run -E 'binary(it)&test(/^(mcp)::/)' --test-threads=1 --locked --release -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' mcp_skills_and_resources_ ; \
	cargo nextest run -E 'binary(it)&test(/^(knowledge_provider)::/)' --test-threads=1 --locked --release -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' admitted_root_swap_

check-knowledge-orientation:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo check --locked --release -p bboxy450-term --bin bboxy450-singularity --target-dir '$(TARGET_DIR)'

.PHONY: test-plugin-approve reopen-prepared-refresh-logic
test-plugin-approve:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run -E 'binary(it)&test(/^(plugin_login)::/)' --test-threads=1 --locked --release -p bboxy450-term --test it --target-dir '$(TARGET_DIR)' plugin_approval_

reopen-prepared-refresh-logic:
	@python3 -I scripts/reopen-gui.py --refresh-logic --prepared '$(abspath $(BUNDLE))' --destination '$(INSTALL_DIR)' $(GUI_OPTIONS)

.PHONY: test-knowledge-orientation-formal
test-knowledge-orientation-formal:
	@set -eu; . ./scripts/cache-env.sh; \
	mkdir -p '$(abspath $(TARGET_DIR))/knowledge-orient/models'; \
	BBOXY_KNOWLEDGE_FORMAL_OUTPUT='$(abspath $(TARGET_DIR))/knowledge-orient/models' cargo nextest run -E 'binary(it)&test(=formal_contracts::selected_knowledge_orientation_ownership)' --locked --release -p bboxy450-term --test it --target-dir '$(TARGET_DIR)' ; \
	sh scripts/qos.sh utility python3 -B -c 'import pathlib,sys; sys.path.insert(0,"scripts"); import formal; target=pathlib.Path(sys.argv[1]).resolve(); root=target/"models"; java,jar,pins=formal.tools(target); rows=[r.split("\t") for r in (root/"manifest.tsv").read_text().splitlines()]; assert len(rows)==6; [formal.check_model(root,row,set(),java,jar,pins,target) for row in rows]' '$(abspath $(TARGET_DIR))/knowledge-orient'

.PHONY: check-provenance-background test-provenance-background
check-provenance-background:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked --release -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)' -- -D warnings; \
	cargo check --locked --release -p bboxy450-term --bin bboxy450-singularity --target-dir '$(TARGET_DIR)'

test-provenance-background:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked --release -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)' --test-threads 1 -E 'test(provenance::worker::tests) | test(knowledge::commit::tests) | test(provenance::projection) | test(provenance::detector::commit_boundary_tests) | test(thirty_second_identity_retry) | test(logic_worker_recovery_yields_) | test(workspace_routing_actor_roots_isolate)'; \
	cargo nextest run --locked --release -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' --test-threads 1 -E '(binary(it)&test(/^(provenance)::/))&(test(twenty_commit_rebase_keeps_control_requests_responsive))'

.PHONY: test-provenance-background-formal
test-provenance-background-formal:
	@set -eu; . ./scripts/cache-env.sh; mkdir -p '$(abspath $(TARGET_DIR))/provenance-background/models'; \
	BBOXY_PROVENANCE_FORMAL_OUTPUT='$(abspath $(TARGET_DIR))/provenance-background/models' cargo nextest run -E 'binary(it)&test(=formal_contracts::selected_provenance_background)' --locked $(profile_flag) -p bboxy450-term --test it --target-dir '$(TARGET_DIR)' ; \
	sh scripts/qos.sh utility python3 -B -c 'import pathlib,sys; sys.path.insert(0,"scripts"); import formal; target=pathlib.Path(sys.argv[1]).resolve(); root=target/"models"; java,jar,pins=formal.tools(target); rows=[r.split("\t") for r in (root/"manifest.tsv").read_text().splitlines()]; assert len(rows)==4; [formal.check_model(root,row,set(),java,jar,pins,target) for row in rows]' '$(abspath $(TARGET_DIR))/provenance-background'

.PHONY: test-provenance-workflow
test-provenance-workflow:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked --release -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' --test-threads 1 -E '(binary(it)&test(/^(provenance)::/))&(test(native_knowledge_mcp) | test(draft_) | test(import_staging_and_ordinary_drafts) | test(claiming_work_in_progress))'

.PHONY: test-knowledge-write-queue check-knowledge-write-queue
test-knowledge-write-queue:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked --release -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)' --test-threads 1 -E 'test(knowledge_effects::queue::tests)'; \
	cargo nextest run --locked --release -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' --test-threads 1 -E '(binary(it)&test(/^(provenance)::/))&(test(native_concurrent_knowledge_writes_wait))'
check-knowledge-write-queue:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked --release -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)' -- -D warnings

.PHONY: test-gitkb-capacity-refusal
test-gitkb-capacity-refusal:
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_GITKB_BIN='$(GITKB_BIN)' cargo nextest run --locked --release -p $(GITKB_CRATE) --bin $(GITKB_CRATE) --target-dir '$(TARGET_DIR)' --test-threads 1 -E 'test(capacity_refusal_is_definite)'; \
	cargo check --locked --release -p $(APP_PACKAGE) --bin $(APP) --target-dir '$(TARGET_DIR)'

.PHONY: test-queued-external-provider
test-queued-external-provider:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked --release -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' --test-threads 1 -E '(binary(it)&test(/^(harmony_host)::/))&(test(selected_source_owns_signed_documents_and_slug_task_lifecycle_without_bundled_fallback))'

.PHONY: test-provenance-mcp check-provenance-mcp test-provenance-mcp-formal test-provenance-inventory
check-provenance-mcp:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked --release -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)' -- -D warnings

test-provenance-mcp:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked --release -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)' --test-threads 1 -E 'test(provenance::queries::tests)'; \
	cargo nextest run --locked --release -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' --test-threads 1 -E '(binary(it)&test(/^(provenance)::/))&(test(provenance_mcp_queries_))'; \
	cargo nextest run --locked --release -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' --test-threads 1 -E '(binary(it)&test(/^(mcp)::/))&(test(mcp_four_methods_forward_to_logic))'

test-provenance-inventory:
	@python3 -B -c 'import sys,tomllib; sys.path.insert(0,"scripts"); import formal; corpus={row["name"]:row["expected"] for row in formal.corpus(formal.ROOT)}; coverage=formal.coverage(formal.ROOT,set(corpus)); positive={"ProvenanceBackground","KnowledgePublication","ProvenanceQueryCursor","ProvenanceEvidenceGrade"}; rows=[row for row in tomllib.loads((formal.ROOT/"verification/contracts.toml").read_text())["contract"] if row["name"] in positive]; assert len(rows)==4; assert positive <= {name for row in coverage for name in row["models"]}; assert all(set(row["models"])=={row["name"],"Broken"+row["name"]} and corpus[row["name"]]=="pass" and corpus["Broken"+row["name"]]=="safety" and row["checks"]==["make test-formal","make test"] and all(row[field] for field in ["title","assumptions","property"]) and all((formal.ROOT/path).is_file() for field in ["sources","implementation_tests"] for path in row[field]) for row in rows); print("provenance: canonical corpus, paired contracts and crate coverage validated")'

test-provenance-mcp-formal: test-provenance-inventory
	@set -eu; . ./scripts/cache-env.sh; mkdir -p '$(abspath $(TARGET_DIR))/provenance-query/models'; \
	BBOXY_PROVENANCE_QUERY_MODELS='$(abspath $(TARGET_DIR))/provenance-query/models' cargo nextest run -E 'binary(it)&test(=formal_contracts::selected_provenance_queries)' --locked --release -p bboxy450-term --test it --target-dir '$(TARGET_DIR)' ; \
	sh scripts/qos.sh utility python3 -B -c 'import pathlib,sys; sys.path.insert(0,"scripts"); import formal; target=pathlib.Path(sys.argv[1]).resolve(); root=target/"models"; java,jar,pins=formal.tools(target); rows=[r.split("\t") for r in (root/"manifest.tsv").read_text().splitlines()]; assert len(rows)==4; [formal.check_model(root,row,set(),java,jar,pins,target) for row in rows]' '$(abspath $(TARGET_DIR))/provenance-query'


.PHONY: check-mcp-feedback test-mcp-feedback
check-mcp-feedback:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked --release -p bboxy450-doc -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)' -- -D warnings

test-mcp-feedback:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked --release -p bboxy450-doc --lib --target-dir '$(TARGET_DIR)' --test-threads 1 -E 'test(reports::tests) | test(links::tests)'; \
	cargo nextest run --locked --release -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)' --test-threads 1 -E 'test(mcp::hints::tests) | test(mcp::knowledge::tests) | test(knowledge::effects::report_tests)'; \
	cargo nextest run --locked --release -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' --test-threads 1 -E '(binary(it)&test(/^(mcp)::/))&(test(mcp_four_methods_forward_to_logic) | test(mcp_feedback_socket_) | test(mcp_socket_refuses_bad_capabilities))'

.PHONY: test-mermaid-fullscreen check-mermaid-fullscreen
test-mermaid-fullscreen:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked --release -p bboxy450-ui --lib --target-dir '$(TARGET_DIR)' --test-threads 1 -E 'test(fullscreen_viewer_)'; \
	cargo nextest run --locked --release -p bboxy450-doc --test record_host --target-dir '$(TARGET_DIR)' --test-threads 1 -E 'test(mermaid_expand_) | test(wide_mermaid_)'; \
	cargo nextest run --locked --release -p bboxy450-term --lib --bin bboxy450-singularity --target-dir '$(TARGET_DIR)' --test-threads 1 -E 'test(fullscreen_mermaid_modal_) | test(keyboard_adapter_uses_neutral_core_and_live_modes)'

check-mermaid-fullscreen:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked --release -p bboxy450-ui -p bboxy450-doc --lib --target-dir '$(TARGET_DIR)' -- -D warnings; \
	cargo check --locked --release -p bboxy450-term --lib --bin bboxy450-singularity --target-dir '$(TARGET_DIR)'

.PHONY: check-workspace-provisioning test-workspace-provisioning test-workspace-owner-progress test-workspace-mcp-regressions
test-workspace-mcp-regressions: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' --test-threads 1 -E '(binary(it)&test(/^(mcp)::/))&(test(knowledge_types_tests::) | test(mcp_artifact_) | test(mcp_channel_tools_) | test(mcp_knowledge266_class_rows_) | test(mcp_numeric_selectors_) | test(mcp_original_operation_recovers_))'

test-workspace-owner-progress: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	for witness in \
	  logic::ownership_tests::projection_ownership_real_io_survives_cancel_restart_and_root_aba \
	  logic::knowledge_responsiveness_tests::workspace_held_scan_keeps_input_chat_and_other_root_live_and_excludes_writes \
	  logic::knowledge_responsiveness_tests::workspace_ready_activity_churn_reaches_writable; do \
	 cargo nextest run --locked -p bboxy450-term-mux --lib --target-dir '$(TARGET_DIR)' --test-threads 1 -E "test(=$$witness)"; \
	done

check-workspace-provisioning: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-term-mux --features model --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings

test-workspace-provisioning: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -p bboxy450-term-mux --features model --lib --target-dir '$(TARGET_DIR)' -E 'test(managed_workspace)'; \
	cargo nextest run --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' -E '(binary(it)&test(/^(mcp)::/))&(test(managed_workspace))'

.PHONY: check-python-execute test-python-execute test-python-execute-boundaries test-python-execute-native
check-python-execute: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	cargo clippy --locked -p bboxy450-harness --features acp-agent --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings; \
	cargo clippy --locked -p bboxy450-harness --features acp-agent,test-fixtures --lib --test mcp_client --test acp_launch_context --test formal_models --target-dir '$(TARGET_DIR)' -- -D warnings; \
	cargo clippy --locked -p bboxy450-term-mux --all-targets --target-dir '$(TARGET_DIR)' -- -D warnings; \
	cargo clippy --locked -p bboxy450-term --example python_execute_fixture --target-dir '$(TARGET_DIR)' -- -D warnings

test-python-execute: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-harness --features acp-agent --lib python_execute::tests --target-dir '$(TARGET_DIR)'

test-python-execute-boundaries: test-python-execute
	@set -eu; . ./scripts/cache-env.sh; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-harness --features acp-agent,test-fixtures --test mcp_client --test acp_launch_context --target-dir '$(TARGET_DIR)'
	$(MAKE) test-python-execute-native

test-python-execute-native: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	cargo build --locked -p bboxy450-term --example python_execute_fixture --target-dir '$(TARGET_DIR)'; \
	BBOXY_PYTHON_EXECUTE_FIXTURE='$(abspath $(TARGET_DIR))/debug/examples/python_execute_fixture' cargo nextest run --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' -E '(binary(it)&test(/^(mcp)::/))&(test(python_))&!test(python_chart_artifact)' --run-ignored all

.PHONY: test-wasm-artifacts
test-wasm-artifacts:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo build --locked -p bboxy450-harness --bin bboxy450-harness --target-dir '$(TARGET_DIR)'; \
	BBOXY_HARNESS_TEST_BIN='$(TARGET_ABS)/debug/bboxy450-harness' \
	BBOXY_WASM_TEST_EVIDENCE='$(TARGET_ABS)/wasm-artifacts' \
	  cargo nextest run --locked -p $(APP_PACKAGE) --test it --target-dir '$(TARGET_DIR)' \
	    -E 'test(=swarm_workdir::wasm_artifacts::wasm_artifacts_paint_documents_and_panes)' \
	    --run-ignored only --retries 0 --no-capture

.PHONY: test-chart-artifacts
test-chart-artifacts: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	chart_install=$$(mktemp -d "$${TMPDIR:-/tmp}/bboxy-chart-install.XXXXXX"); \
	trap 'rm -rf -- "$$chart_install"' EXIT; \
	$(MAKE) install-unsigned UNSIGNED_INSTALL_DIR="$$chart_install"; \
	export BBOXY_CHART_TEST_INSTALL="$$chart_install"; \
	env BBOXY_CAPABILITY_FILE=junk BBOXY_GENERATION=junk BBOXY_PROCESS_GENERATION=junk BBOXY_ROLE=junk BBOXY_RUN_DIR=junk BBOXY_SEAT_ID=junk BBOXY_SOCK=junk \
	  cargo nextest run --locked -p bboxy450-harness --lib --target-dir '$(TARGET_DIR)' -E 'test(store) | test(unavailable_chart_runtime)' --retries 0; \
	cargo build --locked -p bboxy450-term --example python_execute_fixture --target-dir '$(TARGET_DIR)'; \
	cargo nextest run --locked -p bboxy450-term-mux --lib --features model --target-dir '$(TARGET_DIR)' -E 'test(artifact)'; \
	BBOXY_PYTHON_EXECUTE_FIXTURE='$(abspath $(TARGET_DIR))/debug/examples/python_execute_fixture' cargo nextest run --locked -p bboxy450-term-mux --test it --target-dir '$(TARGET_DIR)' -E 'test(artifact_mcp) | test(python_chart_artifact)' --run-ignored all --retries 0 --no-capture; \
	cargo nextest run --locked -p bboxy450-term --test it --target-dir '$(TARGET_DIR)' -E 'test(chart_artifact_live_and_pinned_images_paint_in_private_app)' --run-ignored only --retries 0 --no-capture

# C1 consumer join uses the pinned corpus named in .cargo/config.toml [env].
# DREAM_C1_FIXTURES may name the approved producer worktree for development;
# its receipt is explicitly not a final pinned-source join.
.PHONY: test-dream-c1 test-dream-c1-profile prepare-dream-c1 prepare-dream-c1-worker prepare-dream-c1-seat prepare-dream-c1-development diagnose-dream-c1-launch
test-dream-c1-profile:
	@python3 -I scripts/test-dream-c1.py --check-profile-only

# Decision65882 permits ONE launch. Its fixed O_EXCL claim is never retired;
# diagnostics cannot establish ordinary readiness or final runtime conformance.
diagnose-dream-c1-launch: init-submodules
	@set -eu; $(dream_worker_env); \
	BBOXY_DREAM_BUILD_ENTRY=diagnose-dream-c1-launch CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=1 python3 -I scripts/test-dream-c1.py --target '$(TARGET_ABS)' --diagnose-launch

prepare-dream-c1-worker: init-submodules
	@set -eu; $(dream_worker_env); \
	BBOXY_DREAM_BUILD_ENTRY=prepare-dream-c1-worker CARGO_BUILD_JOBS=2 python3 -I scripts/test-dream-c1.py --target '$(TARGET_ABS)' --worker-only

# Decision66076: exact reviewed private copy admission, never a Dream run.
.PHONY: admit-dream-c1-file
admit-dream-c1-file: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_DREAM_BUILD_ENTRY=admit-dream-c1-file CARGO_BUILD_JOBS=2 python3 -I scripts/test-dream-c1.py --target '$(TARGET_DIR)' --admit-file '$(DREAM_C1_ADMIT_FILE)'

prepare-dream-c1-seat: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_DREAM_BUILD_ENTRY=prepare-dream-c1-seat CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=1 python3 -I scripts/test-dream-c1.py --target '$(TARGET_ABS)' --seat-only

prepare-dream-c1-development:
	@python3 -I scripts/test-dream-c1.py --target '$(TARGET_ABS)' --prepare-development --development-source '$(DREAM_C1_DEVELOPMENT_SOURCE)' --development-worker '$(DREAM_C1_DEVELOPMENT_WORKER)'

prepare-dream-c1: init-submodules
	@set -eu; $(dream_worker_env); \
	BBOXY_DREAM_BUILD_ENTRY=prepare-dream-c1 CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=1 python3 -I scripts/test-dream-c1.py --target '$(TARGET_ABS)' --prepare-only

test-dream-c1: init-submodules
	@python3 -I scripts/test-landing.py CargoProfileForwardingTests IgnoredIntegrationTests
	@set -eu; $(dream_worker_env); \
	BBOXY_DREAM_BUILD_ENTRY=test-dream-c1 CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=1 python3 -I scripts/test-dream-c1.py --target '$(TARGET_ABS)'

# Closed Dream reads/feedback, pinned producer codec, private socket and native process.
.PHONY: test-dream-mcp
test-dream-mcp: init-submodules
	@set -eu; . scripts/cache-env.sh; \
	DREAM_READ_FIXTURES='$(abspath crates/bboxy450-harness/tests/fixtures/dream-read)' sh scripts/quarantine-test.sh --locked -p bboxy450-harness-wake-up --test dream_read --test dream_c1 --target-dir '$(TARGET_DIR)'; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-term-proto --test dream_read --target-dir '$(TARGET_DIR)'; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-term-mux --lib dream_read --target-dir '$(TARGET_DIR)'; \
	sh scripts/quarantine-test.sh --locked -p bboxy450-term --test it dream_read --target-dir '$(TARGET_DIR)'

.PHONY: check-den
check-den:
	@set -eu; . ./scripts/cache-env.sh; \
	python3 -I -B scripts/test-kb-record.py; \
	cargo build --locked -p bboxy450-den --bin bboxy450-den --target-dir '$(TARGET_DIR)'; \
	git ls-files -z -- '*.den' ':!:crates/bboxy450-den/tests/unsound/*.den' | xargs -0 '$(TARGET_DIR)/debug/bboxy450-den' check

# Convert ROOT/KIND/**/*.md records to Den beside them: the same (metadata, body),
# so every signature still verifies; the .md goes. DRY_RUN=1 writes nothing.
# Exit 1 when a record is refused. Prose kinds and artifacts are never converted.
.PHONY: convert-kb
convert-kb:
	@set -eu; test -n '$(KIND)' || { echo 'usage: make convert-kb KIND=reports [ROOT=.bboxy] [DRY_RUN=1]' >&2; exit 2; }; \
	. ./scripts/cache-env.sh; \
	cargo build --locked -p bboxy450-term --bin bboxy450-singularity --target-dir '$(TARGET_DIR)'; \
	'$(TARGET_DIR)/debug/bboxy450-singularity' kb-convert --root '$(or $(ROOT),.bboxy)' --kind '$(KIND)' $(if $(DRY_RUN),--dry-run)

# Mirror every tracked .den record to Markdown: beside its source, or under
# DEN_OUT (a GitKB checkout, say) keeping the relative path. The Den source
# travels inside each .md; the .md is a projection, never the record.
.PHONY: render-den
render-den:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo build --locked -p bboxy450-den --bin bboxy450-den --target-dir '$(TARGET_DIR)'; \
	git ls-files -z -- '*.den' ':!:crates/bboxy450-den/tests/*.den' | xargs -0 '$(TARGET_DIR)/debug/bboxy450-den' render --markdown $(if $(DEN_OUT),--out '$(DEN_OUT)')

# Focused incident regression: schema rollback, both historical JSON orders,
# checkpoint integrity, metadata signatures and a real retained shell restart.
# These are correctness fixtures; avoid optimizing the large mux/app test bodies.
DATA_MIGRATION_CARGO = cargo --config 'profile.test.package.bboxy450-term-mux.opt-level=0' --config 'profile.test.package.bboxy450-term.opt-level=0'
.PHONY: test-data-migrations
test-data-migrations: init-submodules
	@python3 -I scripts/test-harness-submodule.py
	@set -eu; . ./scripts/cache-env.sh; \
	$(DATA_MIGRATION_CARGO) nextest run --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib -E 'test(store::) | test(index::tests::) | test(provenance::queries::)' ; \
	$(DATA_MIGRATION_CARGO) nextest run --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --test it -E 'test(=logic::logic_reconnect_keeps_same_supervisor_child_and_exact_screen) | test(/^storage_bus_index::/)'

.PHONY: test-data-migration-models
test-data-migration-models: init-submodules
	@set -eu; . ./scripts/cache-env.sh; \
	BBOXY_DATA_MIGRATION_MODELS='$(abspath $(TARGET_DIR))/data-migration/models' $(DATA_MIGRATION_CARGO) nextest run --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -E 'test(=formal_contracts::selected_data_migration_models)'; \
	cargo clippy --locked -p bboxy450-term-mux --target-dir '$(TARGET_DIR)' --lib --tests -- -D warnings; \
	cargo clippy --locked -p $(APP_PACKAGE) --target-dir '$(TARGET_DIR)' --test it -- -D warnings; \
	sh scripts/qos.sh utility python3 -B -c 'import pathlib,sys; sys.path.insert(0,"scripts"); import formal; target=pathlib.Path(sys.argv[1]).resolve(); root=target/"models"; java,jar,pins=formal.tools(target); rows=[line.split("\t") for line in (root/"manifest.tsv").read_text().splitlines()]; assert {r[0]:r[1] for r in rows} == {"DataMigration":"pass","BrokenDataMigration":"safety","EventLogCheckpoint":"pass","BrokenEventLogCheckpoint":"safety"}; results=[formal.check_model(root,row,set(),java,jar,pins,target) for row in rows]; import json,hashlib; files=["crates/bbt-mux/src/store/sqlite.rs","crates/bbt-mux/src/store/events.rs","crates/bbt-mux/Cargo.toml","crates/bboxy450-term/tests/formal_contracts/event_log_model.rs"]; (target/"evidence.json").write_text(json.dumps({"models":results,"source_hashes":{f:hashlib.sha256(pathlib.Path(f).read_bytes()).hexdigest() for f in files},"tool_pins":pins},indent=2)+"\n")' '$(abspath $(TARGET_DIR))/data-migration'

.PHONY: test-acp-runtime test-wake-runtime
test-acp-runtime:
	$(MAKE) -C crates/bboxy450-harness test-acp-runtime
	$(MAKE) test-wake-runtime
	python3 -I scripts/check-acp-runtime.py
test-wake-runtime:
	@set -eu; . ./scripts/cache-env.sh; \
	cargo nextest run --locked -j2 --target-dir crates/bboxy450-harness/target -p bboxy450-term-mux --test it --lib -E 'test(circuit_) | test(attention_policy) | test(messaging_flow)'; \
	BBOXY_WAKE_FORMAL_OUT="$(CURDIR)/target/wake-formal" cargo nextest run --locked -j2 --target-dir crates/bboxy450-harness/target -p bboxy450-term --test it -E 'test(focused_wake_circuit_parity_export)'

WH_COUNT ?= 2
.PHONY: test-wormhole-e2e test-wormhole-fly
test-wormhole-e2e test-wormhole-fly: build-node
	@set -eu; export BBOXY_CARGO_TARGET_DIR='$(abspath $(TARGET_DIR))/node'; . ./scripts/cache-env.sh; \
	cargo nextest run --locked --target-dir "$$BBOXY_CARGO_TARGET_DIR" -p bboxy450-term-mux --test it -E 'test(wormhole_e2e_)'
	$(MAKE) build-remote TARGET_DIR='$(TARGET_DIR)/node'
	python3 -B scripts/test-wormhole-e2e.py $(TARGET_DIR)/node/debug/bboxy450-singularity $(WH_COUNT) $(if $(filter test-wormhole-fly,$@),target/linux-amd64)

.PHONY: test-grimoire-orient
test-grimoire-orient:
	cargo nextest run -p bboxy450-term-mux --lib -E 'test(grimoire_orient)'

.PHONY: test-grimoire-sources
test-grimoire-sources: init-submodules
	cargo nextest run -p bboxy450-ui -p bboxy450-term -p bboxy450-term-mux --lib -E 'test(grimoire_sources) | test(grimoire_orient)'

.PHONY: test-den
test-den:
	cargo run --quiet -p bboxy450-den -- check docs/den/public/slots.den

.PHONY: test-den-install test-den-distribution
test-den-install:
	cargo build --locked -p bboxy450-den
	python3 -B scripts/test-den-install.py target/debug/bboxy450-den

.PHONY: publish-den-compiler
publish-den-compiler:
	python3 -I scripts/crates-publisher.py --receipt '$(CRATES_PUBLISHER_RECEIPT)' --target '$(abspath $(TARGET_DIR))' --package bboxy450-den

test-den-distribution: test-den-install
	cargo install --locked --path crates/bboxy450-den --root target/den-install --debug --force
	python3 -B scripts/test-den-install.py target/den-install/bin/bboxy450-den

.PHONY: test-grimoire-graph
test-grimoire-graph:
	cargo run --quiet --locked -p bboxy450-den -- graph docs/den/principles/Review.den --bind ReviewedRevision.den docs/den/principles/ReviewedRevision.den | python3 -B scripts/test-grimoire-graph.py
	python3 -B scripts/test-grimoire.py
	python3 -B scripts/test-distill.py

.PHONY: den-paper deploy-den-paper
.PHONY: test-den-atlas
test-den-atlas: test-den
	python3 -B docs/den/atlas.py

den-paper: test-den-atlas
	uv run --no-project --with markdown==3.8.2 python docs/den/build.py

deploy-den-paper: den-paper
	wrangler deploy --config docs/den/wrangler.jsonc

.PHONY: live-desktop
live-desktop:
	sh lab/live/compile.sh

.PHONY: live-image live-boot live-iso
live-image:
	sh lab/live/package.sh
live-boot:
	cd lab/live && python3 verify_iso.py && python3 verify_iso.py --uefi
live-iso:
	python3 lab/live/runner.py
