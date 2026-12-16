# Linux roadmap

Each change extends the same voice-to-action path. The table orders integration.
Build the accessible controls in jarvis-ui and the setup and recovery pieces of linux-release alongside their consumers. Both are required for beta.

| # | Change | Acceptance focus |
|---|---|---|
| 1 | walking-skeleton | Focused GNOME scroll, paced release CI, timeline and native inference on SandyBridge |
| 2 | linux-desktop-io | Probe GNOME/KDE Wayland and X11 capabilities, verify capture and input across displays and apps |
| 3 | action-safety | Gate every effect, test hostile screens, stop independently and fail closed on lost supervision |
| 4 | voice-input | Local English and Arabic, push-to-talk, model recommendation and diverse speaker tests |
| 5 | instant-commands | Hybrid routing for ~80 built-ins, measured abstention and approved aliases |
| 6 | screen-understanding | Accessible names, numbered targets and scoped visual fallback |
| 7 | agent-loop | Optional ChatGPT plan or BYOK, verified streamed actions, 30-task comparison and spend cap |

## Public beta cut line

Ship only after the above gates, accessible UI, local-only wizard, signed recovery and published Linux matrix pass. Voice and built-ins require no account. Publish measured coverage and unsupported combinations.

## After beta

- skill-memory adds opt-in local workflow replay.
- agent-loop adds realtime engines including Gemini Live under the same sharing policy.
- jarvis-ui adds elaborate orb animation and adaptive effects.
- Follow with wlroots support in v1.1 and Windows and macOS in v2. Any future MCP server for external clients must use the same execution policy.
