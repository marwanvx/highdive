# Highdive

Highdive is a desktop assistant. It runs on Linux, and on Windows as an [untested preview](docs/COMPATIBILITY.md#windows). You type or say a request, and it looks at the focused window and uses the mouse, keyboard and files to do it. A provider you choose plans the steps: Codex, a [provider with an API key](docs/CONFIGURATION.md#providers) such as OpenAI, Claude, Gemini or OpenRouter, or a server of your own. Choosing it is your permission to send it requests and screenshots; with none chosen, nothing is sent. Simple spoken commands such as "stop" and "scroll down" run on your computer. The interface is English; speech can use [other languages](docs/COMPATIBILITY.md).

It is an early project with no installer: you run it from a checkout. On Linux it runs tasks on native X11 and on GNOME 45 to 50 Wayland; KDE and other Wayland desktops cannot run tasks yet. What follows is for Linux; for Windows see [using Highdive](docs/USING.md#windows). See [compatibility](docs/COMPATIBILITY.md).

![The bar hearing a request, working, asking first, and a reply](docs/screenshots/bar.png)

## Install and run (Ubuntu)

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

   `setup screen` is required once before your first task. In the system dialog, allow screen, pointer and keyboard access and let it be remembered.

4. Check the setup with `./run doctor`, then start Highdive with `./run`. Keep that terminal open.

## First task

1. The first start opens Settings. Click **AI** and choose who answers:
   - **Codex**: install the `codex` command line tool and run `codex login` with a ChatGPT account.
   - **A provider with an API key** (OpenAI, Anthropic, Gemini, OpenRouter and others): paste your key and press **Connect**, then pick a model.
   - **Your server** (OpenAI or Anthropic API): enter its address and pick a model that accepts images and tools, plus a key if the server needs one.
2. API use is capped at $5 a day by default. See [what the cap covers](docs/CONFIGURATION.md) before relying on it.
3. Open an empty document in a text editor and keep it focused.
4. Click the keyboard button on the bar, type `Type hello in this empty document and check the text. Leave it unsaved.` and press Enter.
5. If the bar asks **Allow this?**, check what it names before you click **Allow**.

To stop a task, press the square button on the bar or press Escape twice. Stop cannot undo what was already done. The microphone is off until you turn it on.

## Learn more

- [Using Highdive](docs/USING.md): voice, corrections, approvals, troubleshooting
- [Settings and commands](docs/CONFIGURATION.md)
- [Safety](docs/SAFETY.md): what asks first, what is refused, known gaps
- [Privacy](docs/PRIVACY.md): who receives what
- [Contributing](AGENTS.md), [architecture](docs/ARCHITECTURE.md), [development](docs/DEVELOPMENT.md), [roadmap](openspec/ROADMAP.md)

Licensed under [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
