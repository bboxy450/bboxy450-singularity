# bboxy450-singularity · Keep credit attached.
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""One scoped swarm reading, sealed into the existing native WASM player."""
import datetime as dt
import os
from pathlib import Path
import re
import tempfile
import time

MAGIC = b"BBOXY-ROOM-V1!!!"
SIZE = 256 * 13
ID = re.compile("[0-9A-HJKMNP-TV-Z]{26}")


def field(value, width):
    plain = "".join(c if " " <= c <= "~" else "?" for c in str(value))
    return plain.encode("ascii")[:width].ljust(width, b"\0")


def pack(rows, stamp, resources, point="", note="", partial=False, highlight="seat"):
    if point and point not in {row["id"] for row in rows}:
        raise ValueError("Pointer must name a visible seat")
    rows = sorted(rows, key=lambda row: (row["id"] != point, row["name"], row["id"]))
    head = MAGIC + bytes([min(len(rows), 12), int(partial or len(rows) > 12)])
    head += field(stamp, 22) + field(resources, 64) + field(point, 26) + field(note, 110)
    head += bytes([("seat", "task", "build", "usage").index(highlight)])
    blob = bytearray(head.ljust(256, b"\0"))
    for r in rows[:12]:
        blob += (field(r["id"], 26) + field(r["generation"], 20) + field(r["name"], 30)
                 + field(r["activity"], 16) + field(r["task"], 76) + field(r["build"], 40)
                 + field(r["usage"], 47) + bytes([min(255, r.get("tasks", 0))]))
    return bytes(blob).ljust(SIZE, b"\0")


def read_swarm(bboxy, sql, swarm, point=""):
    """Project a bounded, allow-listed view. Never include prompts, paths or shell text."""
    seats = []
    cursor = None
    for _ in range(16):
        args = {"after": cursor} if cursor else {}
        page = bboxy.seat_list(scope="swarm", swarm_id=swarm, limit=100, **args)
        for seat in page["items"]:
            r = seat["record"]
            if r["swarm"] == swarm and r["lifecycle"] == "open":
                seats.append(seat)
        cursor = page.get("next")
        if not cursor:
            break
    tasks = {}
    partial = bool(cursor)
    for status in ("claimed", "reported"):
        page = bboxy.task_list(status=status)
        partial |= bool(page.get("next") or page.get("truncated"))
        for task in page["items"]:
            m = task["metadata"]
            if m.get("swarm") == swarm and m.get("assignee"):
                tasks.setdefault(m["assignee"], []).append(m["title"])
    data = []
    # Do not fan out per-session history queries beyond what can fit.
    seats.sort(key=lambda seat: (seat["record"]["id"] != point, seat["record"]["name"], seat["record"]["id"]))
    partial |= len(seats) > 12
    for seat in seats[:12]:
        r = seat["record"]
        sid = r.get("harness_session_id") or ""
        build, usage = "Make history unavailable", "Usage unavailable"
        if ID.fullmatch(sid):
            try:
                work = sql(f"""select status,exit_code,started_ms from calls
                    where session='{sid}' and kind='command' and label like 'make %'
                    order by started_ms desc limit 1""")
                build = "No Make calls recorded"
                if work:
                    job = work[0]
                    when = dt.datetime.fromtimestamp(job['started_ms']/1000, dt.timezone.utc)
                    build = f"Make {job['status']} at {when:%H:%M} UTC"
                tokens = sql(f"""select sum(input_tokens) as inputs, sum(output_tokens) as outputs
                               from turns where session='{sid}'""")[0]
                if tokens["inputs"] is not None and tokens["outputs"] is not None:
                    usage = f"{tokens['inputs']} in / {tokens['outputs']} out tokens"
                else:
                    ms = sql(f"select sum(duration_ms) as ms from calls where session='{sid}' and kind='command'")[0]["ms"]
                    if ms is not None:
                        usage = f"{ms/1000:.1f}s total command wall time"
            except Exception:
                partial = True
        names = tasks.get("seat:"+r["id"], [])
        task = names[0] if names else "No task observed"
        if len(names) > 1:
            task = f"{len(names)} tasks / {task}"
        data.append(dict(id=r["id"], generation=r["generation"], name=r["name"],
                         activity=(seat.get("adapter") or {}).get("state", "unknown"),
                         tasks=len(names), task=task, build=build, usage=usage))
    return data, partial


def render(template, payload):
    if len(payload) != SIZE or template.count(MAGIC) != 1:
        raise ValueError("Unexpected playground data slot")
    start = template.index(MAGIC)
    if len(template) < start + SIZE or template[start+16:start+SIZE] != b"."*(SIZE-16):
        raise ValueError("Use the unmodified room template")
    return template[:start] + payload + template[start+SIZE:]


def publish(bboxy, sql, template, *, previous=None, point="", note="", highlight="seat", directory="target"):
    """Take one reading. Conflicts stop here, never auto-overwrite a newer picture."""
    swarm = bboxy.orient()["actor"]["swarm_id"]
    rows, partial = read_swarm(bboxy, sql, swarm, point)
    stamp = dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%d %H:%M:%S Z")
    stat = os.statvfs(directory)
    resources = f"Host load {os.getloadavg()[0]:.1f} / {stat.f_bavail*stat.f_frsize/2**30:.1f} GiB free"
    payload = pack(rows, stamp, resources, point, note, partial, highlight)
    data = render(Path(template).read_bytes(), payload)
    with tempfile.NamedTemporaryFile(suffix=".wasm", dir=directory) as f:
        f.write(data)
        f.flush()
        if previous is None:
            return bboxy.artifact_store(media_type="application/wasm", source_path=f.name)
        return bboxy.artifact_update(id=previous["id"], expected_revision=previous["revision"],
                                     source_path=f.name)


def watch(bboxy, sql, template, *, previous, samples=6, interval=30, **options):
    """Bounded live feed. A cancelled Python run leaves the last timestamped view usable."""
    if not 1 <= samples <= 60 or interval < 10:
        raise ValueError("Use 1–60 readings and at least 10 seconds between updates")
    for i in range(samples):
        if i:
            time.sleep(interval)
        previous = publish(bboxy, sql, template, previous=previous, **options)
    return previous
