// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
// License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
// Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
// Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
#![allow(
    clippy::disallowed_methods,
    reason = "signing recipes run against throwaway fake tools, never a Keychain"
)]
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

const IDENTITY: &str = "3943AF130A015B36824B7FBC86AA672E7B25F3C4";
const REQUIREMENT: &str = "identifier \"com.bboxy450.term\" and anchor apple generic and certificate leaf[subject.OU] = \"UQB3368A84\"";
fn executable(path: &Path, source: &str) {
    fs::write(path, source).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

// Fixture Make commands own their build context; outer test/gate overrides
// cannot choose their target, profile, makefiles or bundle destination.
fn fixture_command(program: &str) -> Command {
    let mut command = Command::new(program);
    for var in [
        "MAKEFLAGS",
        "MFLAGS",
        "MAKELEVEL",
        "MAKEOVERRIDES",
        "MAKEFILES",
        "GNUMAKEFLAGS",
        "TARGET_DIR",
        "PROFILE",
        "BROWSER",
        "BUNDLE",
        "INSTALL_DIR",
        "UNSIGNED_INSTALL_DIR",
        "DIST_DIR",
        "CARGO_TARGET_DIR",
        "BBOXY_CARGO_TARGET_DIR",
        "FIXTURE_FAKE_WORKER_FAIL",
        "FIXTURE_FAKE_WORKER_NO_PROOF",
    ] {
        command.env_remove(var);
    }
    // The fixture stubs cache-env.sh, so provide its Cargo job budget directly.
    command.env("CARGO_BUILD_JOBS", "2");
    command
}

// keeps: decision #315
#[test]
fn native_runner_installs_the_team_requirement_and_reuses_it_on_the_next_run() {
    let root = tempfile::tempdir().unwrap();
    let p = root.path();
    let signer = p.join("codesign");
    let security = p.join("security");
    let binary = p.join("bboxy450-singularity");
    executable(
        &signer,
        r#"#!/usr/bin/env python3
import os,sys,json,pathlib
args=sys.argv[1:];root=pathlib.Path(os.environ['FIXTURE_ROOT'])
with (root/'calls').open('a') as f:f.write(json.dumps(args)+'\n')
if '-d' in args:
 print('designated => '+(os.environ['FIXTURE_REQUIREMENT'] if (root/'current').exists() else 'cdhash H"fixture-old-hash"'))
elif '--force' in args:
 assert args[args.index('--requirements')+1]=='=designated => '+os.environ['FIXTURE_REQUIREMENT']
 assert args[args.index('--identifier')+1]=='com.bboxy450.term'
 (root/'current').write_text('team')
"#,
    );
    executable(
        &security,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' {IDENTITY}\nprintf 'lookup\\n' >> \"$FIXTURE_ROOT/lookups\"\n"
        ),
    );
    executable(
        &binary,
        "#!/bin/sh\nprintf 'ran\\n' >> \"$FIXTURE_ROOT/runs\"\n",
    );
    let script = include_str!("../../../scripts/sign-run.sh")
        .replace("/usr/bin/codesign", signer.to_str().unwrap())
        .replace("/usr/bin/security", security.to_str().unwrap());
    let runner = p.join("runner.sh");
    fs::write(&runner, script).unwrap();
    for _ in 0..2 {
        let output = fixture_command("sh")
            .arg(&runner)
            .arg(&binary)
            .env("FIXTURE_ROOT", p)
            .env("FIXTURE_REQUIREMENT", REQUIREMENT)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let calls: Vec<Vec<String>> = fs::read_to_string(p.join("calls"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        calls
            .iter()
            .filter(|args| args.iter().any(|arg| arg == "--force"))
            .count(),
        1
    );
    assert_eq!(
        fs::read_to_string(p.join("lookups"))
            .unwrap()
            .lines()
            .count(),
        1,
        "matching DR avoids private signing-key lookup"
    );
    assert_eq!(
        fs::read_to_string(p.join("runs")).unwrap().lines().count(),
        2
    );
}

// keeps: task 213 — hostile outer Make context cannot escape private signing fixtures.
#[test]
fn native_bundle_recipe_installs_the_same_requirement_without_real_signing() {
    // Configure only the re-executed test process; never change global env in
    // this parallel test binary. All original recipe assertions run in it.
    let outer = tempfile::tempdir().unwrap();
    let foreign = outer.path().join("outer-target");
    let makefile = outer.path().join("outer.mk");
    fs::write(
        &makefile,
        "$(error inherited MAKEFILES escaped private fixture)\n",
    )
    .unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "native_signing::native_bundle_fixture_child",
            "--ignored",
            "--nocapture",
        ])
        .env("BBOXY_NATIVE_SIGNING_FIXTURE", "1")
        .env(
            "MAKEFLAGS",
            "--eval=$(error inherited MAKEFLAGS escaped private fixture)",
        )
        .env("MFLAGS", "--silent")
        .env("MAKELEVEL", "99")
        .env("MAKEOVERRIDES", "TARGET_DIR=outer-target")
        .env("MAKEFILES", &makefile)
        .env(
            "GNUMAKEFLAGS",
            "--eval=$(error inherited GNUMAKEFLAGS escaped private fixture)",
        )
        .env("TARGET_DIR", &foreign)
        .env("CARGO_TARGET_DIR", &foreign)
        .env("BBOXY_CARGO_TARGET_DIR", &foreign)
        .env("PROFILE", "outside-profile")
        .env("BUNDLE", foreign.join("outside.app"))
        .env("INSTALL_DIR", &foreign)
        .env("UNSIGNED_INSTALL_DIR", &foreign)
        .env("DIST_DIR", &foreign)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "hostile Make-context fixture failed: status={}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !foreign.exists(),
        "fixture wrote into the outer caller's target"
    );
}

#[test]
#[ignore = "owned subprocess; parent supplies the hostile Make environment"]
fn native_bundle_fixture_child() {
    assert_eq!(
        std::env::var("BBOXY_NATIVE_SIGNING_FIXTURE").as_deref(),
        Ok("1")
    );
    let root = tempfile::tempdir().unwrap();
    let p = root.path();
    for dir in [
        "scripts",
        "packaging/macos",
        "crates/bboxy450-term",
        "crates/bboxy450-svg/fonts",
        "target/debug",
        "tools",
    ] {
        fs::create_dir_all(p.join(dir)).unwrap();
    }
    fs::write(p.join("Makefile"), include_str!("../../../Makefile")).unwrap();
    // Preserve the Makefile's real recipe dispatcher inside this private tree.
    fs::write(
        p.join("scripts/qos.sh"),
        include_str!("../../../scripts/qos.sh"),
    )
    .unwrap();
    fs::write(
        p.join("scripts/cache-env.sh"),
        "# isolated fake build tools\n",
    )
    .unwrap();
    fs::write(
        p.join("scripts/licenses.sh"),
        "#!/bin/sh\nset -eu\nfor name in LICENSE NOTICE ATTRIBUTION.md LICENSE-MIT LICENSE-APACHE; do test -s \"$name\"; done\nprintf 'checked\\n' >> \"$FIXTURE_ROOT/license-checks\"\n",
    )
    .unwrap();
    fs::write(
        p.join("crates/bboxy450-term/Cargo.toml"),
        "[package]\nversion='0.1.0'\n",
    )
    .unwrap();
    // The bundle recipe delegates identity discovery to this helper. Stub the
    // boundary so this private fixture cannot reach the operator's Keychain.
    fs::write(
        p.join("scripts/signing-identity.sh"),
        "#!/bin/sh\nset -eu\ntest \"$1\" = UQB3368A84\nprintf 'lookup\\n' >> \"$FIXTURE_ROOT/lookups\"\ntest -z \"${FIXTURE_NO_IDENTITY:-}\" || exit 1\nprintf '%s\\n' fixture-only-identity\n",
    )
    .unwrap();
    fs::write(
        p.join("scripts/bundle-macos.sh"),
        include_str!("../../../scripts/bundle-macos.sh"),
    )
    .unwrap();
    fs::write(
        p.join("scripts/bundle-browser.sh"),
        include_str!("../../../scripts/bundle-browser.sh"),
    )
    .unwrap();
    let contents = p.join("target/debug/Singularity.app/Contents");
    let stale = contents.join("Frameworks/Chromium Embedded Framework.framework");
    fs::create_dir_all(&stale).unwrap();
    fs::create_dir_all(contents.join("Resources")).unwrap();
    fs::write(
        contents.join("Resources/CEF-LICENSE.txt"),
        "stale browser notice",
    )
    .unwrap();
    for name in ["Info.plist", "bboxy.icns"] {
        fs::write(p.join("packaging/macos").join(name), "fixture").unwrap();
    }
    for name in [
        "LICENSE",
        "NOTICE",
        "ATTRIBUTION.md",
        "LICENSE-MIT",
        "LICENSE-APACHE",
        "crates/bboxy450-svg/fonts/manifest.json",
        "crates/bboxy450-svg/fonts/SourceSans3-Regular.ttf",
        "crates/bboxy450-svg/fonts/SourceSans3-Bold.ttf",
        "crates/bboxy450-svg/fonts/LICENSE.md",
        "crates/bboxy450-svg/chart_export.py",
    ] {
        fs::write(p.join(name), format!("fixture {name}")).unwrap();
    }
    // Use Mach-O markers for the binaries the recipe never executes.
    let mach_o_magic = [0xcf, 0xfa, 0xed, 0xfe];
    let write_code = |path: &Path, marker: &[u8]| {
        fs::write(path, [mach_o_magic.as_slice(), marker].concat()).unwrap();
    };
    write_code(&p.join("target/debug/bboxy450-singularity"), b"fixture binary");
    // Keep downloads and host caches out of the private signing fixture.
    for (script, name) in [("mail", "bboxy-mail"), ("whisper", "whisper-cli")] {
        write_code(&p.join("tools").join(name), name.as_bytes());
        fs::write(
            p.join(format!("scripts/bundle-{script}.sh")),
            format!(r#"set -eu
file="$2/Contents/MacOS/{name}"
case "$1" in
    copy) cp "$FIXTURE_ROOT/tools/{name}" "$file" && chmod +x "$file" ;;
    check) test -x "$file" ;;
    *) exit 2 ;;
esac
"#),
        )
        .unwrap();
    }
    // The recipe runs only the helper's engine probe before signing.
    let helper = p.join("target/debug/bboxy450-servitor");
    executable(
        &helper,
        r#"#!/bin/sh
test "$#" = 1 && test "$1" = --engine || exit 64
echo cranelift
"#,
    );
    fs::write(p.join("target/debug/bboxy450-harness"), "fixture harness").unwrap();
    write_code(
        &p.join("target/debug/bboxy450-term-event_sink-wasm"),
        b"fixture event sink",
    );
    write_code(&p.join("target/debug/bboxy450-term-wasm"), b"fixture wasm");
    write_code(
        &p.join("target/debug/bboxy450-term-remote"),
        b"fixture remote",
    );
    // Private recipe seam only: these bytes are deliberately neither an
    // executable worker nor a production Dream provisioning receipt.
    let fake_worker = p.join("tools/private-fake-canonical-worker.txt");
    let fake_proof = p.join("tools/private-fake-canonical-worker-proof.json");
    write_code(
        &fake_worker,
        b"PRIVATE FAKE canonical worker for native_signing recipe tests; NEVER EXECUTE\n",
    );
    fs::write(
        &fake_proof,
        serde_json::to_vec(&serde_json::json!({
            "schema":"private.native-signing.fake-worker-proof/1",
            "private_fake":true,"runtime_conformance":false,"authorizes_worker":false,
            "project":"https://github.com/bboxy450/bboxy450-singularity",
            "policy":"https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md"
        }))
        .unwrap(),
    )
    .unwrap();
    executable(
        &p.join("scripts/test-dream-c1.py"),
        r#"#!/usr/bin/env python3
# PRIVATE FAKE build/proof seam: no Cargo, worker, source inspection or signing.
# Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
# License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
import json,os,pathlib,shutil,sys
root=pathlib.Path(os.environ['FIXTURE_ROOT']).resolve()
args=sys.argv[1:]
assert len(args)==3 and args[0]=='--target' and args[2]=='--worker-only', args
assert sys.orig_argv[1:3]==['-I','scripts/test-dream-c1.py'], sys.orig_argv
target=pathlib.Path(args[1])
assert target.is_absolute() and target.resolve()==root/'target', args
assert pathlib.Path.cwd().resolve()==root
assert os.environ['BBOXY_DREAM_BUILD_ENTRY']=='bundle-files'
assert os.environ['CARGO_BUILD_JOBS']=='2'
assert os.environ.get('PROFILE')!='outside-profile'
for name in ('TARGET_DIR','CARGO_TARGET_DIR','BBOXY_CARGO_TARGET_DIR'):
 if os.environ.get(name): assert pathlib.Path(os.environ[name]).resolve()==target.resolve(), name
failed=os.environ.get('FIXTURE_FAKE_WORKER_FAIL')=='1'
without_proof=os.environ.get('FIXTURE_FAKE_WORKER_NO_PROOF')=='1'
worker=target/'release/bboxy450-harness'
proof=worker.with_suffix('.dream-c1.json')
row={'private_fake':True,'runtime_conformance':False,'actual_worker_executed':False,
     'entry':os.environ['BBOXY_DREAM_BUILD_ENTRY'],'argv':args,'target':str(target),
     'cwd':str(pathlib.Path.cwd()),'build_jobs':os.environ['CARGO_BUILD_JOBS'],
     'worker':str(worker),'proof':str(proof),'proof_present':not failed and not without_proof,
     'exit_code':73 if failed else 0}
if not failed:
 worker.parent.mkdir(parents=True,exist_ok=True)
 shutil.copyfile(root/'tools/private-fake-canonical-worker.txt',worker)
 if without_proof: proof.unlink(missing_ok=True)
 else: shutil.copyfile(root/'tools/private-fake-canonical-worker-proof.json',proof)
with (root/'fake-worker-build-calls').open('a') as output:
 output.write(json.dumps(row)+'\n')
if failed:
 print('PRIVATE FAKE canonical worker build refused: 73',file=sys.stderr)
 sys.exit(73)
"#,
    );
    for (name, body) in [
        ("uname", "printf 'Darwin\\n'".to_string()),
        ("security", "printf 'lookup\\n' >> \"$FIXTURE_ROOT/lookups\"; test -z \"${FIXTURE_NO_IDENTITY:-}\" || exit 0; printf '%s\\n' fixture-only-identity".into()),
        ("cargo", "exit 0".into()),
        ("cargo-nextest", "# PRIVATE FAKE availability only; no installation\nexit 0".into()),
        ("kache", "# PRIVATE FAKE availability only; no daemon or cache\nexit 0".into()),
        ("plutil", "if [ \"$1\" = -insert ] && [ \"$2\" = BBOXYHarnessRevision ]; then test \"$4\" = fixture-harness-revision || exit 31; printf '%s' \"$4\" > \"$FIXTURE_ROOT/harness-revision\"; fi".into()),
        ("git", "case \"$1\" in rev-list) printf '17\\n' ;; rev-parse) printf 'fixture-revision\\n' ;; -C) test \"$2\" = crates/bboxy450-harness && test \"$3\" = rev-parse && test \"$4\" = HEAD || exit 2; printf 'fixture-harness-revision\\n' ;; diff) exit 0 ;; *) exit 2 ;; esac".into()),
    ] {
        executable(&p.join("tools").join(name), &format!("#!/bin/sh\n{body}\n"));
    }
    executable(
        &p.join("tools/codesign"),
        r#"#!/usr/bin/env python3
import os,sys,json,pathlib
with (pathlib.Path(os.environ['FIXTURE_ROOT'])/'calls').open('a') as f:f.write(json.dumps(sys.argv[1:])+'\n')
"#,
    );
    let release_worker = p.join("target/release/bboxy450-harness");
    let release_proof = p.join("target/release/bboxy450-harness.dream-c1.json");
    let contents = p.join("target/debug/Singularity.app/Contents");
    let macos = contents.join("MacOS");
    let packaged_worker = macos.join("bboxy450-harness");
    let packaged_proof = contents.join("Resources/bboxy450-harness.dream-c1.json");
    let stale_proof = macos.join("bboxy450-harness.dream-c1.json");
    fs::create_dir_all(&macos).unwrap();
    fs::copy(&fake_proof, &stale_proof).unwrap();
    assert!(!release_worker.exists());
    assert!(!release_proof.exists());
    let output = fixture_command("sh")
        .arg(p.join("scripts/bundle-macos.sh"))
        .env(
            "PATH",
            format!(
                "{}:{}",
                p.join("tools").display(),
                std::env::var("PATH").unwrap()
            ),
        )
        .env("CARGO_TARGET_DIR", p.join("target"))
        .env("FIXTURE_ROOT", p)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !stale.exists(),
        "browser-disabled bundle clears stale Chromium"
    );
    assert!(!contents.join("Resources/CEF-LICENSE.txt").exists());
    let calls: Vec<Vec<String>> = fs::read_to_string(p.join("calls"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(calls.len(), 9);
    let child = &calls[0];
    assert_eq!(
        p.join(child.last().unwrap()),
        macos.join("bboxy450-servitor")
    );
    for pair in [
        ["--sign", "fixture-only-identity"],
        ["--options", "runtime"],
        ["--entitlements", "packaging/macos/servitor.entitlements"],
    ] {
        assert!(child.windows(2).any(|args| args == pair), "{child:?}");
    }
    // Every loose executable carries the hardened runtime before the app is
    // sealed; notarization (scripts/notarize.sh) requires it.
    for (call, name) in calls[1..5].iter().zip([
        "bboxy-mail",
        "whisper-cli",
        "bboxy450-harness",
        "bboxy450-term-remote",
    ]) {
        assert_eq!(p.join(call.last().unwrap()), macos.join(name));
        assert!(call.windows(2).any(|args| args == ["--sign", "fixture-only-identity"]));
        assert!(call.windows(2).any(|args| args == ["--options", "runtime"]));
    }
    // The WASM runners compile to native code at run time, as the servitor does.
    for (call, name) in calls[5..7]
        .iter()
        .zip(["bboxy450-term-event_sink-wasm", "bboxy450-term-wasm"])
    {
        assert_eq!(p.join(call.last().unwrap()), macos.join(name));
        for pair in [
            ["--sign", "fixture-only-identity"],
            ["--options", "runtime"],
            ["--entitlements", "packaging/macos/servitor.entitlements"],
        ] {
            assert!(call.windows(2).any(|args| args == pair), "{call:?}");
        }
    }
    let signed = &calls[7];
    let entitlements: Vec<_> = signed
        .windows(2)
        .filter(|pair| pair[0] == "--entitlements")
        .map(|pair| pair[1].as_str())
        .collect();
    assert_eq!(entitlements, ["packaging/macos/voice.entitlements"]);
    let policy = include_str!("../../../packaging/macos/voice.entitlements");
    assert_eq!(policy.matches("<key>").count(), 1);
    assert!(policy.contains("<key>com.apple.security.device.audio-input</key>\n    <true/>"));
    let sign_at = signed.iter().position(|arg| arg == "--sign").unwrap();
    assert_eq!(signed[sign_at + 1], "fixture-only-identity");
    let at = signed
        .iter()
        .position(|arg| arg == "--requirements")
        .unwrap();
    assert_eq!(signed[at + 1], format!("=designated => {REQUIREMENT}"));
    assert!(calls[8].iter().any(|arg| arg == "--verify"));
    assert!(
        p.join("target/debug/Singularity.app/Contents/MacOS/bboxy450-singularity")
            .is_file()
    );
    assert!(
        p.join("target/debug/Singularity.app/Contents/MacOS/bboxy450-harness")
            .is_file(),
        "bundle ships the harness beside the app binary"
    );
    assert_eq!(
        fs::read(p.join("target/debug/Singularity.app/Contents/Resources/chart_export.py"))
            .unwrap(),
        fs::read(p.join("crates/bboxy450-svg/chart_export.py")).unwrap()
    );
    assert_eq!(
        fs::read(&release_worker).unwrap(),
        fs::read(&fake_worker).unwrap()
    );
    assert_eq!(
        fs::read(&packaged_worker).unwrap(),
        fs::read(&release_worker).unwrap()
    );
    assert_ne!(
        fs::read(&packaged_worker).unwrap(),
        fs::read(p.join("target/debug/bboxy450-harness")).unwrap(),
        "debug app packaging uses the canonical release sibling, not the old debug decoy"
    );
    assert_eq!(
        fs::read(&release_proof).unwrap(),
        fs::read(&fake_proof).unwrap()
    );
    assert_eq!(
        fs::read(&packaged_proof).unwrap(),
        fs::read(&release_proof).unwrap()
    );
    assert!(
        !stale_proof.exists(),
        "rebuild must remove the old JSON from MacOS"
    );
    let compatibility_link = macos.join("bboxy450-term");
    assert_eq!(
        fs::read_link(&compatibility_link).unwrap(),
        Path::new("bboxy450-singularity")
    );
    let mut code_names: Vec<_> = fs::read_dir(&macos)
        .unwrap()
        .map(Result::unwrap)
        .filter(|entry| entry.path() != compatibility_link)
        .map(|entry| {
            assert!(entry.file_type().unwrap().is_file(), "{:?}", entry.path());
            let bytes = fs::read(entry.path()).unwrap();
            if entry.path() == macos.join("bboxy450-servitor") {
                assert_eq!(bytes, fs::read(&helper).unwrap());
            } else {
                assert!(
                    bytes.starts_with(&mach_o_magic),
                    "non-Mach-O artifact in {:?}",
                    entry.path()
                );
            }
            entry.file_name().into_string().unwrap()
        })
        .collect();
    code_names.sort();
    assert_eq!(
        code_names,
        [
            "bboxy-mail",
            "bboxy450-harness",
            "bboxy450-servitor",
            "bboxy450-singularity",
            "bboxy450-term-event_sink-wasm",
            "bboxy450-term-remote",
            "bboxy450-term-wasm",
            "whisper-cli"
        ]
    );
    let worker_calls = || {
        fs::read_to_string(p.join("fake-worker-build-calls"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>()
    };
    let preparation = worker_calls();
    assert_eq!(preparation.len(), 1);
    let first = &preparation[0];
    assert_eq!(first["private_fake"], true);
    assert_eq!(first["runtime_conformance"], false);
    assert_eq!(first["actual_worker_executed"], false);
    assert_eq!(first["entry"], "bundle-files");
    assert_eq!(first["build_jobs"], "2");
    assert_eq!(first["argv"].as_array().unwrap().len(), 3);
    assert_eq!(first["argv"][0], "--target");
    assert_eq!(first["argv"][1], first["target"]);
    assert_eq!(first["argv"][2], "--worker-only");
    assert!(Path::new(first["target"].as_str().unwrap()).is_absolute());
    for (field, expected) in [
        ("target", p.join("target")),
        ("cwd", p.to_path_buf()),
        ("worker", release_worker.clone()),
        ("proof", release_proof.clone()),
    ] {
        assert_eq!(
            Path::new(first[field].as_str().unwrap())
                .canonicalize()
                .unwrap(),
            expected.canonicalize().unwrap(),
            "fake canonical preparation {field} stays inside its owned fixture"
        );
    }
    assert_eq!(first["exit_code"], 0);
    assert_eq!(first["proof_present"], true);
    assert_eq!(
        fs::read_to_string(p.join("harness-revision")).unwrap(),
        "fixture-harness-revision"
    );
    for name in [
        "LICENSE",
        "NOTICE",
        "ATTRIBUTION.md",
        "LICENSE-MIT",
        "LICENSE-APACHE",
    ] {
        assert_eq!(
            fs::read(
                p.join("target/debug/Singularity.app/Contents/Resources")
                    .join(name)
            )
            .unwrap(),
            fs::read(p.join(name)).unwrap(),
            "bundle preserves {name} bytes"
        );
    }
    assert_eq!(
        fs::read_to_string(p.join("license-checks")).unwrap(),
        "checked\n"
    );
    let path = format!(
        "{}:{}",
        p.join("tools").display(),
        std::env::var("PATH").unwrap()
    );
    let refused = fixture_command("make")
        .arg("bundle")
        .arg("PROFILE=debug")
        .current_dir(p)
        .env("PATH", &path)
        .env("FIXTURE_ROOT", p)
        .env("FIXTURE_NO_IDENTITY", "1")
        .output()
        .unwrap();
    assert!(
        !refused.status.success(),
        "signed bundle must fail without the approved identity"
    );
    assert_eq!(
        fs::read_to_string(p.join("calls")).unwrap().lines().count(),
        9,
        "failed signed build must not fall back to ad-hoc signing"
    );
    let lookups = fs::read_to_string(p.join("lookups")).unwrap();
    let unsigned = fixture_command("make")
        .arg("bundle-unsigned")
        .current_dir(p)
        .env("PATH", &path)
        .env("FIXTURE_ROOT", p)
        .env("FIXTURE_NO_IDENTITY", "1")
        .env("FIXTURE_FAKE_WORKER_NO_PROOF", "1")
        .output()
        .unwrap();
    assert!(
        unsigned.status.success(),
        "{}",
        String::from_utf8_lossy(&unsigned.stderr)
    );
    assert_eq!(
        fs::read_to_string(p.join("lookups")).unwrap(),
        lookups,
        "unsigned tests never look up the private signing identity"
    );
    let calls: Vec<Vec<String>> = fs::read_to_string(p.join("calls"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(calls.len(), 11);
    let at = calls[9].iter().position(|arg| arg == "--sign").unwrap();
    assert_eq!(calls[9][at + 1], "-");
    assert_eq!(
        fs::read(&packaged_worker).unwrap(),
        fs::read(&fake_worker).unwrap()
    );
    assert!(
        !release_proof.exists() && !packaged_proof.exists(),
        "optional proof omission removes a previously packaged sidecar"
    );
    let preparation = worker_calls();
    assert_eq!(preparation.len(), 3);
    assert_eq!(preparation[2]["exit_code"], 0);
    assert_eq!(preparation[2]["proof_present"], false);
    for args in &calls[7..] {
        assert_eq!(
            p.join(args.last().unwrap()),
            p.join("target/debug/Singularity.app"),
            "every signer/verification call stays in the private fixture bundle"
        );
    }
    let before_failure = fs::read(p.join("calls")).unwrap();
    let artifact_before_failure = fs::read(&release_worker).unwrap();
    let bundled_before_failure = fs::read(&packaged_worker).unwrap();
    let failed_preparation = fixture_command("make")
        .arg("bundle-unsigned")
        .current_dir(p)
        .env("PATH", &path)
        .env("FIXTURE_ROOT", p)
        .env("FIXTURE_FAKE_WORKER_FAIL", "1")
        .output()
        .unwrap();
    assert_eq!(failed_preparation.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&failed_preparation.stderr)
            .contains("PRIVATE FAKE canonical worker build refused: 73"),
        "failure must come from the actual fake canonical preparation command"
    );
    assert_eq!(fs::read(p.join("calls")).unwrap(), before_failure);
    assert_eq!(fs::read(&release_worker).unwrap(), artifact_before_failure);
    assert_eq!(fs::read(&packaged_worker).unwrap(), bundled_before_failure);
    assert!(!release_proof.exists() && !packaged_proof.exists());
    assert_eq!(fs::read_to_string(p.join("lookups")).unwrap(), lookups);
    let preparation = worker_calls();
    assert_eq!(preparation.len(), 4);
    assert_eq!(preparation[3]["exit_code"], 73);
    assert_eq!(preparation[3]["actual_worker_executed"], false);
    executable(&helper, "#!/bin/sh\necho pulley\n");
    let interpreted = fixture_command("make")
        .arg("bundle-unsigned")
        .current_dir(p)
        .env("PATH", &path)
        .env("FIXTURE_ROOT", p)
        .output()
        .unwrap();
    assert!(!interpreted.status.success());
    assert!(String::from_utf8_lossy(&interpreted.stderr).contains("helper must run Cranelift"));
    assert_eq!(fs::read(p.join("calls")).unwrap(), before_failure);
    assert_eq!(worker_calls().len(), 4);
    fs::remove_file(p.join("ATTRIBUTION.md")).unwrap();
    let calls_before = fs::read(p.join("calls")).unwrap();
    let worker_calls_before = fs::read(p.join("fake-worker-build-calls")).unwrap();
    let missing = fixture_command("make")
        .arg("bundle-unsigned")
        .current_dir(p)
        .env("PATH", &path)
        .env("FIXTURE_ROOT", p)
        .output()
        .unwrap();
    assert!(
        !missing.status.success(),
        "missing attribution stops bundling before signing"
    );
    assert_eq!(fs::read(p.join("calls")).unwrap(), calls_before);
    assert_eq!(
        fs::read(p.join("fake-worker-build-calls")).unwrap(),
        worker_calls_before,
        "missing attribution also prevents canonical worker preparation"
    );
}
