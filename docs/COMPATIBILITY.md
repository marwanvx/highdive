# Desktops and languages

On Linux, the release is a `.deb` for Ubuntu 24.04 or later, on 64-bit Intel, AMD or ARM; elsewhere, [build from source](../README.md#from-source). Windows is an [untested preview](#windows).

## Desktops

Evidence levels: **CI** means automated tests in isolated sessions, **checked once** means a manual run, **code only** means read from the code and never run.

| Desktop | Runs tasks | Evidence |
|---|---|---|
| Native X11 | Yes, with the limits below | CI, on Xvfb fixtures; no full desktop or hardware matrix |
| GNOME 50.1 Wayland | Yes | Extension logic in CI; selected checks once in a headless Shell; no live compositor in CI |
| GNOME 45 to 49 Wayland | Declared | Code only; see [GNOME Shell versions](#gnome-shell-versions) |
| KDE Plasma Wayland | No | Highdive has no source of window positions and focus there |
| Sway, Hyprland, River, labwc, Wayfire, niri, COSMIC and other Wayland desktops | No | Same reason |
| [Windows](#windows) 10 (2004 or newer) and 11 | Untested preview | CI on Windows Server 2025; never run on a Windows 10 or 11 PC |
| macOS | No | Not supported; maybe later |

On an unsupported Wayland desktop the agent refuses to start and names it, and `highdive doctor` fails with the same message. A Wayland session that names no desktop is tried as GNOME. The choice follows the session type (`XDG_SESSION_TYPE`, then `WAYLAND_DISPLAY`, then `DISPLAY`) and `XDG_CURRENT_DESKTOP`.

The bar runs through X11 or XWayland on every Linux desktop, so that it does not take focus.

## Windows

**Untested preview: never run on a Windows 10 or 11 PC.** It needs a 64-bit Intel or AMD processor and Windows 10 version 2004 (build 19041) or newer, and no administrator rights. The [release](https://github.com/marwanvx/highdive/releases/latest) has a per-user installer, and [a one-hour check](WINDOWS-CHECK.md) is waiting for someone with a PC.

CI on Windows Server 2025 runs whole tasks through the real daemon with a scripted model, not a real provider; it tests capture, input, controls, the key watch and the bar on that machine's one screen, and, as a new standard user, starts the packaged zip and installs, upgrades and removes the installer.

**Unknown**, because CI cannot show it: real Windows 10 and 11 PCs, graphics cards, HDR, screens with different scaling, a live microphone and speakers, the permission prompt and the lock screen, screen readers, and tasks on ARM: Windows 11 on ARM runs the Intel programs by emulation, and CI only starts them there. There is no 32-bit version, because Qt 6 and the speech engine have none.

**Known limits:**

- Double Escape does nothing while an administrator window is in front; use Stop. Highdive cannot act in that window, on a permission prompt or on the lock screen, and waits until you leave it.
- On Windows 10, a window that draws its own see-through parts gives no picture.
- A terminal that a program draws itself is [not recognised](SAFETY.md#known-gaps).
- The installer is not signed, so Windows SmartScreen warns about it, and antivirus software may warn or block.

## Native X11

Needs a 24-bit display with MIT-SHM, XTEST and XKB.

- With a compositing manager running, **32-bit windows cannot be captured or operated**. That includes GTK4 and libadwaita apps such as Text Editor, Files and Settings. Shaped windows are always refused. Tested with a stand-in compositor only.
- Password fields are [not masked](PRIVACY.md).
- Screenshots carry no element numbers.

## GNOME Wayland

Needs:

- GNOME Shell 45 to 50 with the bundled Highdive extension ([setup](../README.md)). Sign out and in after installing or updating it;
- the RemoteDesktop portal (version 2 or newer, keyboard and pointer) and ScreenCast, granted once with `highdive setup screen`;
- XWayland, for the bar.

The push-to-talk and type shortcuts use the GlobalShortcuts portal, which GNOME has from version 48 (code only for older versions). The microphone button and `highdive stop` do not need it. Double Escape and stopping the task by moving your mouse during an agent pointer action work through the extension.

Besides an unknown focus, a frame is refused while the overview, a Shell menu or a system dialog is open, and for a translucent focused window.

## GNOME Shell versions

The extension declares Shell 45 to 50. Every Shell and mutter API it uses was looked up in the sources of those releases, and the two that 45 and 46 lack have tested fallbacks. **Only 50.1 has been run.** `highdive doctor` fails a Shell outside this range. Later versions are added once they are checked the same way.

## Monitors and rotation

On X11 a frame covers the monitors the focused window touches. On Wayland each granted monitor has its own stream, and the focused window's monitor is used; a monitor without a grant gives no frame, and the part of a window past its monitor is not shown.

Rotation and multiple monitors are tested with fake layouts only. **No physical second or rotated monitor has been tested.** A stream whose shape does not match its monitor is refused.

## Slow machines

Time limits for accessibility, the GNOME extension, frames and `doctor` checks are multiplied by 1 to 4, measured by a short CPU test (`HIGHDIVE_TIME_FACTOR` overrides it). On Linux, if the password-field scan or the terminal check still times out, it is skipped and the next tool result says so; the action is not refused. On Windows, a password search that does not finish gives no picture. What a skipped password scan exposes is in [Privacy](PRIVACY.md).

CI also runs a release command-line build on an emulated CPU without AVX2, with one OCR image and one English speech file. That does not test a real old machine, a microphone or the desktop.

## Voice languages

One `voice_language` setting (**Settings → Voice**) drives speech recognition, reading text on screen, spoken controls and the reply voice. Empty means automatic: your system language, or English if the chosen Moonshine model or Flux cannot serve it. The interface is English only. `highdive setup voice languages` shows what is installed.

| Language | Moonshine (local, streaming) | Piper reply voice |
|---|---|---|
| English | Tiny, Medium | Amy |
| Arabic | Tiny | Kareem |
| German | Tiny | Thorsten |
| Spanish | Tiny | davefx |
| Japanese | Tiny | Kokoro |
| Chinese (Simplified) | Tiny | Huayan |
| Vietnamese | Tiny | VAIS1000 |
| Tagalog | Tiny | none |
| French | none | Siwis |
| Hindi | none | Pratham |
| Italian | none | Paola |
| Korean | none | KSS |
| Dutch | none | Pim |
| Portuguese | none | Faber |
| Russian | none | Irina |
| Turkish | none | DFKI |
| Ukrainian | none | Lada |

All of these have screen-text reading (Tesseract) and spoken controls.

Highdive ships no speech model or voice. Each download keeps its publisher's licence: the Korean voice, for example, is for non-commercial use (CC BY-NC-SA 4.0). Check the voice's model card in [piper-voices](https://huggingface.co/rhasspy/piper-voices) before commercial use.

- **Without a Moonshine model**, choose Whisper (multilingual; an English-only `.en` model is refused) or type. Accuracy has not been measured outside English.
- **Deepgram Flux** (cloud) takes every language in the table.
- **Speaking to the AI model directly** needs a model that takes audio: `gpt-6.3-astra` with an OpenAI key, or a ChatGPT-plan model that Codex lists with audio. It has been tried only against fake servers, not against OpenAI or a real plan.
- **Moonshine library**: Linux x86-64 (glibc 2.34 or newer) or aarch64 (glibc 2.31 or newer), and Windows x86-64. Elsewhere local Moonshine needs `HIGHDIVE_MOONSHINE_LIB` pointing at a build you trust.
- **Spoken replies** need `piper` and `aplay` on Linux; Windows uses its own voices. A voice reads only its own script; without one the reply stays on screen. Japanese, Korean and Chinese voices need a Piper build with their phonemizer, which has not been verified.
- **Screen text** needs Tesseract installed. Highdive's downloaded data is preferred, else Tesseract's own.
- **Spoken controls** (stop, cancel, pause, yes, no) work in English and the voice language; a spoken yes [never approves](SAFETY.md). The non-English phrases have had no native-speaker review.
- **Agent replies** are requested in the language of your request; quality depends on the model.

Approval detection covers its own [list of languages](SAFETY.md).
