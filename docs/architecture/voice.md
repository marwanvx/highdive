# Voice

The path from microphone to reply. Recognition is off on a new install, and the microphone runs only after the user starts it. Setup is in [using Highdive](../USING.md), settings and commands in [configuration](../CONFIGURATION.md), languages in [compatibility](../COMPATIBILITY.md). The code is in [`crates/voice`](../../crates/voice/src).

The listener is its own process (`highdive listen`): microphone, speech gate, decoder and reflexes. Everything that is not a reflex goes to the daemon.

## Speech gate

Earshot scores 16 ms frames. An utterance opens after three frames at 0.5 or more on a smoothed score (newest frame weighted 0.4), so a click or a door does not open one; the last 16 frames, including those three, are kept. It ends after 336 ms of quiet, judged on the raw score so smoothing cannot split a pause (320 ms split the 300 ms test pause). Sustained noise can still open the gate.

An utterance is at most 20 s. Hands-free finalizes it there. Push-to-talk drops the whole hold and asks to press again; otherwise one hold is one utterance and release ends it.

A full queue never blocks the microphone. A dropped frame, overrun or device switch marks a gap, and that utterance is discarded as incomplete: nothing acts and the bar asks to repeat. A lost device ends listening with an error; Windows first tries to reopen the default microphone.

## Push-to-talk

The key comes from the XDG GlobalShortcuts portal (GNOME 48+, KDE), which needs the installed `io.github.marwanvx.highdive` desktop entry. A refused shortcut is an error and the microphone does not start. A lost portal session is registered again after 1 s, doubling to 30 s. Pressing the key while a task runs stops the task and does not listen.

On Windows the listener holds the talk key with the low-level keyboard hook described in [desktop.md](desktop.md#windows), and the daemon speaks with Windows' own voices ([windows/speech.rs](../../crates/voice/src/windows/speech.rs)) instead of the Linux routes on this page.

## Decoders

| Engine | Where | Activation |
|---|---|---|
| Moonshine | local, streaming | hands-free or push-to-talk |
| whisper.cpp | local, one decode per utterance | hands-free or push-to-talk |
| Deepgram Flux | cloud | push-to-talk only, English only |

**Moonshine** gives partial text during speech. Partials start once a first final has measured the decode cost, and are skipped when they would delay the final, which always gets all the audio. It takes recognition hints: the English command phrases (English only) and up to 256 application names. Hints bias recognition and grant nothing. A size not published for a language gives way to the nearest published one, with a note on stderr.

**whisper.cpp** runs `whisper-cli` for each utterance on one thread, loading the model every time, which is too slow for live use on slow machines. The program is taken from `HIGHDIVE_WHISPER_CLI`, else Highdive's own download, else `PATH`. An English-only model (`.en`) is refused for other languages.

**Flux** is used only when chosen and a `deepgram` key is saved; that choice is the consent to send audio. Each hold opens a connection when the key goes down, before any audio is sent (and a fresh one if speech starts more than 5 s later), to [Flux v1.5](https://developers.deepgram.com/docs/flux/migrate-to-v1-5), sending 16 kHz audio with model-improvement opt-out; release ends the turn. There is no fallback to local recognition and no retry. See [privacy](../PRIVACY.md).

**Audio capture** is mixed to mono and reduced to 16 kHz through a windowed-sinc low-pass ([`resample.rs`](../../crates/voice/src/resample.rs)): flat to 7 kHz, over 40 dB down from 9 kHz.

**Most accurate local model:** for English, Moonshine Medium, by [its publisher's figures](https://moonshine-voice.readthedocs.io/en/latest/models/accuracy/) (6.65% word error averaged over the Open ASR Leaderboard's sets, against 12.00% for Tiny); Highdive has not measured it against Whisper. Settings recommends it. Other languages have no Moonshine Medium; there Whisper `large-v3-turbo` is the largest choice and slow on older machines.

## From text to action

Moonshine returns no probabilities, so a final is checked for plausibility ([`confidence.rs`](../../crates/voice/src/confidence.rs)): enough speech (250 ms), a believable rate of characters per second, no word dominating, few odd characters. A doubtful final does nothing, even if it is a command. The check does not catch a fluent hallucination, and any other plausible sentence goes to the agent. Use push-to-talk or turn the microphone off in noisy or private places.

Reflexes are stop, cancel, pause, yes and no, matched as the whole utterance against English and the voice language ([phrase tables](../../crates/core/src/reflexes)). Stop, cancel and pause also act on partial text, so a partial that equals one halts early. When nothing was running, the sentence goes on: "stop the music" is a request. They never wait for a model. A spoken yes never approves; see [safety](../SAFETY.md).

A final is dropped if Stop was used or the pending question changed since the utterance began, so late speech cannot answer a different prompt.

A new phrase needs a measured reason and must be unmistakable on its own. A new language needs a row in [`languages.tsv`](../../crates/core/src/languages.tsv), pinned speech and OCR files, and a [phrase table](../../crates/core/src/reflexes) registered in [`commands.rs`](../../crates/core/src/commands.rs); tests check that they agree. Add its approval words too ([safety](../SAFETY.md#what-is-detected-and-in-which-language)). Non-English tables have no native-speaker review.

## Model files

Only setup commands and Settings buttons download; the daemon and recognizer never do. Every file is pinned by SHA-256 to what its vendor publishes, in the `*.sha256` manifests beside the code (the `whisper-cli` builds in `whisper.rs`). A download goes to a `.part` file, resumes after a dropped connection and is renamed only when the hash matches.

Locations are in [configuration](../CONFIGURATION.md#files-and-keyring). Moonshine models use the folder layout of Moonshine's own Python package, so copies it fetched are found.

The Moonshine library comes from the official wheel: Linux x86-64 or aarch64, Windows x86-64. `HIGHDIVE_MOONSHINE_LIB` points at another trusted build.

`highdive setup voice` replays two computer-made English clips on each installed Moonshine model and recommends the most accurate one whose 90th-percentile time from end of speech to text is within 1 s. If none is that fast, it recommends the fastest. It only advises and never writes the configuration.

## Spoken replies

The daemon speaks with Piper through `aplay`, so both programs must be on its `PATH`, along with a voice for the language. A voice reads only its own script; Latin text under a non-Latin voice uses the English voice if installed. Otherwise the reply stays on screen. A new request, the talk key, Stop or pause cuts playback off. Piper is one process per reply, started when the request begins so its voice is loaded by the time the text arrives; it is killed if the request ends without a spoken reply, and replaced if the reply needs another voice.

There is no echo cancellation. Use headphones with hands-free.
