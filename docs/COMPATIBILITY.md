# Desktops and languages

On Linux, the release is a `.deb` for Ubuntu 24.04 or later, on 64-bit Intel, AMD or ARM; elsewhere, [build from source](DEVELOPMENT.md#build-from-source). Windows is a [preview](#windows).

## Desktops

Evidence levels: **CI** means automated tests in isolated sessions, **checked once** means a manual run, **code only** means read from the code and never run.

| Desktop | Runs tasks | Evidence |
|---|---|---|
| Native X11 | Yes, with the limits below | CI, on Xvfb fixtures; no full desktop or hardware matrix |
| GNOME 50.1 Wayland | Yes | Extension logic in CI; selected checks once in a headless Shell; no live compositor in CI |
| GNOME 45 to 49 Wayland | Declared | Code only; see [GNOME Shell versions](#gnome-shell-versions) |
| KDE Plasma Wayland | No | Highdive has no source of window positions and focus there |
| Sway, Hyprland, River, labwc, Wayfire, niri, COSMIC and other Wayland desktops | No | Same reason |
| [Windows](#windows) 10 (2004 or newer) and 11 | Preview | CI on Windows Server 2025; earlier versions tried by hand on a PC |
| macOS | No | Not supported |

On an unsupported Wayland desktop the agent refuses to start and names it, and `highdive doctor` fails with the same message. A Wayland session that names no desktop is tried as GNOME. The choice follows the session type (`XDG_SESSION_TYPE`, then `WAYLAND_DISPLAY`, then `DISPLAY`) and `XDG_CURRENT_DESKTOP`.

The bar runs through X11 or XWayland on every Linux desktop, so that it does not take focus.

## Windows

**Preview: it has been used on Windows PCs, but far less than on Linux.** It needs a 64-bit Intel or AMD processor and Windows 10 version 2004 (build 19041) or newer, and no administrator rights. The [release](https://github.com/marwanvx/highdive/releases/latest) has a per-user installer. If you have a PC, please run [the one-hour check](WINDOWS-CHECK.md).

CI on Windows Server 2025 runs whole tasks with a scripted model, not a real provider, tests capture, input, controls, the key watch and the bar on one screen, and installs, upgrades and removes the installer.

**Unknown**, because CI cannot show it: real Windows 10 and 11 PCs, graphics cards, HDR, screens with different scaling, a live microphone and speakers, the permission prompt and the lock screen, screen readers, and tasks on ARM: Windows 11 on ARM runs the Intel programs by emulation, and CI only starts them there. There is no 32-bit version, because Qt 6 and the speech engine have none.

**Known limits:**

- Highdive cannot act on a permission prompt or on the lock screen, and waits until you leave it. In an administrator window it waits too, unless you [restart it as administrator](USING.md#windows).
- On Windows 10, a window that draws its own see-through parts gives no picture.
- Approvals have [known gaps](SAFETY.md#known-gaps) on Windows too.
## Native X11

Needs a 24-bit display with MIT-SHM, XTEST and XKB.

- With a compositing manager running, **32-bit windows cannot be captured or operated**. That includes GTK4 and libadwaita apps such as Text Editor, Files and Settings. Shaped windows are always refused. Tested with a stand-in compositor only.
- Password fields are [not masked](PRIVACY.md).
- Screenshots carry no element numbers.

## GNOME Wayland

Needs:

- GNOME Shell 45 to 50 with the bundled Highdive extension ([setup](../README.md)). Log out and in once after installing it;
- the RemoteDesktop portal (version 2 or newer, keyboard and pointer) and ScreenCast, granted once with `highdive setup screen`;
- XWayland, for the bar.

The push-to-talk and type shortcuts use the GlobalShortcuts portal, which GNOME has from version 48. The microphone button and `highdive stop` do not need it. Double Escape and stopping the task by moving your mouse during an agent pointer action work through the extension.

Besides an unknown focus, a frame is refused while the overview, a Shell menu or a system dialog is open, and for a translucent focused window.

## GNOME Shell versions

The extension declares Shell 45 to 50. Every Shell and mutter API it uses was looked up in the sources of those releases, and the two that 45 and 46 lack have tested fallbacks. **Only 50.1 has been run.** `highdive doctor` fails a Shell outside this range. Later versions are added once they are checked the same way.

## Monitors and rotation

On X11 a frame covers the monitors the focused window touches. On Wayland each granted monitor has its own stream, and the focused window's monitor is used; a monitor without a grant gives no frame, and the part of a window past its monitor is not shown.

Rotation and multiple monitors are tested with fake layouts only. **No physical second or rotated monitor has been tested.** A stream whose shape does not match its monitor is refused.

## Slow machines

Time limits for accessibility, the GNOME extension, frames and `doctor` checks are multiplied by 1 to 4, measured by a short CPU test (`HIGHDIVE_TIME_FACTOR` overrides it). On Linux, if the terminal check still times out, it is skipped and the next tool result says so; the action is not refused. The search for password fields has a fixed short limit on every system and never holds a picture back: what that exposes is in [Privacy](PRIVACY.md).

Processors without AVX2 are tested only by emulating one in CI, not on a real old machine.

## Live conversation

Tested on Linux with local servers that imitate Google's and OpenAI's and with made-up audio devices: never against the real services, a real microphone or a real speaker, and not on Windows. Echo removal needs no AVX2.

GPT-Live sees the screen over WebRTC, which needs outgoing UDP: no proxy or relay carries it. It was tested only against a peer on the same computer. Of Cisco's OpenH264 builds, only the x86-64 Linux one has been run.

## Voice languages

One `voice_language` setting (**Settings → Voice and microphone → Spoken language**) drives speech recognition, reading text on screen, spoken controls and the reply voice. Empty means automatic: your system language, or English if Highdive does not know it. The interface is English only. `highdive setup voice languages` shows what is installed.

| Language | Parakeet (local) | Piper reply voice |
|---|---|---|
| English | yes | Amy |
| Arabic | no | Kareem |
| German | yes | Thorsten |
| Spanish | yes | davefx |
| Japanese | no | Kokoro |
| Chinese (Simplified) | no | Huayan |
| Vietnamese | no | VAIS1000 |
| Tagalog | no | none |
| French | yes | Siwis |
| Hindi | no | Pratham |
| Italian | yes | Paola |
| Korean | no | KSS |
| Dutch | yes | Pim |
| Portuguese | yes | Faber |
| Russian | yes | Irina |
| Turkish | no | DFKI |
| Ukrainian | yes | Lada |

Whisper and Deepgram know all of them. All of them have screen-text reading (Tesseract) and spoken controls.

Highdive ships no speech model or voice. Each download keeps its publisher's licence: the Korean voice, for example, is for non-commercial use (CC BY-NC-SA 4.0). Check the voice's model card in [piper-voices](https://huggingface.co/rhasspy/piper-voices) before commercial use.

- **Local speech** is Parakeet TDT 0.6B v3 (25 languages), Whisper (multilingual; an English-only `.en` model is refused) or another `.gguf` speech model that knows your language. Accuracy and speed have not been measured. Text appears after you stop speaking; captions while you speak need Deepgram.
- **Deepgram Flux** (cloud) takes every language in the table.
- **Speaking to the AI model directly** needs a model that takes audio: `gpt-6.3-astra` with an OpenAI key, or a ChatGPT-plan model that Codex lists with audio. It has been tried only against fake servers, not against OpenAI or a real plan.
- **transcribe.cpp**, for `.gguf` models: Linux x86-64 or aarch64 and Windows x86-64, without needing AVX2. Elsewhere it needs `HIGHDIVE_TRANSCRIBE_LIB` pointing at a 0.6.0 build you trust. Of its builds only Linux x86-64 has been loaded, and no model has been run with it here.
- **Spoken replies** need `piper` and `aplay` on Linux; Windows uses its own voices. A voice reads only its own script; without one the reply stays on screen. Japanese, Korean and Chinese voices need a Piper build with their phonemizer, which has not been verified.
- **Screen text** needs Tesseract installed. Highdive's downloaded data is preferred, else Tesseract's own.
- **Spoken controls** (stop, cancel, pause, yes, no) work in English and the voice language; a spoken yes [never approves](SAFETY.md). The non-English phrases have had no native-speaker review.
- **Agent replies** are requested in the language of your request; quality depends on the model.

Approval detection covers its own [list of languages](SAFETY.md).
