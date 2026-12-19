# Proposal

## Why

The owner wants it to feel like Jarvis, not a browser page. The interface is also where trust is built: users must see what it heard, what it is about to do and how to stop it.

## What Changes

- Accessible Qt Quick controls, subtitles, persistent sharing status and independent stop before visual polish.
- Add animated voice orb states after beta.
- An on-screen preview that marks the target before each click, and an annotation overlay the agent draws on (circles, arrows, highlights, short text) without clicking.
- Subtitles whose colour, background and size the user changes by asking, a text box to type or talk in one session and a visible stop button.
- A settings app with engine (with speed tier and live mode), keys, voice, pointer speed, privacy and spend sections.
- A small GNOME Shell extension so the bar and preview float above windows on GNOME.
- Sound cues for "heard you" and "done".

## Capabilities

### New Capabilities
- `assistant-ui`: the bar, target preview, settings and their behaviour in English.

### Modified Capabilities

## Impact

`crates/ui` provides the Qt 6/CXX-Qt bar, text input, subtitles and settings. The UI process uses Qt xcb (X11 or XWayland); the Shell 50 extension supplies GNOME geometry and drawing, not a native bar. Native layer-shell placement, the sharing-on-UI-loss interlock, sound cues and the full accessibility/hardware acceptance runs remain in [tasks.md](tasks.md). A proposed feature in this document is not a support claim.
