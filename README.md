<div align="center">

<img src="packaging/icons/highdive.svg" width="128" alt="">

# Highdive

**Tell your computer what to do. Highdive does it for you.**

[![Release](https://img.shields.io/github/v/release/marwanvx/highdive)](https://github.com/marwanvx/highdive/releases/latest)
[![Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)

[Download](#download) · [Start](#start-in-3-steps) · [Choose an AI](#which-ai-should-i-choose) · [Is it safe?](#is-it-safe) · [Questions](#questions) · [Support](#support)

<img src="docs/screenshots/demo.gif" width="800" alt="You ask Highdive to tell Maya you are running late. It opens her chat, writes the message, asks you before it sends it, and says it is done.">

<sub>An animation made with Highdive's real bar. The chat app is only an example.</sub>

</div>

Highdive is a small bar at the top of your screen. You type or say what you want. It looks at the window you are using, then clicks and types for you, in almost any app.

It is free and open source, and it works with the AI you choose. It is an alternative to Skydive for Linux and Windows.

## What you can ask

- "Reply to Maya that I'm running late."
- "Rename these photos by date."
- "Turn on dark mode."
- "Add up the totals in these invoices."
- "What does this error message mean?"

You can correct it while it works: "no, the other one".

## Download

**[Get the latest version](https://github.com/marwanvx/highdive/releases/latest)** and choose the file for your computer:

| Your computer | File |
|---|---|
| Windows 10 or 11 | the one that ends in `setup.exe` |
| Ubuntu 24.04 or later | the one that ends in `amd64.deb` |
| Ubuntu on an ARM computer | the one that ends in `arm64.deb` |

**On Windows:** open the file and follow the steps. Windows warns you first: [here is why](#windows-warns-me-is-that-normal). The Windows version is a preview, so expect more problems than on Ubuntu.

**On Ubuntu:** double-click the file and press **Install**. If that does not work, open Terminal in your downloads folder and run:

```sh
sudo apt install ./highdive_*.deb
```

Not available yet: Mac, and Linux with KDE. [See all supported systems](docs/COMPATIBILITY.md).

## Start in 3 steps

1. **Open Highdive** from your apps. A short guide opens. On Ubuntu it may ask you to log out and back in once, and then to allow Highdive to see and control the screen.
2. **Choose your AI** in the guide. The next part helps you decide.
3. **Ask for something small.** Open any window, click the keyboard button on the bar, type "What is on my screen?" and press Enter. Then try a real task.

To talk instead of typing, turn on voice in the guide or in Settings. The microphone stays off until you turn it on.

## Which AI should I choose?

Highdive is the hands. The AI is the brain, and it comes from a company you choose. Highdive itself costs nothing.

| You have | Choose | What you pay |
|---|---|---|
| A ChatGPT plan with Codex | **ChatGPT plan.** Install [Codex](https://github.com/openai/codex) and sign in once | Nothing extra: it uses your plan's limits |
| No plan | **An API key** from [OpenAI](https://platform.openai.com/api-keys), [Claude](https://platform.claude.com/), [Gemini](https://aistudio.google.com/apikey) or [another company](docs/CONFIGURATION.md#providers) | That company charges you for what you use |
| An AI model on your own computer | **Your own server** | Nothing. The model must understand pictures and use tools |

An **API key** is a long code that lets Highdive use your account with that company. Keep it secret, like a password.

There is no spending limit at first. If you use an API key, set a daily limit in **Settings → Safety**. [It does not cover every company](docs/CONFIGURATION.md#provider-and-spending).

## Is it safe?

- **It asks first.** Before risky steps, such as sending, deleting or buying, it shows what it is about to do and waits for your **Allow**. It cannot recognize every risky step, so [some can be missed](docs/SAFETY.md#known-gaps).
- **You can always stop it.** Press **Escape twice**, or click the Stop button beside the bar. Stop cannot undo what is already done.
- **You choose who sees your screen.** Until you choose an AI, no request or picture of your screen leaves your computer. After that, the company you chose gets your requests, pictures of the window you are using (or of the whole screen, when no app is in front) and what the task needs, such as text it reads there. [See exactly what is sent](docs/PRIVACY.md).
- **We get nothing.** There is no Highdive account, and we do not track you.

AI makes mistakes and this is an early version. Watch it work, and try it first on things that do not matter.

## Questions

### Windows warns me. Is that normal?

Yes. Highdive is not signed yet, so Windows does not know who made it. Download it only from [our releases page](https://github.com/marwanvx/highdive/releases/latest). If you trust it, click **More info**, then **Run anyway**.

### Does it work in my language?

Yes, you can write to it in the language you use. The buttons and menus are in English. For voice, see the [list of languages](docs/COMPATIBILITY.md#voice-languages).

### Who hears my voice?

That depends on what you choose. Speech can be turned into text on your own computer, so no recording leaves it. Online voice and Live conversation send your voice to the company you chose. [More about voice and privacy](docs/PRIVACY.md).

### Can I use my computer while it works?

It is better to wait. It uses the same mouse and keyboard as you, and moving the mouse can stop the task.

### Something does not work. What now?

Look at [common problems](docs/USING.md#troubleshooting). If that does not help, [tell us](https://github.com/marwanvx/highdive/issues) what you did and what happened. Please leave out private information.

## Learn more

- [How to use Highdive](docs/USING.md)
- [All settings](docs/CONFIGURATION.md)
- [What is new](CHANGELOG.md)

## Support

If Highdive helps you, give it a star so others can find it, or buy me a coffee:

[![Support me on Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/W4Y52BT776)

## For developers

Highdive is written in Rust and Qt.

- [Build it from source](docs/DEVELOPMENT.md#build-from-source)
- [How it works](docs/ARCHITECTURE.md)
- [How to help](CONTRIBUTING.md), also without code
- [Report a security problem](SECURITY.md) privately

Highdive is an independent project and is not affiliated with Skydive. License: [Apache-2.0](LICENSE). Copyright 2026 Highdive contributors.
