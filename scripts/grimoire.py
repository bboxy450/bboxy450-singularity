# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Run dependency-ordered Den graph steps in memory.

Grimoire(steps, handlers, checks).ready() lists runnable names. run(name)
calls handlers[run](inputs) -> outputs then checks[check](inputs, outputs)
-> True. Inputs use qualified names, outputs use local names. Values are JSON.
Messages, durable effect deduplication and routing belong to the host.
invalidate(name) retires that step and its consumers. receipts is a copy
of the attempt history. Use versioned registry IDs when behavior changes.
"""

from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
from threading import Lock


def digest(value):
    data = json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False)
    if json.loads(data) != value:
        raise ValueError("snapshot requires lossless JSON")
    return sha256(data.encode()).hexdigest()


def _follow(item, result):
    if result is not None and item["result"] != result:
        raise ValueError("artifact identity changed")
    return item


class Replay:
    """Inspect a recorded e-den run. The caller supplies a trusted absolute executable."""

    def __init__(self, executable, file, run):
        self.exe = str(executable)
        self.file = Path(file).absolute()
        self.run = run
        if (not Path(self.exe).is_absolute() or self.file.suffix != ".den"
                or self.file.name.startswith("-") or not re.fullmatch(r"R[0-9]+", run)):
            raise ValueError("expected absolute executable, Den file and run ID")

    def _read(self, *view):
        proc = subprocess.run(
            [self.exe, self.file.name, "--replay", self.run, *view, "--json"],
            cwd=self.file.parent, stdin=subprocess.DEVNULL, capture_output=True,
            timeout=10, check=True)
        return json.loads(proc.stdout)

    def _validate(self, item, node=None):
        if not (isinstance(item, dict) and item.get("run") == self.run
                and isinstance(item.get("node"), str) and item["node"]
                and (node is None or node == item["node"])):
            raise ValueError("unexpected replay identity")

    def _artifact(self, item, node=None):
        self._validate(item, node)

        def identity(pair):
            return (isinstance(pair, list) and len(pair) == 2
                    and isinstance(pair[0], str) and pair[0]
                    and isinstance(pair[1], str) and re.fullmatch("[0-9a-f]{64}", pair[1]))

        if not (identity([item["node"], item.get("result")])
                and isinstance(item.get("parents"), list)
                and all(map(identity, item["parents"]))
                and isinstance(item.get("name"), str) and isinstance(item.get("kind"), str)
                and "locator" in item
                and (item["locator"] is None or isinstance(item["locator"], str))
                and (node is None or item["locator"] is None or isinstance(item.get("answer"), str))):
            raise ValueError("invalid artifact")
        return item

    def artifacts(self):
        items = self._read("--artifacts")
        if not isinstance(items, list):
            raise ValueError("expected artifact list")
        return [self._artifact(item) for item in items]

    def artifact(self, node, result=None):
        item = self._artifact(self._read("--artifact", node), node)
        return _follow(item, result)

    def check_file(self, node):
        item = self._read("--check-file", node)
        self._validate(item, node)
        if item.get("status") not in ("matching", "changed", "missing"):
            raise ValueError("invalid file check")
        return item


class Grimoire:
    def __init__(self, steps, handlers, checks):
        self._steps = {}
        self._ports = {}
        self._handlers = dict(handlers)
        self._checks = dict(checks)
        self._history = []
        self._current = {}
        self._lock = Lock()
        for step in deepcopy(steps):
            name = step["name"]
            if name in self._steps or not set(step["needs"]).issubset(self._ports):
                raise ValueError(f"duplicate or unresolved step: {name}")
            if step["run"] not in handlers or step["check"] not in checks:
                raise ValueError(f"unregistered handler or check: {name}")
            self._steps[name] = step
            for port in step["gives"]:
                key = f"{name}.{port}"
                if key in self._ports:
                    raise ValueError(f"duplicate port: {key}")
                self._ports[key] = (name, port)

    @property
    def receipts(self):
        with self._lock:
            return deepcopy(self._history)

    def _passed(self, key):
        receipt = self._current.get(self._ports[key][0])
        return receipt is not None and receipt["status"] == "passed"

    def _ready(self, name):
        return name not in self._current and all(map(self._passed, self._steps[name]["needs"]))

    def _artifact(self, key, full=False):
        name, port = self._ports[key]
        receipt = self._current[name]
        parents = [[k, self._current[self._ports[k][0]]["digest"]]
                   for k in receipt["step"]["needs"]]
        item = dict(node=key, name=port, kind="port", result=receipt["digest"],
                    snapshot=receipt["snapshot"], parents=parents)
        if full:
            item["answer"] = deepcopy(receipt["outputs"][port])
        return item

    def artifacts(self):
        with self._lock:
            return [self._artifact(k) for k in self._ports if self._passed(k)]

    def artifact(self, node, result=None):
        with self._lock:
            if node not in self._ports or not self._passed(node):
                raise ValueError(f"no checked artifact: {node}")
            return _follow(self._artifact(node, full=True), result)

    def ready(self):
        with self._lock:
            return [name for name in self._steps if self._ready(name)]

    def invalidate(self, name):
        with self._lock:
            if name not in self._steps:
                raise ValueError(f"unknown step: {name}")
            retired = {name}
            for node, step in self._steps.items():
                if node in retired or any(self._ports[k][0] in retired for k in step["needs"]):
                    retired.add(node)
                    if receipt := self._current.pop(node, None):
                        receipt["status"] = "invalid"

    def run(self, name):
        with self._lock:
            if name not in self._steps or not self._ready(name):
                raise ValueError(f"not ready: {name}")
            step = self._steps[name]
            inputs = {}
            for key in step["needs"]:
                parent, port = self._ports[key]
                inputs[key] = self._current[parent]["outputs"][port]
            receipt = dict(step=step, inputs=inputs, snapshot=digest([step, inputs]),
                           status="running")
            self._current[name] = receipt
            self._history.append(receipt)

        # Call user code outside the lock. Attempt identity survives A → B → A.
        try:
            outputs = deepcopy(self._handlers[step["run"]](deepcopy(inputs)))
            if not isinstance(outputs, dict) or outputs.keys() != set(step["gives"]):
                raise ValueError(f"wrong output ports: {name}")
            checksum = digest(outputs)
            check = self._checks[step["check"]]
            if check(deepcopy(inputs), deepcopy(outputs)) is not True:
                raise ValueError(f"check failed: {name}")
            with self._lock:
                if self._current.get(name) is not receipt:
                    raise ValueError(f"stale result: {name}")
                receipt.update(status="passed", outputs=outputs, digest=checksum)
            return deepcopy(outputs)
        finally:
            with self._lock:
                if receipt["status"] == "running":
                    receipt["status"] = "failed"
                    del self._current[name]
