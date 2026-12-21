# Swarm Room

Open the room beside a rich harness conversation. Use the player's **Zoom** for focus or **Float** to keep the readings beside the original composer. The fox blinks. **Still** stops the motion. The portrait is the original project asset. A blink never indicates an open microphone.

Use the composer mic or type “Which seat is building this?” A seat can answer by pointing to a reading and updating its caption. Dictation stays in the normal reviewable draft. No recording or shell control is granted to the WASM player. The agent cannot see local taps. Refer to the seat by name in a follow-up.

## Explore

Tap the fox to rehearse an interruption with scripted data. Next and Back step through the conversation, from agreement to a lost connection and recovery. Swarm returns to your own reading.

- A gold ring identifies the speaker's reference. The line leads from the selected row to the highlighted field. The blue selection belongs to you. Select another seat to compare. **Follow** returns to the speaker's reference and clears the pin.
- **Hold** preserves the current reading and timestamp. While held, choose another seat or let a new observation arrive. Wide displays and tall phones show both panels. In a compact view use Follow to get back to the current reading.
- **Quiet** hides commentary while updates continue. **Speak** restores it. This is visual narration. **Still** and **Blink** control the portrait. Keys H, F, Q, M and N/P operate hold, follow, quiet, motion and paging with the player focused.
- Each mark across the top represents one observed seat. Green is active, gold waiting, blue idle and grey unknown. Mint ticks on a row count claimed and reported tasks up to six. The first task is shown with the total count when there are several. **Next** cycles pages.
- Close or dock the player to put the room away. Stop a running feed by cancelling its Python execution. A bounded feed ends on its own. It leaves the latest dated picture available.

## Open from a seat

Run `make playground-room` in the signed checkout, then in Singularity Python from that root run the following. The build uses the existing guest ABI and the project's pinned Python image tools. It writes no source data into Git.

```python
import runpy
feed = runpy.run_path("lab/playground/feed.py")
room = feed["publish"](bboxy, sql, "target/room/room.wasm")
store["swarm-room"] = room
f'[Swarm Room](artifact:{room["id"]})'
```

Use the unpinned link in the harness for updates. Use the returned snapshot reference for immutable evidence. Reuse the exact prior handle. To point at the calling seat's work, use this in the same workspace.

```python
import runpy
feed = runpy.run_path("lab/playground/feed.py")
me = bboxy.orient()["actor"]["seat_id"]
store["swarm-room"] = feed["publish"](
    bboxy, sql, "target/room/room.wasm", previous=store["swarm-room"],
    point=me, highlight="task", note="Here is the work I am doing."
)
```

Choose seat, task, build or usage for the highlighted field. For a bounded live feed replace `publish` in the second example with `watch` and set `samples=6, interval=30`. It sends one reading immediately and five more with 30 seconds between calls. No permanent poller. Each update creates one local artifact revision. On conflict, read the current revision and reconcile. An interrupted watch may have published intermediate revisions.

The publisher reads only the current swarm, up to 16 pages and 12 open seats. A named seat gets priority. A partial badge warns of truncation or missing history. Data includes names, task titles, generated notes, the latest recorded Make command status and aggregate session token counts when available. The fallback is total recorded command wall time, which may include overlapping commands. No inferred tokens or CPU percentages. Host load is the one-minute load average. Disk is free space at staging. Keep the artifact within that audience. Treat missing or old readings as unknown. No raw command lines or transcript are displayed.

## Rehearse and evaluate

`python3 lab/playground/voice.py` shows the scripted conversation, including agreement, a long pause, a late reference, duplicate delivery, correction, interruption, background speech, disconnect and recovery. It exercises the same [Playground SDK](../../docs/playground.py) as the [shared attention example](../../docs/voice-visual.md).

To compare a local model, use `python3 lab/playground/voice.py --adapter /path/local.py --cases /path/cases.json`. Only use trusted local modules. The runner imports the module as Python. Keep recordings and models out of Git. The evaluation tool itself makes no network calls.

A module supplies four independent functions. `transport(wav_bytes)` returns received WAV bytes. `recognize(received)` returns text. `turn(text)` returns question, correction, stop, background, backchannel or silence. `synthesize(reply)` returns WAV bytes. An identity transport covers the local case. Substitute one function at a time with the same recordings. The adapter is responsible for staying local.

```json
[
  {"audio":"quiet.wav","text":"","cue":"silence"},
  {"audio":"wait.wav","text":"wait","cue":"stop"},
  {"audio":"point.wav","text":"what changed","cue":"question","reply":"Run four was slower."}
]
```

Report exact case-insensitive word matches, turn decisions, voiced replies and median and p95 elapsed processing time in milliseconds before and after synthesis. An empty set, invalid recording or any transcript or intent mismatch fails. Measure hardware and model versions alongside these figures. This evaluates completed clips. It does not assess partial speech, acoustic echo, real call jitter or intelligibility.

## Evidence

Run `make test-native-playground`. The native Stage loads the compiled room, takes scripted taps, replaces a seat generation, preserves held data and renders offscreen at desktop and phone sizes. The Yarn and TLA+ models check that selection never jumps to a restarted seat and that updates preserve pins. Both broken controls must fail. The models cover finite transitions, not pixel quality, device timing or language accuracy.
