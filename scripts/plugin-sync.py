#!/usr/bin/env python3
# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-term — https://github.com/bboxy450/bboxy450-term
# License: https://github.com/bboxy450/bboxy450-term/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-term/blob/main/ATTRIBUTION.md
"""Follow one signed plugin release channel. Only stage data, never execute it."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlsplit


def fetch(url, dest, limit):
    response = subprocess.run(["curl", "-q", "--fail", "--silent", "--show-error", "--globoff",
                    "--proto", "=https", "--max-filesize", str(limit), "--max-time", "60",
                    "--output", str(dest), "--write-out", "%{http_code}", "--", url],
                   check=True, stdout=subprocess.PIPE, timeout=65)
    if response.stdout != b"200":
        raise ValueError("expected HTTP 200 without redirects")
    if not 0 < dest.stat().st_size <= limit:
        raise ValueError("invalid download size")


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def sync(base, name, keys, inbox):
    url = urlsplit(base)
    if url.scheme != "https" or not url.hostname or url.username is not None or url.query or url.fragment:
        raise ValueError("expected a public HTTPS release directory")
    if not re.fullmatch(r"bboxy450-term-[a-z0-9_]+-[a-z0-9-]+(?:\.wasm)?", name):
        raise ValueError("expected one plugin filename")
    inbox.mkdir(mode=0o700, parents=True, exist_ok=True)
    if inbox.is_symlink() or inbox.stat().st_uid != os.getuid() or inbox.stat().st_mode & 0o077:
        raise ValueError("expected a private staging directory")
    with tempfile.TemporaryDirectory(dir=inbox) as tmp:
        work = Path(tmp)
        sums = work / "SHA256SUMS"
        sig = work / "SHA256SUMS.asc"
        for path in (sums, sig):
            fetch(f"{base}/{path.name}", path, 1 << 20)
        subprocess.run(["gpgv", "--homedir", tmp, "--keyring", str(keys.resolve(strict=True)),
                        str(sig), str(sums)], check=True, timeout=15)
        pins = [line[:64] for line in sums.read_text(encoding="ascii").splitlines()
                if line[64:] in ("  " + name, " *" + name)]
        if len(pins) != 1 or not re.fullmatch("[0-9a-f]{64}", pins[0]):
            raise ValueError("expected one signed SHA-256 for " + name)
        pin = pins[0]
        folder = inbox / pin
        folder.mkdir(mode=0o700, exist_ok=True)
        if folder.is_symlink():
            raise ValueError("invalid staging path")
        dest = folder / name
        if not dest.exists():
            part = work / name
            fetch(f"{base}/{name}", part, 256 << 20)
            if digest(part) != pin:
                raise ValueError("plugin digest mismatch")
            part.chmod(0o400)
            try:
                os.link(part, dest)
                return dest
            except FileExistsError:
                pass  # An independent fetch may have published the same object.
        if dest.is_symlink() or not dest.is_file() or dest.stat().st_mode & 0o111 or digest(dest) != pin:
            raise ValueError("invalid staged copy")
        return dest


def main(wait=time.sleep):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--follow", action="store_true")
    args = parser.parse_args()
    base = os.environ.get("PLUGIN_CHANNEL", "").rstrip("/")
    name = os.environ.get("PLUGIN_NAME", "")
    keys = Path(os.environ.get("PLUGIN_KEYRING", ""))
    if not keys.is_absolute() or not keys.is_file():
        parser.error("PLUGIN_KEYRING must name a dedicated publisher public keyring")
    inbox = Path.home() / ".bboxy-plugin-inbox"
    last = None
    while True:
        try:
            staged = sync(base, name, keys, inbox)
            if staged != last:
                print("Verified for local review:", staged, flush=True)
            last = staged
        except (OSError, ValueError, subprocess.SubprocessError) as error:
            print("Plugin sync failed:", error, file=sys.stderr)
            if not args.follow:
                return 1
        if not args.follow:
            return 0
        wait(300)


if __name__ == "__main__":
    sys.exit(main())
