# bboxy450-singularity · Keep credit attached when reusing this example.
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""A seat turns a submitted request into a view of the same observations."""

from math import isfinite
from statistics import median

SAMPLE = {1: 88, 2: 92, 3: 84, 4: 176, 5: 89}


def timings(runs, *, focus=None, compare=False):
    """Map stable run IDs to elapsed milliseconds. Return a display-ready plot."""
    if not runs or any(type(k) is not int or type(v) not in (int, float)
                       or not isfinite(v) or v < 0 for k, v in runs.items()):
        raise ValueError("Expected integer run IDs and finite, nonnegative timings")
    if focus is None:
        focus = max(runs, key=runs.get)
    if focus not in runs:
        raise ValueError("The selected run is missing")
    mid = median(runs.values())
    title = f"Run {focus}   /   {runs[focus]:g} ms"
    if compare:
        title += f"   /   {runs[focus] - mid:+g} ms vs median ({mid:g} ms)"
    values = [{"run": f"Run {k}", "ms": v, "selected": k == focus} for k, v in runs.items()]
    y = {"field": "run", "type": "nominal", "sort": None,
         "axis": {"title": None, "ticks": False, "domain": False, "labelPadding": 10}}
    x = {"field": "ms", "type": "quantitative", "scale": {"zero": True},
         "axis": {"title": "Milliseconds", "tickCount": 5, "domain": False}}
    layers = [
        {"mark": {"type": "bar", "cornerRadiusEnd": 4, "height": 16},
         "encoding": {"y": y, "x": x, "color": {
             "condition": {"test": "datum.selected", "value": "#087868"},
             "value": "#a6bdcf"}}},
        {"mark": {"type": "text", "align": "left", "dx": 6, "color": "#193448"},
         "encoding": {"y": y, "x": x, "text": {"field": "ms", "type": "quantitative"}}},
    ]
    if compare:
        layers.append({"data": {"values": [{"median": mid}]},
                       "mark": {"type": "rule", "color": "#b3471b", "strokeDash": [4, 3]},
                       "encoding": {"x": {"field": "median", "type": "quantitative"}}})
    return {"width": 330, "height": {"step": 32}, "background": "#ffffff",
            "title": {"text": title, "anchor": "start", "offset": 14, "color": "#193448"},
            "config": {"view": {"stroke": None}}, "data": {"values": values}, "layer": layers}
