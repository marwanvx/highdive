# Desktop compatibility and test coverage

Highdive is an early Linux project. Run `./run` from the checkout: there is no published installer, update channel, or release package yet. The Qt bar needs X11 or XWayland even when the agent uses native Wayland capture and input.

| Environment | What is available | What is verified or limited |
|---|---|---|
| Linux, native X11 | Desktop agent through MIT-SHM capture and XTEST input | CI tests real X11 input, capture and the Qt bar against isolated Xvfb fixtures, not the full application or hardware matrix. With several monitors, a frame covers the monitors the focused window touches (the strip between them is black) and clicks map back to root pixels; this is tested with fake layouts of two monitors, not on a real second screen. |
| Linux, GNOME 45 to 50 Wayland | Desktop agent with the included [Highdive Shell extension](ARCHITECTURE.md#gnome-shell-extension), a saved combined screen/input portal grant, and XWayland for the bar | The extension declares Shell 45 to 50 on the evidence in [GNOME Shell versions](#gnome-shell-versions). Only 50.1 has run in a headless Shell; 45 to 49 are source-checked, not run. Every granted monitor is bound when a window on it is framed; the focused window's monitor chooses the stream. A buffer whose shape does not match its monitor (a rotated stream) is refused, not cropped. CI tests the extension logic with fixtures, not a complete live compositor session. [Selected GNOME 50.1 tests](ARCHITECTURE.md#linux-desktop-adapters) are documented separately. |
| Linux, KDE Plasma Wayland | Portal and shortcut checks can be available | **Genuine gap.** Wayland gives apps no window positions or focus; GNOME has the Highdive extension for that and KDE would need a KWin script or D-Bus service that does the same. The agent refuses to start and says so, and `highdive doctor` fails with the same text. A valid desktop portal does not establish KDE desktop control. |
| Sway, Hyprland, River, labwc, Wayfire, niri | No supported full agent backend | **Genuine gap.** These need a window-position source built on `wlr-foreign-toplevel` (with the positions it does not carry). The agent refuses to start and names the compositor. |
| Other Wayland desktops (COSMIC and others) | No supported full agent backend | **Genuine gap**, same refusal. A Wayland session that names no desktop is tried as GNOME and fails with the bridge's own message if it is not. |

The backend is chosen from the session type (`XDG_SESSION_TYPE`, then `WAYLAND_DISPLAY`, then `DISPLAY`) and `XDG_CURRENT_DESKTOP`, in one place (`DesktopSession::backend`) shared by the agent, `highdive doctor` and Settings, not from `WAYLAND_DISPLAY` alone: an X11 session with XWayland variables left over takes the X11 backend.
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

- **No local streaming model.** Moonshine publishes streaming models only for English, Arabic, German, Spanish, Japanese, Chinese, Tagalog and Vietnamese. For Korean and Ukrainian it has only older non-streaming models under a non-commercial licence, which Highdive's streaming interface cannot use; French, Hindi, Italian, Dutch, Portuguese, Russian and Turkish have none. For these, choose Whisper in Settings → Voice (download a size, or use your own multilingual ggml file; an English-only `.en` model is refused), or type. Automatic then uses English and Settings says why. Deepgram Flux listens in English only.
- **Moonshine sizes.** Small is published for English, German, Spanish and Japanese, and is not pinned here yet; choosing it falls back to Tiny (English also has Medium). The other languages have Tiny only. Accuracy of the Tiny models in other languages has not been measured by Highdive.
- **Moonshine library.** `highdive setup library` installs it from the official 0.1.6 wheel for x86-64 (glibc 2.34 or newer) or aarch64 (glibc 2.31 or newer). Moonshine publishes no other Linux CPU, so there local recognition is unavailable unless `HIGHDIVE_MOONSHINE_LIB` points at a build you trust.
- **Spoken replies.** There is no Tagalog Piper voice, so Tagalog replies stay on screen. A voice speaks only text in its own script (an Arabic reply is never read by the English voice, English text under a Japanese voice is read by the English voice when it is installed). Japanese, Korean and Chinese voices need a Piper build with their phonemizer; this was not tested here with Piper 1.9.2.
- **Reading text on screen.** Highdive downloads and checks the Tesseract fast data for the language and English. A language the pinned data does not cover is used when Tesseract itself has it installed (`tesseract --list-langs`). Text in a script the data lacks is not read.
- **Spoken controls.** Stop, cancel, pause, scroll, volume, play/pause, yes and no work in English and in the voice language. The non-English tables have had no native-speaker review, and a word that starts everyday sentences (such as Spanish "para") is left out on purpose, so a few natural phrases will go to the agent instead. The Stop button, double Escape and `highdive stop` work in every language. Recognition quality, not the table, decides most misses.
- **Agent replies.** The agent is asked to answer in the language of the request. Quality depends on the engine and model chosen.

Files follow `XDG_CACHE_HOME` and `XDG_DATA_HOME`; see [Architecture](ARCHITECTURE.md#voice-debugging).

## GNOME Shell versions

`metadata.json` lists Shell 45, 46, 47, 48, 49 and 50. The extension is ESM, which Shell 45 introduced. Every Shell and mutter API it calls was looked up in the `gnome-45` to `gnome-50` branches of the GNOME sources (headers, `window.c`, `display.c`, `shell-global.c`, `messageTray.js`, `layout.js`, `overview.js`, `popupMenu.js`, `modalDialog.js`, `main.js`):

- present in all six: the display's monitor, focus, stacking and tab-list getters; `restacked`, `workareas-changed`, `in-fullscreen-changed` and `window-created`; the window's frame and buffer rectangles, monitor, type, pid, class and its position, size, workspace and unmanaged signals; the monitor manager's `monitors-changed`; the `FLAG_REPEATED` and `FLAG_SYNTHETIC` event flags, `get_source_device`, `get_device_node` and `Clutter.Seat.warp_pointer`; the Shell's `get_pointer`, `get_window_actors`, `backend`, `workspace_manager`, the message tray banner, `addChrome` with `trackFullscreen` and `affectsStruts`, the overview's `showing`, `hiding` and `hidden`, and `Main.actionMode`, which is `POPUP` under a popup menu and `SYSTEM_MODAL` under a modal dialog;
- **absent in 45 and 46, handled:** `Meta.Window.get_client_content_rect` (added in 47: the frame, less the border of a server-decorated X11 window) is computed from `frame_rect_to_client_rect` by the same rule, and `stage.context` (47) gives way to `Clutter.get_default_backend()` for the pointer restore. Both have tests with fake windows in `gnome-extension/test.js`.

Not established: no Shell older than 50.1 has been started (the headless recipe in [ARCHITECTURE.md](ARCHITECTURE.md#gnome-shell-extension) needs a container per release, which CI does not run yet), so behaviour of the GJS bindings, rendering and focus on 45 to 49 is expected from the sources, not observed. `highdive doctor` fails a Shell outside 45 to 50 with that range. Shell 51 and later are not declared until someone checks them the same way.

## Monitors and rotation

X11: RandR monitors give one stream each; a window's frame is the box of the monitors it touches, in root pixels. Wayland: the portal grant lists one stream per monitor; the Shell extension reports which monitor the focused window is on, and a monitor with no granted stream, or two streams for one monitor, gives no frame. A window that reaches past its monitor shows only the part on it, and points on the rest are refused. Rotated and portrait monitors: the coordinate math covers all four quarter turns (tests with fake rotated layouts), and mutter is expected to deliver the monitor as the user sees it, so a rotated monitor needs no turn. A buffer whose shape contradicts the monitor's (for instance a portrait buffer for a landscape rectangle) is refused with `stream_rotation`, because cropping it would read the wrong pixels. No physical second or rotated monitor has been tested.

## Time limits

The limits on accessibility scans, bridge calls, the terminal check, frame freshness and the doctor probes are base values multiplied by a factor from 1 to 4 that a short CPU probe measures at first use (`HIGHDIVE_TIME_FACTOR` overrides it). A limit that fires is retried once at the ceiling. If it fires again, a check that only adds safety (the password-field scan, the terminal check) is skipped and the next tool result says "unverified: ... did not finish in time"; the work is not refused for being slow. A found private field, a changed focus, no frame or no window geometry still refuse. A retry that succeeds raises the factor. The agent loop's settle and focus-verify limits (`run.rs`) are separate work.

## Isolated GNOME launch check

On 2026-12-21, an Ubuntu 26.04.1 headless GNOME Shell 50.1 Wayland session used a private bus, temporary home, one 1280×800 virtual monitor and the repository extension. With Settings closed, `gio launch` returned success and D-Bus started the service, but the bridge reported zero candidates for over 16 seconds. GTK activation yielded `org.gnome.Settings`. On a separate Xvfb display Settings exposed the X11 class `gnome-control-center`. No title or executable alias was added.

A launch-only adapter exercised Highdive's `open_app` executor with real launch, listing, activation and focus. Separate bridge reads confirmed one Settings window, the same native ID on reuse, a new Text Editor window, and focus back on the original Settings ID. A second session started with Text Editor closed and repeated the checks in the opposite order. This check used no capture or input portal, provider, or personal session. It cannot establish the cause of an earlier unlabelled launch on a different session.

## Interface languages

The approval policy recognises risky controls in English, French, German, Spanish, Portuguese, Italian, Russian, Turkish, Chinese, Japanese, Hindi and Arabic, plus structure the toolkit exposes in any language. In any other language it asks more instead of less. Speech recognition, reflexes and OCR are separate and have their own language limits. See [what is detected](SAFETY.md#what-is-detected-and-in-which-language).
