# bboxy450-singularity · Keep credit attached when reusing this example.
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Listen, Speak, Show without an audio dependency. See docs/voice-visual.md."""

from typing import NamedTuple


class Picture(NamedTuple):
    artifact: str
    revision: int
    focus: int
    rows: tuple

    @classmethod
    def capture(cls, artifact, revision, rows, focus=None):
        if not artifact or revision < 1 or not rows:
            raise ValueError("A named, revisioned picture needs observations")
        if focus is None:
            focus = max(rows, key=rows.get)
        if focus not in rows:
            raise ValueError("The selected run is missing")
        return cls(artifact, revision, focus, tuple(rows.items()))

    def target(self):
        return {"artifact": self.artifact, "revision": self.revision, "object": f"run-{self.focus}"}


class Playground:
    """One viewer. A new session gets a fresh instance, never a recycled turn."""

    def __init__(self, picture):
        self.live = picture
        self.held = None
        self.quiet = False
        self._pending = None
        self._turn = None

    def show(self, picture):
        self.live = picture

    def listen(self):
        """Capture an immutable picture at the reference word or speech onset."""
        if self._turn is not None:
            return None
        self._turn = object()
        self._pending = self.live
        return self._turn

    def hold(self, turn):
        """Confirm a reference. Old, duplicate and cancelled replies have no effect."""
        if turn is None or turn is not self._turn:
            return False
        self.held = self._pending
        self.cancel()
        return True

    def cancel(self):
        self._turn = self._pending = None

    def follow(self):
        self.cancel()
        self.held = None

    def silence(self):
        self.quiet = True

    def speak(self):
        self.quiet = False

    def answer(self, turn, draft):
        """Apply a reviewed mock reply only to the exact picture that prompted it."""
        if turn is None or turn is not self._turn:
            return False
        status = draft["status"]
        if status == "preview":
            return False
        if status == "review" and draft["target"] == self._pending.target():
            return self.hold(turn)
        self.cancel()
        if status == "quiet":
            self.silence()
        return False

    def caption(self):
        """Describe only observations the viewer can inspect."""
        def describe(pic):
            return f"Run {pic.focus} took {dict(pic.rows)[pic.focus]:g} milliseconds."

        if self.held is None or self.held == self.live:
            return describe(self.live)
        return f"Held: {describe(self.held)} Live: {describe(self.live)}"

    def narration(self):
        """Text for an optional voice. No audio is started by the playground."""
        return "" if self.quiet else self.caption()

    def chart(self, timings):
        """Show the held evidence alongside the current result, even when quiet."""
        panels = []
        for label, picture in (("Held", self.held), ("Live", self.live)):
            if picture is None:
                continue
            plot = timings(dict(picture.rows), focus=picture.focus, compare=True)
            config = plot.pop("config")
            plot.pop("background")
            plot["title"]["subtitle"] = f"{label}  /  {picture.artifact}  /  revision {picture.revision}"
            panels.append(plot)
        return {"vconcat": panels, "resolve": {"scale": {"x": "shared", "y": "independent"}},
                "config": config, "background": "#ffffff", "spacing": 26}
