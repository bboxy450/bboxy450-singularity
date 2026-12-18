# bboxy450-audio

Sound for the bboxy450 suite. One crate is the home for everything that listens
or speaks, so the phone, the desktop composer and a harness all use the same
code.

Part of [bboxy450-singularity](https://github.com/bboxy450/bboxy450-singularity).

## What it does now

Speech to text, on this machine, with no network:

```rust
use bboxy450_audio::{Transcriber, WhisperCpp};

let whisper = WhisperCpp::find(model_dir).ok_or("whisper.cpp is not installed")?;
let said = whisper.transcribe(Path::new("note.wav"))?;
println!("{}", said.text);
```

- `Transcriber` is the one trait a speech-to-text backend implements.
- `WhisperCpp` runs [whisper.cpp](https://github.com/ggml-org/whisper.cpp)'s
  `whisper-cli` as a process: `brew install whisper-cpp`, and a `ggml-*.bin`
  model in the directory you pass to `find`. It detects the spoken language
  unless you set one, and it is stopped if it runs far longer than the audio.
- `wav::read_header` reads a WAV header, and `wav::speech` checks the one form
  every speech backend here accepts: 16 kHz, mono, 16-bit PCM.

The crate has no dependencies. A backend is a process or a library behind a
trait, never a framework.

## What comes next

Each is a new trait or backend beside `Transcriber`, added when a caller needs it:

- speech generation (text to speech), so a harness can answer aloud;
- streaming in both directions, for real-time voice conversation with a harness;
- other processing steps (voice activity, noise) where a backend needs them.

Try it: `cargo run -p bboxy450-audio --example transcribe -- <models dir> note.wav`.
