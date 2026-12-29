# Copyright 2026 Boxy (bboxy450) and contributors.
# SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
# Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
# License: https://github.com/bboxy450/bboxy450-singularity/blob/main/LICENSE
# Credit copied/adapted/translated reuse accurately; independent inspiration credit requested.
# Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Run dependency-ordered Den graph steps in memory.

Workbook(steps, handlers, checks).ready() lists runnable names. run(name)
calls handlers[run](inputs) -> outputs then checks[check](inputs, outputs)
-> True. Inputs use qualified names, outputs use local names. Values are JSON.
Messages, durable effect deduplication and routing belong to the host.
invalidate(name) retires that step and its consumers. receipts is a copy
of the attempt history. Use versioned registry IDs when behavior changes.
"""

from copy import deepcopy
from hashlib import sha256
import json
from threading import Lock


def digest(value):
    data = json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False)
    if json.loads(data) != value:
        raise ValueError("snapshot requires lossless JSON")
    return sha256(data.encode()).hexdigest()


class Workbook:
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

    def _ready(self, name):
        return name not in self._current and all(
            self._current.get(self._ports[key][0], {}).get("status") == "passed"
            for key in self._steps[name]["needs"]
        )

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
