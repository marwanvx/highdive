# Settings and commands

Most settings are in the Settings window (the gear on the bar, or `./run settings`). This page lists everything, including what you can only set in the file.

## Config file

`$XDG_CONFIG_HOME/highdive/config.toml` (`~/.config/highdive/config.toml` by default; on Windows `%APPDATA%\highdive\config.toml`). It is created with all defaults the first time Highdive reads a setting. Saving from Settings keeps your comments. An unknown key or a bad value makes the whole file invalid, and Highdive does not overwrite an invalid file.

### Provider and spending

| Key | Default | Values and effect |
|---|---|---|
| `engine` | `""` | A [provider](#providers). Empty sends nothing. |
| `model` | `""` | Model ID. Empty uses the provider's default, if it has one. A [live model](#voice) written here is moved to `live_model`. |
| `base_url` | `""` | Your own server, or your Databricks workspace. Must be `https`, or `http` on this computer (`localhost`, `127.0.0.1`, `[::1]`). |
| `saved_models`, `saved_addresses` | unset | The `model` and `base_url` of the providers not chosen now. Settings swaps them when you switch; if you edit `engine` by hand, set `model` too. |
| `codex_path` | unset | Path to `codex`. Unset searches `PATH`, the usual install folders and the copy inside the ChatGPT app. |
| `thinking` | `"low"` | `low`, `medium` or `high`: how long the model thinks before each step. Settings shows it for models that let it be chosen. |
| `daily_spend_cap_cents` | `-1` | Daily limit for API use, in US cents, per UTC day. `-1` is no limit; `0` allows no paid request. |

What a daily limit covers:

- It counts from when you turn it on.
- It is checked before each request against spend already recorded, so the last request can go over. Your provider's bill is the authority.
- Most providers are counted with the prices from [models.dev](https://models.dev) that came with your version of Highdive. A model that is not listed is counted at that provider's highest listed rate.
- OpenRouter, Vercel AI Gateway, OpenCode Go, Ollama Cloud, Poe and your own server are counted only by the cost a reply reports. OpenRouter and Vercel document that they report it. **A reply that reports none adds nothing, so the cap never stops it.** Set a limit with that company too. Servers on this computer are not capped.
- With the ChatGPT, Claude or Google plan the limit stops nothing; your plan's own limits apply.
- The limit does not cover Deepgram, which charges for speech itself.

### Providers

| `engine` | Default model | Key variable | Protocol and address |
|---|---|---|---|
| `codex` | Codex's own | none | The `codex` program, on your ChatGPT plan |
| `claude-code` | Claude Code's own | none | The `claude` program, on your Claude plan, found on `PATH` or in the usual install folders |
| `antigravity` | Antigravity's own | none | The `agy` program, on your Google plan, found the same way. See [the Google plan](#the-google-plan) |
| `openai` | `gpt-6.2-sol` | `OPENAI_API_KEY` | OpenAI Responses |
| `anthropic` | `claude-sonnet-5-6` | `ANTHROPIC_API_KEY` | Anthropic Messages |
| `gemini` | `gemini-helium` | `GEMINI_API_KEY` | Gemini |
| `openrouter` | pick one | `OPENROUTER_API_KEY` | Chat completions, `openrouter.ai` |
| `vercel` | pick one | `AI_GATEWAY_API_KEY` | Chat completions, `ai-gateway.vercel.sh` |
| `deepseek` | `deepseek-flash` | `DEEPSEEK_API_KEY` | Chat completions, `api.deepseek.com` |
| `opencode-go` | pick one | `OPENCODE_API_KEY` | The protocol of the model's maker, `opencode.ai` |
| `opencode-zen` | pick one | `OPENCODE_API_KEY` | The protocol of the model's maker, `opencode.ai` |
| `google-cloud` | `gemini-helium` | `GOOGLE_API_KEY` | Gemini, `aiplatform.googleapis.com` |
| `databricks` | `system.ai.claude-sonnet-5-6` | `DATABRICKS_TOKEN` | Chat completions at the host of `base_url` + `/ai-gateway/mlflow/v1` |
| `compatible` | pick one | `HIGHDIVE_COMPATIBLE_API_KEY` | Chat completions at `base_url` + `/chat/completions` |
| `compatible-anthropic` | pick one | `HIGHDIVE_ANTHROPIC_COMPATIBLE_API_KEY` | Anthropic Messages at `base_url` + `/v1/messages` |

More than 200 other services from [models.dev](https://models.dev) are under **More providers** in Settings (one you have used stands beside the common ones), each with the address your key and screen pictures go to. In the file, `engine` is the service's id there; the model is yours to pick, and [models.tsv](../crates/core/src/providers/models.tsv) has the id, address and key variable of each. **Highdive has not reviewed these companies or tried them with real accounts**: choose one you trust.

- The model must accept pictures and use tools. The model list leaves out those a provider says cannot, says how many and why, and says when a provider does not tell. You can type the id of one that is not listed.
- "Compatible" means the same request shapes, not the same behaviour. A model or server can ignore or refuse parts of a request.
- A key saved in Settings goes only to the provider it was saved for, and a key for your own server only to that server (scheme, host and port). A key you put in an environment variable is not tied to an address: it goes to whatever `base_url` says, so check that address.
- Google Cloud takes an [API key of its Gemini platform](https://docs.cloud.google.com/gemini/platform/models/start/express-mode), and Google chooses the region. Highdive offers its own list of models, because Google does not list them to a key. It has not been tried with a real account.
- For Databricks, paste your workspace's address and a [personal access token](https://docs.databricks.com/aws/en/dev-tools/auth/pat). Choose a Claude or Gemini model: Databricks lets its [newer GPT models](https://docs.databricks.com/aws/en/machine-learning/foundation-model-apis/supported-models) use tools only through another API, which Highdive does not speak to it. It has not been tried with a real workspace.
- [OpenCode describes Go](https://opencode.ai/v2/docs/console/go/) as made for coding agents and monitors its use. Check that your use is allowed before choosing it.

### The Google plan

It uses the [Antigravity CLI](https://antigravity.google/docs/install) you installed and signed in to, on the free quota or a paid Google AI plan. Your Antigravity chats, settings, rules and MCP servers are not used or changed.

- **Google decides who may use it.** Its [terms](https://antigravity.google/terms) (read 2027-01-02) allow other apps to run the unmodified program, as Highdive does, but not to use it as a bare model behind an app's own agent. If Google sees it otherwise it can suspend your access to Antigravity; it says the rest of your Google account is not affected. To be sure, use a Gemini API key instead.
- Antigravity is not offered in every country, and its models differ between plans.
- It has been tried on Linux only.

### Behaviour

| Key | Default | Values and effect |
|---|---|---|
| `approvals` | `"dangerous"` | `dangerous` asks before risky actions; `never` does them without asking you and only shows them. See [Safety](SAFETY.md). |
| `custom_instructions` | `""` | Your own words on how to work and answer, sent with every conversation. At most 4000 characters. |
| `memory` | `false` | Keep facts you approve and send them with every conversation. See [Using](USING.md#memory). |
| `show_guide` | `false` | Show the setup guide when Highdive starts. `true` only in the file a new install creates, until you finish or skip the guide. |
| `update_automatically` | `true` | Look for a new release once a day and download it. You choose when to install it. A copy built from source never updates itself. |
| `pointer_speed` | `"instant"` | How long the pointer takes to travel to each click at most: `instant`, `fast` (0.2 s), `normal` (0.6 s) or `slow` (1.5 s). A short way takes less. The mouse pointer travels with Highdive's arrow, so each click waits that long; with `instant` it goes straight to its target. |
| `save_chats` | `true` | Save what was asked, said and done to files in the state folder. See [Privacy](PRIVACY.md#saved-chats). |
| `debug_log` | `false` | Write what happened, without any content, to a file in the state folder. See [Privacy](PRIVACY.md#debug-log). |
| `double_escape_ms` | `600` | Two Escape presses this close together stop the task. `0` turns it off; at most `5000`. |
| `type_hotkey` | `"Ctrl+Alt+Return"` | Opens the text box while Highdive runs. On Linux it needs the desktop's GlobalShortcuts portal. `highdive type` works from any desktop shortcut. |

### Voice

| Key | Default | Values and effect |
|---|---|---|
| `voice_model` | `""` | `""` (off), `gguf` (the model in `gguf_model`), `whisper`, `deepgram-flux` or `astra` (your recording goes to the AI model that does the task, which has to take audio: see [privacy](PRIVACY.md#speaking-to-the-ai-model-directly)). |
| `voice_language` | `""` | Language for recognition, spoken commands and replies. Empty follows the system. Codes are in [Compatibility](COMPATIBILITY.md) and `setup voice languages`. |
| `whisper_model` | `"base"` | `tiny`, `base`, `small`, `medium`, `large-v3-turbo`, or the absolute path of your own ggml file. |
| `gguf_model` | `""` | Absolute path of the `.gguf` speech model that `voice_model = "gguf"` runs. |
| `voice_activation` | `"hands-free"` | No effect. `hands-free` and `push-to-talk` are accepted so that older files load. |
| `talk_hotkey` | `"Super+Alt+Space"` | Hold to talk; always available beside the microphone button. |
| `spoken_replies` | `true` | Speak replies when a voice is installed. With a live model: play its own voice, which needs no installed one. |

Live models:

| Key | Default | Meaning |
|---|---|---|
| `live_model` | `""` | `""` (off), `gemini-live-1`, `gemini-4-live`, `gpt-live-1.2`, `gemini-live-duplex-1` or `minicpm-o-5.5`. Settings sets it when you pick a live model under **Model**. While it is set, its maker is the provider, whatever `engine` says: it uses the key saved for that maker — Gemini, OpenAI or ModelBest — or `GEMINI_API_KEY` / `OPENAI_API_KEY` / `MODELBEST_API_KEY`, and counts against the daily limit. |
| `live_screen` | `false` | `true` lets the live model see the window in front while you talk. Picking a live model in Settings sets it to `true`; the switch there changes it. For GPT-Live, Highdive downloads Cisco's [video library](USING.md#live-models) by itself. |

`highdive setup live-check` opens a session with the chosen model, closes it at once and prints `Ready` or why not.

### Appearance

| Key | Default | Values and effect |
|---|---|---|
| `subtitle_color` | `"#ffffff"` | Colour of replies on the screen, `#rrggbb`. |
| `subtitle_background` | `"#000000"` | Its background. Contrast with the text must be at least 4.5:1. |
| `subtitle_size` | `24` | 14 to 48 pixels. Rolling the wheel over a reply changes it. |
| `reply_place` | `""` | Where you dragged the replies: "x y" in thousandths of the screen area without panels. Empty: under the bar. |
| `bar_place` | `""` | Where you dragged the bar, in the same way. Empty: at the top, in the middle. |

## Commands

Run them as `highdive <command>`. From a checkout, use `./run <command>` (builds, then runs) or `target/debug/highdive <command>`; on Windows, `highdive <command>` in its folder. `doctor --gnome-bridge`, `setup extension`, `setup screen` and `setup controls` are Linux only.

| Command | Effect |
|---|---|
| (none) | Start Highdive, or open the text box if it is running (Settings if no provider is chosen or a paid one has a cap of 0). |
| `--version` | Print the version. |
| `daemon` | Run the background service without the bar. |
| `settings`, `type` | Open Settings or the text box. Exit 0 opened, 1 no bar, 2 no background service. |
| `stop` | Stop the running task. Exit 0 stopped, 1 nothing running, 2 error. |
| `ask <request>` | Send a request to the running service and print tool calls, results and questions. |
| `listen` | Run the voice client in the terminal. It uses the microphone. |
| `doctor` | Read-only health check. Opens no permission dialog. |
| `doctor --gnome-bridge` | Check the GNOME extension and the saved screen access. |
| `setup codex`, `setup claude`, `setup antigravity` | Open the own sign-in of Codex, Claude Code or Antigravity in the browser. |
| `setup extension` | Turn on the GNOME extension. If GNOME loads it only at a login, its log out dialog opens, and Highdive opens once after that login. |
| `setup screen` | Ask GNOME Wayland for screen, pointer and keyboard access. |
| `setup controls [on\|off]` | Turn the desktop's accessibility support on or off, so that apps list their buttons and share their text. Without a word: print which it is. |
| `forget-keys` | Windows only: delete every saved key. The uninstaller asks first, then uses it if you choose to remove your settings and keys. |
| `setup voice` | Try the chosen local speech model on a bundled clip. |
| `setup voice try <whisper\|gguf> <model>` | Try this model without choosing it: `<model>` is a path, or a Whisper size. |
| `setup voice found [--json]` | List the speech models already on this computer. |
| `setup voice download <parakeet\|engine\|tts> [language]` | Download Parakeet and transcribe.cpp, transcribe.cpp alone, or a reply voice. |
| `setup voice languages [--json]` | List voice languages and what is installed. |
| `setup whisper download <size>` | Download a Whisper model, or with `program` in place of a size, the Whisper program. |
| `models` | Ask the chosen provider for its models. |
| `debug log [on\|off\|path]` | Turn the [debug log](PRIVACY.md#debug-log) on or off, or print its folder. Without a word: say whether it is on, and where. |
| `memory [clear]` | List what is remembered, or delete all of it. |
| `setup update check [--json]`, `setup update download`, `setup update install` | Look for a new release, download it, install it. |
| `timing` | List the steps of the latest request with times. |

Models and voices are downloaded only by `setup` commands and the Settings download buttons; releases also by [`update_automatically`](#behaviour). `bench` and the other `debug` commands are in [Development](DEVELOPMENT.md).

## Environment variables

The background service and the voice listener read these, so set them where you start Highdive.

| Variable | Effect |
|---|---|
| The key variables of [providers](#providers) | API key, used when the keyring has none. |
| `HIGHDIVE_TIME_FACTOR` | `1` to `4`. Stretches desktop time limits on a slow machine instead of measuring. |
| `HIGHDIVE_TRANSCRIBE_LIB` | Absolute path of your own transcribe.cpp 0.6.0 library. |
| `HIGHDIVE_WHISPER_CLI` | Your own `whisper-cli` program. |
| `HIGHDIVE_WHISPER_MODEL` | Whisper model file, overriding `whisper_model`. |

The usual `XDG_*` directories and the locale variables (`LC_ALL`, `LC_MESSAGES`, `LANGUAGE`, `LANG`) are honoured.

## Files and keyring

| Where | Contents |
|---|---|
| `~/.config/highdive/config.toml` | Settings. |
| `~/.local/state/highdive/remote-desktop.token` | Your permission for Highdive to see and control the screen on GNOME. |
| `~/.local/state/highdive/debug-*.jsonl` | The [debug log](PRIVACY.md#debug-log), while it is on. |
| `~/.local/state/highdive/chats/` | [Saved chats](PRIVACY.md#saved-chats), not encrypted, at most 50 MB. |
| `~/.local/state/highdive/spend.json` | Today's spend. If it is damaged, paid requests are refused. |
| `~/.local/state/highdive/memory.json` | Saved memories, not encrypted. If it is damaged it is reported and left alone: nothing is sent or saved until you repair it or delete all. |
| `~/.cache/highdive/` | Speech models, reply voices, GPT-Live's video library and a downloaded update. |
| `~/.local/share/highdive/` | transcribe.cpp and the Whisper program. |
| `$XDG_RUNTIME_DIR/highdive/control.sock` | Control socket, open to your user only. |
| System keyring (Secret Service) | API keys and the Deepgram key, under `application=highdive`. If that keyring is still locked after you log in, your desktop's own window asks for its password when Highdive needs a key; Highdive never sees it. |

The paths under `~` follow `XDG_CONFIG_HOME`, `XDG_STATE_HOME`, `XDG_CACHE_HOME` and `XDG_DATA_HOME`.

On Windows:

| Where | Contents |
|---|---|
| `%APPDATA%\highdive\config.toml` | Settings. |
| `%LOCALAPPDATA%\highdive\` | Today's spend, saved memories, saved chats (in `chats\`), the bar's log, the debug log, and downloaded speech files. |
| Credential Manager, names starting `highdive/` | API keys and the Deepgram key. |

[Privacy](PRIVACY.md) says what leaves your computer.
