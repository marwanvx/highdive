# Roadmap

What is being built, why, and what is left. Update it in the same change as the work: tick what is shown to work, record decisions, and add new requirements without dropping the original ones.

**Goal:** a polished, secure, extensible, production-ready open-source application that a community of contributors can maintain, without depending on one person's rules, preferences or computer.

Status: **done**, **in progress**, **blocked** (with the reason), **pending**, **on hold**.

| # | Work | Status |
|---|---|---|
| 1 | Inspect the repository and its architecture | done |
| 2 | Save this roadmap | done |
| 3 | [Project rules for any contributor](#project-rules) | done |
| 4 | [Open-source structure and clean-up](#open-source-structure) | done |
| 5 | [AI providers](#ai-providers) | done; tested with recorded replies, not yet with real accounts |
| 6 | [Provider icons](#provider-icons) | done; initials where a brand asks for permission first |
| 7 | [Custom instructions](#custom-instructions) | done; not yet tried with a real provider |
| 8 | [Memory](#memory) | done; not yet tried with a real provider |
| 9 | [Live voice](#live-voice) | on hold: becomes an enhancement issue when the maintainer says so |
| 10 | [Integration: review, tests, regressions](#production-readiness) | done on private displays and in CI; not yet clicked through on a real GNOME or Windows desktop |
| 11 | [Public-release checks, then make the repository public](#public-release) | done |
| 12 | [First release](#first-release) | on hold: the last step, started only when the maintainer asks |
| | macOS | on hold: no work until it is explicitly requested |

## How the work is done

- Independent parts are done in parallel, each on its own branch, without two people or agents changing the same thing.
- One coordinator reviews every change for code quality, security, architecture, consistency and production readiness, and checks that the parts work together. Nothing is accepted because its author, human or automated, says it works.

## Project rules

- [x] Review all rules, agent instructions and development guidelines; remove wording, assumptions, preferences and workflows that belong to one person.
- [x] Rewrite them as professional guidelines for any developer, contributor, maintainer or coding agent, understandable without knowing the project's history.
- [x] Set clear standards for architecture, code quality, testing, security, documentation, pull requests, compatibility and maintenance.
- [x] Keep them practical and suited to the technology used.

## Open-source structure

- [x] Remove internal, outdated, redundant and unnecessary documents. Keep what is needed to understand, build, use or maintain the project.
- [x] Have what a professional project needs: README, licence, contributing guide, security policy, code of conduct, and the configuration, build and development files.
- [x] Review cleanliness, dependencies, configuration, secrets, environment files and release readiness.
- [x] Expose no credentials, API keys, personal information, private configuration or internal material, in the files or in the git history.

## AI providers

Providers to investigate and support: DeepSeek, OpenCode (Zen and Go), OpenRouter, Vercel AI Gateway and its plans, Anthropic, OpenAI. Gemini, Codex and custom servers stay supported.

- [x] Native integrations where they fit; OpenAI-compatible APIs; Anthropic-compatible APIs.
- [x] Endpoint, credentials and model configurable per provider where the provider allows it.
- [x] Current API capabilities, authentication, models, prices, plan limits and compatibility checked against the provider's own documentation, not assumed.
- [x] A new provider can be added without a major rewrite.
- [x] Differences in request format, streaming, errors, model lists and capabilities handled cleanly.
- [x] Nothing claims that a compatible API means identical features.

## Provider icons

- [x] Each provider's official icon beside its name, from a suitable source and within its brand guidelines.
- [x] A consistent, accessible and easy provider list.
- [x] A sensible fallback where an icon is unavailable or may not be used.

## Custom instructions

- [x] The user can write instructions that influence how the assistant behaves and answers.
- [x] It is clear where they apply and how they relate to the application's own instructions.
- [x] They can be edited, saved, cleared and managed.
- [x] They cannot override security requirements or other safeguards.

## Memory

- [x] Study how memory works in Skydive, the comparable application, before adopting any idea from it. Learn from it; copy no code, text or artwork.
- [x] Keep useful information across conversations where appropriate.
- [x] The user can inspect, edit and delete memories, delete all of them, and turn memory on or off.
- [x] What is saved, how it is used and how to remove it is visible.
- [x] Privacy, consent, retention, storage security and separation between users are designed in. No sensitive information is stored without need.
- [x] Memory is managed separately from custom instructions.

## Live voice

An optional spoken conversation in which the user and the assistant can talk at the same time (full duplex), beside today's speech-to-text, which stays the default and needs no live service.

Design: the live service is only the ears and the mouth. It hands each task to Highdive's own agent, so the user's chosen provider still does the work and every action still passes the approval policy. OpenAI documents this as *client delegation*; Gemini offers asynchronous function calls.

- [ ] One interface for live services: start, audio in and out, transcripts, hand over a task, report progress and result, interrupt, end.
- [ ] OpenAI [GPT-Live](https://developers.openai.com/api/docs/guides/live) first, over WebSocket, which needs no new media library.
- [ ] Gemini [Live Duplex](https://ai.google.dev/gemini-api/docs/models/gemini-live-duplex-1) second: it is a beta and tuned for English, so check whether Gemini Live 1 serves other languages better.
- [ ] A spoken yes never approves a risky action. The live service cannot act, approve or change settings; it can only hand over a request.
- [ ] Stop works at once by button, Escape and, where local speech recognition is installed, by voice, without waiting for the service.
- [ ] The assistant does not hear itself: echo cancellation on Linux and Windows, tested with speakers and with headphones.
- [ ] Off until chosen. Always visible while listening, ends by itself after a period of silence, counts in the daily spending cap, and shows the price per minute before it is turned on.
- [ ] Privacy text: audio leaves the computer for the whole session, and what each service keeps. Free Gemini use may be used to improve Google's products.
- [ ] Tested against recorded or simulated services in CI. A real check needs a paid key and agreement.

Prices published on 2026-12-25, without the cost of the agent's own work: GPT-Live $0.05 per minute active and $0.02 on standby; Gemini Live Duplex $0.09 active and $0.02 on standby.

## Production readiness

Applies to every change:

- Clean, modular, maintainable architecture; no unnecessary complexity or duplicated implementations.
- Secure handling of API keys and credentials; input validation and error handling.
- Reliable switching and configuration of providers.
- Automated tests and regression coverage.
- Accessible, consistent interface; sensible defaults and useful error messages.
- User settings, provider configuration, custom instructions and memory kept clearly separate.
- No hardcoded personal preferences or assumptions about one owner.

Also done, found while reviewing the documentation:

- [x] Approval questions say in plain words what will happen, not internal names such as `Click(Left)`; a choice in a list names the choice.
- [x] Built-in spoken commands are only stop, cancel, pause, yes and no. Scroll, volume, mute and play/pause go to the model like any other request; their code and phrases are removed in every language.
- [x] The recorded voice clips used by the speech tests and by `highdive setup voice` are replaced with computer-made ones.

## Public release

- [x] All checks above pass; the history and files are scanned for secrets and personal data.
- [x] Continuous integration passes on Linux and Windows.
- [x] The repository is public, with private vulnerability reporting turned on, because [SECURITY.md](SECURITY.md) depends on it.

## First release

Always the last step. Everything else, including features still to be requested, goes in first, so that one release covers it all. Nothing is tagged or published before the maintainer asks.

- [ ] Decide the final name and logo.
- [x] First-start guide: choose a provider, see what it receives, grant permissions, choose voice or typing, try one safe task. Every step can be skipped.
- [x] A Windows installer for one user, without administrator rights, tested in CI (install, upgrade, removal).
- [ ] Metadata, version, a Linux package, and signing for Windows.
- [ ] One real-provider run and a check on a real Windows 11 PC.

## Known unfinished work

Carried over from the earlier plans. Pending, in no fixed order.

**Evidence on real systems**
- [ ] An [app suite](docs/APP-SUITE.md) baseline for Codex and each key-based provider, then the choice of default.
- [ ] Safety: allow and deny matrix, a run on a hostile page, stale targets, every way to stop within 200 ms.
- [ ] Desktops: GNOME portal input, keyboard layouts, common toolkits and sandboxed apps, second and rotated monitors.
- [ ] Voice: noise, device changes, accents, offline use, live Deepgram, interruption of spoken replies, phrases checked by native speakers.
- [ ] Accessibility and hardware: keyboard and screen-reader use, large text and contrast, GPU and capture fallbacks.

**Linux**
- [ ] X11: spoken scroll, password masks, element numbers, drawings that follow windows.
- [ ] KDE Wayland; the bar on KDE and wlroots.
- [ ] Keyboard access to Allow, Deny and Stop; a provider indicator, sound cues and today's spend.
- [ ] More `doctor` checks; pin the Moonshine Small model or stop offering it.
- [ ] Later: ChatGPT sign-in without Codex, opt-in replay of verified tasks.

**Release engineering**
- [ ] Signed AppImage and tarball with a verifying installer, run on a CPU without AVX2.
- [ ] Release tests on the real voice path; a published matrix of distributions and suite results.
- [ ] Signed updates with rollback and key rotation; a local, redacted crash summary with no telemetry.

**Windows, testable in CI**
- [ ] Administrator windows, opening apps and files, clipboard, Recycle Bin, text scale and contrast, speech engines.
- [ ] The command line on a CPU without AVX2.

**Windows, needs a real PC** ([one-hour check](docs/WINDOWS-CHECK.md))
- [ ] Permission prompt and lock screen, volume and media, live microphone and voices, screen reader.
- [ ] GPUs, HDR, mixed scaling and antivirus programs. Windows stays a preview until this is recorded.

## Decisions

| Date | Decision | Why |
|---|---|---|
| 2026-12-25 | The repository went public before the last checks had run. | GitHub did not start jobs while it was private; the maintainer approved it, and everything was scanned and tested locally first. |
| 2026-12-25 | Providers are rows in one table, and a saved key belongs to one provider or one server address. | Adding a service needs no new code, and a key cannot reach a server it was not saved for. |
| 2026-12-25 | OpenAI, Anthropic, Google and OpenCode show an initial instead of a logo. | Their brand rules ask for permission or do not clearly allow it ([sources](crates/core/icons/NOTICE.md)). |
| 2026-12-25 | Live voice is a front end to Highdive's agent, not a second agent. | Any provider can still do the work, and there is one approval policy and one Stop. |
| 2026-12-25 | The model handles every spoken request except stop, cancel, pause, yes and no. | One path that works in any app and language; spoken scroll worked on one desktop only. The cost: these commands are no longer instant, free or offline. Stopping never waits for a model. |
| 2026-12-25 | This file replaces the separate planning folders. | One place for direction; two plans drift apart. |
| 2026-12-25 | Memory is off until the user turns it on, and every save, change or forget shows the exact text and asks. Nothing is collected in the background. | Saving information about someone needs their consent, and a page must not be able to plant a memory. |
| 2026-12-25 | Custom instructions and memory never change the approval policy, which runs in code after the model. | A prompt cannot be a security boundary. |
