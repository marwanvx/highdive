# Proposal

## Why

The owner wants it to feel like Jarvis, not a browser page. The interface is also where trust is built: users must see what it heard, what it is about to do and how to stop it.

## What Changes

- A Qt Quick (QML) interface connected to the Rust core: a floating bar with a living voice orb, live subtitles, status and stop button.
- An on-screen preview that marks the target before each click.
- A settings app with engine, keys, language, voice, privacy and spend sections, fully right-to-left in Arabic.
- A small GNOME Shell extension so the bar and preview float above windows on GNOME.
- Sound cues for "heard you" and "done".

## Capabilities

### New Capabilities
- `assistant-ui`: the bar, target preview, settings and their behaviour in English and Arabic.

### Modified Capabilities

## Impact

New crate `crates/ui` (CXX-Qt + QML), `gnome-extension/` (GJS); Qt 6 runtime dependency.
