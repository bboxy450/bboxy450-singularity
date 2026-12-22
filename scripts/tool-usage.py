#!/usr/bin/env python3
"""Count shell programs and MCP tools in bboxy Python and Codex code-mode records.

Code-reading share compares bboxy_code calls with source-reading shell
programs at the start of a pipeline. The top list includes downstream programs.

bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
LicenseRef-bboxy450-Software-License-1.0-Draft; retain accurate source credit on reuse.
Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""
import argparse
import collections
import fnmatch
import glob
import json
import os
import re
import shlex
import time
from pathlib import Path

PUNCTUATION = ";&|()`"
PREFIXES = {"env", "nohup", "time", "command", "exec", "sudo", "nice", "timeout"}
SHELL_WORDS = {"if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac", "!", "{", "}"}
CODE_READING = {"rg", "grep", "git grep", "sed", "cat", "nl", "find", "fd"}

# Match literal calls in Codex exec input, skipping strings and comments in JS.
JS_STRING = r'''"(?:\\[\s\S]|[^"\\])*"|'(?:\\[\s\S]|[^'\\])*'|`(?:\\[\s\S]|[^`\\])*`'''
CODEX_CALL = re.compile(
    rf"\btools\.(?:mcp__bboxy_code__(?P<tool>\w+)\s*\("
    rf"|exec_command\s*\(\s*\{{\s*cmd\s*:\s*(?P<command>{JS_STRING})(?=\s*[,}}]))"
    rf"|{JS_STRING}|//[^\n]*|/\*[\s\S]*?\*/"
)
JS_ESCAPE = re.compile(r"\\(\r\n|[\s\S])|\$\{")
JS_ESCAPES = {"n": "\n", "r": "\r", "t": "\t", "\n": "", "\r": "", "\r\n": ""}


def programs(line):
    """Yield each shell program and whether it starts its pipeline."""
    lexer = shlex.shlex(line, posix=True, punctuation_chars=PUNCTUATION)
    lexer.whitespace_split = True
    lexer.commenters = ""
    try:
        words = list(lexer)
    except ValueError:  # unbalanced quotes: count the first word only
        words = line.split()[:1]
    start, pipeline_head = True, True
    for i, word in enumerate(words):
        if word and all(char in PUNCTUATION for char in word):
            start = True
            pipeline_head = word not in {"|", "|&"}
            continue
        if not start:
            continue
        if word in SHELL_WORDS or "=" in word.split("/")[0] or word in PREFIXES or word.isdigit():
            continue
        start = False
        if word == "cd":
            continue
        name = os.path.basename(word)
        if name == "git" and i + 1 < len(words) and words[i + 1] == "grep":
            name = "git grep"
        yield name, pipeline_head


def count_shell(calls, reading, line):
    for name, pipeline_head in programs(line):
        key = f"sh {name}"
        calls[key] += 1
        if pipeline_head and name in CODE_READING:
            reading[key] += 1


def recent_files(root, pattern, since):
    for path in glob.iglob(os.path.join(os.path.expanduser(root), pattern), recursive=True):
        try:
            if os.path.getmtime(path) >= since:
                yield path
        except OSError:
            continue


MCP = re.compile(r"(?:mcp__|mcp\.)?(bboxy(?:_code|_python)?)(?:__|: *|\.)([a-z][a-z0-9_]*)")


class Review:
    """One session votes once for reach, even across direct and nested calls."""

    def __init__(self, now):
        self.now = now
        self.counts = collections.defaultdict(collections.Counter)
        self.sessions = collections.defaultdict(set)
        self.last = {}
        self.skipped = 0

    def add(self, name, session, stamp, status):
        if not MCP.fullmatch(name):
            return
        outcome = ("ok" if status in ("succeeded", "completed") else
                   "failed" if status == "failed" else "unknown")
        counts = self.counts[name]
        counts[outcome] += 1
        counts["recent"] += stamp >= self.now - 7 * 86400
        self.sessions[name].add(session)
        self.last[name] = max(stamp, self.last.get(name, 0))

    def direct(self, root, since):
        for path in recent_files(root, "*.jsonl", since):
            try:
                with open(path, "rb") as stream:
                    for line in stream:
                        if b"item_completed" not in line or b"tool_call" not in line:
                            continue
                        try:
                            row = json.loads(line)
                        except ValueError:
                            self.skipped += 1
                            continue
                        event = row.get("event") if isinstance(row, dict) else None
                        if not isinstance(event, dict) or event.get("type") != "item_completed":
                            continue
                        body = event.get("body")
                        if not isinstance(body, dict) or body.get("kind") != "tool_call":
                            continue
                        match = MCP.fullmatch(str(body.get("name")))
                        if not match:
                            continue
                        stamp = row.get("ts_ms")
                        if type(stamp) is not int:
                            self.skipped += 1
                            continue
                        if stamp / 1000 >= since:
                            status = event.get("status")
                            if isinstance(status, dict):
                                status = status.get("status")
                            self.add(".".join(match.groups()), Path(path).stem, stamp / 1000, status)
            except OSError:
                self.skipped += 1

    def rows(self, catalog, literals, verdicts=()):
        for name in sorted(self.counts.keys() | catalog | literals.keys()):
            c = self.counts[name]
            reach = len(self.sessions[name])
            calls = c["ok"] + c["failed"] + c["unknown"]
            if not calls:
                action = "source" if literals[name] else "unseen"
            elif not c["recent"]:
                action = "dormant"
            elif c["failed"] >= 2 and c["failed"] * 4 >= c["ok"] + c["failed"]:
                action = "adjust"
            elif reach >= 2:
                action = "repeated"
            else:
                action = "trial"
            # A recorded verdict ends the review of a quiet tool; failures still show.
            verdict = next((text for pattern, text in verdicts if fnmatch.fnmatchcase(name, pattern)), None)
            if verdict and action in ("dormant", "unseen"):
                action = "decided"
            yield dict(tool=name, verdict=verdict, codex_literals=literals[name], review=action, sessions=reach, calls=calls,
                       recent=c["recent"], ok=c["ok"], failed=c["failed"], unknown=c["unknown"],
                       days_ago=int((self.now - self.last[name]) / 86400) if calls else None,
                       listed=name in catalog if catalog else None)


def python_usage(root, since, review=None):
    calls, reading = collections.Counter(), collections.Counter()
    sessions, records = set(), 0
    for path in recent_files(root, "*/python/*.json", since):
        try:
            with open(path, encoding="utf-8") as handle:
                record = json.load(handle)
                stamp = os.fstat(handle.fileno()).st_mtime
        except (OSError, ValueError):
            if review:
                review.skipped += 1
            continue
        # cron.json shares this directory with execution records.
        if not isinstance(record, dict) or not isinstance(record.get("children"), list):
            continue
        records += 1
        session = Path(path).parent.parent.name
        sessions.add(session)
        for child in record["children"]:
            if not isinstance(child, dict):
                continue
            if child.get("kind") == "call":
                key = f"{child.get('server')}.{child.get('tool')}"
                calls[key] += 1
                if review:
                    review.add(key, session, stamp, child.get("status"))
                if key.startswith("bboxy_code."):
                    reading[key] += 1
            elif child.get("kind", "command") == "command" and isinstance(child.get("label"), str):
                count_shell(calls, reading, child["label"])
    return calls, reading, len(sessions), records


def literal_command(literal):
    value = literal[1:-1]
    # A template with interpolation has no recoverable command string here.
    if literal[0] == "`" and any(match.group(1) is None for match in JS_ESCAPE.finditer(value)):
        return ""
    return JS_ESCAPE.sub(
        lambda match: JS_ESCAPES.get(match.group(1), match.group(1)) if match.group(1) else match[0],
        value,
    )


def codex_usage(root, since):
    calls, reading = collections.Counter(), collections.Counter()
    sessions, records = 0, 0
    for path in recent_files(root, "**/*.jsonl", since):
        before = records
        try:
            with open(path, encoding="utf-8", errors="replace") as handle:
                for line in handle:
                    try:
                        row = json.loads(line)
                    except ValueError:
                        continue
                    payload = row.get("payload") if isinstance(row, dict) else None
                    if not isinstance(payload, dict) or payload.get("name") != "exec":
                        continue
                    source = payload.get("input")
                    if not isinstance(source, str):
                        continue
                    records += 1
                    for match in CODEX_CALL.finditer(source):
                        if tool := match["tool"]:
                            key = f"bboxy_code.{tool}"
                            calls[key] += 1
                            reading[key] += 1
                        elif command := match["command"]:
                            count_shell(calls, reading, literal_command(command))
        except OSError:
            pass
        sessions += records > before
    return calls, reading, sessions, records


def summarize(calls, reading, sessions, records, top):
    shell = sum(n for key, n in reading.items() if key.startswith("sh "))
    code = sum(reading.values()) - shell
    return {
        "records": records,
        "sessions": sessions,
        "top": calls.most_common(top),
        "code_reading": {
            "shell": shell,
            "bboxy_code": code,
            "bboxy_code_share": round(code / (shell + code), 3) if shell + code else None,
            "by_tool": reading.most_common(),
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--root", default="~/.bboxy450-harness/sessions")
    parser.add_argument("--codex-root", default="~/.codex/sessions")
    parser.add_argument("--days", type=float, default=0, help="only records modified in the last N days (0: all)")
    parser.add_argument("--top", type=int, default=25)
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--catalog", type=Path, help="one current server.tool per line")
    parser.add_argument("--verdicts", type=Path, default=Path(__file__).with_name("tool-verdicts.txt"),
                        help="pattern, verdict and reason per line; a quiet tool with a verdict leaves the cull review")
    args = parser.parse_args()
    catalog = set(args.catalog.read_text().split()) if args.catalog else set()
    if args.catalog and (not catalog or not all(re.fullmatch(r"bboxy(?:_code|_python)?\.[a-z]\w*", k)
                                                for k in catalog)):
        parser.error("expected bboxy, bboxy_code or bboxy_python server.tool names")
    verdicts = [tuple(line.split(None, 1)) for line in args.verdicts.read_text().splitlines()
                if len(line.split(None, 1)) == 2 and not line.startswith("#")] if args.verdicts.is_file() else []
    now = time.time()
    review = Review(now)
    since = now - args.days * 86400 if args.days else 0
    python = python_usage(args.root, since, review)
    review.direct(args.root, since)
    codex = codex_usage(args.codex_root, since)
    total = tuple(a + b for a, b in zip(python, codex))
    result = summarize(*total, args.top)
    result["days"] = args.days or None
    result["sources"] = {"bboxy python": summarize(*python, args.top), "codex": summarize(*codex, args.top)}
    literals = collections.Counter({k: v for k, v in codex[0].items() if k.startswith("bboxy_code.")})
    result["review"] = list(review.rows(catalog, literals, verdicts))
    result["review_skipped"] = review.skipped
    result["review_scope"] = ("Harness MCP outcomes. Codex literals counted separately. Direct completion time and nested Python file mtime. "
                              "Recent = last 7 days within selection. Completion does not prove benefit.")
    if args.json:
        print(json.dumps(result, indent=2))
        return
    window = f", last {args.days:g} days" if args.days else ""
    print(f"total: {result['records']} executions, {result['sessions']} sessions{window}")
    for key, n in result["top"]:
        print(f"{n:8d}  {key}")
    for name, summary in [("total", result), *result["sources"].items()]:
        reading = summary["code_reading"]
        share = reading["bboxy_code_share"]
        share_text = f" ({share:.1%} bboxy_code)" if share is not None else ""
        print(f"\n{name} code reading: shell {reading['shell']}, bboxy_code {reading['bboxy_code']}{share_text}")
        for key, n in reading["by_tool"]:
            print(f"{n:8d}  {key}")

    print("\nExpansion / culling —", result["review_scope"])
    print(f"Skipped files or malformed records: {review.skipped}. * = outside supplied catalogue.")
    if not catalog:
        print("Supply CATALOG=path (one server.tool per line) to see never-observed tools.")
    for action, label in [
        ("adjust", "Adjust — at least two failures and ≥25% of known outcomes"),
        ("dormant", "Cull review — earlier calls only"),
        ("source", "Codex source only — literals lack completion evidence"),
        ("unseen", "Cull review — no observed calls, check exposure and age"),
        ("decided", f"Decided — quiet, with a verdict in {args.verdicts.name}"),
        ("trial", "Trial — one session"),
        ("repeated", "Repeated — multiple sessions"),
    ]:
        rows = [r for r in result["review"] if r["review"] == action]
        if not rows:
            continue
        print(f"\n{label} ({len(rows)})")
        if action in ("unseen", "source", "decided"):
            for row in rows:
                print(" ", row["tool"], row["verdict"] if action == "decided" else row["codex_literals"] or "")
            continue
        print("sessions   calls  recent      ok  failed unknown age(d)  tool")
        for r in sorted(rows, key=lambda r: (-r["sessions"], -r["calls"])):
            print("{sessions:8} {calls:7} {recent:7} {ok:7} {failed:7} {unknown:7} {days_ago:6}  {tool}".format(**r)
                  + (" *" if r["listed"] is False else ""))


if __name__ == "__main__":
    main()
