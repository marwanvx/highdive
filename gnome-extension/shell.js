// Trust model: the Shell hands window geometry to exactly one peer, the process
// that currently owns io.github.marwanvx.Highdive on the session bus (the Highdive daemon).
// Anyone else gets AccessDenied, and Changed is sent only to that owner, never broadcast.
// Residual risk: another process of the same user that claims the name first.
// PointerTakeover is the one thing seen of the mouse: input from a physical one while the agent is using
// the one seat pointer (between PointerAt and PointerRelease), sent to that same owner only. Under
// Highdive's own pointer the user's is hidden from the agent's first movement to the user's next one, and it stays
// where the agent left it.
// EscapePressed is the one thing seen of the keyboard: a fresh Escape press, sent to that same owner only.
// The focused app still gets the key. No other key is read or reported.
// CommitText puts the agent's text into the focused text field, as the on-screen keyboard does.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Cairo from 'gi://cairo';
import Shell from 'gi://Shell';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// With this file's own query, so an update replaces these too (see extension.js).
const query = import.meta.url.match(/\?.*/)?.[0] ?? '';
const {bounds, clip, lifetime, paint, paintPointer, parse, place, DRAW_MS, GLIDE_MS, MAX_MS, POINTER_BOX, RING_MS} = await import(`./overlay.js${query}`);
const {IFACE, PATH, TRUSTED_NAME, XML, covered, find, freshEscape, isTrusted, listing, outward, snapshot, usersPointer} = await import(`./windows.js${query}`);

const DEBOUNCE_MS = 30;
// An app reads one committed text at a time: a second one sent too soon replaces the first.
const COMMIT_MS = 30;

export default class HighdiveWindows {
    enable() {
        this._generation = 1;
        this._windows = new Set();
        this._timer = 0;
        this._commits = new Map();
        this._dbus = Gio.DBusExportedObject.wrapJSObject(XML, this);
        this._dbus.export(Gio.DBus.session, PATH);

        const changed = () => this._changed();
        const on = (obj, ...signals) => obj.connectObject(...signals.flatMap(s => [s, changed]), this);
        on(global.display, 'restacked', 'notify::focus-window', 'workareas-changed', 'in-fullscreen-changed');
        on(global.backend.get_monitor_manager(), 'monitors-changed');
        on(global.workspace_manager, 'active-workspace-changed');
        on(Main.overview, 'showing', 'hiding', 'hidden');
        global.display.connectObject('window-created', (_d, w) => {
            this._watch(w);
            this._changed();
        }, this);
        for (const a of global.get_window_actors())
            this._watch(a.meta_window);
        this._drawing = null;
        this._pointer = null;
        this._own = null;
        this._seatHidden = false;
        // Whether the user's mouse was the last to act; unknown at first.
        this._users = null;
        this._daemon = Gio.bus_watch_name_on_connection(Gio.DBus.session, TRUSTED_NAME,
            Gio.BusNameWatcherFlags.NONE, null, () => {
                this._clear();
                this._removeOwnPointer();
                this._release();
            });
        // The stage sees no movement over an app's window, but the Shell says which device acted when it is another
        // one than before. It says so a moment later than the pointer moves.
        global.backend.connectObject('last-device-changed', (_backend, device) => {
            const users = usersPointer(device, Clutter.InputDeviceType);
            if (users === null)
                return;
            this._users = users;
            // Never restore over the user's new position.
            this._hideSeat(!users && !!this._own);
            if (users && this._pointer) {
                this._release();
                this._emit('PointerTakeover', null);
            }
        }, this);
        this._tracker = global.backend.get_cursor_tracker?.() ?? Meta.CursorTracker.get_for_display(global.display);
        this._tracker.connectObject('position-invalidated', () => {
            if (this._own && this._users === false)
                this._hideSeat(true);
        }, this);
        this._watchEscape();
    }

    // The stage sees no key that goes to a Wayland app (seen on GNOME 50). A shortcut is looked up for every
    // key, and one that the filter turns down goes on to the app as if there were no shortcut.
    _watchEscape() {
        this._escape = global.display.grab_accelerator('Escape', Meta.KeyBindingFlags.NONE);
        if (this._escape === Meta.KeyBindingAction.NONE) {
            console.error('Highdive cannot see Escape: something else holds it');
            return;
        }
        const name = Meta.external_binding_name_for_action(this._escape);
        // The Shell's own filter runs first and would end the search.
        Main.wm.allowKeybinding(name, Shell.ActionMode.ALL);
        global.window_manager.connectObject('filter-keybinding', (_wm, binding) => {
            if (binding.get_name() !== name)
                return false;
            if (freshEscape(Clutter.get_current_event(), Clutter))
                this._emit('EscapePressed', null);
            return true;
        }, this);
    }

    disable() {
        this._clear();
        this._removeOwnPointer();
        this._release();
        if (this._escape !== Meta.KeyBindingAction.NONE)
            global.display.ungrab_accelerator(this._escape);
        Gio.bus_unwatch_name(this._daemon);
        for (const obj of [global.display, global.window_manager, global.backend.get_monitor_manager(), global.workspace_manager,
            Main.overview, global.backend, this._tracker, ...this._windows])
            obj.disconnectObject(this);
        if (this._timer)
            GLib.source_remove(this._timer);
        for (const [source, answer] of this._commits) {
            GLib.source_remove(source);
            answer();
        }
        this._dbus.unexport();
        this._windows = null;
        this._dbus = null;
        this._commits = null;
        this._timer = 0;
    }

    _watch(w) {
        if (!w || this._windows.has(w))
            return;
        // A drawing points at pixels of the screen: when a window moves it would point at nothing.
        const moved = () => {
            this._clear();
            this._changed();
        };
        w.connectObject('position-changed', moved, 'size-changed', moved, 'notify::minimized', moved, 'workspace-changed', moved,
            'unmanaged', () => {
                // The Shell's tracker would otherwise keep the closed window alive.
                w.disconnectObject(this);
                this._windows.delete(w);
                moved();
            }, this);
        this._windows.add(w);
    }

    _changed() {
        this._generation++;
        if (this._timer)
            return;
        this._timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, DEBOUNCE_MS, () => {
            this._timer = 0;
            this._emit('Changed', GLib.Variant.new_tuple([GLib.Variant.new_uint64(this._generation)]));
            return GLib.SOURCE_REMOVE;
        });
    }

    // To the owner of the Highdive name only, never broadcast.
    _emit(signal, parameters) {
        this._owner().then(owner => owner && Gio.DBus.session.emit_signal(owner, PATH, IFACE, signal, parameters)).catch(() => {});
    }

    _owner() {
        return new Promise(resolve => Gio.DBus.session.call(
            'org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'GetNameOwner',
            GLib.Variant.new_tuple([GLib.Variant.new_string(TRUSTED_NAME)]), null, Gio.DBusCallFlags.NONE, 1000, null,
            (c, res) => {
                try {
                    resolve(c.call_finish(res).deepUnpack()[0]);
                } catch {
                    resolve(null);
                }
            }));
    }

    SnapshotAsync(_params, invocation) {
        this._trusted(invocation, () => {
            const banner = Main.messageTray._banner && Main.messageTray._bannerBin;
            const [x, y, width, height] = banner?.visible ? (e => [e.get_x(), e.get_y(), e.get_width(), e.get_height()])(banner.get_transformed_extents()) : [0, 0, 0, 0];
            const result = snapshot({
                display: global.display,
                actors: global.get_window_actors(),
                overview: covered(Main.overview.visible, Main.actionMode, Shell.ActionMode),
                banner: width > 0 ? outward({x, y, width, height}) : null,
                generation: this._generation,
            });
            invocation.return_value(new GLib.Variant('(tba(iiii)a(iiiid)a(tu(iiii)(iiii)(iiii)ibyu))', result));
        });
    }

    WindowsAsync(_params, invocation) {
        this._trusted(invocation, () => invocation.return_value(new GLib.Variant('(a(tss))', [listing(global.display)])));
    }

    ActivateAsync([id], invocation) {
        this._trusted(invocation, () => {
            const w = find(global.display, id);
            if (!w) {
                invocation.return_dbus_error('org.freedesktop.DBus.Error.Failed', 'no such window');
                return;
            }
            Main.activateWindow(w);
            invocation.return_value(null);
        });
    }

    AnnotateAsync([json, milliseconds], invocation) {
        this._trusted(invocation, () => {
            let shapes;
            try {
                shapes = parse(json);
            } catch (e) {
                invocation.return_dbus_error('org.freedesktop.DBus.Error.InvalidArgs', String(e));
                return;
            }
            this._clear();
            // Text width needs a font; any cairo context has one.
            const probe = new Cairo.Context(new Cairo.ImageSurface(Cairo.Format.A8, 1, 1));
            probe.selectFontFace('Sans', 0, 1);
            probe.setFontSize(22);
            const whole = bounds(shapes, text => probe.textExtents(text).width).map(Math.floor);
            probe.$dispose();
            const rect = clip(whole, [global.stage.width, global.stage.height]);
            if (!rect) {
                invocation.return_dbus_error('org.freedesktop.DBus.Error.InvalidArgs', 'outside the screen');
                return;
            }
            const [x, y, width, height] = rect;
            // Not reactive, so every click goes through to the window below.
            const actor = new St.DrawingArea({reactive: false, x, y, width, height});
            const start = St.Settings.get().enable_animations ? GLib.get_monotonic_time() : 0;
            const grown = () => Math.min(1, (GLib.get_monotonic_time() - start) / (DRAW_MS * 1000));
            actor.connect('repaint', () => {
                const cr = actor.get_context();
                paint(cr, shapes, [x, y], grown());
                cr.$dispose();
            });
            place(Main.layoutManager, actor);
            // It draws itself once, then the screen is still again.
            const drawing = start ? GLib.timeout_add(GLib.PRIORITY_DEFAULT, 16, () => {
                actor.queue_repaint();
                return grown() < 1 ? GLib.SOURCE_CONTINUE : (this._drawing.drawing = 0, GLib.SOURCE_REMOVE);
            }) : 0;
            this._drawing = {actor, rect, drawing, timer: GLib.timeout_add(GLib.PRIORITY_DEFAULT, lifetime(milliseconds), () => {
                this._drawing.timer = 0;
                this._clear();
                return GLib.SOURCE_REMOVE;
            })};
            invocation.return_value(null);
        });
    }

    // The agent is about to move the one seat pointer: until the release, the user's own hand on it is a takeover.
    PointerAtAsync(_params, invocation) {
        this._trusted(invocation, () => {
            const p = this._pointer ??= {timer: 0};
            if (p.timer)
                GLib.source_remove(p.timer);
            p.timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, MAX_MS, () => {
                p.timer = 0;
                this._release();
                return GLib.SOURCE_REMOVE;
            });
            invocation.return_value(null);
        });
    }

    PointerReleaseAsync(_params, invocation) {
        this._trusted(invocation, () => {
            this._release();
            invocation.return_value(null);
        });
    }

    // False when no text field that takes text this way has the focus: nothing is typed then.
    CommitTextAsync([text], invocation) {
        this._trusted(invocation, () => {
            const field = !!Main.inputMethod.currentFocus;
            if (field)
                Main.inputMethod.commit(text);
            const answer = () => invocation.return_value(new GLib.Variant('(b)', [field]));
            const source = GLib.timeout_add(GLib.PRIORITY_DEFAULT, field ? COMMIT_MS : 0, () => {
                this._commits.delete(source);
                answer();
                return GLib.SOURCE_REMOVE;
            });
            this._commits.set(source, answer);
        });
    }

    PointerPositionAsync(_params, invocation) {
        this._trusted(invocation, () =>
            invocation.return_value(new GLib.Variant('(ii)', global.get_pointer().slice(0, 2))));
    }

    // Mutter's screencast sends a frame only when the stage paints, so a still screen needs one asked for.
    RedrawAsync(_params, invocation) {
        this._trusted(invocation, () => {
            global.stage.queue_redraw();
            invocation.return_value(null);
        });
    }

    ClearAnnotationsAsync(_params, invocation) {
        this._trusted(invocation, () => {
            this._clear();
            invocation.return_value(null);
        });
    }

    // The compositor draws the seat pointer above everything, so it would cover Highdive's own.
    _hideSeat(on) {
        const changed = on !== this._seatHidden;
        const backend = global.stage.context?.get_backend?.() ?? Clutter.get_default_backend();
        // A hidden pointer is over no window: without this no click, ours or the user's, would arrive.
        if (changed && on)
            backend.get_default_seat().inhibit_unfocus();
        const tracker = this._tracker;
        if (!tracker.inhibit_cursor_visibility) {
            // Before GNOME 49 the Shell shows it again by itself when another device moves it, so it is told each time.
            if (on || changed)
                tracker.set_pointer_visible(!on);
        } else if (changed) {
            // Counted, so each call needs its opposite.
            if (on)
                tracker.inhibit_cursor_visibility();
            else
                tracker.uninhibit_cursor_visibility();
        }
        if (changed && !on)
            backend.get_default_seat().uninhibit_unfocus();
        this._seatHidden = on;
    }

    // Highdive's own pointer: a drawing, never the seat pointer.
    PointAsync([x, y, ms, click], invocation) {
        this._trusted(invocation, () => {
            this._point(x, y, ms, click);
            invocation.return_value(null);
        });
    }

    HidePointerAsync([on], invocation) {
        this._trusted(invocation, () => {
            const p = this._own;
            if (p)
                p.actor.visible = !on;
            invocation.return_value(null);
        });
    }

    RemovePointerAsync(_params, invocation) {
        this._trusted(invocation, () => {
            this._removeOwnPointer();
            invocation.return_value(null);
        });
    }

    OverlaysAsync(_params, invocation) {
        this._trusted(invocation, () => {
            const rects = this._drawing ? [this._drawing.rect] : [];
            // Where it is going, not where it is: the frame check refuses rectangles that move under it.
            const p = this._own;
            const own = p?.actor.visible && clip([p.goal[0] + POINTER_BOX[0], p.goal[1] + POINTER_BOX[1], POINTER_BOX[2], POINTER_BOX[3]],
                [global.stage.width, global.stage.height]);
            if (own)
                rects.push(own);
            invocation.return_value(new GLib.Variant('(a(iiii))', [rects]));
        });
    }

    _point(x, y, ms, click) {
        const animate = St.Settings.get().enable_animations;
        const [left, top, width, height] = POINTER_BOX;
        let p = this._own;
        const first = !p;
        if (first) {
            const actor = new St.DrawingArea({reactive: false, x: x + left, y: y + top, width, height});
            const own = {actor, goal: [x, y], arrives: 0, ring: 1, ringing: 0, timer: 0};
            actor.connect('repaint', () => {
                const cr = actor.get_context();
                paintPointer(cr, [-left, -top], own.ring);
                cr.$dispose();
            });
            place(Main.layoutManager, actor);
            p = this._own = own;
        }
        p.actor.visible = true;
        if (first || p.goal[0] !== x || p.goal[1] !== y) {
            this._stopRing();
            p.goal = [x, y];
            const duration = first || !animate ? 0 : ms;
            p.arrives = GLib.get_monotonic_time() + duration * 1000;
            p.actor.remove_all_transitions();
            if (duration)
                p.actor.ease({x: x + left, y: y + top, duration,
                    mode: duration > GLIDE_MS ? Clutter.AnimationMode.EASE_IN_OUT_SINE : Clutter.AnimationMode.EASE_OUT_CUBIC});
            else
                p.actor.set_position(x + left, y + top);
        }
        if (click && animate) {
            this._stopRing();
            // The ring grows on arrival.
            const start = Math.max(GLib.get_monotonic_time(), p.arrives);
            p.ringing = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 16, () => {
                const u = Math.min(1, Math.max(0, (GLib.get_monotonic_time() - start) / (RING_MS * 1000)));
                p.ring = u > 0 ? 1 - (1 - u) ** 2 : 1;
                p.actor.queue_repaint();
                if (u < 1)
                    return GLib.SOURCE_CONTINUE;
                p.ringing = 0;
                return GLib.SOURCE_REMOVE;
            });
        }
        // A daemon that hangs says nothing more.
        if (p.timer)
            GLib.source_remove(p.timer);
        p.timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, MAX_MS, () => {
            p.timer = 0;
            this._removeOwnPointer();
            return GLib.SOURCE_REMOVE;
        });
    }

    _stopRing() {
        const p = this._own;
        if (p.ringing)
            GLib.source_remove(p.ringing);
        p.ringing = 0;
        p.ring = 1;
        p.actor.queue_repaint();
    }

    _removeOwnPointer() {
        this._hideSeat(false);
        const p = this._own;
        if (!p)
            return;
        this._stopRing();
        this._own = null;
        if (p.timer)
            GLib.source_remove(p.timer);
        Main.layoutManager.removeChrome(p.actor);
        p.actor.destroy();
    }

    _clear() {
        const d = this._drawing;
        if (!d)
            return;
        this._drawing = null;
        for (const source of [d.timer, d.drawing])
            if (source)
                GLib.source_remove(source);
        Main.layoutManager.removeChrome(d.actor);
        d.actor.destroy();
    }

    _release() {
        const p = this._pointer;
        if (!p)
            return;
        this._pointer = null;
        if (p.timer)
            GLib.source_remove(p.timer);
    }

    _trusted(invocation, run) {
        const sender = invocation.get_sender();
        this._owner().then(owner => {
            if (!isTrusted(sender, owner)) {
                invocation.return_dbus_error('org.freedesktop.DBus.Error.AccessDenied', `only the owner of ${TRUSTED_NAME} may call`);
                return;
            }
            // Turned off while the owner was looked up: nothing would clean up after the call.
            if (!this._dbus) {
                invocation.return_dbus_error('org.freedesktop.DBus.Error.Failed', 'the extension is off');
                return;
            }
            run();
        }).catch(e => invocation.return_dbus_error('org.freedesktop.DBus.Error.Failed', String(e)));
    }

    get Version() {
        return 13;
    }
}
