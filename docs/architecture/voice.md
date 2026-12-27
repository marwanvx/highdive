# Voice

The path from microphone to reply. Recognition is off on a new install, and the microphone runs only after the user starts it. Setup is in [using Highdive](../USING.md), settings and commands in [configuration](../CONFIGURATION.md), languages in [compatibility](../COMPATIBILITY.md). The code is in [`crates/voice`](../../crates/voice/src).

The listener is its own process (`highdive listen`): microphone, speech gate, decoder and reflexes. Everything that is not a reflex goes to the daemon.

## Speech gate

Earshot scores 16 ms frames. An utterance opens after three frames at 0.5 or more on a smoothed score (newest frame weighted 0.4), so a click or a door does not open one; about 500 ms before it, those frames included, are kept. Voice is judged on the raw score so smoothing cannot split a pause. Sustained noise can still open the gate.

There are two ways to talk. A held talk key makes one utterance, sent on release however long the pauses. With the microphone on, the pause that ends a request depends on the evidence ([`turn.rs`](../../crates/voice/src/turn.rs)):

| What the text so far says | Quiet that ends the request |
|---|---|
| a spoken control such as "stop" | 400 ms |
| ends a sentence | 960 ms |
| nothing either way, or the engine gives none | 1.1 s |
| ends in a comma, conjunction, article or filler | 2.5 s |

It also grows, up to 2.5 s, to half as long again as the longest pause already spoken through, and by 256 ms after 8 s of speech. Local engines seldom have text before a request ends (Moonshine decodes only closed lines, whisper.cpp only whole utterances), so the finished text is judged too: one that asks for more is held until 2.5 s after the speech, and what is said meanwhile joins it. A spoken control such as "stop" is never joined to it. A key press while the microphone is on turns the sentence under way, or the next one, into a held utterance; listening goes on after release.

An utterance is at most 5 minutes, and what was heard by then is sent. A local engine gets a long one in parts, cut at a pause after 45 s (at 55 s without one), and the text is joined.

A full queue never blocks the microphone. The decoder may fall 60 s behind, so speech goes on while the previous request is decoded. A dropped frame, overrun or device switch marks a gap, and that utterance is discarded as incomplete: nothing acts and the bar asks to repeat. A lost device ends listening with an error; Windows first tries to reopen the default microphone.

## Push-to-talk

The bar starts one listener (`highdive listen --bar`) once a voice model is chosen, with the microphone closed; the mic button writes `open` or `close` to its stdin, and the pipe's end ends it. The microphone is open only while the talk key is held or the button is on. A local model is loaded at the first press or click, and audio heard meanwhile waits in the queue. A listener that dies is restarted once, then shown as failed.

The key comes from the XDG GlobalShortcuts portal (GNOME 48+, KDE), which needs the installed `io.github.marwanvx.highdive.voice` desktop entry. GNOME keeps only the shortcuts an app bound last and asks again for the others, so the talk key and the type shortcut, bound by two processes, have an entry each. A refusal is kept in the state folder until the shortcut changes. It is bound beside the button, so a refused shortcut is said once and the button still works. A lost portal session is registered again after 1 s, doubling to 30 s. Pressing the key while a task runs stops the task and does not listen.

On Windows the listener holds the talk key with the low-level keyboard hook described in [desktop.md](desktop.md#windows), and the daemon speaks with Windows' own voices ([windows/speech.rs](../../crates/voice/src/windows/speech.rs)) instead of the Linux routes on this page.

## Decoders

| Engine | Where | Gives |
|---|---|---|
| Moonshine | local, streaming | text, with partials |
| whisper.cpp | local, one decode per utterance | text |
| Deepgram Flux | cloud | text, with partials |
| AI model (`astra`) | your AI provider | the recording itself |

Every engine works with the talk key and the mic button.

**Moonshine** gives partial text during speech. Partials start once a first final has measured the decode cost, and are skipped when they would delay the final, which always gets all the audio. It takes recognition hints: the English command phrases (English only) and up to 256 application names. Hints bias recognition and grant nothing. A size not published for a language gives way to the nearest published one, with a note on stderr.

**whisper.cpp** runs `whisper-cli` for each utterance on up to four threads, loading the model every time, which is slow on older machines. The program is taken from `HIGHDIVE_WHISPER_CLI`, else Highdive's own download, else `PATH`. An English-only model (`.en`) is refused for other languages.

**Flux** is used only when chosen and a `deepgram` key is saved; that choice is the consent to send audio. Each utterance has its own connection to [Flux](https://developers.deepgram.com/docs/flux/quickstart), opened when the talk key goes down or, with the microphone on, at local speech onset; no audio leaves before local speech detection (and a connection older than 5 s when speech starts is replaced). It sends 16 kHz audio with model-improvement opt-out and the recognition vocabulary as `keyterm` parameters. English uses `flux-general-en-v1.5`, other languages `flux-general-multi-v1.5` with a `language_hint`. With the microphone on, a request ends when Flux's turn detection (`eot_threshold` 0.8, `eot_timeout_ms` 7000) says so and the quiet on this computer has lasted as long as the table above gives for its words. Audio keeps flowing until then, so speech that resumes joins the request. An end that Flux keeps for 2.5 s wins even if the local gate still hears sound. A held key ends with `ForceEndTurn` on release; turns the server ends during the hold are joined. There is no fallback to local recognition and no retry. See [privacy](../PRIVACY.md).

**`astra`** transcribes nothing ([`record.rs`](../../crates/voice/src/record.rs)). The gate, talk key and turn timing are the same; at the end of a turn the audio goes as a 16 kHz mono WAV, held in memory, over the control socket (a `voice` line followed by the bytes, at most five minutes) to the agent, which puts it in the same model request as the screen and the tools. No request precedes it. There are no words on this computer, so there are no partials and no spoken stop, yes or no, and a recording never answers a prompt. With the mic on, under 250 ms of speech is dropped. See [agent](agent.md#corrections).

**Audio capture** is mixed to mono and reduced to 16 kHz through a windowed-sinc low-pass ([`resample.rs`](../../crates/voice/src/resample.rs)): flat to 7 kHz, over 40 dB down from 9 kHz.

Settings offers Moonshine Medium (English only) first, as the most accurate local model by [its publisher's figures](https://moonshine-voice.readthedocs.io/en/latest/models/accuracy/). Highdive has not measured it against Whisper.

## From text to action

Moonshine returns no probabilities, so a final is checked for plausibility ([`confidence.rs`](../../crates/voice/src/confidence.rs)): enough speech (250 ms), a believable rate of characters per second, no word dominating, few odd characters. A doubtful final does nothing, even if it is a command. The check does not catch a fluent hallucination, and any other plausible sentence goes to the agent.

Reflexes are stop, cancel, pause, yes and no, matched as the whole utterance against English and the voice language ([phrase tables](../../crates/core/src/reflexes)). Stop, cancel and pause also act on partial text, so a partial that equals one halts early. When nothing was running, the sentence goes on: "stop the music" is a request. They never wait for a model. A spoken yes never approves; see [safety](../SAFETY.md).

A final is dropped if Stop was used or the pending question changed since the utterance began, so late speech cannot answer a different prompt.

A new phrase needs a measured reason and must be unmistakable on its own. A new language needs a row in [`languages.tsv`](../../crates/core/src/languages.tsv), pinned speech and OCR files, and a [phrase table](../../crates/core/src/reflexes) registered in [`commands.rs`](../../crates/core/src/commands.rs); tests check that they agree. Add its approval words too ([safety](../SAFETY.md#what-is-detected-and-in-which-language)). Non-English tables have no native-speaker review.

## Model files

Only setup commands and Settings buttons download; the daemon and recognizer never do. Every file is pinned by SHA-256 to what its vendor publishes, in the `*.sha256` manifests beside the code (the `whisper-cli` builds in `whisper.rs`). A download goes to a `.part` file, resumes after a dropped connection and is renamed only when the hash matches.

Locations are in [configuration](../CONFIGURATION.md#files-and-keyring). Moonshine models use the folder layout of Moonshine's own Python package, so copies it fetched are found.

The Moonshine library comes from the official wheel: Linux x86-64 or aarch64, Windows x86-64. `HIGHDIVE_MOONSHINE_LIB` points at another trusted build.

`highdive setup voice` replays two computer-made English clips on each installed Moonshine model and recommends the most accurate one whose 90th-percentile time from end of speech to text, including the pause that ends a request, is within 1.8 s. If none is that fast, it recommends the fastest. It only advises and never writes the configuration.

## Live conversation

`crates/voice/src/live/`. The microphone goes to a model that answers aloud: Gemini Live, GPT-Live or Gemini Live Duplex, chosen by `live_model`.

- `gemini.rs` and `openai.rs` are each maker's wire format and do no I/O; `socket.rs` carries them (time limits, three reconnects, closing); `session.rs` acts on what they say; `devices.rs` is the microphone, speaker and jitter buffer.
- Echo removal (`echo.rs`) takes what is played out of what is heard, so a model does not answer itself.
- Audio leaves in 20 ms chunks with no speech gate, and waits (up to 10 s) while the session connects, so first words are kept.
- When the user starts speaking over the model, playback is held at once, resumed after a short sound and discarded after 0.6 s of speech.
- The models get four tools: `act` (up to five `do` steps, aimed by name), `task` (hand work to the chosen AI), `stop` and `look`. GPT-Live takes no tools: it delegates, and the request is the transcript of what the user said.
- `act` runs the same checks as a model's `do`, takes no screenshot for keys, media, volume, open or focus, and answers as soon as its last input is sent.
- A session ends on the mic button, Stop, two quiet minutes, 30 s with no answer, the daily limit or a failure, always with one sentence.
- The wire formats follow the makers' documents and SDKs and are tested only against local servers that speak their examples. No real session has been run.

## Spoken replies

The daemon speaks with Piper through `aplay`, so both programs must be on its `PATH`, along with a voice for the language. A voice reads only its own script; Latin text under a non-Latin voice uses the English voice if installed. Otherwise the reply stays on screen. A new request, the talk key, Stop or pause cuts playback off. Piper is one process per reply, started when the request begins so its voice is loaded by the time the text arrives; it is killed if the request ends without a spoken reply, and replaced if the reply needs another voice.

There is no echo cancellation.
