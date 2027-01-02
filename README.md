<div align="center">

<img src="packaging/icons/highdive.svg" width="112" alt="">

# Highdive

### Tell your computer what to do. Watch it get done.

**The free, open-source Skydive alternative for Windows and Linux.**<br>
Type or say a job. Highdive sees your screen, clicks, types and moves between your apps until it is finished.<br>
You choose the AI.

[![Release](https://img.shields.io/github/v/release/marwanvx/highdive)](https://github.com/marwanvx/highdive/releases/latest)
[![Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)

**[Download](#download)** · [What it can do](#give-it-the-whole-job) · [Compare with Skydive](#highdive-and-skydive) · [Choose an AI](#choose-your-ai) · [Safety](#you-stay-in-control) · [Questions](#questions)

<img src="docs/screenshots/demo.gif" width="860" alt="You type: Open weavesilk.com and draw a big glowing butterfly in several colours. Highdive opens the page in Chrome, picks the colours and draws the wings, the body and the antennae with the mouse, then says it is done.">

</div>

## Give it the whole job

You don't guide it click by click. Say what you want at the end, and it works through the steps.

| | Say something like |
|---|---|
| **Research** | "Find next year's bank holidays on gov.uk and save them in a file, one per line." |
| **Compare** | "Open these three laptops, make a table with price, memory and battery, and tell me which one to buy." |
| **Collect data** | "Search this site for Boston, put the last five seasons in a spreadsheet and add up the wins." |
| **Clean up** | "Rename every photo in this folder by date." |
| **Paperwork** | "Add up all the invoices in this folder and write the total in my report." |
| **Create** | "Open Paint and draw a cat on the moon." |
| **Understand** | "What does this error mean, and where do I fix it?" |

Change your mind while it works: "no, the other one", or "also add the weight". It hears you and carries on.

## Why Highdive

- **Works in the apps you already have.** Browser, files, documents, settings: it uses the screen, mouse and keyboard as you do, so an app needs no plugin.
- **Your choice of AI.** Your ChatGPT, Claude or Google plan, or a key for OpenAI, Claude, Gemini, DeepSeek, OpenRouter and more, or a model on your own computer.
- **Type, talk, or have a conversation.** Speech can be turned into text on your own computer. Pick a **live** Gemini, OpenAI or ModelBest model and it listens, answers, sees your screen and does the work while you talk.
- **It shows you, too.** It can point and draw on your screen to explain where something is.
- **Small and native.** Written in Rust and Qt, with no browser inside. The Windows installer is about 22 MB, and Highdive is made to run on older 64-bit computers too.
- **Private by design.** No Highdive account and no tracking. Keys you save go into your system's own key store and are sent only to the company or server they are for. Chats are [saved on your computer](docs/PRIVACY.md#saved-chats), and you can switch that off.

## Highdive and Skydive

| | Highdive | OpenAI Skydive |
|---|---|---|
| **Price** | Free. You pay only for the AI you choose, or nothing with your own model | Part of ChatGPT Pro and Business Premium |
| **Computers** | Windows 10 and 11, Ubuntu 24.04 or later | Windows, and Mac with macOS 26 or later |
| **AI** | The one you choose, also on your own computer | OpenAI's |
| **Region** | No limit of its own; your AI company may have one | Pro plans: not in the EEA, the UK or Switzerland |
| **Source code** | Open, Apache-2.0 | Closed |

<sub>Skydive's side is from [OpenAI's help page](https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows) on 29 December 2026, and leaves out its short holiday trial.</sub>

## Download

Click your computer to get the newest version:

| Your computer | File |
|---|---|
| **[Windows 10 or 11](https://github.com/marwanvx/highdive/releases/latest/download/Highdive-windows-x64-setup.exe)** | [Highdive-windows-x64-setup.exe](https://github.com/marwanvx/highdive/releases/latest/download/Highdive-windows-x64-setup.exe) |
| **[Ubuntu 24.04 or later](https://github.com/marwanvx/highdive/releases/latest/download/highdive_amd64.deb)** | [highdive_amd64.deb](https://github.com/marwanvx/highdive/releases/latest/download/highdive_amd64.deb) |
| **[Ubuntu on an ARM computer](https://github.com/marwanvx/highdive/releases/latest/download/highdive_arm64.deb)** | [highdive_arm64.deb](https://github.com/marwanvx/highdive/releases/latest/download/highdive_arm64.deb) |

Older versions and checksums are on the [releases page](https://github.com/marwanvx/highdive/releases).

**On Windows:** open the file and follow the steps. Windows warns you first: [here is why](#windows-warns-me-is-that-normal).

**On Ubuntu:** double-click the file and press **Install**. If that does not work, open Terminal in your downloads folder and run:

```sh
sudo apt install ./highdive_*.deb
```

Not available yet: Mac, and Linux with KDE. [See all supported systems](docs/COMPATIBILITY.md).

## Start in 3 steps

1. **Open Highdive** from your apps. A short guide opens. On Ubuntu it may ask you to log out and back in once, and then to allow Highdive to see and control the screen.
2. **Choose your AI** in the guide, then press **Try it now**. The next part helps you decide.
3. **Give it a job.** Click the keyboard button on the bar, type what you want and press Enter.

To talk instead, turn on voice in Settings. The microphone stays off until you turn it on.

## Choose your AI

Highdive is the hands. The AI is the brain. A stronger model finishes harder jobs.

| You have | Choose | What you pay |
|---|---|---|
| A ChatGPT plan with Codex | **ChatGPT plan.** Install [Codex](https://github.com/openai/codex) and sign in once | Nothing extra: it uses your plan's limits |
| A Claude plan | **Claude plan.** Install [Claude Code](https://code.claude.com/docs/en/setup) and sign in once | Nothing extra: it uses your plan's limits |
| A Google account with Antigravity, free or paid | **Google plan.** Install the [Antigravity CLI](https://antigravity.google/docs/install) and sign in once | Nothing extra: it uses your plan's limits. [Read Google's rules first](docs/CONFIGURATION.md#the-google-plan) |
| No plan | **An API key** from [OpenAI](https://platform.openai.com/api-keys), [Claude](https://platform.claude.com/settings/keys), [Gemini](https://aistudio.google.com/apikey) or [another company](docs/CONFIGURATION.md#providers) | That company charges you for what you use |
| An AI model on your own computer | **Your own server** | Nothing. The model must understand pictures and use tools |

An **API key** is a long code that lets Highdive use your account with that company. Keep it secret, like a password.

There is no spending limit at first. If you use an API key, set a daily limit in **Settings → Safety**. For some companies it cannot count the cost, so [check their billing page too](docs/CONFIGURATION.md#provider-and-spending).

## You stay in control

- **It asks before risky steps.** Before it sends, deletes or buys, it shows what it is about to do and waits for your **Allow**. It cannot recognize every risky step, so [some can be missed](docs/SAFETY.md#known-gaps).
- **Stop it at any moment.** Press **Escape twice**, or click the Stop button beside the bar. Stop cannot undo what is already done.
- **You choose who sees your screen.** Until you choose an AI, no request or picture of your screen leaves your computer. After that, the company you chose gets your requests, pictures of the window you are using (or of the whole screen, when no app is in front) and what the task needs, such as text it reads there or in your files. [See exactly what is sent](docs/PRIVACY.md).
- **We get nothing.** Highdive does not send us your requests, your screen or your usage.

AI makes mistakes, so check work that matters.

## Questions

### Windows warns me. Is that normal?

Yes. Highdive is not signed yet, so Windows does not know who made it. Download it only from [our releases page](https://github.com/marwanvx/highdive/releases/latest). If you trust it, click **More info**, then **Run anyway**.

### Does it work in my language?

Yes, you can write to it in the language you use. The buttons and menus are in English. For voice, see the [list of languages](docs/COMPATIBILITY.md#voice-languages).

### Who hears my voice?

That depends on what you choose. Speech can be turned into text on your own computer, so no recording leaves it; the words go to the AI you chose, like typed ones. Online voice and live models send your voice to the company you chose. [More about voice and privacy](docs/PRIVACY.md).

### Can I use my computer while it works?

It is better to wait. It uses the same mouse and keyboard as you, and moving the mouse can stop the task.

### Something does not work. What now?

Look at [common problems](docs/USING.md#troubleshooting). If that does not help, [tell us](https://github.com/marwanvx/highdive/issues) what you did and what happened. Please leave out private information.

## Learn more

[How to use Highdive](docs/USING.md) · [All settings](docs/CONFIGURATION.md) · [Supported systems](docs/COMPATIBILITY.md) · [What is new](CHANGELOG.md)

**For developers:** [build it from source](docs/DEVELOPMENT.md#build-from-source) · [how it works](docs/ARCHITECTURE.md) · [how to help](CONTRIBUTING.md), also without code · [report a security problem](SECURITY.md) privately

## Support

If Highdive helps you, **give it a star** so others can find it, or buy me a coffee:

[![Support me on Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/W4Y52BT776)

Highdive is an independent project and is not affiliated with OpenAI or Skydive. License: [Apache-2.0](LICENSE). Copyright 2026 Highdive contributors.
