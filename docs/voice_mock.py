# bboxy450-singularity · Keep credit attached when reusing this example.
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Offline voice fixture. Resolve a word against what was visible when spoken."""

# Response choices inspired by Lu et al., https://arxiv.org/abs/2609.13117
from typing import NamedTuple


class View(NamedTuple):
    at_ms: int                    # presentation time on the viewer's clock
    artifact: str
    revision: int
    pointing: str | None         # stable object ID, never a screen coordinate
    selected: str | None = None  # an explicit human selection takes priority


class Utterance(NamedTuple):
    text: str
    at_ms: int                    # time of "that", or speech onset as fallback
    final: bool = False           # recognition is never submission
    cue: str = "question"         # scripted listener intent, not inferred by ASR


def describe(views, speech, *, now_ms):
    """Return a JSON-ready draft. Supply only the current seat generation's views."""
    if not 0 <= speech.at_ms <= now_ms:
        raise ValueError("Speech and presentation must use the same clock")
    draft = {"text": speech.text, "status": "preview", "target": None, "playback": "continue"}
    if not speech.text.strip() or not speech.final:
        return draft
    if speech.cue in ("backchannel", "background"):
        return dict(draft, status="ignore")
    if speech.cue == "stop":
        return dict(draft, status="quiet", playback="yield")
    if speech.cue not in ("question", "correction"):
        raise ValueError("Unknown scripted cue")
    draft["playback"] = "adapt" if speech.cue == "correction" else "yield"
    visible = [v for v in views if 0 <= v.at_ms <= speech.at_ms]
    last = max((v.at_ms for v in visible), default=None)
    matches = {v for v in visible if v.at_ms == last}
    if len(matches) == 1:
        view = matches.pop()
        item = view.selected or view.pointing
        if item and view.artifact and view.revision > 0:
            return dict(draft, status="review", target={
                "artifact": view.artifact, "revision": view.revision, "object": item,
            })
    return dict(draft, status="clarify", playback="yield")


def rehearsal():
    """A recorded interruption, with the answer arriving after a new result."""
    views = [View(0, "build", 1, "run-4"), View(700, "build", 2, "run-6")]
    return [
        describe(views, Utterance("mm-hmm", 200, True, "backchannel"), now_ms=300),
        describe(views, Utterance("hold", 450), now_ms=500),
        describe(views, Utterance("hold that", 450, True), now_ms=1100),
        describe(views, Utterance("actually this one", 950, True, "correction"), now_ms=1300),
        describe(views, Utterance("stop talking", 1350, True, "stop"), now_ms=1400),
    ]


if __name__ == "__main__":
    import json
    print(json.dumps(rehearsal(), indent=2))
