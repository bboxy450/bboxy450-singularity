# Talk while the picture changes

Singularity should let you point at work, say what you want to understand and see the answer take shape where you are looking. Speech is good for intent and correction. A picture holds detail, shows uncertainty and stays available while you think. The enduring unit of work is the thing you are both looking at.

Imagine a build in flight. Five timings appear. “Show me the slowest run.” One bar lights up. “How far from normal?” A median line appears in the same chart. “Actually, the second one.” The highlight moves. “Keep this.” The current revision becomes a reference you can return to while the live chart follows the next build.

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
