# Desktop compatibility and test coverage

Highdive is an early Linux project. Run `./run` from the checkout: there is no published installer, update channel, or release package yet. The Qt bar needs X11 or XWayland even when the agent uses native Wayland capture and input.

| Environment | What is available | What is verified or limited |
|---|---|---|
| Linux, native X11 | Desktop agent through MIT-SHM capture and XTEST input | CI tests real X11 input, capture and the Qt bar against isolated Xvfb fixtures, not the full application or hardware matrix. This route supports one monitor. |
| Linux, GNOME 50 Wayland | Desktop agent with the included [Highdive Shell extension](ARCHITECTURE.md#gnome-shell-extension), a saved combined screen/input portal grant, and XWayland for the bar | The live path uses one monitor. CI tests the extension logic with fixtures, not a complete live compositor session. [Selected GNOME 50.1 tests](ARCHITECTURE.md#linux-desktop-adapters) are documented separately. |
| Linux, KDE Plasma Wayland | Portal and shortcut checks can be available | The full agent still needs GNOME window geometry on Wayland. A valid desktop portal or a passing portal check from `highdive doctor` does not establish full KDE desktop control. |
| Other Wayland desktops | No supported full agent backend | Sway and Hyprland are not supported. |
| Windows | Not built or tested yet | Planned after Linux. CI stopped compiling it until that work starts. |
| macOS | No supported desktop app | Not a target of the desktop test workflow. |

The Sandy Bridge job is configured to start the release CLI under QEMU without AVX2, run Tesseract on an English fixture and transcribe one WAV with Tiny English. This is not a physical-machine test: it does not establish speaker accuracy, a working microphone, a packaged install or desktop control. See the [CI workflow](../.github/workflows/ci.yml) for the current checks.

On a PR that changes only top-level Markdown, `docs/**` or `openspec/**`, the [workflow’s path check](../.github/workflows/ci.yml) skips the expensive builds/tests. A green documentation-only PR therefore does not mean these platform checks ran. On a code change, the Linux jobs are configured to run workspace tests, model-free replay, GNOME extension logic, isolated X11 fixtures and the strict scripted task suite. None establishes success with a live provider or physical microphone.

Use the square Stop button or `highdive stop` for an active task. Double Escape needs native X11 or the compatible GNOME extension and must be enabled; the start shortcut also depends on setup. Automatic takeover on ordinary typing or pointer movement has not been verified across desktops and is not a substitute for Stop.


## Voice languages

One `voice_language` setting (Settings → Voice, or `voice_language` in the config; empty means automatic) drives speech recognition, reading text on screen, spoken controls and the reply voice. Automatic uses the system language (`LC_ALL`, `LC_MESSAGES`, `LANGUAGE`, `LANG`) when the chosen speech model serves it, and English otherwise. `highdive setup voice languages` prints this table for the machine, with what is installed. The interface itself stays English.

| Language | Moonshine (pinned sizes) | Piper voice | Tesseract | Spoken controls |
|---|---|---|---|---|
| English | tiny, medium | Amy | eng | yes (native) |
| Arabic | tiny | Kareem | ara | yes |
| German | tiny | Thorsten | deu | yes |
| Spanish | tiny | davefx | spa | yes |
| French | none | Siwis | fra | yes |
| Hindi | none | Pratham | hin | yes |
| Italian | none | Paola | ita | yes |
| Japanese | tiny | Kokoro | jpn | yes |
| Korean | none | KSS | kor | yes |
| Dutch | none | Pim | nld | yes |
| Portuguese | none | Faber | por | yes |
| Russian | none | Irina | rus | yes |
| Turkish | none | DFKI | tur | yes |
| Ukrainian | none | Lada | ukr | yes |
| Vietnamese | tiny | VAIS1000 | vie | yes |
| Chinese (Simplified) | tiny | Huayan | chi_sim | yes |
| Tagalog | tiny | none | fil | yes |

Genuine gaps, stated as they are:

- **No local streaming model.** Moonshine publishes streaming models only for English, Arabic, German, Spanish, Japanese, Chinese, Tagalog and Vietnamese. For Korean and Ukrainian it has only older non-streaming models under a non-commercial licence, which Highdive's streaming interface cannot use; French, Hindi, Italian, Dutch, Portuguese, Russian and Turkish have none. For these, choose Whisper (`voice_model = "whisper"` with a multilingual model and `HIGHDIVE_WHISPER_CLI` and `HIGHDIVE_WHISPER_MODEL` set; an English-only `.en` model is refused), or type. Automatic then uses English and Settings says why. Deepgram Flux listens in English only.
- **Moonshine sizes.** Small is published for English, German, Spanish and Japanese, and is not pinned here yet; choosing it falls back to Tiny (English also has Medium). The other languages have Tiny only. Accuracy of the Tiny models in other languages has not been measured by Highdive.
- **Moonshine library.** `highdive setup library` installs it from the official 0.1.6 wheel for x86-64 (glibc 2.34 or newer) or aarch64 (glibc 2.31 or newer). Moonshine publishes no other Linux CPU, so there local recognition is unavailable unless `HIGHDIVE_MOONSHINE_LIB` points at a build you trust.
- **Spoken replies.** There is no Tagalog Piper voice, so Tagalog replies stay on screen. A voice speaks only text in its own script (an Arabic reply is never read by the English voice, English text under a Japanese voice is read by the English voice when it is installed). Japanese, Korean and Chinese voices need a Piper build with their phonemizer; this was not tested here with Piper 1.9.2.
- **Reading text on screen.** Highdive downloads and checks the Tesseract fast data for the language and English. A language the pinned data does not cover is used when Tesseract itself has it installed (`tesseract --list-langs`). Text in a script the data lacks is not read.
- **Spoken controls.** Stop, cancel, pause, scroll, volume, play/pause, yes and no work in English and in the voice language. The non-English tables have had no native-speaker review, and a word that starts everyday sentences (such as Spanish "para") is left out on purpose, so a few natural phrases will go to the agent instead. The Stop button, double Escape and `highdive stop` work in every language. Recognition quality, not the table, decides most misses.
- **Agent replies.** The agent is asked to answer in the language of the request. Quality depends on the engine and model chosen.

Files follow `XDG_CACHE_HOME` and `XDG_DATA_HOME`; see [Architecture](ARCHITECTURE.md#voice-debugging).

## Isolated GNOME launch check

On 2026-12-21, an Ubuntu 26.04.1 headless GNOME Shell 50.1 Wayland session used a private bus, temporary home, one 1280×800 virtual monitor and the repository extension. With Settings closed, `gio launch` returned success and D-Bus started the service, but the bridge reported zero candidates for over 16 seconds. GTK activation yielded `org.gnome.Settings`. On a separate Xvfb display Settings exposed the X11 class `gnome-control-center`. No title or executable alias was added.

A launch-only adapter exercised Highdive's `open_app` executor with real launch, listing, activation and focus. Separate bridge reads confirmed one Settings window, the same native ID on reuse, a new Text Editor window, and focus back on the original Settings ID. A second session started with Text Editor closed and repeated the checks in the opposite order. This check used no capture or input portal, provider, or personal session. It cannot establish the cause of an earlier unlabelled launch on a different session.
