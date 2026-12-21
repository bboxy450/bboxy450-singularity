# bboxy450-singularity · Keep credit attached.
# https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
"""Replay the reference conversation, or score an installed local speech adapter."""
import argparse
import importlib.util
import json
import io
import wave
from math import ceil
from pathlib import Path
import sys
from time import perf_counter_ns

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "docs"))
from playground import Picture, Playground
from voice_mock import Utterance, View, describe
from voice_visual import SAMPLE


def replay():
    """Each entry is a real SDK result. Time here is a scripted presentation clock."""
    first = Picture.capture("build", 1, SAMPLE)
    second = Picture.capture("build", 2, {**SAMPLE, 6: 240})
    room = Playground(first)
    history = [View(0, "build", 1, "run-4")]
    log = []

    def hear(key, text, at, now, cue="question", final=True):
        result = describe(history, Utterance(text, at, final, cue), now_ms=now)
        applied = room.answer(key, result)
        log.append(dict(ms=now, text=text, playback=result["playback"], status=result["status"],
                        applied=applied, held=room.held.focus if room.held else None,
                        live=room.live.focus, spoken=room.narration()))

    hear(room.listen(), "mm-hmm", 40, 80, "backchannel")
    key = room.listen()
    hear(key, "hold", 120, 170, final=False)
    # A pause does not authorize a submission. New evidence can arrive in the gap.
    room.show(second)
    history.append(View(800, "build", 2, "run-6"))
    hear(key, "hold that", 120, 3800)
    hear(key, "hold that", 120, 3850)
    hear(room.listen(), "actually this one", 3900, 4020, "correction")
    hear(room.listen(), "stop talking", 4100, 4250, "stop")
    room.speak()
    hear(room.listen(), "someone else's conversation", 4300, 4400, "background")
    interrupted = room.listen()
    room.cancel()
    room = Playground(first)
    # The old connection delivers after a new turn begins.
    history = [View(4500, "build", 1, "run-4")]
    fresh = room.listen()
    hear(interrupted, "late answer", 4350, 4700)
    hear(fresh, "this run", 4600, 4900)
    return log


def percentile(values, p):
    return sorted(values)[ceil(len(values)*p/100)-1]


def validate_wav(data):
    if not isinstance(data, bytes):
        raise ValueError("Expected WAV bytes")
    with wave.open(io.BytesIO(data), "rb") as wav:
        frames = wav.getnframes()
        if frames == 0 or len(wav.readframes(frames)) != frames * wav.getsampwidth() * wav.getnchannels():
            raise ValueError("Empty or truncated WAV")


def evaluate(adapter, cases, root):
    """Adapters receive only their input. Reference answers never enter the pipeline."""
    results = []
    for case in cases:
        wav = (root / case["audio"]).read_bytes()
        validate_wav(wav)
        start = perf_counter_ns()
        received = adapter.transport(wav)
        validate_wav(received)
        text = adapter.recognize(received)
        cue = adapter.turn(text)
        ready = perf_counter_ns()
        if not isinstance(text, str) or cue not in {
            "question", "correction", "stop", "backchannel", "background", "silence"
        }:
            raise ValueError("Invalid recognition or cue")
        # Only a requested reply is voiced. Never transmit the original recording as output.
        reply = case.get("reply", "")
        audio = adapter.synthesize(reply) if reply and cue in ("question", "correction") else b""
        end = perf_counter_ns()
        if reply and cue in ("question", "correction"):
            validate_wav(audio)
        results.append(dict(correct_text=text.casefold().split() == case["text"].casefold().split(),
                            correct_turn=cue == case["cue"], voiced=bool(audio),
                            ready_ms=(ready-start)/1e6, total_ms=(end-start)/1e6))
    if not results:
        raise ValueError("An empty recording set cannot qualify a model")
    return dict(cases=len(results), correct_text=sum(r["correct_text"] for r in results),
                correct_turn=sum(r["correct_turn"] for r in results),
                voiced=sum(r["voiced"] for r in results),
                **{f"{key}_p{p}": percentile([r[key] for r in results], p)
                   for key in ("ready_ms", "total_ms") for p in (50, 95)})


def write_rehearsal(path):
    """Pass the actual replay to the guest as fixed-size, data-only captions."""
    def box(s):
        return s.encode("ascii")[:64].ljust(64, b"\0")
    with path.open("wb") as f:
        for step in replay():
            action = step["playback"] if step["status"] != "preview" else "listening"
            if step["status"] == "review" and not step["applied"]:
                action = "late reply ignored"
            for text in (step["text"], f'{step["ms"]} ms  /  {action}',
                         f'Live run {step["live"]}', f'Held run {step["held"]}' if step["held"] else "No pin",
                         step["spoken"].replace("milliseconds", "ms") or "Speech is quiet"):
                f.write(box(text))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adapter", type=Path)
    parser.add_argument("--cases", type=Path)
    parser.add_argument("--write-rehearsal", type=Path)
    args = parser.parse_args()
    if args.write_rehearsal:
        write_rehearsal(args.write_rehearsal)
    elif args.adapter is None and args.cases is None:
        print(json.dumps(replay(), indent=2))
    elif args.adapter and args.cases:
        spec = importlib.util.spec_from_file_location("local_voice", args.adapter)
        adapter = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(adapter)
        score = evaluate(adapter, json.loads(args.cases.read_text()), args.cases.parent)
        print(json.dumps(score, indent=2))
        if score["cases"] != score["correct_text"] or score["cases"] != score["correct_turn"]:
            raise SystemExit(1)
    else:
        parser.error("Provide both --adapter and --cases")
