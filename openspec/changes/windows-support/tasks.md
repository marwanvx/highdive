Evidence is marked **Linux** (unit or private-display test), **CI** (`windows-2025`, a real desktop on Windows Server) or **PC** (a real Windows 10 or 11 machine). CI evidence is not support.

## 1. Ground work, no Windows behaviour yet

- [x] 1.1 Move the shared types and helpers named in design decision 1 out of `linux/`. Linux: format, Clippy, all tests, the X11 and private-display checks and the app suite with the fake engine give the same results as before.
- [x] 1.2 Split the clipboard, volume, media, browser, handler and launch defaults by system. Linux: their tests pass unchanged.
- [x] 1.3 Bring the Windows workflow and small build fixes from `feat/windows-build`, with caching and path filters, and fix its two Clippy warnings. CI: build, Clippy and tests green; record the minutes a run takes (Windows 16, Desktop 12 and Bar 17, side by side).

## 2. Safety before any input

- [x] 2.1 Terminals, program files, Win+R and Win+X in the policy. Linux: table tests, including names in other letter case, a renamed console program and every extension in the base list.
- [x] 2.2 Windows paths in tools and scripts: drive letters, UNC, `~`, reserved names; no overwrite on move; protected paths by file identity. CI: short name, `\\?\`, letter case, junction, link and alternate stream all refused.
- [x] 2.3 Typing in the Start menu and its search asks first, like a terminal, however it was opened. CI: a command typed there with Enter does not run unasked. Linux stays as it is: GNOME on Wayland already refuses input in the overview; launchers on other X11 desktops are untested and named in COMPATIBILITY.md.
- [ ] 2.4 Recognise administrator windows, the permission prompt and the lock screen. CI: a window with higher rights is refused; the prompt and lock screen need PC.

## 3. Runtime

- [x] 3.1 Known folders, private files, configuration with atomic writes, Credential Manager. CI: round trips; the key appears in no file.
- [x] 3.2 Named pipe for daemon and clients, single instance, Ctrl+C. CI: commands work, a second daemon exits, a pipe created first by another program is not trusted, another account is refused.
- [x] 3.3 Job object for helper processes, and finding and starting Codex. CI: kill the daemon; helpers end and an app it opened stays.
- [x] 3.4 `highdive doctor` on Windows: version, session, capture method, key watch, rights, voices, each with a fix. CI: output checked, and free of window titles and user names.

## 4. See, click and type

- [x] 4.1 A test window that logs every message, key and character it gets, with a switch to freeze. CI: used by the tasks below.
- [x] 4.2 Window list, focus, monitors and DPI, and capture with both methods, filter and masks. CI: time 200 captures of each method; exact pixels at the edges; bar and covering windows black; a capture-hidden window refused. Compare window by window for black areas.
- [x] 4.3 Input with the checks before and after. CI: 500 mixed characters, 30 times, into the test window, Notepad, Edge and a console, with no loss; record speed per app; choose the pause for unreadable fields from these numbers. Layouts US, German, French and Arabic for shortcuts.
- [x] 4.4 Hold, drag, scroll and release on cancel. CI: killing the task mid-drag leaves no button or key down.
- [x] 4.5 Key watch, talk key, takeover and heartbeat. CI: double Escape stops within 200 ms while the app is frozen; our own Escape does not; a removed hook pauses the task.

## 5. Controls

- [x] 5.1 UI Automation list, partial results, stale numbers and password fields, feeding `context` for the policy. CI: Notepad, Edge, a WinForms window and the test window; time each; a Send button is recognised as risky.
- [x] 5.2 Operate and set by pattern with read-back, field text and focus reports. CI: invoke opening a dialog does not block; a changed control is refused.
- [x] 5.3 Frozen app. CI: the step ends in time, the next app works, threads do not pile up over 50 tries.

## 6. A whole task

- [x] 6.1 Windows `Desktop` complete and `highdive ask` working with a key provider, console approval and stop. CI: the app suite's tasks that have a Windows app pass with the fake engine; the others are listed, not skipped silently.
- [ ] 6.2 Opening apps, files, folders and sites; clipboard with sensitive entries refused; Recycle Bin; volume; media. CI: each effect checked itself; volume and media need a sound device, so PC.
- [ ] 6.3 One real provider run on CI or PC, with the user's agreement because it costs money.

## 7. Bar and voice

- [x] 7.1 Qt build on CI, native window part, overlay and Settings. CI: the UI tests; clicks do not take focus; typing returns it; absent from model frames; software rendering.
- [ ] 7.2 Text scale, high contrast, dark mode, reduced motion and screen-reader names. CI: values read; the reader itself needs PC.
- [ ] 7.3 Microphone, Moonshine, Whisper and Deepgram. CI: recorded clips give the same text as on Linux; live microphone and denied permission need PC.
- [ ] 7.4 Windows voices with barge-in. CI: the voice is chosen by language and stops on request; hearing it needs PC.

## 8. Preview

- [ ] 8.1 CI builds a portable zip with Qt and its licences. CI: it starts on a clean machine with no developer tools; the CLI runs on an emulated CPU without AVX2.
- [x] 8.2 README, using, safety, privacy, compatibility, architecture and development docs, with Windows marked as untested preview and each unknown named.
- [ ] 8.3 A one-page check for a tester with a Windows 11 PC, about an hour: first start and warnings, bar and typing, the apps of 4.3, Task Manager as administrator, permission prompt, lock screen, two monitors with different scaling, microphone, an old PC. PC: results recorded; only then may the docs say supported.
