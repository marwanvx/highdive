# Linux roadmap

Highdive runs from a source checkout. Linux support today is narrower than the beta target: see the [current compatibility matrix](../docs/COMPATIBILITY.md) and [user workflow](../docs/WORKFLOW.md). English is the product language for controls, requests, speech, replies and OCR. User text, names and paths remain Unicode.

The tables below give the order of work and link to the actual checklists. A change can have working code while its acceptance tests or platform evidence are still open. Use `openspec list` for counts; consult each task for the evidence behind a checkmark. The proposals and delta specs are contracts, not a list of verified releases.

## Direction

Highdive is a general computer agent: it must operate any app through generic tools, with no task-, app- or dialog-specific code. Progress is the pass rate of a multi-app suite. See [general agent](changes/general-agent/tasks.md); it comes before further work below.

## Beta path

| Order | Change | What must be established |
|---|---|---|
| 1 | [Walking skeleton](changes/walking-skeleton/tasks.md) | Run the same focused action from speech to desktop effect. Distinguish the model-free replay budget and QEMU CLI smoke from paced real speech and packaged release evidence. |
| 2 | [Linux desktop I/O](changes/linux-desktop-io/tasks.md) | Verify capture, coordinates, focused input and recovery on the supported desktop/app matrix; record driver and physical-input gaps. A portal probe alone does not certify KDE. |
| 3 | [Action safety](changes/action-safety/tasks.md) | Keep effects on the common policy path. Verify Stop, physical takeover, stale targets, manual handoff and loss of supervision with the specified timing and desktop conditions. |
| 4 | [Agent loop](changes/agent-loop/tasks.md) | Verify turn-based provider sessions, consent, fixed-schema tools, post-action checks and spending limits. Run the 30 English tasks with real engines before using results to choose defaults. Scripted results validate the harness. |
| 5 | [Screen understanding](changes/screen-understanding/tasks.md) | Verify scoped accessibility and OCR reads, element targeting, ambiguity handling and fallback; record results on the reference hardware. |
| 6 | [Desktop UI](changes/jarvis-ui/tasks.md) | Verify the bar, target preview, sharing state, settings, approval and independent stop with keyboard and screen reader, including realistic UI-loss and compositor cases. |
| 7 | [Linux release](changes/linux-release/tasks.md) | Produce signed artifacts and a verified install/update/recovery path, finish first-run setup, and publish the tested Linux matrix and its limits. |

Two tracks feed this path throughout:

- [Voice input and replies](changes/voice-input/tasks.md): local English recognition and optional speech output. Hands-free is the default listening *mode*, not an always-on microphone. Measure accuracy and latency on real speakers and microphones.
- [Offline reflexes](changes/reflexes/tasks.md): exact stop/cancel/pause and a short list of desktop controls are local. Verify the live path and timing; ordinary requests go to a consented engine.

## Release decision

Do not describe the source launcher as a public installer. Before a public beta, verify the applicable gates above: keyboard and screen-reader setup, disclosure and consent, functioning supervision, signed install and recovery, packaged no-AVX2 compatibility, and published real-engine task and Linux matrix results. Record unsupported combinations rather than inferring support from a successful build. Account-free local voice/reflex operation with installed models is distinct from provider-assisted tasks.

## After beta

- [Skill memory](changes/skill-memory/tasks.md): opt-in, local, individually approved templates with safe replay. This is planned, not available.
- [Agent loop](changes/agent-loop/tasks.md): live audio/image or video sessions with separate consent; a Sign in with ChatGPT route for users without Codex requires its own client ID. Existing turn-based Codex and API-key routes are distinct.
- [Desktop UI](changes/jarvis-ui/tasks.md): expanded animation and adaptive effects, after accessibility and safety.
- Target wlroots (including Sway/Hyprland) after the initial Linux release; Windows and macOS desktop support are later goals. Windows CI is a compile check, not desktop support. Any future external MCP interface must use the same execution policy.
