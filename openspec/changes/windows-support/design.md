## Context

See [proposal.md](proposal.md) for why. Nobody on the project has a Windows PC, so the design prefers what can be proven on Linux or on CI, and asks Windows at run time instead of assuming.

What is known, and how:

- **Ran on CI** (Windows Server 2025, branch `feat/windows-build`): the workspace builds, its tests pass, and Highdive's own code lists windows, takes the screen with BitBlt, clicks the exact pixel and types mixed scripts into Notepad. Only two Clippy warnings failed that run.
- **Documented by Microsoft**: `SendInput` does not report input blocked by a more privileged window; `SetForegroundWindow` may be refused at any time; low-level hooks that answer late are removed without notice; capture exclusion needs Windows 10 version 2004.
- **Seen in a shipping assistant** (static reading of its import tables, never run): Windows Graphics Capture, `SendInput`, keyboard hooks, UI Automation in its app-control helpers, and an explicit "delivery unconfirmed" state. Only these facts are used. No code, text or artwork is copied, and its files never enter this repository.
- **Reported once by others**: the Windows 11 Notepad drops or repeats characters when long text arrives in one batch.

## Goals / Non-Goals

**Goals:** the same tools, prompts and policy as on Linux; every Windows limit detected and named; no per-app code; pure logic tested on Linux too.

**Non-Goals:** `uiAccess`, running as administrator, a system service, drawing over full-screen games, and matching Linux feature for feature before the core works.

## Decisions

### 1. Move shared types first, then add a folder
`Rect`, `Scene`, `Transform`, `Element`, `Elements`, `Outcome`, `Operability`, `FieldQuery`, `FieldSample`, the image helpers, `key_char` and `EscapeTwice` are not about Linux but live in `crates/desktop/src/linux/`. They move to the crate root in one commit that changes no behaviour. The trait defaults for clipboard, volume, media, browser, handler and launch call Linux code; they become per-system functions behind the same names. Windows then implements the existing `Desktop` trait.
*Rejected:* a new abstraction layer over both systems; the trait already is one. *Rejected:* merging the parked branch as it is; its capture, input and test code is reused piece by piece.

### 2. Logic apart from system calls
Scan codes, pixel scaling, typing progress, stale-window checks, path comparison and program detection are plain functions compiled and tested on every system. Files under `windows/` only call Windows and hand over the values. Without a Windows PC this puts most mistakes where Linux tests find them.

### 3. One coordinate space: physical pixels
The process declares per-monitor-v2 DPI awareness, so Windows reports real pixels everywhere. Each monitor becomes a `coords::Stream` with scale 1 at its signed origin. A monitor or DPI change bumps the layout generation, which already refuses old targets.

### 4. Seeing: monitor capture, cropped by the filter we have
Take the monitor and let the existing scene filter crop to the focused window and black out what covers it. Menus and pop-ups are separate windows on Windows, so capturing a single window would miss them. BitBlt of the composed screen is used on ordinary screens; Windows Graphics Capture on HDR screens, or where BitBlt fails. Graphics Capture came first in the plan, but on CI it was slower (111-141 ms a picture against 48-59 ms) and sometimes flashed its yellow border although Windows had allowed it to be hidden. The choice is made at run time from what the system reports. A still screen sends no new frame, so freshness is judged by asking, not by a frame arriving.
Before a capture, `GetWindowDisplayAffinity` tells whether the window hides itself: then what is *behind* it could be shown, so the frame is refused with the reason.
*Rejected:* PrintWindow (a hung app blocks it) and Desktop Duplication (fails on some two-GPU laptops and remote sessions).

### 5. Controls: UI Automation on its own thread
One thread owns UI Automation. A request is one cached query of the focused window with short timeouts and an overall deadline; passing it returns a partial list. If an app never answers, the caller moves on and the thread is replaced, within a limit, so Stop and other apps are unaffected. Password fields come from `IsPassword` and are masked. No tree means working from the picture, as on Linux. Actions use patterns the control reports (invoke, value, toggle, select, expand, scroll), then read the control again.

### 6. Input: `SendInput`, then check
- Keys keep evdev codes inside Highdive and become scan codes at the edge. Shortcuts are looked up in the layout of the *target* window.
- Text is sent as Unicode characters. Where the field can be read, the next group goes out when the last has arrived, so speed follows the app. Where it cannot, characters go one at a time with a pause taken from the CI measurement in tasks 4.3. Text that arrives wrong is reported and never typed again blindly.
- Before every input: the same window is in front, it did not move, the user did not touch it since the frame, no user key is held down, and its integrity level is not above ours.
- After: pointer position, focus and the control or picture. No evidence means "not confirmed", which the model sees; it is not a failure.
- Our events carry a random per-process marker in `dwExtraInfo`.

*Rejected:* posting messages to windows (Chromium ignores them) and the clipboard as a typing method (project rule).

### 7. One hook thread for stop, talk key and takeover
A thread that does nothing else holds a low-level keyboard and mouse hook. It passes every event on, and only counts: double Escape, release of the talk key, pointer motion without our marker while a task holds the pointer. Other programs' injected events count as the user, because a remote-control session is one. `RegisterHotKey` reserves the shortcut and reports conflicts.
Windows can remove a slow hook silently, so our own input doubles as a heartbeat: if the hook does not see an event we sent, it is reinstalled, the task pauses and the bar says so.
*Fallback:* Raw Input, if the CI test shows the hook missing events.

### 8. Refuse what Windows would swallow
An administrator window, the permission prompt and the lock screen are recognised from the integrity level and the input desktop, not from names. Highdive stops, says which it is, and continues when the user is back in a normal window. An unreadable level counts as higher.

### 9. Policy
- An app is identified by its program file name and, for packaged apps, its package identity. Terminals gain their Windows names, plus the console window class, which covers any console program.
- Win+R and Win+X are refused like Alt+F2.
- What counts as a program comes from `PATHEXT` and the registered handler, with a fixed base list that can only add.
- Protected paths are compared by file identity after resolving, so short names, `\\?\` prefixes, letter case, links and alternate streams reach the same file. A path that cannot be resolved is refused.

### 10. Platform services
| Need | Choice | Why |
|---|---|---|
| Control channel | Named pipe, current user only, remote clients rejected, first instance claimed | Built into tokio; also gives the single-instance lock |
| Keys | Credential Manager | Windows' equivalent of the Secret Service; room for an API key |
| Child processes | Job object that ends them with Highdive | Nothing is left running after a crash |
| Files | Known-folder calls | Profiles are moved and renamed |
| Volume, media, clipboard, trash | Core Audio, system media session, Win32, Recycle Bin | Structured, no shell |
| Spoken replies | Windows' own voices | Nothing to install; Piper needs a Python setup |

### 11. The bar stays Qt
The same QML. A small native part sets no-activate, topmost, tool-window and capture exclusion. Typing in the bar activates it, then gives focus back to the window that had it. If exclusion fails, the bar is masked like any window on top. Without a GPU, Qt's software renderer and an opaque bar are used.

### 12. CI is our Windows PC
Every code change builds, lints and tests on `windows-2025`. Desktop tests drive three kinds of target: a small test window of our own that records exactly what it receives, programs already on the machine (Notepad, Edge, a console), and a deliberately frozen window. Each prints its timing; budgets are set from those numbers, not guessed.
CI cannot show: Windows 10 or 11 desktops, real GPUs, mixed-DPI monitors, microphones, touchpads, antivirus. Those stay open tasks for a real PC and are listed in COMPATIBILITY.md.

## Risks / Trade-offs

- **No real PC before release** → preview label, exact unknowns published, and `highdive doctor` prints what was detected so a tester can send it without screen content.
- **CI minutes run out, or billing blocks runs again** → path filters, caching, desktop tests in the same job; the last run took about two minutes.
- **Linux breaks during the move** → the move is its own commit and must pass the full Linux suite before any Windows code follows.
- **Typing is slow where text cannot be read** → measured per kind of app; correct text wins over fast text.
- **Antivirus or SmartScreen blocks an unsigned program that sends keys** → said in the download notes; signing is a separate change.
- **A hook reads every key** → it stores only whether a key was Escape or the talk key, never which other key, and never logs.
- **The Start menu can launch programs by typing** → task 2.3 treats it like a terminal, so typing there asks first.

## Migration Plan

No user data changes. Each task group is one pull request that leaves Linux green. Windows code compiles only for Windows, so removing it is deleting the `windows/` folders.
