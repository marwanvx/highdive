
# highdive

highdive is an AI agent with powerful, safe tools to control your computer. Say what you want in English or Arabic (hands-free or push-to-talk, local speech-to-text) and the agent looks at the focused window and does it with the real mouse and keyboard: click, type, scroll, open apps, URLs, files and folders, switch windows, read text, set volume. The model is the brain for every request; highdive supplies the tools and runs each action through one safety policy with verification, a stop key and takeover.

- Engine: your own Codex through its app-server (shell, MCP and file-write disabled), or your own key for OpenAI, Claude, Gemini or an OpenAI-compatible endpoint, with a daily spend cap. Each engine has a faster or smarter tier, and the pointer moves from slow enough to watch to instant.
- Show, don't click: the agent can circle, point at and label things on an overlay that is never in the model's frames, and teach-me mode shows where to click instead of acting. Replies appear as subtitles you can restyle by asking, and the bar has a text box (type or talk, switch anytime) and a stop button.
- Live mode (later): your own OpenAI Realtime or Gemini Live key lets the agent start working while you are still speaking.
- Privacy: nothing is shared until you consent, and only the focused window is ever shared.
- Reflexes: stop, cancel and pause (and a few controls such as scroll) work instantly and offline. Stop is also the stop button, Escape pressed twice or the start shortcut pressed again; your own mouse or keyboard input always wins, and sending or deleting pauses for your review.
- Listening costs no AI usage: speech-to-text runs on your computer, so only the requests that reach an engine count. This differs from OpenAI Skydive, whose listening draws on your ChatGPT and Codex usage limits. Live mode, which streams audio to your own key, is the exception and is counted.

Rust core, Qt Quick UI, Linux first. Plan: [openspec/ROADMAP.md](openspec/ROADMAP.md).

status: early development
