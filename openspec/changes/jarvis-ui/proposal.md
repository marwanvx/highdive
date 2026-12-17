# Proposal

## Why

The owner wants it to feel like Jarvis, not a browser page. The interface is also where trust is built: users must see what it heard, what it is about to do and how to stop it.

## What Changes

- Accessible Qt Quick controls, subtitles, persistent sharing status and independent stop before visual polish.
- Add animated voice orb states after beta.
- An on-screen preview that marks the target before each click, and an annotation overlay the agent draws on (circles, arrows, highlights, short text) without clicking.
- Subtitles whose colour, background and size the user changes by asking, a text box to type or talk in one session and a visible stop button.
- A settings app with engine (with speed tier and live mode), keys, language, voice, pointer speed, privacy and spend sections, fully right-to-left in Arabic.
- A small GNOME Shell extension so the bar and preview float above windows on GNOME.
- Sound cues for "heard you" and "done".

## Capabilities

### New Capabilities
- `assistant-ui`: the bar, target preview, settings and their behaviour in English and Arabic.

### Modified Capabilities

## Impact

New crate `crates/ui` (CXX-Qt + QML), `gnome-extension/` (GJS); Qt 6 runtime dependency.
