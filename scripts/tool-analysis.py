# bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# LicenseRef-bboxy450-Software-License-1.0-Draft. Please retain accurate reuse credit.
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Local ACP trajectories. No prompts, commands or identifiers in the report."""
# Inspired by https://huggingface.co/blog/harness-hub/introducing-oppi-a-pi-plugin-optimized-for-the-har
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import random
import re
import statistics
import time

PROFILES = ("codex", "claude")
RATES = {
    "bboxy share": ("bboxy", "calls"),
    "bboxy failure": ("failed", "bboxy"),
    "status checks": ("get", "calls"),
    "get after pending": ("after_pending", "get"),
    "repeat on same run": ("repeat", "get"),
    "next Python completed": ("recover", "python_fail"),
    "truncated commands": ("truncated", "known_limit"),
    "commands nonzero": ("nonzero", "known_exit"),
    "nested MCP failure": ("nested_failed", "nested"),
}


def nested(folder, execution, counts):
    try:
        run = json.loads((folder / "python" / (execution + ".json")).read_bytes())
    except (OSError, ValueError):
        return
    if not isinstance(run, dict) or not isinstance(run.get("children"), list):
        return
    counts["linked"] += 1
    for child in run["children"]:
        if not isinstance(child, dict):
            continue
        if child.get("kind") == "command":
            counts["commands"] += 1
            result = child.get("result")
            code = child.get("exit_code")
            if isinstance(result, dict):
                if code is None:
                    code = result.get("exit_code")
                if "stdout_truncated" in result and "stderr_truncated" in result:
                    counts["known_limit"] += 1
                    counts["truncated"] += bool(result["stdout_truncated"] or result["stderr_truncated"])
            if type(code) is int:
                counts["known_exit"] += 1
                counts["nonzero"] += code != 0
        elif child.get("kind") == "call":
            counts["nested"] += 1
            counts["nested_failed"] += child.get("status") == "failed"
            counts["bboxy_code"] += child.get("server") == "bboxy_code"


def scan(path, start, end, quality):
    # Pair in completion order within a turn. Starts can precede the window.
    profile = None
    turns, previous, linked, pending = {}, {}, set(), set()
    groups = defaultdict(Counter)
    with path.open("rb") as stream:
        for line in stream:
            try:
                row = json.loads(line)
            except ValueError:
                quality["invalid_json"] += 1
                continue
            event = row.get("event") if isinstance(row, dict) else None
            if not isinstance(event, dict) or not isinstance(row.get("ts_ms"), int):
                quality["invalid_envelope"] += 1
                continue
            kind = event.get("type")
            if kind == "session_started":
                meta = event.get("meta")
                profile = meta.get("profile") if isinstance(meta, dict) else None
                previous.clear()
            elif kind == "profile_changed":
                profile = event.get("profile")
                previous.clear()
            elif kind == "item_started":
                turns[event.get("item")] = event.get("turn")
            elif kind == "turn_ended":
                previous.pop(event.get("turn"), None)
            elif kind == "item_completed":
                turn = turns.pop(event.get("item"), None)
                body = event.get("body")
                if not (start <= row["ts_ms"] < end and isinstance(body, dict)
                        and body.get("kind") == "tool_call"):
                    continue
                if profile not in PROFILES:
                    quality["other_profile_calls"] += 1
                    continue
                c = groups[profile]
                name = str(body.get("name", "")).lower()
                box = "bboxy" in name
                py = box and name.endswith("python_execute")
                get = box and name.endswith("python_execution_get")
                status = event.get("status")
                if isinstance(status, dict):
                    status = status.get("status")
                c["calls"] += 1
                c["bboxy"] += box
                c["failed"] += box and status == "failed"
                c["python"] += py
                c["python_fail"] += py and status == "failed"
                c["get"] += get
                c["terminal"] += name == "terminal"
                run_id = None
                if get or py:
                    raw = body.get("input_raw" if get else "raw_output")
                    match = re.search(r"""execution_id["'\s:]+([A-Z0-9]{26})\b""",
                                      str(raw).replace(chr(92), ""))
                    if match:
                        run_id = match[1]
                    else:
                        c["missing_id"] += 1
                if py and run_id and re.search(r"""completion_wake["'\s:]+pending\b""",
                                               str(raw).replace(chr(92), "")):
                    pending.add(run_id)
                if get and run_id in pending:
                    c["after_pending"] += 1
                if py and run_id and run_id not in linked:
                    nested(path.with_suffix(""), run_id, c)
                    linked.add(run_id)
                if turn is None:
                    c["missing_turn"] += 1
                    continue
                last_get, failed = previous.get(turn, (None, False))
                if get and run_id and last_get == run_id:
                    c["repeat"] += 1
                if failed and py:
                    c["retry"] += 1
                    c["recover"] += status == "completed"
                previous[turn] = (run_id if get else None, py and status == "failed")
    return groups


def estimate(rows, num, den):
    pairs = [(r[num], r[den]) for r in rows if r[den]]
    hits, total = sum(a for a, b in pairs), sum(b for a, b in pairs)
    n = len(pairs)
    result = dict(hits=hits, total=total, sessions=n, rate=hits / total if total else None)
    if n:
        a, b = max(pairs, key=lambda pair: pair[1])
        result.update(median=statistics.median(x / y for x, y in pairs),
                      largest_share=b / total,
                      without_largest=(hits - a) / (total - b) if n > 1 else None)
    if n >= 5:
        rng = random.Random(450)
        samples = []
        for _ in range(2000):
            draw = rng.choices(pairs, k=n)
            samples.append(sum(x for x, y in draw) / sum(y for x, y in draw))
        samples.sort()
        result["ci95"] = [samples[49], samples[1949]]
    return result


def analyze(root, start, end):
    quality = Counter()
    sessions = defaultdict(list)
    for path in sorted(root.glob("*.jsonl")):
        try:
            if path.stat().st_mtime_ns // 1000000 < start:
                continue
            for profile, counts in scan(path, start, end, quality).items():
                sessions[profile].append(counts)
        except OSError:
            quality["unreadable"] += 1
    profiles = {}
    for profile, rows in sessions.items():
        totals = Counter()
        for row in rows:
            totals.update(row)
        profiles[profile] = dict(sessions=len(rows), counts=dict(totals),
                                 rates={k: estimate(rows, *v) for k, v in RATES.items()})
    return dict(start_ms=start, end_ms=end, quality=dict(quality), profiles=profiles)


def pct(x):
    return "   —  " if x is None else f"{x:6.1%}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path.home() / ".bboxy450-harness/sessions")
    parser.add_argument("--days", type=float, default=7)
    parser.add_argument("--end-ms", type=int, default=time.time_ns() // 1000000)
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    if args.days < 0 or not args.root.is_dir():
        parser.error("expected an existing sessions directory and nonnegative days")
    start = args.end_ms - int(args.days * 86400000) if args.days else 0
    report = analyze(args.root, start, args.end_ms)
    if args.json:
        print(json.dumps(report, indent=2, sort_keys=True))
    else:
        print(f"ACP [{start}, {args.end_ms}) ms   exclusions {report['quality']}")
        for profile, data in report["profiles"].items():
            c = Counter(data["counts"])
            print(f"\n{profile}   {data['sessions']} sessions   {c['calls']} tools   "
                  f"{c['terminal']} Terminal   {c['linked']}/{c['python']} Python linked")
            print(f"{c['commands']} commands ({c['known_exit']} exits)   "
                  f"{c['bboxy_code']} bboxy_code   {c['retry']} immediate Python retries")
            print("metric                    hits/base   rate    95% session CI   median  drop top    n")
            for label, r in data["rates"].items():
                lo, hi = r.get("ci95", (None, None))
                print(f"{label:22} {r['hits']:6}/{r['total']:<6} {pct(r['rate'])}  "
                      f"{pct(lo)}–{pct(hi)}   {pct(r.get('median'))}   "
                      f"{pct(r.get('without_largest'))}  {r['sessions']:3}")
    if not report["profiles"]:
        raise SystemExit("No matching ACP calls in this window")


if __name__ == "__main__":
    main()
