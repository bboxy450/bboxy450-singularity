#!/usr/bin/env python3
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# Copyright 2026 Boxy (bboxy450) and contributors
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
import plistlib
from pathlib import Path
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parent.parent
PRODUCT = "bboxy450-singularity"
PREVIOUS = "bboxy450-term"
HELPER = ROOT / "scripts/app-bundle.sh"


def bundle_path(operation, path):
    return Path(subprocess.check_output(["sh", HELPER, operation, path], text=True).rstrip("\n"))


with (ROOT / "packaging/macos/Info.plist").open("rb") as file:
    current_info = plistlib.load(file)

for key in ("CFBundleName", "CFBundleDisplayName", "CFBundleExecutable"):
    assert current_info[key] == (PRODUCT if key == "CFBundleExecutable" else "Singularity"), (key, current_info[key])
assert current_info["CFBundleIdentifier"] == "com.bboxy450.term"
with (ROOT / "crates/bboxy450-term/Cargo.toml").open("rb") as file:
    manifest = tomllib.load(file)
assert any(binary["name"] == PRODUCT for binary in manifest["bin"]), manifest["bin"]

with tempfile.TemporaryDirectory(prefix="singularity branding ") as directory:
    root = Path(directory)
    fresh = root / "Singularity.app"
    existing = root / f"{PREVIOUS}.app"
    assert bundle_path("installed", root) == fresh
    interim = root / f"{PRODUCT}.app"
    (interim / "Contents").mkdir(parents=True)
    assert bundle_path("installed", root) == interim
    interim.rename(existing)
    legacy_contents = existing / "Contents"
    assert legacy_contents.is_dir()
    info_file = legacy_contents / "Info.plist"
    info_file.write_bytes(plistlib.dumps({**current_info, "CFBundleExecutable": PREVIOUS}))
    inode = existing.stat().st_ino
    assert bundle_path("installed", root) == existing
    assert bundle_path("executable", existing) == legacy_contents / "MacOS" / PREVIOUS
    info_file.write_bytes(plistlib.dumps(current_info))
    assert bundle_path("installed", root) == existing and existing.stat().st_ino == inode
    assert bundle_path("executable", existing) == legacy_contents / "MacOS" / PRODUCT
    fresh.mkdir()
    assert bundle_path("installed", root) == fresh
    info_file.write_bytes(plistlib.dumps({**current_info, "CFBundleExecutable": "../unexpected"}))
    refused = subprocess.run(["sh", HELPER, "executable", existing], capture_output=True)
    assert refused.returncode == 2 and refused.stdout == b"", refused

print("branding: fresh install, existing bundle, old/new executable, and invalid executable passed")
