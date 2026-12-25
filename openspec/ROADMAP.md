# Roadmap

What Highdive does now is in [specs](specs/); what is not done is in [changes](changes/). Tested desktops are in [compatibility](../docs/COMPATIBILITY.md).

## Goal

An interface for the computer that turns natural language into actions: speak or type, watch it work in any app, correct or interrupt it, and have it recover when something unexpected happens. The measure is real tasks finished, faster and without the user managing each step.

Highdive works from screenshots and accessibility information, because no model available to it understands live video of the screen. That is not equivalent to continuous vision. Live video can be added when a suitable model exists; nothing else waits for it.

## Order

Linux comes first because it is the system Highdive is developed on.

| Order | Change | Outcome |
|---|---|---|
| 1 | [Beta verification](changes/beta-verification/tasks.md), real engines first | A suite baseline and live evidence for what ships |
| 2 | [Linux coverage](changes/linux-coverage/tasks.md), sections 1 to 3 | GNOME and X11 gaps closed, then KDE |
| 3 | [Linux release](changes/linux-release/tasks.md) | Signed artifacts, first run, updates, published matrix |
| After beta | [Linux coverage](changes/linux-coverage/tasks.md) section 4, [skill memory](changes/skill-memory/tasks.md) | Sign in with ChatGPT, live audio, replay |

Later: wlroots compositors after the first Linux release, then [Windows](changes/windows-support/tasks.md), then maybe macOS. Any external MCP interface must use the same execution policy.

## Release gates

A public beta needs all of these; `./run` is not an installer, and a successful build is not support.

- Setup, approval and stop work by keyboard and screen reader.
- The user sees what a provider receives before choosing it.
- Stop and supervision are timed on real desktops.
- Signed install, update and recovery work.
- The packaged build and inference run without AVX2.
- Real-engine suite results and the tested Linux matrix are published, with unsupported combinations named.
