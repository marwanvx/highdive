# Capture and input

How Highdive sees the screen and acts on it. What leaves the machine is in [privacy](../PRIVACY.md), which desktops work is in [compatibility](../COMPATIBILITY.md), and how to test this code is in [development](../DEVELOPMENT.md).

## Backends

[`desktop_session.rs`](../../crates/core/src/desktop_session.rs) picks the backend from the session variables and the desktop name, never from `WAYLAND_DISPLAY` alone. Desktops without a backend are refused with the missing piece named.

| | GNOME Wayland | X11 |
|---|---|---|
| Frames | ScreenCast portal over PipeWire | MIT-SHM read of the root window |
| Input | RemoteDesktop portal (EIS) | XTEST |
| Window geometry | Highdive Shell extension | the X server |
| Grant | saved portal token | none needed |

The accessibility, extension and frame limits on this page are base values that slow machines stretch up to 4x.

## Windows

[`desktop/src/windows/`](../../crates/desktop/src/windows/) holds the parts; [`agent/src/windows/desktop.rs`](../../crates/agent/src/windows/desktop.rs) joins them into the desktop a task runs on. It waits, saying why on the bar, while an administrator window, a permission prompt or the lock screen is in front. For an administrator window the bar of an administrator's account offers to [restart Highdive elevated](../../crates/core/src/windows/shell.rs): the new `Start Highdive.exe` waits for the old daemon to go. An elevated Highdive opens apps through Explorer, which runs with normal rights ([open.rs](../../crates/agent/src/windows/open.rs)). Every call hangs off `Win32::connect`, which declares per-monitor-v2 DPI awareness and refuses a process already declared otherwise, so all numbers are physical pixels of the virtual screen. A window is identified by program file name, class and package family name, looking behind the frame host of a packaged app.

`Screen` takes a monitor and cuts it to the focused window with the shared filter. [`stack`](../../crates/desktop/src/capture/stack.rs) decides from the windows above it what is blacked out, and gives no picture when the window hides from capture, is see-through as a whole or is wholly covered. With the desktop or a taskbar focused the picture is the whole monitor, with only Highdive's windows masked, and a click may land on any window in it.

- Many programs draw their own transparency pixel by pixel, which Windows does not report. For such a focused window, Windows Graphics Capture takes the window's own drawing, with nothing behind it, and that replaces what the screen shows of it, pop-ups excepted. Where this cannot be done without the yellow border (Windows 10), the window is refused as see-through.
- Highdive's own windows are not excluded from capture, so that recordings and shared screens show them. They are blacked out of every frame instead, click-through drawings included; a window cut to a region (the bar) only in that region.
- Overlays of other programs are common, so their windows count only where they take the pointer: one that lets clicks through never does, and a layered or shaped one is asked point by point (`Win32::over`). Input goes by the same rule.
- A disabled window cannot be asked. Layered and above all others, it is an overlay that takes no click, so it does not cover. Otherwise (an app behind its own dialog) it counts whole. A refusal for a covered window names the program.
- Pictures come from BitBlt after `DwmFlush`, which is faster than Windows Graphics Capture. It may miss protected video and overlay planes of the hardware.
- Windows Graphics Capture takes monitors in HDR or advanced colour (untested) and stands in where BitBlt fails, both only where it can drop its yellow border. It needs one session per picture, because a still screen sends no second frame.
- Neither captures the pointer. Desktop Duplication is not used: it fails on some two-GPU laptops and remote sessions. Input is never posted as window messages, which Chromium ignores.
- Not covered: a monitor other than the one showing most of the window; rounded corners (what is behind shows in them, because DWM reports what a program asked for, not what it draws); what a click-through overlay draws (it is in the picture); and notifications, which are untested.

**Input** ([injector.rs](../../crates/desktop/src/windows/injector.rs)) goes through `SendInput`. It is refused, with the reason:

- at a window with a higher integrity level (an unreadable one counts as higher), on a protected screen or in a locked session;
- when the window of the last frame is no longer in front or has moved, or another program's window covers the point;
- when a key or button is held, or the user has used the keyboard or mouse since the frame.

Shortcuts are looked up in the keyboard layout of the target window; a character that needs Shift, AltGr or a dead key there is typed as text. Text is sent as Unicode characters: in groups where the field can be read back, each waiting for the last, otherwise one at a time with a pause ([typing.rs](../../crates/desktop/src/typing.rs)). Typing stops when the user presses something or another window comes to the front, and what nothing shows to have arrived is reported as not confirmed and never retyped. A field that rewrites a few characters, as autocorrect does, is typed on and reported as not confirmed; a larger loss stops the typing. A second small process releases held keys and buttons if Highdive is killed ([guard.rs](../../crates/desktop/src/windows/guard.rs)).

**Key watch** ([keywatch.rs](../../crates/desktop/src/windows/keywatch.rs)): one thread with low-level keyboard and mouse hooks reports double Escape, the talk key and the user taking the mouse. Highdive's own input carries a random mark; anything else, including other programs' input, counts as the user. Windows removes a slow hook silently, so before each input a harmless movement and key release must come back through both. While a window with higher rights has the keyboard the hooks of an ordinary program see nothing: double Escape does not work then, no input is sent, and Stop remains.

Controls come from UI Automation ([`windows/elements.rs`](../../crates/desktop/src/windows/elements.rs)) on a thread of its own: one cached read of the focused window and its program's pop-ups, cut where the time limit ran out. A call that never returns leaves that thread behind and starts another, at most four. Actions use the patterns a control reports and are read back. A password field is never listed or read, only masked, and a search for them that fails or takes more than half a second does not hold the picture back. Nothing is done for a caller that stopped waiting, and a click or change counts as sent from the moment it is made. `InputEvent::Text` on a listed element is unsupported: UI Automation replaces a whole value and cannot insert at the caret.

Traps:

- `SetForegroundWindow` returns, and the window counts as foreground, before its thread has raised it. `focus` waits until nothing ordinary covers it and then for one composition; input sent earlier lands on the window behind.
- UI Automation's click on a native button sends it and waits: a dialog it opens holds the program inside that call and cannot be read until closed. Buttons of Windows' own class are clicked with a posted `BM_CLICK`, only while their window is in front: Windows may drop it otherwise, so the pointer clicks then.
- A Win32 track bar reports its position in percent and takes a number in the same unit; a WinForms drop-down list reports no expand pattern and is chosen by setting its value.
- Chromium builds a page's tree only once asked. The first list waits for it within its limit; a browser just started can take longer.
- Of wheel events sent in the same instant Windows loses some: a scroll is one event per axis with all its notches.
- A mouse movement by nothing never reaches a low-level hook, and the mouse hook reports only the low 32 bits of `dwExtraInfo`.
- Windows keeps an injected key or button down when the process that pressed it is killed.
- While the Start menu or search is open, `SetForegroundWindow` is refused; Escape closes them.
- `PrintWindow` of a window that draws its own transparency sends its program messages: it waits for a hung one, and can leave the window blank.
- Without the access for borderless capture, `IsBorderRequired` reads back as false but the border is still drawn.

## Portal session

`highdive setup screen` asks for pointer, keyboard and monitor access, kept until revoked (RemoteDesktop version 2 or later). The portal gives it back only to the app id it was given to, so every process declares `io.github.marwanvx.highdive` first. The token is stored in `$XDG_STATE_HOME/highdive/remote-desktop.token` and rotated on every restore. A missing or partial grant stops the request without a second prompt. A fresh setup that fails leaves the old token in place. The cursor is hidden in captured frames. A dropped session is closed, so the sharing indicator does not stay on.

## PipeWire frames

The stream worker keeps only the newest frame, and copies none from one second after a capture until the next: the stream outlives the task.
- A frame is usable for 100 ms after its producer timestamp. A still desktop sends no new frame, so each GNOME capture asks the extension (version 8) to repaint once while it waits. With an older one the capture waits for something on screen to change and fails at its time limit.
- Shared memory is offered first; DMA-BUF only as single-plane linear. A failed negotiation or import retries with shared memory alone.
- A failed stream restarts after 500 ms. No frame for 2 s counts as a failed start. An all-black frame is valid (a locked screen).

## Frames for models

A model never gets a raw frame. On GNOME Wayland, [`filter.rs`](../../crates/desktop/src/linux/capture/filter.rs) reads the window geometry, takes a frame presented after that, filters it and reads the geometry again; a change discards the frame. Password fields are scanned only for the first reading, so the second compares geometry, focus, overlays and banners. Cropping and masking are in the shared [`capture/filter.rs`](../../crates/desktop/src/capture/filter.rs). One capture has 4.1 s and up to three attempts; Stop cancels it, and capture never resends input.

The frame is cropped to the focused window, and these are blacked out:

- windows above it, except the focused application's own menus and drop-downs (same process);
- notification banners and Highdive's drawings;
- password fields that accessibility (AT-SPI) reports.

With the desktop or a panel focused, or no window at all, the frame is the whole monitor, with Highdive's windows and banners masked; with no window focused it can be clicked but nothing can be typed. Otherwise there is no full-screen fallback. The frame is refused when more than one window has the focus, its monitor does not have exactly one granted stream, the window is translucent (after a short wait, because GNOME fades windows in and out), the overview, a Shell popup menu or a modal dialog is open, or the buffer shape contradicts the monitor. Per-pixel alpha is not reported, so a translucent terminal can show what is behind it.

The scan has 500 ms. One that takes longer or fails (a lost bus, a full result page, a field with no usable bounds) keeps the masks it found and never withholds the frame: the next result says it did not finish. An application with no accessibility tree or an unmatched window leaves fields unmasked.

**X11** ([`agent/src/linux/x11.rs`](../../crates/agent/src/linux/x11.rs); focus, masking and refusal rules in [`filter/x11.rs`](../../crates/desktop/src/linux/capture/filter/x11.rs)) copies the visible pixels of the focused window onto a black canvas the size of the monitors it touches, and masks windows above it (again keeping its own menus) and Highdive's windows. It has **no password or notification masks** and no element numbers. A focused desktop or panel gives the whole screen, with only Highdive's windows masked.

The window that holds the focus counts with the window around it: GTK 3 keeps it on one pixel beside the window people see, and then the whole window is the picture. X11 refuses a frame without real focus, with shaped or unmapped ancestors, with a 32-bit window while a compositor runs (the server could blend in what is behind), or when Highdive's windows cannot be listed. A change in what covers the window is retried twice.

A position means the middle of a pixel, in every picture: pixel 0 of a picture shrunk to a third is the middle one of three on the screen ([`coords.rs`](../../crates/desktop/src/coords.rs)). What is under a point is asked for the pixel the pointer goes to, the nearest one.

Pointer input is refused on a masked point, when the window or its size differs from the last frame shown, and, on X11, when the window moved. Highdive's own pointer, drawn after the frame, does not block the click.

`highdive doctor` reports the running daemon's capture counts, stage times and refusal reasons.

## Element map

[`elements/atspi.rs`](../../crates/desktop/src/linux/elements/atspi.rs) lists the visible controls of one window: role, name and rectangle. Password fields are never listed. Names are untrusted text, cut to 100 characters.

- At most 150 controls, within 250 ms. A cut-off list is marked partial.
- Chrome, Electron and other toolkits with AT-SPI `Collection` are asked for 60 matches: Chrome walks its whole tree when it has fewer matches than requested. GTK4 and Qt are walked breadth-first, at most 2000 nodes.
- Positions are asked in window coordinates, because GTK4 reports 0,0 for screen coordinates and Wayland clients cannot know theirs. The window system supplies the origin. The accessible window must belong to the same process and match its size within 3 px; a tie or mismatch gives no map, and the model aims by screenshot.

Browsers, Electron and other toolkits share nothing until `org.a11y.Status` `IsEnabled` is true. A new install sets it once, at its first start; after that only `highdive setup controls` and the switch in Settings change it. `ScreenReaderEnabled` stays untouched, because GNOME starts a screen reader with it. Chromium lists only its window even then, until a client asks for an object's attributes, as screen readers do; its pages follow some 20 ms later. So the window about to be read is asked for them each time, and one that was still empty is read again until its list stops growing. Other windows are left alone, because a page's list costs the browser work. Seen with Chrome 159; an app built on an older Chromium may still need `--force-renderer-accessibility`.

A control's own name comes first. One without gets, as in a screen reader, the label the app links to it (GTK 4 keeps those of menu items out of its tree, with only a text); for a row, the words inside it; for a field, the label just before it in its row or right above it; then the first line of its tooltip; then the words inside. A label's final colon is no part of the name. Windows follows the same order with `LabeledBy` and `HelpText`.

The model sees ids 1..n with role and name. Before an id is used, the map is read again and the element found by role and name, plus the same accessibility object or an identical entry; after a rebuild, only a unique non-empty name counts. So ids survive scrolling and small layout changes. An element that is gone or ambiguous, or a changed window, is refused as stale.

On GNOME Wayland, frames also carry numbered boxes for the ids, drawn under the privacy masks. `highdive debug elements [--list]` prints what the map finds and writes nothing.

## GNOME Shell extension

[`gnome-extension/`](../../gnome-extension/) serves `io.github.marwanvx.Highdive.Windows1` on `org.gnome.Shell`. Installation is in the [README](../../README.md).

| Member | Use |
|---|---|
| `Snapshot`, `Changed` | geometry, focus, monitors, banners; no titles |
| `Windows`, `Activate` | list and focus windows. Titles stay on the machine; application names can reach the model |
| `Annotate`, `ClearAnnotations`, `Overlays` | drawings and where they are |
| `Point`, `HidePointer`, `RemovePointer` | Highdive's own pointer; needs version 11 |
| `Redraw` | one repaint, so that a still screen sends a frame |
| `PointerAt`, `PointerRelease`, `PointerPosition`, `PointerTakeover` | stopping a step when the user takes the mouse |
| `EscapePressed` | double-Escape stop. The stage sees no key that goes to a Wayland app, so Escape is a shortcut that the Shell's filter turns down: it is reported, and the app still gets it. Extensions below version 12 report it only while the Shell itself has the keyboard |
| `Version` | the daemon needs 4 or later; takeover needs 7, `Redraw` 8 |

It answers only the owner of the bus name `io.github.marwanvx.Highdive`, which the daemon claims without replacement, and sends signals only there. Any software running as the same user could claim that name, so this is not a wall against it. GNOME keeps an extension's code until the next login, so `extension.js` only loads the real code, `shell.js`, and loads it again under a new address when an update replaces the files. Broken code changes nothing: what ran keeps running. Only a change to `extension.js` itself, or a first installation, needs a login. [`test-update.sh`](../../gnome-extension/test-update.sh) checks this.

When adding an actor, pass only chrome options that every supported Shell knows: an unknown one throws after the actor is added and leaves it on screen.

## Drawings

The agent can draw up to four circles, arrows, highlights or labels (80 characters) for at most 60 s. They never take clicks and are kept out of model frames. Recordings and shared screens show them, as they show the bar; sharing a single window shows neither.

They draw themselves in half a second, or appear at once when the desktop asks for less motion.

## Highdive's pointer

An orange arrow shows where the agent acts: accessibility actions and real clicks, drags and scrolls. It is a drawing, not a cursor, and clicks go through it. It glides to the next spot in 180 ms, or as long as `pointer_speed` says, and then the real pointer travels with it. It rings on a click, and leaves when the task ends, stops, pauses or waits for the user. The model cannot draw it: it is not a shape, but a separate [`Cue`](../../crates/core/src/overlay.rs) that the executor gates as display.

The system draws the user's pointer above everything, so after a click it would sit on the arrow. While the arrow is up, a movement of ours hides the user's pointer, and their next movement, click or scroll shows it again, as does the end of the arrow or of Highdive, however it ends:

- **GNOME:** the extension, by which device acted last. A pointer hidden there is over no window, so no click would arrive: the extension holds the Shell's `inhibit_unfocus` as long. Before GNOME 49 the Shell shows it by itself now and then, and the next movement hides it again; this has not been run.
- **X11:** [`cursor.rs`](../../crates/desktop/src/linux/cursor.rs) with XFixes on a connection of its own; the server shows the pointer when that closes.
- **Windows:** `MagShowSystemCursor`, called by the `release-guard` process, which shows it when Highdive ends or is killed. Without that process it is never hidden.

The arrow is hidden while a picture is grabbed for the model (50 ms and the grab), because a mask would black out the control just used. The frames that only detect change mask the area of its last move instead. A toggle changes exactly there, so when nothing else has moved 150 ms after an input, the pointer is hidden once and what lies under it is compared with the model's last view. That needs a view with no earlier input since; otherwise such a change waits the full time. Samples that decide whether a batch goes on are taken with the pointer hidden.

The bar's overlay ([Overlay.qml](../../crates/ui/Overlay.qml)) draws it on X11 and Windows, the extension on GNOME Wayland. An extension older than version 11 is not asked, and tasks run without it. On X11 without a compositor no pointer is shown, because its window would be a black box.

- **GNOME:** the extension draws them. They also disappear when a watched window moves, resizes, minimizes or closes, or the daemon goes away. If the daemon cannot learn where they are, the frame fails.
- **X11 and Windows:** the bar process draws them in its own window ([`Overlay.qml`](../../crates/ui/Overlay.qml)); on Windows a frame blacks out all of that window, the box around every shape. It needs a compositor, or the area shows black. Positions come in the screen's own pixels, which Qt scales from each monitor's corner.

## Pointer and keys

There is one real pointer, so you see Highdive move it. Actions done through accessibility do not touch it. It stays where the last step left it, also after the task, because a pointer that jumps back and forth hides what is happening. For a live model a task ends, and the orange arrow leaves, when it listens again or its session ends.

- **GNOME Wayland:** this needs extension 7. Physical mouse input stops the task from the moment a click, scroll or drag is at its target until that step is over, not on the way there or between steps.
- **Windows and X11:** nothing starts while you hold a mouse button (after 5 s it fails). The pointer moves to the target, waits 15 ms (100 ms before a scroll, which Chrome may otherwise count twice), goes back there if your hand moved it, sends the input and stays at least 30 ms. On Windows, moving the mouse during a drag stops the task. X11 has no takeover.

Every step of an animated move passes the executor, and a drag takes at least 200 ms because applications need intermediate motion to see it. It stays on every point of its path for more than a frame of a 60 Hz screen: applications read the pointer once a frame, so a corner left sooner is lost.

On Linux, text is typed as key events resolved against the active keyboard layout. For text with a character the layout lacks, GNOME puts the whole text into the focused field through the extension, as its on-screen keyboard does. It does not switch the layout: the Shell delivers keys late, so an app would read some of them in the wrong one. Sensitive text, an app that takes no text this way and X11 text outside every layout end in an error: nothing is approximated or pasted. Live input-method composition is not detected. A successful send only means the events were delivered to the desktop; the next frame shows the effect.

**Double Escape** is watched without grabbing the key, so the application still gets both presses. X11 reads XInput2 raw events and ignores XTEST ones. GNOME reports fresh physical presses through the extension. Because Escape sent by the agent may not be marked as synthetic there, each one excuses one report within 300 ms; your own press in that window is mistaken for the agent's.
