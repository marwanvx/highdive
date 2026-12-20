# GNOME Save handoff

On Ubuntu 26.04.1 LTS, GNOME Shell 50.1 Wayland, a cold GNOME Text Editor opened a Save chooser in **Files (Nautilus)**. These observations apply to this session and the installed version 4 Highdive extension.

| Surface | Observed behavior |
| --- | --- |
| Desktop entries | Highdive resolved the installed Text Editor entry. Normal startup sometimes exceeded the launch deadline or failed to produce a usable window during session restoration. A disposable copy of the entry running the same binary with `--standalone` and fresh editor state started blank reliably. |
| Shell bridge | A client without the Highdive bus name was denied. The authorized snapshot reported the editor and a different focused modal ID. The switcher omitted that modal. Activating the editor returned focus to the modal. |
| Desktop portals | The saved combined grant restored. Protected PipeWire frames of both windows and keyboard input over EIS worked. Nautilus exported a single delegated request with the same object path as the desktop portal. Its sender resolved to the editor PID. |
| AT-SPI | The blank document, both lines and focused filename and location values were readable. A separate tree walk found the Save button and Downloads breadcrumb. The general Highdive element map returned zero chooser controls in a probe. Focused values can be unscoped. |

At `10059a3` the executor required the original editor ID after Ctrl+S. It rejected the new frame before sharing it. Refocusing that editor also failed exact-ID verification. The chooser was neither an ordinary switchable editor window nor evidence of a revoked screen grant.

## How to repeat the check

Use an authorized live GNOME session with the existing grant and real token store. Set `HIGHDIVE_LIVE_PORTAL=1` for live tests. Keep the editor closed initially and isolate only the disposable editor's state. Use a fresh filename, check that no directory entry exists (including symlinks), and refuse any replacement prompt.

1. Drive the Highdive executor with one tool per step. Use `open_app` for Text Editor and get a protected screenshot. Verify the blank field before typing.
2. Send two separate `type_text` calls, ending the first with a newline. Check the document value after each edit.
3. Press Ctrl+S and request a new screenshot. The new ID must be the unique focused Files modal linked to the confirmed window through a new portal request. Multiple candidates, missing identities and unsupported backends give no authority to follow a new window.
4. Use Ctrl+A and type the disposable filename. Check the value. Use Ctrl+L and type the absolute Downloads directory ending in a slash. Check the location and press Enter. Take another screenshot. Verify the destination and filename again before Alt+S.
5. Require a fresh frame of the original editor. Derive the reply from line two of the current document. Independently compare both saved lines with the intended text and the second with the successful `done` summary. Dismissal alone cannot prove persistence.

A local scripted driver ran these steps through the real tools with the disposable launcher. The driver supplied approvals for the specified input steps and independently checked accessibility and disk state. The saved lines were “Highdive disposable note” and “Sunrise on the pier.” The latter matched the reply exactly. No provider, microphone or chat UI participated. No unrelated desktop pixels or titles were recorded.

The automated Rust regressions cover request ambiguity, wrong ownership, focus loss, fresh frames, directory read-back and refusal to send a second confirmation when Save stays open. An actual overwrite was never attempted. Live provider planning, other chooser implementations, pointer control and other application combinations remain unverified. The portal object layout is a GNOME implementation detail. Unknown layouts fail closed.
