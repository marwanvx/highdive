<div align="center">

<img src="packaging/icons/highdive.svg" width="128" alt="">

# Highdive

**Tell your computer what to do. Highdive does it, in any app.**

[![CI](https://img.shields.io/github/actions/workflow/status/marwanvx/highdive/ci.yml?branch=main&label=CI)](https://github.com/marwanvx/highdive/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/marwanvx/highdive)](https://github.com/marwanvx/highdive/releases/latest)
[![Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)

[![Support me on Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/W4Y52BT776)

[Install](#install) · [First task](#first-task) · [Documentation](#documentation) · [Contributing](CONTRIBUTING.md)

<img src="docs/screenshots/bar.png" width="500" alt="Highdive's bar hearing a request, showing the step it is working on, and at rest">

</div>

Highdive is an open-source AI desktop assistant and computer use agent for Linux, and a free alternative to Skydive. Type or say what you want: it looks at the window you are working in and uses the mouse, keyboard and files to get it done. You choose the AI model that plans the steps.

> "Rename these photos by date." · "Reply to Maya that I'm running late." · "Turn on dark mode." · "Add up the totals in these invoices."

## Why Highdive

- **Any app.** It works with what is on the screen, so apps need no plugin or integration.
- **Your choice of AI.** Use a ChatGPT plan through Codex, an API key for OpenAI, Claude, Gemini, OpenRouter, DeepSeek and [others](docs/CONFIGURATION.md#providers), or your own server.
- **You stay in charge.** By default it asks before risky actions such as sending, deleting or buying. Press Escape twice to stop it.
- **Talk or type.** Speech can be recognized on your own computer, in [many languages](docs/COMPATIBILITY.md#voice-languages). The microphone is off until you turn it on.
- **Private by default.** No account with us and no telemetry. Until you choose a provider, no request or screenshot leaves your computer. API keys stay in the system keyring.
- **Out of the way.** A small bar at the top of the screen, not another chat window.

## Supported systems

| System | Status |
|---|---|
| Linux, GNOME on Wayland | Supported: GNOME 45 to 50, run on 50.1 |
| Linux, X11 | Supported, with [limits](docs/COMPATIBILITY.md#native-x11) |
| Linux, KDE and other Wayland desktops | Not yet |
| Windows 10 and 11 | [Untested preview](docs/COMPATIBILITY.md#windows) |
| macOS | Not supported |

## Install

### Ubuntu 24.04 or later

Download the `.deb` (`amd64` for Intel and AMD processors, `arm64` for ARM) from the [latest release](https://github.com/marwanvx/highdive/releases/latest), then:

```sh
sudo apt install ./highdive_*.deb
```

Then start **Highdive** from your apps. A short guide has a button for each step.

On **GNOME Wayland**, that includes logging out and back in once, so that GNOME loads Highdive's extension: press **Log out…** in the guide, log in and start Highdive again. Then press **Allow…**, allow the screen, pointer and keyboard in the system dialog, and let it be remembered.

### Windows (untested preview)

Run the `setup.exe` from the [latest release](https://github.com/marwanvx/highdive/releases/latest). It is not signed, so Windows warns about it: see [Highdive on Windows](docs/USING.md#windows).

### From source

For another Ubuntu version or distribution.

<details>
<summary>Build it (packages named as on Ubuntu)</summary>

1. Install the packages and [rustup](https://rustup.rs). The pinned Rust version downloads on the first build.

   ```sh
   # build
   sudo apt install build-essential pkg-config git curl python3 libasound2-dev \
     libpipewire-0.3-dev libclang-dev qt6-base-dev qt6-declarative-dev
   # run
   sudo apt install libxkbcommon0 xkb-data qt6-qpa-plugins qml6-module-qtquick \
     qml6-module-qtquick-window qml6-module-qtquick-shapes \
     qml6-module-qtqml-workerscript qml6-module-qt-labs-platform xclip wl-clipboard
   # optional: read text inside pictures
   sudo apt install tesseract-ocr tesseract-ocr-eng
   ```

2. Get the code and build it.

   ```sh
   git clone https://github.com/marwanvx/highdive.git
   cd highdive
   ./run --version
   ```

3. On GNOME Wayland, link the extension, then log out and back in:

   ```sh
   extensions="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions"
   mkdir -p "$extensions"
   ln -s "$PWD/gnome-extension" "$extensions/highdive@marwanvx.github.io"
   ```

4. Continue as above with `./run` in place of `highdive`. Start it with `./run` and keep that terminal open.

</details>

## First task

1. The first start opens a short setup guide. Choose who answers: your ChatGPT plan (install [Codex](https://github.com/openai/codex) and sign in), an API key, or your own server with a model that accepts images and tools.
2. Open an empty document in a text editor and keep it focused.
3. Click the keyboard button on the bar, type `Type hello in this empty document and check the text. Leave it unsaved.` and press Enter.
4. Before a risky action the bar asks **Allow this?** Check what it names before you click **Allow**.

API use has no daily limit by default. You can set one in Settings, under Safety; read [what it covers](docs/CONFIGURATION.md#provider-and-spending) before you rely on it.

## Good to know

This is an early release and AI models make mistakes, so watch it work and try it first on things that do not matter. Choosing a provider sends it your requests and pictures of the window you are working in. Approvals depend on what each app reports and have [known gaps](docs/SAFETY.md#known-gaps). Stop cannot undo what was already done.

## Documentation

- [Using Highdive](docs/USING.md): voice, corrections, approvals, troubleshooting
- [Settings and commands](docs/CONFIGURATION.md)
- [Safety](docs/SAFETY.md) and [privacy](docs/PRIVACY.md)
- [Supported desktops and languages](docs/COMPATIBILITY.md)
- [Architecture](docs/ARCHITECTURE.md) and [development](docs/DEVELOPMENT.md)
- [Changelog](CHANGELOG.md)

Highdive is an independent project, written in Rust and Qt. It is not affiliated with Skydive.

## Contributing

Bug reports, tests on real hardware and code are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) lists where help matters most. Report security problems privately, as [SECURITY.md](SECURITY.md) says.

## Support

If Highdive is useful to you, star the repository so others can find it, or buy me a coffee:

[![Support me on Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/W4Y52BT776)

## License

[Apache-2.0](LICENSE). Copyright 2026 Highdive contributors.
