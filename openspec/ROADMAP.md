# Roadmap (v1, Linux)

Order matters: each milestone widens a path that already works end to end.

| # | Change | Outcome |
|---|---|---|
| 1 | walking-skeleton | Say "scroll down" → page scrolls on GNOME Wayland in <400 ms; timeline, bench, CI budgets |
| 2 | linux-desktop-io | Full capture + input on GNOME/KDE (portal) and X11; overlay masked; own input never mistaken for the user |
| 3 | voice-input | English + Arabic local speech, speculative final, keyterms, optional spoken replies |
| 4 | instant-commands | ~80 EN/AR commands with no model; safe system actions; "open X" with web fallback |
| 5 | screen-understanding | Named elements with exact screen positions (accessibility + extension geometry); click by name; numbered marks for the model |
| 6 | agent-loop | ChatGPT subscription via Codex by default (no API key); other engines optional; 30-task suite picks the model; warm start, streamed actions, verification, real-takeover safety, spend cap |
| 7 | skill-memory | Verified tasks replay locally next time; model only when the screen differs |
| 8 | jarvis-ui | Qt orb bar, subtitles, target preview, Arabic RTL settings, GNOME extension |
| 9 | linux-release | Signed AppImage/tarball, wizard, resumable downloads, safe updates |

Later: wlroots backend (v1.1), Windows and macOS (v2), MCP server for other agents.
