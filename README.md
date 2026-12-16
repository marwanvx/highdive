
# highdive

highdive is an AI agent with powerful, safe tools to control your computer. Say what you want in English or Arabic (push-to-talk, local speech-to-text) and the agent looks at the focused window and does it with the real mouse and keyboard: click, type, scroll, open apps, URLs, files and folders, switch windows, read text, set volume. The model is the brain for every request; highdive supplies the tools and runs each action through one safety policy with verification, a stop key and takeover.

- Engine: your own Codex through its app-server (shell, MCP and file-write disabled), or your own key for OpenAI, Claude, Gemini or an OpenAI-compatible endpoint, with a daily spend cap.
- Privacy: nothing is shared until you consent, and only the focused window is ever shared.
- Reflexes: stop, cancel and pause (and a few controls such as scroll) work instantly and offline.

Rust core, Qt Quick UI, Linux first. Plan: [openspec/ROADMAP.md](openspec/ROADMAP.md).

status: early development
