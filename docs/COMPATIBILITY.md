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


## Isolated GNOME launch check

On 2026-12-21, an Ubuntu 26.04.1 headless GNOME Shell 50.1 Wayland session used a private bus, temporary home, one 1280×800 virtual monitor and the repository extension. With Settings closed, `gio launch` returned success and D-Bus started the service, but the bridge reported zero candidates for over 16 seconds. GTK activation yielded `org.gnome.Settings`. On a separate Xvfb display Settings exposed the X11 class `gnome-control-center`. No title or executable alias was added.

A launch-only adapter exercised Highdive's `open_app` executor with real launch, listing, activation and focus. Separate bridge reads confirmed one Settings window, the same native ID on reuse, a new Text Editor window, and focus back on the original Settings ID. A second session started with Text Editor closed and repeated the checks in the opposite order. This check used no capture or input portal, provider, or personal session. It cannot establish the cause of an earlier unlabelled launch on a different session.

## Interface languages

The approval policy recognises risky controls in English, French, German, Spanish, Portuguese, Italian, Russian, Turkish, Chinese, Japanese, Hindi and Arabic, plus structure the toolkit exposes in any language. In any other language it asks more instead of less. Speech recognition, reflexes and OCR are separate and have their own language limits. See [what is detected](SAFETY.md#what-is-detected-and-in-which-language).
