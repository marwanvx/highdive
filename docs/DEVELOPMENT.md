# Development

How to build, test and debug Highdive. The packages to build and run it are [below](#build-from-source). The tests also need these ([ci.yml](../.github/workflows/ci.yml) is authoritative):

```sh
sudo apt install gjs nodejs libglib2.0-bin gsettings-desktop-schemas xvfb xauth x11-xkb-utils \
  dbus-daemon at-spi2-core python3-gi gir1.2-gtk-3.0 gir1.2-gtk-4.0
```

## Build from source

For work on Highdive, or for an Ubuntu version or distribution without a package. Packages are named as on Ubuntu.

1. Install the packages and [rustup](https://rustup.rs). The pinned Rust version downloads on the first build.

   ```sh
   # build
   sudo apt install build-essential pkg-config git curl cmake python3 libasound2-dev \
     libpipewire-0.3-dev libclang-dev qt6-base-dev qt6-declarative-dev
   # run
   sudo apt install libxkbcommon0 xkb-data qt6-qpa-plugins qml6-module-qtquick \
     qml6-module-qtquick-window qml6-module-qtquick-shapes \
     qml6-module-qtqml-workerscript qml6-module-qt-labs-platform xclip wl-clipboard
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

4. Start it with `./run` and keep that terminal open. Then follow the [README](../README.md#start-in-3-steps), with `./run` in place of `highdive` in commands.

5. For the talk and type shortcuts, newer desktops want an installed application entry before they accept them:

   ```sh
   apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"; mkdir -p "$apps"
   for id in io.github.marwanvx.highdive io.github.marwanvx.highdive.voice; do
     sed "s|^Exec=.*|Exec=$PWD/target/debug/highdive|" "packaging/linux/$id.desktop" > "$apps/$id.desktop"
   done
   ```

## Build and check

Use the toolchain pinned in [rust-toolchain.toml](../rust-toolchain.toml). `./run` puts it on `PATH`, builds both binaries and starts Highdive; `./run --version` only builds and prints the version. From the checkout:

```sh
cargo build --locked -p highdive-cli -p highdive-ui
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
node --test crates/ui/tests/settings-readiness.test.cjs crates/ui/tests/pill.test.cjs
gjs -m gnome-extension/test.js
```

`gjs` tests the extension's logic with fake objects. It is not a live GNOME Shell test. After a change to `extension.js` or to how the user's pointer is hidden, run `gnome-extension/test-update.sh`: it updates the extension and moves two mice inside a private GNOME Shell.

## Isolate desktop tests

Tests marked `#[ignore]` open windows, move the pointer, type or change the keyboard layout. Run them only in a private session: your desktop session bus, keyring, settings and Wayland display must not be reachable. Define this once per shell, from the checkout:

```sh
iso=$(mktemp -d); mkdir -p "$iso"/{home,config,state,data,cache}; mkdir -m 700 "$iso/run"
isolated() {
  env -i PATH="$PATH" LANG=C.UTF-8 HOME="$iso/home" \
    CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" \
    XDG_CONFIG_HOME="$iso/config" XDG_STATE_HOME="$iso/state" XDG_DATA_HOME="$iso/data" \
    XDG_CACHE_HOME="$iso/cache" XDG_RUNTIME_DIR="$iso/run" \
    XDG_SESSION_TYPE=x11 GDK_BACKEND=x11 HIGHDIVE_TEST_XVFB=1 \
    xvfb-run -a dbus-run-session -- "$@"
}
```

`env -i` matters: services that the private bus starts inherit the outer environment. `xvfb-run -a` picks a free display, so parallel worktrees do not collide. A snap or distribution `cargo` wrapper can fail inside `dbus-run-session`; put the rustup toolchain's `bin` folder first on `PATH`.

## X11 suites (run by CI)

The first line builds for all the suites. Name the whole workspace in each one: with `-p`, Cargo picks other features and builds again.

```sh
cargo build --locked --workspace --bins --tests
isolated cargo test --locked --workspace --test x11 -- --ignored
isolated cargo test --locked --workspace --lib filter::x11 -- --ignored   # one test needs GTK 4
isolated cargo test --locked --workspace --lib suite::wm -- --ignored
isolated cargo test --locked --workspace --test live -- --ignored --test-threads=1   # both tests use one window title
target/debug/highdive bench --apps --engine fake --strict   # makes its own sessions
isolated crates/agent/tests/ui.sh   # the bar and Settings
```

[ui.sh](../crates/agent/tests/ui.sh) runs one test on each of several private screens at once, as many as the machine has processors. `isolated env SCREENS=7` sets another number, and an argument picks tests by name.

`HIGHDIVE_SHOTS=/absolute/folder` makes the `ui` tests save screenshots of the bar (add it after `isolated env`). If generated Qt bridge code is stale after a bridge change, run `cargo clean -p highdive-ui`.

[APP-SUITE.md](APP-SUITE.md) describes the multi-app suite and its paid real-model runs.

## Windows

The [Windows workflow](../.github/workflows/windows.yml) runs on Windows Server 2025, with the same documentation-only filter on pull requests, as jobs side by side:

- **Windows**: Clippy and `cargo test` without the bar, a run with German formats, the core, agent and CLI tests again as a standard user with a Unicode name ([windows-standard-user.ps1](../.github/windows-standard-user.ps1), which creates and removes a local account: CI only).
- **Desktop**: capture, input, key watch, UI Automation and whole-task tests on the runner's own desktop, set to 1920x1080.
- **Bar**, on two machines (`looks` and `use`): builds the bar and runs [screen.ps1](../crates/ui/tests/windows/screen.ps1), which clicks, types, changes accessibility settings and uploads screenshots as the `windows-bar` artifacts. The `test-driver` feature lets [Drive.qml](../crates/ui/tests/windows/Drive.qml) stand in for the daemon; never ship a build with it. The last part runs the real daemon and bar, with [stand_in_daemon.rs](../crates/core/examples/stand_in_daemon.rs) in place of the agent.
- **Clippy for the bar**, with and without the test driver.

While fixing one Windows test, put only its commands in [try.ps1](../.github/try.ps1) and push a `try/windows-*` branch: [windows-try.yml](../.github/workflows/windows-try.yml) runs just that.

The [Windows voice workflow](../.github/workflows/windows-voice.yml) runs the speech engines when `crates/voice` changes. The agent's tests really use the runner's clipboard, Start menu, Recycle Bin and sound device where there is one, and the desktop and bar tests move the pointer and type, so run them only on a throwaway Windows machine:

```powershell
cargo build -p highdive-desktop --example testwin
$env:HIGHDIVE_TEST_DESKTOP=1
cargo test -p highdive-desktop --test windows --test windows_capture -- --ignored --test-threads=1 --nocapture
cargo test -p highdive-desktop --test windows_input -- --ignored --test-threads=1 --nocapture
cargo test -p highdive-desktop --test elements -- --ignored --test-threads=1 --nocapture
```

A failed desktop test keeps a screenshot in CI.

[testwin](../crates/desktop/examples/testwin/main.rs) is the window they act on; tests drive it through [support](../crates/desktop/tests/support/mod.rs). The [UI Automation tests](../crates/desktop/tests/elements.rs) also start Edge, Notepad, Settings, a console and small WinForms and WPF windows. [normal_user](../crates/desktop/tests/normal_user/mod.rs) reruns a test with a standard user's rights, because the runner is elevated.

[windows_task.rs](../crates/cli/tests/windows_task.rs) runs whole tasks through the real daemon with a scripted model on 127.0.0.1 (`cargo test -p highdive-cli --test windows_task -- --ignored --nocapture`, after building testwin; `HIGHDIVE_TASK` picks tasks by name). It names the app suite's tasks that it does not run. Run elevated, as on CI, it first stops Explorer and hides every window, then runs everything with a standard user's rights: a throwaway machine only.

## The Linux package

[package.sh](../packaging/linux/package.sh) makes a release build and from it `target/package/highdive_<version>_<arch>.deb`, with the GNOME extension, desktop entry, [app metadata](../packaging/linux/io.github.marwanvx.highdive.metainfo.xml), icons, and its own Qt and ICU. Those two differ between Ubuntu versions; with them inside, one package fits the system it was built on and later ones, so release packages are built on the oldest supported one. [packages.yml](../.github/workflows/packages.yml) does that for Intel and ARM when packaging files or the version change, and [try.sh](../packaging/linux/try.sh) installs, starts and removes the package in clean Ubuntu 24.04 and 26.04 containers.

## Releases

Run `node crates/core/src/providers/update.mjs` for the current models and prices and read its diff, above all the addresses it prints: people's keys go there. Set the version in the workspace [Cargo.toml](../Cargo.toml) and the app metadata, and move the `[Unreleased]` lines of the [changelog](../CHANGELOG.md) under it. That pull request builds and tries the packages. After merging it, push the tag `v<version>`: [release.yml](../.github/workflows/release.yml) publishes those same packages with the changelog lines and SHA-256 files, without building again. It refuses when no successful run had exactly the tagged files; then run Packages by hand on that commit.

A tag publishes a **pre-release**. The updater and the README's download links skip it, so only people who fetch it from the [releases page](https://github.com/marwanvx/highdive/releases) get it. Use it for at least 24 hours on Linux and on Windows: install it over the public version, do a real task, talk to it, change a setting, and try everything the changelog names. Then make the same files public:

```sh
gh release edit v<version> --prerelease=false --latest
```

- A serious bug found in that time is fixed in a new version, which is a pre-release for 24 hours again. The one with the bug never becomes public.
- Say in the release notes what nobody tried, such as a system or a provider.
- Only a crash, lost data, a security problem or something important that used to work skips the 24 hours, and then the version holds that fix alone: branch from the public version's tag.

## The Windows package

[windows-package.yml](../.github/workflows/windows-package.yml) is the Windows part of packages.yml and also runs on demand. [package.ps1](../packaging/windows/package.ps1) makes one release build and from it the [installer](../packaging/windows/installer.iss), with Qt, the Visual C++ runtime, licences and a SHA-256 file, and fails if an imported DLL is missing or a program holds a path of the building machine. The installer is made with [Inno Setup](https://jrsoftware.org/isinfo.php) 6, which the `windows-2025` runner image includes and whose [licence](https://jrsoftware.org/files/is/license.txt) permits this use. A second job tries it on a machine that did not build it, as a new standard user and from a Unicode path: install, start, upgrade over a running copy and removal. A third installs and starts it on Windows 11 for ARM. Those scripts change accounts and Defender settings, so run them only on a throwaway machine. A person with a Windows PC follows [WINDOWS-CHECK.md](WINDOWS-CHECK.md).

Processors without AVX are not emulated: [windows-package-cpu.ps1](../.github/windows-package-cpu.ps1) reads the disassembly instead and fails when a function that is not named for a processor feature uses newer instructions.

## Other ignored tests (not in CI)

| Covers | Command | Needs |
|---|---|---|
| Double Escape on X11 | `isolated cargo test --locked -p highdive-desktop --test keys -- --ignored` and `isolated cargo test --locked -p highdive-agent --lib double_escape -- --ignored` | |
| Hiding the user's pointer on X11 | `cargo test --locked -p highdive-desktop --test cursor -- --ignored` | |
| Setting values in real toolkits | `isolated cargo test --locked -p highdive-desktop --test set gtk3 -- --ignored` (or `gtk4`, one toolkit per run; see [set.rs](../crates/desktop/tests/set.rs) for the others) | the toolkit, at-spi2-core |
| Element positions | `cargo build --locked -p highdive-cli`, then `isolated node crates/desktop/tests/manual/elements.mjs` | Chrome, GTK 4, Node |
| Real Secret Service | `isolated sh -c 'echo x \| gnome-keyring-daemon --unlock --components=secrets >/dev/null && cargo test --locked --lib a_real_keyring -- --ignored'` | gnome-keyring |
| Installed Codex offers only Highdive's tools | `cargo test --locked --lib installed_codex -- --ignored` | Codex CLI; calls no model |
| The same for Claude Code | `cargo test --locked --lib installed_claude -- --ignored` | Claude Code; calls no model |
| Installed Antigravity sees the view after a call | `cargo test --locked --lib live_antigravity -- --ignored --nocapture` | a signed-in Antigravity CLI; uses a little of its plan |
| Speech recognition and Piper | `cargo test --locked -p highdive-voice <name> -- --ignored --nocapture` with `whisper_hears_the_english_commands` or `english_pcm` | the installed models |

Run the keyring line only through `isolated`: on your own session it writes to your keyring. The speech tests read the models installed in your own home, so they run outside `isolated`. The pipeline colour-latency test ([capture.rs](../crates/desktop/tests/capture.rs)) needs a private PipeWire node built from `tests/manual/colour.c`, and has no recipe.

### Tests that spend money or quota

These use your real sign-in or keys.

| Command | Sends |
|---|---|
| `HIGHDIVE_LIVE_KEYS=1 cargo test --locked -p highdive-agent --lib live_keys -- --ignored` | one small request per provider with a stored or environment key; your own server also needs `HIGHDIVE_LIVE_BASE_URL`, and it or a provider without a default model `HIGHDIVE_LIVE_MODEL` |
| `HIGHDIVE_LIVE_CODEX=1 cargo test --locked -p highdive-agent --lib live_codex -- --ignored` | a synthetic window and one request to your signed-in Codex |
| `HIGHDIVE_LIVE_CODEX=1 cargo test --locked --lib live_model_list -- --ignored` | lists models; no model request |

## Portal checks

Automated tests use a fake portal. These opt-in checks use the real portal: they **act on your live GNOME Wayland desktop**, and need the saved grant from `highdive setup screen`. Run them only when you mean to, with your normal environment, never with a temporary XDG home (the grant token is stored there).

```sh
HIGHDIVE_LIVE_PORTAL=1 cargo test --locked -p highdive-desktop --lib _live -- --ignored        # restore the grant
HIGHDIVE_LIVE_PORTAL=1 cargo test --locked -p highdive-desktop --lib gtk_delivery -- --ignored # input into a GTK window
```

## Nested GNOME Shell check

Four tests in [filter/gnome.rs](../crates/desktop/src/linux/capture/filter/gnome.rs) draw, move the pointer, take over from the session before, read the focused window and type in several languages through the real extension. **Never run them with `cargo test` from your desktop terminal**: they talk to whatever Shell is on the session bus. Build the test binary first, then run it only inside the private session below, which has its own bus, runtime folder and settings file.

```sh
cargo test --locked -p highdive-desktop --lib --no-run     # prints "Executable ... (target/debug/.../highdive_desktop-HASH)"
bin=$PWD/PRINTED_PATH                                      # the path in the brackets
n=$(mktemp -d); mkdir -p "$n"/{home,data/gnome-shell/extensions,config/glib-2.0/settings}; mkdir -m 700 "$n/run"
ln -s "$PWD/gnome-extension" "$n/data/gnome-shell/extensions/highdive@marwanvx.github.io"
printf '[org/gnome/shell]\nenabled-extensions=["highdive@marwanvx.github.io"]\nwelcome-dialog-last-shown-version="999"\n' \
  > "$n/config/glib-2.0/settings/keyfile"
cat > "$n/check.sh" <<'EOF'
gnome-shell --headless --wayland --virtual-monitor 1280x800 --wayland-display=nested >"$1/shell.log" 2>&1 &
shell=$!
sleep 8
export HIGHDIVE_TYPED="$1/typed"
WAYLAND_DISPLAY=nested GDK_BACKEND=wayland python3 -c '
import gi, os; gi.require_version("Gtk", "4.0")
from gi.repository import Gtk, GLib
Gtk.init(); w = Gtk.Window(title="nested"); w.set_default_size(400, 300)
v = Gtk.TextView(); b = v.get_buffer(); w.set_child(v)
b.connect("changed", lambda b: open(os.environ["HIGHDIVE_TYPED"], "w").write(b.get_text(*b.get_bounds(), True)))
w.present()
GLib.MainLoop().run()' &
window=$!
sleep 3
gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell \
  --method org.freedesktop.DBus.Properties.Set org.gnome.Shell OverviewActive "<false>" >/dev/null  # a new Shell starts in the overview
sleep 2
"$2" filter::gnome::tests::nested --ignored --test-threads=1; status=$?
kill $window $shell
exit $status
EOF
env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$n/home" XDG_DATA_HOME="$n/data" XDG_CONFIG_HOME="$n/config" \
  XDG_RUNTIME_DIR="$n/run" GSETTINGS_BACKEND=keyfile XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME \
  dbus-run-session -- sh "$n/check.sh" "$n" "$bin"
```

The Shell's output is in `$n/shell.log`. It still sees the system bus.

## Debug log

[Testers' log](PRIVACY.md#debug-log) of what happened, one JSON object per line with a `time` (UTC) and an `event`. Code adds to it through `highdive_core::debuglog::record`, which takes only fixed words, numbers and checked IDs: keep it that way, and never add a field that takes a message.

## Timing trace

`highdive timing` (`./run timing`) shows where the latest agent task spent its time. The daemon keeps the last 1,024 milestones of that task in memory, says how many it dropped, and also prints each one to its standard error. Read it before starting another task or restarting the daemon. It holds milliseconds since dispatch, the round number and fixed labels, plus the engine and model names and one line per model reply (milliseconds, token counts, actions; `?` where the engine does not say). A `tool_error` or `runtime_failed` label carries the error's first line without quoted text, paths, addresses or non-ASCII text; none for tools that read content. No arguments, page content or reply text.

| Interval | Meaning |
|---|---|
| `callback_received` to `call_validated` | Codex tool call received and checked. A rejection ends it early. |
| `call_validated` to `dispatch_finished` | Running the tool, including its own verification. |
| `capture_ok` to `png_ready` | Encoding the view; key engines may first wait for the batch to end. |
| `png_ready` to `response_flushed` | Codex: building the reply and writing it to the local pipe. |
| `response_flushed` to `first_inbound` | Next app-server message, which can be metadata. Not inference time. |
| `prepare` to `send` | Building the provider request, pictures included. |
| `send` to `first_data` | Upload, network and provider until the first event. |
| `first_data` to `stream_end` | Rest of the reply; a tool may already be running. |
| an action, such as `click`, to `tool_ok` / `tool_error` | The local call, including approvals. |
| `verify` | Waiting for the window to settle; `visual_changing` or `visual_unchanged` may follow. |

Intervals can overlap; do not add them. Labels for a stuck launch: `open_unresolved` (target not found, nothing launched), `launch_focus` (the launch call returned, window not yet found), `focus_unconfirmed` (the window did not take focus), `launch_already_sent` (repeat suppressed), `launch_timeout` followed by the last thing seen (for example `no_matching_window`). A missing `open_app` proves it was not tried only if the trace runs from `start` to the end.

Before the first agent task, `timing` instead prints the voice stages measured from the end of speech.

A running daemon is reused even after you rebuild. Quit the bar and its daemon before testing a new build.

## Debug commands

`highdive debug listen` prints each utterance it hears, `debug transcribe <wav>` decodes a file and `debug elements [--list]` prints the element map of the open windows. **`debug voice-commands [wav]` sends what it recognizes to a running daemon**, which acts on your desktop.

## Replay benchmark

`highdive bench` (or `bench replay`) runs two computer-made [English clips](../crates/voice/tests/fixtures/README.md) through the speech gate and router against a fake desktop: no microphone, desktop or network. With a local speech model chosen it also scores transcripts; otherwise it uses recorded results and says accuracy is unavailable. It is unpaced, so it does not predict live latency. A running daemon receives the timelines.

CI checks the stage times against [budgets.rs](../crates/bench/src/budgets.rs); a median more than 20% over fails:

```sh
cargo test --locked --lib replay_latency_budget -- --ignored --nocapture
```

The tests of Stop only hold it to its budget with `HIGHDIVE_TEST_BUDGETS=1`, which CI sets where nothing runs beside them.

## What CI covers

- **Ubuntu**: script tests, format, clippy, `cargo test`, replay budgets.
- **X11**: the X11 suites above.
- **Sandy Bridge**: a release CLI under QEMU without AVX2 (start, `doctor`, whisper.cpp transcription of a file). Not a packaged install, microphone or desktop test.

Merging does not repeat the checks: they run on `main` only when a dependency, the toolchain or the build setup changed, to save a build cache for later pull requests. Only `main` saves caches, without Highdive's own crates and under a name that a new version does not change ([cargo-cache](../.github/actions/cargo-cache/action.yml)): GitHub keeps 10 GB and drops the oldest.

A pull request that changes only `docs/` or top-level Markdown skips the product checks, except when it changes `docs/PRIVACY.md`, which a test reads. Skipped is not passed. macOS is not built.

After an input or capture change, check the effect by read-back in the apps it can affect, and record the desktop and backend.
