# Linux roadmap

Highdive is an AI agent with a safe toolset. The model is the brain for every request; the code gives it excellent tools and runs them fast and safely through one action-safety executor. Each change extends the same text-to-action path. English is the only supported language for the interface, requests, speech recognition, replies and OCR. This does not limit the user's content: preserve Unicode names, filenames and typed text.

| # | Change | Acceptance focus |
|---|---|---|
| 1 | walking-skeleton | Focused GNOME scroll as the first reflex, paced release CI, timeline and native inference on SandyBridge |
| 2 | linux-desktop-io | Probe GNOME/KDE Wayland and X11 capabilities, verify capture and input across displays and apps |
| 3 | action-safety | Gate every effect, test hostile screens, stop independently and fail closed on lost supervision |
| 4 | agent-loop | The agent and its tool catalogue: engines, streamed verified actions, 30-task comparison and spend cap |
| 5 | screen-understanding | Accessible names, element ids, read text and scoped visual fallback as agent tools |
| 6 | jarvis-ui | Accessible bar, target preview, consent and stop controls, settings |
| 7 | linux-release | Install, wizard, signed updates and published Linux matrix |

Parallel tracks, built alongside the rows above:
- voice-input: local English speech-to-text, hands-free by default or push-to-talk. It feeds final text to the agent.
- reflexes: the tiny offline set (stop, cancel, pause, and optionally scroll, volume and play/pause). Everything else goes to the agent.

## Public beta cut line

Ship only after the above gates, accessible UI, setup wizard, signed recovery and published Linux matrix pass. Reflexes and speech-to-text need no account or network. Every other request needs an enabled engine (the user's Codex by default, or BYOK) and consent before anything is shared. Publish the 30-task results and unsupported combinations.

## Later

- skill-memory: opt-in local reuse of successful tool sequences as a speed-up.
- agent-loop adds live mode on OpenAI Realtime and Gemini Live with the user's own key, under the same sharing policy and with separate audio consent.
- jarvis-ui adds elaborate orb animation and adaptive effects.
- wlroots support in v1.1 and Windows and macOS in v2. Any future MCP server for external clients must use the same execution policy.
