# bboxy450-singularity · Keep credit attached.
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Compare the shared attention family with pinned Java TLC and the live Python reducer."""

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / "scripts"), str(ROOT / "docs")]
import formal

target, tools = map(Path, sys.argv[1:])
models = target / "models"
family = {"RoomSelection": "pass", "BrokenRoomGeneration": "safety", "BrokenRoomPin": "safety",
          "SharedAttention": "pass", "BrokenAttentionTarget": "safety",
          "BrokenAttentionLate": "safety", "BrokenAttentionProgress": "liveness"}
rows = [line.split("\t") for line in (models / "manifest.tsv").read_text().splitlines()]
rows = [row for row in rows if row[0] in family]
if len(rows) != len(family) or {r[0]: r[1] for r in rows} != family:
    raise ValueError("Missing or unexpected attention verdict")
inventory = {r["name"]: r["expected"] for r in formal.corpus(ROOT)}
if any(inventory.get(k) != v for k, v in family.items()):
    raise ValueError("Playground corpus disagrees with exporter")
if not {"SharedAttention", "RoomSelection"} <= {r["name"] for r in formal.contracts(ROOT, set(inventory))}:
    raise ValueError("Missing SharedAttention contract")
java, jar, pins = formal.tools(tools)
for row in rows:
    formal.check_model(models, row, family, java, jar, pins, target)

# Walk from the real constructor. Never inject a model state into the implementation.
from collections import defaultdict
from copy import copy
from playground import Picture, Playground

metadata = formal.contract_metadata(models, "SharedAttention")
if [v["name"] for v in metadata["variables"]] != ["live", "pending", "held", "expected", "quiet"]:
    raise ValueError("Update the replay projection")
states, edges = formal.native_graph(models, "SharedAttention")
outgoing = defaultdict(list)
for start, action, end in edges:
    outgoing[start].append((metadata["actions"][action].split("::")[0], end))

pictures = (Picture.capture("runs", 1, {4: 176}), Picture.capture("runs", 2, {6: 240}))


def project(room):
    def index(pic):
        return -1 if pic is None else pictures.index(pic)

    if (room._pending is None) != (room._turn is None):
        raise ValueError("Pending reference and turn disagree")
    held = index(room.held)
    return index(room.live), index(room._pending), held, held, int(room.quiet)


initial = Playground(pictures[0])
if project(initial) != tuple(v["initial"] for v in metadata["variables"]):
    raise ValueError("Initial state mismatch")
todo = [initial]
seen = set()
count = 0
while todo:
    room = todo.pop()
    start = project(room)
    if start in seen:
        continue
    seen.add(start)
    for event, end in outgoing[start]:
        step = copy(room)
        actions = {
            "ShowA": lambda: step.show(pictures[0]), "ShowB": lambda: step.show(pictures[1]),
            "Listen": step.listen, "Hold": lambda: step.hold(room._turn),
            "Late": lambda: step.hold(object()), "Cancel": step.cancel,
            "Follow": step.follow, "Silence": step.silence, "Speak": step.speak,
        }
        actions[event]()
        if project(step) != end:
            raise ValueError((start, event, project(step), end))
        if event in ("Listen", "Late", "Silence", "Speak", "ShowA", "ShowB") and (
                room._turn is not None and step._turn is not room._turn):
            raise ValueError(f"{event} replaced an active turn")
        count += 1
        todo.append(step)
if seen != states or count != len(edges) or (len(states), count) != (36, 324):
    raise ValueError("Incomplete playground replay")
print(f"playground: Python replay matched {len(seen)} states and {count} transitions")
