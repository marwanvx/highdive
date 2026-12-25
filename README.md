# Highdive

Highdive is an open-source desktop assistant. You type or say a request, and it looks at the focused window and uses the mouse, keyboard and files to do it, in any app. A provider you choose plans the steps: Codex, a [provider with an API key](docs/CONFIGURATION.md#providers) such as OpenAI, Claude, Gemini or OpenRouter, or a server of your own.

![The bar hearing a request, working, and a reply](docs/screenshots/bar.png)

## What works

- **Linux:** native X11 and GNOME Wayland (GNOME 45 to 50; only 50.1 has been run). KDE and other Wayland desktops cannot run tasks yet.
- **Windows:** an [untested preview](docs/COMPATIBILITY.md#windows) that has never run on a Windows 10 or 11 PC.
- **macOS:** not supported.
- **Voice:** optional, recognized on your computer or by Deepgram, in [several languages](docs/COMPATIBILITY.md#voice-languages). The interface is English.

It is an early project with no release or installer.

## Safety and limits

- With no provider chosen, no request or screenshot is sent. Choosing one is your permission to send it your requests and pictures of the window you are working in. See [privacy](docs/PRIVACY.md).
- By default it asks before risky actions such as sending, deleting or buying, and it leaves password and payment fields to you. This depends on what each app reports and has [known gaps](docs/SAFETY.md#known-gaps).
- To stop a task, press the Stop button beside the bar or press Escape twice. Stop cannot undo what was already done.
- The model makes mistakes. Watch it, and try it on things that do not matter first.

## Install and run (Ubuntu)

For Windows, see [using Highdive](docs/USING.md#windows).

1. Install the packages and [rustup](https://rustup.rs) (or `sudo apt install rustup`). The pinned Rust version downloads on the first build.

   ```sh
   # build
   sudo apt install build-essential pkg-config git curl python3 libasound2-dev \
     libpipewire-0.3-dev libclang-dev qt6-base-dev qt6-declarative-dev
   # run
   sudo apt install libxkbcommon0 xkb-data qt6-qpa-plugins qml6-module-qtquick \
     qml6-module-qtquick-window qml6-module-qtquick-shapes \
     qml6-module-qtqml-workerscript xclip wl-clipboard
   # optional: read text inside pictures
   sudo apt install tesseract-ocr tesseract-ocr-eng
   ```

2. Get the code and build it.

   ```sh
   git clone https://github.com/marwanvx/highdive.git
   cd highdive
   ./run --version
   ```

3. **GNOME Wayland only** (X11 users skip this). Install the Shell extension:

   ```sh
   extensions="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions"
   mkdir -p "$extensions"
   ln -s "$PWD/gnome-extension" "$extensions/highdive@marwanvx.github.io"
   ```

   Log out and back in, then run these from the checkout:

   ```sh
   gnome-extensions enable highdive@marwanvx.github.io
   ./run setup screen
   ```

   `setup screen` is required once before your first task (the setup guide's **Allow…** button does the same). In the system dialog, allow screen, pointer and keyboard access and let it be remembered.

4. Check the setup with `./run doctor`, then start Highdive with `./run`. Keep that terminal open.

## First task

1. The first start opens a short setup guide, where you can skip any step. Choose who answers:
   - **ChatGPT plan** (Codex): install the Codex app or the `codex` command line tool and sign in to it with a ChatGPT account. On Windows, if Highdive does not find the app's copy, install the command line tool.
   - **A provider with an API key** (OpenAI, Anthropic, Gemini, OpenRouter and others): paste your key and press **Connect**, then pick a model.
   - **Your server** (OpenAI or Anthropic API): enter its address and pick a model that accepts images and tools, plus a key if the server needs one.
2. API use is capped at $5 a day by default. See [what the cap covers](docs/CONFIGURATION.md) before relying on it.
3. Go through the rest of the guide (voice or typing), then open an empty document in a text editor and keep it focused.
4. Click the keyboard button on the bar, type `Type hello in this empty document and check the text. Leave it unsaved.` and press Enter.
5. If the bar asks **Allow this?**, check what it names before you click **Allow**.

The microphone is off until you turn it on.

## Documentation

- [Using Highdive](docs/USING.md): voice, corrections, approvals, troubleshooting
- [Settings and commands](docs/CONFIGURATION.md)
- [Safety](docs/SAFETY.md) and [privacy](docs/PRIVACY.md)
- [Supported desktops and languages](docs/COMPATIBILITY.md)
- [Architecture](docs/ARCHITECTURE.md) and [development](docs/DEVELOPMENT.md)
- [Roadmap](ROADMAP.md)

## Contributing

Bug reports, tests on real hardware and code are welcome: start with [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems privately, as [SECURITY.md](SECURITY.md) says.

## Licence

[Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
