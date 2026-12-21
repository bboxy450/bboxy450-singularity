# Talk while the picture changes

Singularity should let you point at work, say what you want to understand and see the answer take shape where you are looking. Speech is good for intent and correction. A picture holds detail, shows uncertainty and stays available while you think. The enduring unit of work is the thing you are both looking at.

Imagine a build in flight. Five timings appear. “Show me the slowest run.” One bar lights up. “How far from normal?” A median line appears in the same chart. “Actually, the second one.” The highlight moves. “Keep this.” The current revision becomes a reference you can return to while the live chart follows the next build.

## Open the native room

[Swarm Room](../lab/playground/README.md) puts a real seat reading in the harness player. Point at a seat, pin its current evidence, compare it with another reading and leave dictation in the composer. Run `make test-native-playground` for the compiled WASM, headless desktop and phone layouts, conversation replay, adapter scoring controls and the formal checks.

## Try the first two turns today

Use the existing mic in the composer or type the same words. Check the transcript and submit it to a seat. The seat interprets ordinary language. The example is a Python recipe for that seat. It needs no phrase matcher, microphone API or speech model. The data is the [five-run example](../.bboxy/specs/visual-python.den), in milliseconds. These are illustrative values.

In Singularity Python with the repository as the working directory, for “Show me the slowest run” run

```python
import runpy
example = runpy.run_path("docs/voice_visual.py")
rows = example["SAMPLE"]
store["timing_view"] = display(example["timings"](rows))
```

For “Compare it to the median” keep run 4 selected, even if the order changes. Use the exact returned handle.

```python
import runpy
example = runpy.run_path("docs/voice_visual.py")
plot = example["timings"](example["SAMPLE"], focus=4, compare=True)
store["timing_view"] = display(plot, update=store["timing_view"])
```

Expect 176 ms for run 4, median 89 ms, difference +87 ms. For “Actually, run two” change focus to 2. Expect +3 ms. Follow the returned reference for the latest view or keep its snapshot reference for an exact revision. To finish, leave the view. No worker or audio listener stays running. Run `make test-voice-visual` to check the rendered SVG and selection without a device.

This exercise updates once per submitted turn. The seat supplies the focus explicitly. Automatic pointing, continuous redraw, spoken replies and interruption are future work.

## Keep the moment while the work continues

[The Playground SDK](playground.py) runs in local Python. The example below uses Singularity's existing `display` to compare two snapshots of a build. A user points at run 4, run 6 finishes and a delayed answer arrives. Both charts share a time scale. The held panel retains the old median. Each panel identifies its source and revision.

```python
from docs.playground import Picture, Playground
from docs.voice_mock import Utterance, View, describe
from docs.voice_visual import SAMPLE, timings

room = Playground(Picture.capture("build", 1, SAMPLE))
turn = room.listen()
room.show(Picture.capture("build", 2, {**SAMPLE, 6: 240}))
views = [View(0, "build", 1, "run-4"), View(700, "build", 2, "run-6")]
reply = describe(views, Utterance("hold that", 450, final=True), now_ms=1100)
room.answer(turn, reply)
room.silence()
saved = display(room.chart(timings))
room.caption()
```

The first picture stays available until another confirmed hold or `room.follow()`. Use `room.cancel()` to abandon just the pending question. Call `room.speak()` to make `room.narration()` available again. Refresh the saved picture with `display(room.chart(timings), update=saved)`. No microphone, audio engine or build control is connected. Close the Python session to discard its in-memory references. Stored pictures remain ordinary Singularity artifacts.

**Boundary.** One viewer owns a room in one Python process. Capture at the intended word or speech onset. A second listen while busy returns None. A correction can cancel and start a fresh turn. Late or duplicate answers cannot use that turn. Create a fresh room on a seat change. The host supplies ordered presentations, unique immutable revisions, access checks and reviewed intent. No token crosses a process boundary.

**Verification.** Run `make test-playground`. The [Yarn model](../verification/shared_attention.rs) explores two pictures, a pending reference, a held reference, an independent expected value and speech availability. Pinned Java TLC and native Yarn must agree on every state, transition and verdict. Python replays every reachable transition from its constructor. Two controls accept the wrong picture or an obsolete reply. A third removes the weak fairness assumption that a continuously enabled hold eventually completes. Progress has no time bound. SVG and transcript tests cover details outside this model. This is a finite check of the SDK, with no claim about recognition accuracy or a real device.

## Rehearse an interruption without a voice engine

Run `python3 docs/voice_mock.py` offline. The [Python SDK fixture](voice_mock.py) prints five JSON drafts. Nothing listens, sends, cancels work or needs credentials. No service to dismiss.

Imagine a harness window with just the familiar fox and the thing we are looking at. The fox is prominent on arrival. As soon as there is evidence, the picture takes the space. The fox moves to its edge. A brief blink could make the welcome feel alive, but only an explicit indicator should ever mean the mic is on. A still portrait and captions should work equally well. Keep the existing setup and error screens reachable. Try this as a presentation of one existing conversation before adding a window type.

**The revealing moment is the interruption.** The fox points to run 4. You begin “hold that” at 450 ms. At 700 ms run 6 becomes the slowest. Recognition completes at 1100 ms. Leave the live build running. Offer a small pinned view of run 4 as it looked when you spoke, with the live result beside it. “Actually this one” can move the reference to run 6. If the object is gone, keep its historical label and ask what to use.

```python
from docs.voice_mock import View, Utterance, describe

seen = [View(0, "build", 1, "run-4"), View(700, "build", 2, "run-6")]
draft = describe(seen, Utterance("hold that", 450, final=True), now_ms=1100)
assert draft["target"] == {"artifact": "build", "revision": 1, "object": "run-4"}
```

The host supplies presentation times and speech on the same monotonic clock. Use word time if known, otherwise onset. Record what was actually shown, including a clear with no pointers. Use the active seat generation only, discard old turns on reconnect and never mix clock domains. A deliberate selection wins over the fox's pointer. Equal conflicting timestamps ask for clarification. This pure lookup has no queue or concealed global state. Repeating it repeats the draft. A real host must verify access, check the exact revision, review and deduplicate submissions.

| Scripted cue | Voice suggestion | Visual effect |
|---|---|---|
| Background voice or “mm-hmm” | Continue | Leave focus alone |
| Unfinished utterance | Preview only | No new target |
| “Wait, what is that?” | Yield | Offer the historical target |
| “Actually, this one” | Adapt | Offer the corrected target |
| “Stop talking” | Yield | Leave the job and picture alone |

The fixture takes cue labels as input. It cannot infer intention from words or sound. Recognition finality and an invitation to act are different. Keep background results free to update a picture silently. If a listener takes the floor, resume from the last audible phrase, never from text that was generated but unheard.

**Experiment.** Replay the same visible history with different recognition delays and reversed delivery order. A lookup at delivery time should fail the run-4 case. Compare a small pinned reference against freezing the whole screen. Count wrong targets, unnecessary stops and how often the person has to repeat themselves. Measure time to silence separately from time to the first correct frame. The fox earns its place if people can tell what it means and interrupt it more easily.

Inspired by [Brian Atwood on timing](https://www.linkedin.com/posts/batwood011_most-people-remark-on-the-low-latency-when-activity-7279526647043694592-42l3), [Sindarin Persona](https://www.npmjs.com/package/@sindarin/persona/v/0.6.0), [Continue, Adapt, or Yield](https://arxiv.org/abs/2609.13117) and [Full-Duplex-Bench](https://arxiv.org/abs/2507.23159). These are design influences. No vendor code or model runs here.

## How to evolve it

```mermaid
flowchart LR
    A[Dictate or type] --> B[Review and send]
    B --> C[Seat reads selected revision]
    C --> D[Render answer]
    D --> E[Same object, new revision]
    E --> F[Point or correct]
    F --> B
    E --> G[Pin evidence]
```

1. **Give “this” a location.** Start with a selected canvas frame. Inspired by [Pi Roam's region handoff](https://github.com/earendil-works/pi/blob/dadd95045c6902b9c05c4f19a0e35bd7c788c553/apps/roam/plugins/canvas/sends.ts#L44-L100), show the destination seat and a thumbnail beside the draft. Capture the existing root, canvas ID, frame ID and sequence at the start of dictation. A later focus change cannot retarget it. Before delivery check seat generation, access and membership. Read only that frame. A lost selection or changed revision deserves a visible explanation. Start read-only. The canvas records stale sequences, so an expected sequence alone cannot guard a write.
2. **Let the visual answer before the agent finishes.** Use the current Python cell and artifact revision for completed observations. Show the last observed value and its age while waiting. For continuous motion use an existing WASM servitor drawing the latest sample locally. Coalesce interim frames, cursors and partial speech in memory. Keep durable revisions for meaningful results and explicit pins. A slow renderer can skip frames without delaying the conversation. If it fails, leave the last good picture and the underlying rows readable.
3. **Make correction cheap.** “Stop speaking”, “freeze this picture” and “stop the build” act on three different owners. Only the last requests a job cancellation. Preserve selection by object ID through sorting and renderer replacement. Share a pinned result first. A guest reading it gains no seat or phone controls.
4. **Then replace the ears.** Keep [composer insertion](../crates/bboxy450-term/src/rich_pane/voice.rs) as today's boundary. A recognizer owns audio and emits text. The seat owns interpretation. The visual owns presentation. A future partial transcript is a disposable preview. Only one reviewed submission may create a turn. No model-specific commands, audio in chart history or network fallback. Retain typing whenever inference is unavailable.

## When an open model makes another path worthwhile

Keep the [streaming conversation decision](../.bboxy/decisions/d1794292861628249-voice-conversation-parked.den) and [voice research](../.bboxy/specs/voice-research.den) intact. On a credible model or runtime change, rerun the same local fixtures on Apple silicon and CPU-only Linux. Include quiet speech, noise, silence, mid-sentence corrections, project names and “run two” versus “run four”. Record model revision, license, hardware, cold start, memory, p50/p95 end-of-speech to usable text and time to first correct painted frame separately. Score intended object and number as well as transcription. Compare with current dictation on Mac and record Linux independently. Prefer a candidate that improves latency without losing target accuracy or privacy. Roll back by changing the recognizer alone.

Before continuous speech ships, replay duplicate finals, delayed results after cancellation, disconnect, A → B → A and a permission change. Require zero unintended submissions, stale paints or duplicate actions. Model turn ownership and renderer generations with TLC and Yarn, and break the generation check as a negative control. Exercise a rejected renderer between two good ones and prove retired instances drain, inspired by [Roam's reload probe](https://github.com/earendil-works/pi/blob/dadd95045c6902b9c05c4f19a0e35bd7c788c553/apps/roam/src/api/v1/testing/hot-swap/probe.ts). The useful benchmark is how quickly the right thing changes under your hand.
