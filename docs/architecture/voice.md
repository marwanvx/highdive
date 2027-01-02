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

It also grows, up to 2.5 s, to half as long again as the longest pause already spoken through, and by 256 ms after 8 s of speech. Local engines seldom have text before a request ends (they decode whole utterances), so the finished text is judged too: one that asks for more is held until 2.5 s after the speech, and what is said meanwhile joins it. A spoken control such as "stop" is never joined to it. A key press while the microphone is on turns the sentence under way, or the next one, into a held utterance; listening goes on after release.

An utterance is at most 5 minutes, and what was heard by then is sent. A local engine gets a long one in parts, cut at a pause after 45 s (at 55 s without one), and the text is joined.

A full queue never blocks the microphone. The decoder may fall 60 s behind, so speech goes on while the previous request is decoded. A dropped frame, overrun or device switch marks a gap, and that utterance is discarded as incomplete: nothing acts and the bar asks to repeat. A lost device ends listening with an error; Windows first tries to reopen the default microphone.

## Push-to-talk

The bar starts one listener (`highdive listen --bar`) once a voice model is chosen, with the microphone closed; the mic button writes `open` or `close` to its stdin, and the pipe's end ends it. The microphone is open only while the talk key is held or the button is on. A local model is loaded at the first press or click, and audio heard meanwhile waits in the queue. A listener that dies is restarted once, then shown as failed.

The key comes from the XDG GlobalShortcuts portal (GNOME 48+, KDE), which needs the installed `io.github.marwanvx.highdive.voice` desktop entry. GNOME keeps only the shortcuts an app bound last and asks again for the others, so the talk key and the type shortcut, bound by two processes, have an entry each. A refusal is kept in the state folder until the shortcut changes. It is bound beside the button, so a refused shortcut is said once and the button still works. A lost portal session is registered again after 1 s, doubling to 30 s. Pressing the key while a task runs stops the task and does not listen.

On Windows the listener holds the talk key with the low-level keyboard hook described in [desktop.md](desktop.md#windows), and the daemon speaks with Windows' own voices ([windows/speech.rs](../../crates/voice/src/windows/speech.rs)) instead of the Linux routes on this page.

## Decoders

| Engine | Where | Gives |
|---|---|---|
| transcribe.cpp (`.gguf` models) | local, one decode per utterance | text |
| whisper.cpp | local, one decode per utterance | text |
| Deepgram Flux | cloud | text, with partials |
| AI model (`astra`) | your AI provider | the recording itself |

Every engine works with the talk key and the mic button.

**A local model gives no text while you speak**, so captions while speaking need Flux. A spoken "stop" must still act quickly: 192 ms into the first pause of an utterance with under 1.5 s of voice, the decoder reads it once, shows that text, and uses it as the final if no voice follows. If voice resumes, the text is dropped and the whole utterance is decoded at its end, so a stop is never lost or joined to earlier words.

**transcribe.cpp** ([`transcribe.rs`](../../crates/voice/src/transcribe.rs)) runs `.gguf` speech models in the listener through the C API of version 0.6.0, on up to four CPU threads; its GPU module is not installed. The library's version and struct sizes are checked before a struct is passed. The model stays loaded and is freed after 10 minutes with the microphone closed. Where the model has vocabulary boosting it is given the command phrases and up to 256 application names. A transcript the library reports as cut short or repeating is an error, so half a command never acts. `HIGHDIVE_TRANSCRIBE_LIB` points at another trusted build of the same version.

**whisper.cpp** runs `whisper-cli` for each utterance on up to four threads, loading the model every time. The program is taken from `HIGHDIVE_WHISPER_CLI`, else Highdive's own download, else `PATH`. An English-only model (`.en`) is refused for other languages.

**Flux** is used only when chosen and a `deepgram` key is saved; that choice is the consent to send audio. Each utterance has its own connection to [Flux](https://developers.deepgram.com/docs/flux/quickstart), opened when the talk key goes down or, with the microphone on, at local speech onset; no audio leaves before local speech detection, and a connection older than 5 s when speech starts is replaced. It sends 16 kHz audio with model-improvement opt-out and the recognition vocabulary as `keyterm` parameters. English uses `flux-general-en-v1.5`, other languages `flux-general-multi-v1.5` with a `language_hint`.

With the microphone on, a request ends when Flux's turn detection (`eot_threshold` 0.8, `eot_timeout_ms` 7000) says so and the quiet on this computer has lasted as long as the table above gives for its words. Audio keeps flowing until then, so speech that resumes joins the request. An end that Flux keeps for 2.5 s wins even if the local gate still hears sound. A held key ends with `ForceEndTurn` on release; turns the server ends during the hold are joined. There is no fallback to local recognition and no retry. See [privacy](../PRIVACY.md#deepgram-flux-cloud-speech).

**`astra`** transcribes nothing ([`record.rs`](../../crates/voice/src/record.rs)). The gate, talk key and turn timing are the same; at the end of a turn the audio goes as a 16 kHz mono WAV, held in memory, over the control socket (a `voice` line followed by the bytes, at most five minutes) to the agent, which puts it in the same model request as the screen and the tools. No request precedes it. There are no words on this computer, so there are no partials and no spoken stop, yes or no, and a recording never answers a prompt. With the mic on, under 250 ms of speech is dropped. See [agent](agent.md#corrections).

**Audio capture** is mixed to mono and reduced to 16 kHz through a windowed-sinc low-pass ([`resample.rs`](../../crates/voice/src/resample.rs)): flat to 7 kHz, over 40 dB down from 9 kHz. A live voice goes through the same one to a speaker that plays only 16 kHz.

## From text to action

The local engines give Highdive no probabilities, so a final is checked for plausibility ([`confidence.rs`](../../crates/voice/src/confidence.rs)): enough speech (250 ms), a believable rate of characters per second, no word dominating, few odd characters. A doubtful final does nothing, even if it is a command. The check does not catch a fluent hallucination, and any other plausible sentence goes to the agent.

Reflexes are stop, cancel, pause, yes and no, matched as the whole utterance against English and the voice language ([phrase tables](../../crates/core/src/reflexes)). Stop, cancel and pause also act on partial text, so a partial that equals one halts early. When nothing was running, the sentence goes on: "stop the music" is a request. They never wait for a model. A spoken yes never approves; see [safety](../SAFETY.md).

A final is dropped if Stop was used or the pending question changed since the utterance began, so late speech cannot answer a different prompt.

A new phrase needs a measured reason and must be unmistakable on its own. A new language needs a row in [`languages.tsv`](../../crates/core/src/languages.tsv), pinned speech files, and a [phrase table](../../crates/core/src/reflexes) registered in [`commands.rs`](../../crates/core/src/commands.rs); tests check that they agree. Add its approval words too: a section in [words.toml](../../crates/core/src/risk/words.toml) and its code in the list in [risk/tests.rs](../../crates/core/src/risk/tests.rs). Non-English tables have no native-speaker review.

## Models already on the computer

[`found.rs`](../../crates/voice/src/found.rs) lists, only while the Voice page is open, the speech models that known apps keep ([which folders](../PRIVACY.md)). Of each file only the header is read, to tell a Whisper `ggml` file from a `.gguf` speech model and from other files with the same first bytes; only what an engine here can load is offered. A model file is input to a native parser, so it is loaded only after the user picks it.

A picked model is first tried by `highdive setup voice try`, a process of its own, on a short bundled English clip: a crash in a speech library ends only that process. The setting changes only if it answered. If a second run of the clip takes over 3 s, the model is called slow and a smaller one is offered; after 120 s the try gives up.

## Model files

Only setup commands and Settings buttons download; the daemon and recognizer never do. `setup live-check` fetches Cisco's video library for GPT-Live. The one exception to the rule: a session with the screen shared that finds it missing fetches it too, so that nobody has to by hand. Every file is pinned by SHA-256 to what its vendor publishes: the `*.sha256` manifests beside the code, the `whisper-cli` builds in `whisper.rs`, the transcribe.cpp builds in `transcribe.rs`, the Parakeet file in `models.rs` and Cisco's video library in `live/video.rs`. A download goes to a `.part` file, resumes after a dropped connection and is renamed only when the hash matches. Locations are in [configuration](../CONFIGURATION.md#files-and-keyring).

When the spoken language is one of its 25, the model Highdive suggests is Parakeet TDT 0.6B v3 by NVIDIA, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), converted to GGUF by [handy-computer](https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf); otherwise Whisper small on a CPU with AVX2 and Whisper base without.

## Live models

`crates/voice/src/live/`. The microphone goes to a model that answers aloud: Gemini Live, Gemini 4 Live, GPT-Live, Gemini Live Duplex or MiniCPM-o 5.5, chosen by `live_model`.

- `gemini.rs` (Gemini Live and Duplex, Google's Live Interactions API), `bidi.rs` (Gemini 4 Live, `BidiGenerateContent`), `openai.rs` (GPT-Live) and `minicpm.rs` (MiniCPM-o 5.5, ModelBest's realtime API) are the wire formats and do no I/O. `socket.rs` carries them (time limits, reconnecting, closing), `rtc.rs` carries GPT-Live while it sees the screen, and `session.rs` acts on what either says. `devices.rs` is the microphone, speaker and jitter buffer.
- Echo removal (`echo.rs`) takes what is played out of what is heard, so a model does not answer itself.
- The bar gets the loudness of what is left, as in a voice turn. Fifteen seconds of nothing but zeros from the start (`devices.rs` keeps them zero through echo removal) is said on the bar, once: the microphone is muted or dead. After any sound it is not said, as some microphones give zeros in a quiet room.
- Audio leaves in 20 ms chunks with no speech gate, and waits (up to 10 s) while the session connects, so first words are kept.
- When the user starts speaking over the model, playback is held at once, resumed after a short sound and discarded after 0.6 s of speech. More than a second of silence from the model is not queued, as some never stop sending.
- The models get the agent's own tools, made from the same descriptions (`agent/src/live.rs`): `do`, `script`, `elements`, `read_text` and, if memory is on, `memory`; `stop` and `look` belong to the session. A call goes over the control socket (`control/door.rs`) to the worker, which runs it as it runs any model's (`agent/src/replay.rs`), with the same checks and questions. Window handles last from one call to the next. Duplex gets one step per `do`, the others the usual number. No other model takes part.
- `do` takes no screenshot for keys, media, volume, open or focus, and answers as soon as its last input is sent.
- GPT-Live takes no tools: it delegates, and the request, the transcript of what the user said, is a task for OpenAI's usual model. A task that ended in words only is passed on as an answer that confirms nothing, not as finished.
- A typed request goes the usual way to the daemon, which handles stop words and answers to a question first. If the live model takes text (`Model::reads`), the daemon gives it back to the bar, which writes it to the listener. That sends it to the running session, or starts one with no microphone, which ends after a quiet minute. The next session gets the end of the talk; it is kept in memory only, for 30 minutes. The [saved chat](control.md#saved-chats) is never read back.
- MiniCPM-o 5.5 speaks ModelBest's realtime wire: one `session.init` with FC duplex, then one `input.append` per Unit — always one second of 16 kHz sound, 16,000 float32 samples with no header. With the screen shared the mode is omni, fixed at the connection: exactly one JPEG frame per Unit at a fixed 640×360 for the whole session, one of the two sizes they recommend and the one that keeps a 16:9 screen unstretched; small text is read with `read_text` and `elements`, not the frame. The last frame goes again when no newer one has come, and a Unit waits for the first frame. Its session does not survive a dropped connection: a new one begins and is told the talk, and the results of the old one's calls are not sent to it. Typed requests, updates and the talk of a new session go as external events; the documents do not say the model takes what the user types there, so that is unverified.

Pictures, while the screen is shared:

- Each Google model gets about one video frame a second. A second one within a second is never sent to Duplex, which would drop it unsaid.
- Gemini Live and Gemini 4 Live also get a full-size picture as a message of its own: after each `do` (the screen 0.5 s later), for `look`, and, not to be answered, when the user starts speaking. A picture inside a tool result would be shrunk. Gemini Live gets it at the resolution Google advises for using a computer (`ultra_high`). It answers every message, so its picture goes first and unanswered, and the result follows; otherwise it does the next step twice.
- GPT-Live takes video only over WebRTC: sound as Opus both ways, the screen as an H.264 track (`video.rs`) and the events on a data channel. It gets at most one frame a second, of at most 1280×720 pixels in all. Its delegations carry no picture, so the agent takes its own.
- If the video connection cannot be made, or is lost and not made again, it says so, the screen counts as not shared (also for the price) and the talk goes on over the WebSocket.
- What goes with a picture as text ends with the names of the open apps (`Tools::open_apps`, as for a typed task). A typed request's picture also goes with the names of its controls (at most 40, as a task model gets), so that an icon can be clicked by name; a spoken request's picture has none. The picture after a step goes with the names the model was not told yet: a new window's, or the controls that appeared (`new_names`, the rule a task model's views follow). Gemini 4 Live takes no text with the picture at a request's start, so its instructions say how to reach a window behind the one in front.
- A `look` within a second of the last picture gets that one; the daemon takes at most one a second, and a new one right after a `do`.
- Over a WebSocket, pictures never stand in the voice's way (`socket.rs`): a video frame goes only when no sound is waiting, at most one waits and a newer one replaces it, and the next goes only when a pong to a ping sent behind the last says that it has left this computer. The time that took sets the pause after it and the size of the next frame, down to 640 pixels on the longer side. A picture the model is to read keeps at least 1366. A message is given time for its size and for the pictures ahead of it, so a slow line is not taken for a lost one. MiniCPM-o 5.5 is the exception to the sizing: its frames are always at its one fixed size, however the line goes.

A position (`x`, `y` from 0 to 1000, wherever `do` takes one) is on the last picture the model was given. The daemon numbers each picture and the worker keeps the last eight frame targets (`Tools::place`), so a position is mapped and checked like the main agent's. It is refused if that picture is older than 20 s or another window has the focus. The session does not repeat a click at the same position before the model has a new picture. Within one `do`, the group's own check stops at a position that no longer holds. Of several `do` calls made at once only the first runs, and one that aims at a point while the picture after the last step is still on its way is refused; the model is told so.

A `do` that a picture follows is waited for however long it takes; another call, and every call of Duplex, is answered "still running" after 10 s.

- Gemini 4 Live cuts itself off at every message of ours that is a turn, so what needs no answer goes as video, and a result that a picture follows is scheduled silent. A dropped connection resumes with the server's handle. A turn that ends with nothing in it is asked for again, at most twice for a request and never after an action.
- A lost connection is made again up to five times in a row, after 0.5, 1, 2, 4 and 4 s. Google allows one connection per session and goes on counting a lost one for a while, so being refused on the way back is not final. After two refusals, or when the server no longer knows the session, a new one begins. It gets the last 3000 characters of the talk as a silent message (Duplex takes none), and no results of the old one's calls.
- What a model that calls tools says after a step is kept back until 0.6 s pass with no call, 2 s at most: a call that comes first drops it, as it was only a remark on that step. A prompt rule alone does not stop such remarks, because Google's models answer the picture after every step. Duplex sends sound without a break, so nothing of it is kept back.
- The bar shows the model's words as they come: the reply so far, again and again, which `Reply.qml` continues. They go to it as the state `said`, which the journal leaves out. With `spoken_replies` off the sound still comes, as the words are its transcript, and is not played.
- A session ends on the mic button, Stop, two quiet minutes, 30 s with no answer, the daily limit or a failure, always with one sentence.
- The whole start, the keyring's question and the spending file included, has 45 s; then the bar says so and the microphone closes (`cli/src/live.rs`).
- A failure's sentence ends with the maker's error code and the HTTP status or close code, such as "(too_many_requests, HTTP 429)", and the debug log adds what kind of message went last. Both hold only words from a list of ours (`CODES` in `mod.rs`) and numbers, never the server's text.
- The wire formats follow the makers' documents and SDKs, and the tests run them against local servers that speak their examples (`crates/voice/tests/fixtures/live/`) and, for WebRTC, a peer on the same computer (`rtc_tests.rs`). What has been run against the real services is in [compatibility](../COMPATIBILITY.md#live-models).

## Spoken replies

The daemon speaks with Piper through `aplay`, so both programs must be on its `PATH`, along with a voice for the language. A voice reads only its own script; Latin text under a non-Latin voice uses the English voice if installed. Otherwise the reply stays on screen. A new request, the talk key, Stop or pause cuts playback off. Piper is one process per reply, started when the request begins so its voice is loaded by the time the text arrives; it is killed if the request ends without a spoken reply, and replaced if the reply needs another voice.

There is no echo cancellation.
