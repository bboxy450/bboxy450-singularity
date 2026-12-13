# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Read the paired Worker API with Python's standard MIME decoder."""
import base64
import hashlib
import json
import os
import re
import sys
from email import policy
from email.parser import BytesParser
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import HTTPRedirectHandler, Request, build_opener

ROOT = Path.home() / ".config/bboxy-mail"
NAME = re.compile(r"[a-z0-9][a-z0-9_-]{0,62}")
DEFAULT = Path(os.environ.get("BBOXY_MAIL_CONFIG") or ROOT / "profile.json")
MAX_MAIL = 8 * 1024 * 1024


class Direct(HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def number(value, minimum=0):
    if type(value) is not int or not minimum <= value <= 4294967295:
        raise ValueError
    return value


def read(tool, args):
    if tool == "mail_list" and not args:
        names = sorted(p.stem for p in (ROOT / "profiles").glob("*.json")
                       if NAME.fullmatch(p.stem) and p.stem != "default" and p.is_file())
        return {"mailboxes": (["default"] if DEFAULT.is_file() else []) + names}
    name = args.pop("mailbox", "default")
    if not NAME.fullmatch(name):
        raise ValueError
    path = DEFAULT if name == "default" else ROOT / "profiles" / (name + ".json")
    profile = json.loads(path.read_bytes())
    origin = profile["url"].rstrip("/")
    if not re.fullmatch(r"https://[a-zA-Z0-9.-]+(:[0-9]+)?", origin):
        raise ValueError
    route = "info"
    if tool == "mail_inbox":
        route = "messages"
        if "before" in args:
            route += "?before=" + str(number(args.pop("before"), 1))
    elif tool in ("mail_read", "mail_attachment"):
        uid = number(args.pop("uid"), 1)
        route = f"messages/{uid}/raw"
        if tool == "mail_attachment":
            index = number(args.pop("index"))
            offset = number(args.pop("offset", 0))
    elif tool != "mail_info":
        raise ValueError
    if args:
        raise ValueError
    request = Request(origin + "/v1/" + route, headers={
        "Authorization": "Bearer " + profile["token"], "User-Agent": "bboxy-mail-mcp"})
    with build_opener(Direct).open(request, timeout=10) as response:
        raw = response.read(MAX_MAIL + 1)
    if len(raw) > MAX_MAIL:
        raise ValueError
    if tool in ("mail_info", "mail_inbox"):
        return {**json.loads(raw), "mailbox": name}
    msg = BytesParser(policy=policy.default).parsebytes(raw)
    result = {"mailbox": name, "uid": uid}
    attachments = []
    for part in msg.walk():
        if part.is_multipart() or not (part.is_attachment() or part.get_filename()):
            continue
        data = part.get_payload(decode=True) or b""
        meta = {"index": len(attachments), "name": str(part.get_filename() or "")[:256],
                "type": part.get_content_type(), "bytes": len(data),
                "sha256": hashlib.sha256(data).hexdigest()}
        if tool == "mail_attachment" and index == len(attachments):
            if offset > len(data):
                raise ValueError
            chunk = data[offset:offset + 49152]
            end = offset + len(chunk)
            return {**result, **meta, "offset": offset, "next_offset": end if end < len(data) else None,
                    "base64": base64.b64encode(chunk).decode("ascii")}
        attachments.append(meta)
    if tool == "mail_attachment":
        raise IndexError
    body = msg.get_body(preferencelist=("plain", "html"))
    text = body.get_content() if body else ""
    return {**result, **{k: str(msg.get(k, ""))[:1024] for k in ("from", "to", "subject", "date")},
            "text": text[:32768], "truncated": len(text) > 32768, "attachments": attachments}


if __name__ == "__main__":
    try:
        print(json.dumps(read(sys.argv[1], json.loads(sys.argv[2])), ensure_ascii=False))
    except HTTPError as exc:
        print(json.dumps({"error": f"Mailbox returned HTTP {exc.code}"}))
        sys.exit(1)
    except FileNotFoundError:
        print(json.dumps({"error": "Mailbox profile missing. Check mail_list."}))
        sys.exit(1)
    except IndexError:
        print(json.dumps({"error": "Attachment index missing"}))
        sys.exit(1)
    except (ValueError, TypeError, KeyError, OSError, LookupError):
        print(json.dumps({"error": "Check mail arguments, profile and Worker availability"}))
        sys.exit(1)
