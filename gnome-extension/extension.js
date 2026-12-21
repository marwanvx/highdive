// Trust model: the Shell hands window geometry to exactly one peer, the process
// that currently owns io.github.marwanvx.Highdive on the session bus (the Highdive daemon).
// Anyone else gets AccessDenied, and Changed is sent only to that owner, never broadcast.
// Residual risk: another process of the same user that claims the name first.
// EscapePressed is the one thing seen of the keyboard: a fresh Escape press, observed on the stage
// without consuming it and sent to that same owner only. No other key is read or reported.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import Cairo from 'gi://cairo';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {bounds, clip, lifetime, paint, parse, place} from './overlay.js';
import {IFACE, PATH, TRUSTED_NAME, XML, captured, find, isTrusted, listing, snapshot} from './windows.js';

const DEBOUNCE_MS = 30;

export default class HighdiveWindows extends Extension {
    enable() {
        this._pointer = Cairo.ImageSurface.createFromPNG(this.dir.get_child('pointer.png').get_path());
        this._generation = 1;
        this._ids = [];
        this._windows = new Map();
        this._timer = 0;
        this._dbus = Gio.DBusExportedObject.wrapJSObject(XML, this);
        this._dbus.export(Gio.DBus.session, PATH);

        const connect = (obj, signal) => this._ids.push([obj, obj.connect(signal, () => this._changed())]);
        const display = global.display;
        for (const s of ['restacked', 'notify::focus-window', 'workareas-changed', 'in-fullscreen-changed'])
            connect(display, s);
        connect(global.backend.get_monitor_manager(), 'monitors-changed');
        connect(global.workspace_manager, 'active-workspace-changed');
        for (const s of ['showing', 'hiding', 'hidden'])
            connect(Main.overview, s);
        this._ids.push([display, display.connect('window-created', (_d, w) => {
            this._watch(w);
            this._changed();
        })]);
        for (const a of global.get_window_actors())
            this._watch(a.meta_window);
        this._drawing = null;
        this._daemon = Gio.bus_watch_name_on_connection(Gio.DBus.session, TRUSTED_NAME,
            Gio.BusNameWatcherFlags.NONE, null, () => this._clear());
        this._escape = global.stage.connect('captured-event', (_stage, event) => {
            // Physical devices have a device node. EIS virtual devices do not.
            // Never consume the event or restore over the user's new position.
            const E = Clutter.EventType;
            if (this._drawing?.cursor && [E.MOTION, E.BUTTON_PRESS, E.SCROLL].includes(event.type()) &&
                event.get_source_device()?.get_device_node()) {
                this._clear(false);
                this._emit('PointerTakeover', null);
            }
            return captured(event, Clutter, () => this._emit('EscapePressed', null));
        });
    }

    disable() {
        this._clear();
        Gio.bus_unwatch_name(this._daemon);
        this._pointer = null;
        global.stage.disconnect(this._escape);
        for (const [obj, id] of this._ids)
            obj.disconnect(id);
        for (const [w, ids] of this._windows)
            ids.forEach(id => w.disconnect(id));
        if (this._timer)
            GLib.source_remove(this._timer);
        this._dbus.unexport();
        this._ids = this._windows = this._dbus = null;
        this._timer = 0;
    }

    _watch(w) {
        if (!w || this._windows.has(w))
            return;
        // A drawing points at pixels of the screen: when a window moves it would point at nothing.
        const moved = () => {
            if (!this._drawing?.cursor)
                this._clear();
            this._changed();
        };
        const ids = ['position-changed', 'size-changed', 'notify::minimized', 'workspace-changed'].map(s => w.connect(s, moved));
        ids.push(w.connect('unmanaged', () => {
            this._windows.delete(w);
            moved();
        }));
        this._windows.set(w, ids);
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
        const sender = invocation.get_sender();
        this._owner().then(owner => {
            if (!isTrusted(sender, owner)) {
                invocation.return_dbus_error('org.freedesktop.DBus.Error.AccessDenied', `only the owner of ${TRUSTED_NAME} may call`);
                return;
            }
            const banner = Main.messageTray._banner && Main.messageTray._bannerBin;
            const [x, y, width, height] = banner?.visible ? (e => [e.get_x(), e.get_y(), e.get_width(), e.get_height()])(banner.get_transformed_extents()) : [0, 0, 0, 0];
            const result = snapshot({
                display: global.display,
                actors: global.get_window_actors(),
                overview: Main.overview.visible,
                banner: width > 0 ? {x: Math.floor(x), y: Math.floor(y), width: Math.ceil(width), height: Math.ceil(height)} : null,
                generation: this._generation,
            });
            invocation.return_value(new GLib.Variant('(tba(iiii)a(iiiid)a(tu(iiii)(iiii)(iiii)ibyu))', result));
        }).catch(e => invocation.return_dbus_error('org.freedesktop.DBus.Error.Failed', String(e)));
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
            if (shapes.length === 1 && shapes[0].kind === 'pointer') {
                this._moveCursor(shapes[0], milliseconds);
                invocation.return_value(null);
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
            actor.connect('repaint', () => {
                const cr = actor.get_context();
                paint(cr, shapes, [x, y], this._pointer);
                cr.$dispose();
            });
            place(Main.layoutManager, actor);
            this._drawing = {actor, rect, timer: GLib.timeout_add(GLib.PRIORITY_DEFAULT, lifetime(milliseconds), () => {
                this._drawing.timer = 0;
                this._clear();
                return GLib.SOURCE_REMOVE;
            })};
            invocation.return_value(null);
        });
    }

    // Stage coordinates are logical pixels. Keep one non-reactive actor across
    // motion samples and balance the compositor's visibility lock exactly once.
    _moveCursor(point, milliseconds) {
        const rect = bounds([point]);
        if (!clip(rect, [global.stage.width, global.stage.height]))
            throw new Error('outside the screen');
        if (!this._drawing?.cursor) {
            this._clear();
            const actor = new St.DrawingArea({reactive: false, width: rect[2], height: rect[3]});
            const cursor = global.backend.get_cursor_tracker();
            const d = {actor, cursor, original: global.get_pointer().slice(0, 2)};
            actor.connect('repaint', () => {
                const cr = actor.get_context();
                paint(cr, [d.point], d.rect, this._pointer);
                cr.$dispose();
            });
            place(Main.layoutManager, actor);
            cursor.inhibit_cursor_visibility();
            this._drawing = d;
        }
        const d = this._drawing;
        d.point = point;
        d.rect = rect;
        d.actor.set_position(rect[0], rect[1]);
        d.actor.queue_repaint();
        if (d.press)
            GLib.source_remove(d.press);
        d.press = point.pressed ? GLib.timeout_add(GLib.PRIORITY_DEFAULT, 140, () => {
            d.press = 0;
            point.pressed = false;
            d.actor.queue_repaint();
            return GLib.SOURCE_REMOVE;
        }) : 0;
        if (d.timer)
            GLib.source_remove(d.timer);
        d.timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, lifetime(milliseconds), () => {
            d.timer = 0;
            this._clear();
            return GLib.SOURCE_REMOVE;
        });
    }

    PointerPositionAsync(_params, invocation) {
        this._trusted(invocation, () =>
            invocation.return_value(new GLib.Variant('(ii)', global.get_pointer().slice(0, 2))));
    }

    ClearAnnotationsAsync(_params, invocation) {
        this._trusted(invocation, () => {
            this._clear();
            invocation.return_value(null);
        });
    }

    OverlaysAsync(_params, invocation) {
        this._trusted(invocation, () => invocation.return_value(new GLib.Variant('(a(iiii))', [this._drawing ? [this._drawing.rect] : []])));
    }

    _clear(restore = true) {
        const d = this._drawing;
        if (!d)
            return;
        this._drawing = null;
        if (d.cursor) {
            const [x, y] = global.get_pointer();
            const atTarget = Math.abs(x - d.point.x) <= 1 && Math.abs(y - d.point.y) <= 1;
            try {
                if (restore && atTarget)
                    global.stage.context.get_backend().get_default_seat().warp_pointer(...d.original);
            } catch (error) {
                console.error('Highdive could not restore the pointer', error);
            } finally {
                d.cursor.uninhibit_cursor_visibility();
            }
        }
        if (d.press)
            GLib.source_remove(d.press);
        if (d.timer)
            GLib.source_remove(d.timer);
        Main.layoutManager.removeChrome(d.actor);
        d.actor.destroy();
    }

    _trusted(invocation, run) {
        const sender = invocation.get_sender();
        this._owner().then(owner => {
            if (!isTrusted(sender, owner)) {
                invocation.return_dbus_error('org.freedesktop.DBus.Error.AccessDenied', `only the owner of ${TRUSTED_NAME} may call`);
                return;
            }
            run();
        }).catch(e => invocation.return_dbus_error('org.freedesktop.DBus.Error.Failed', String(e)));
    }

    get Version() {
        return 6;
    }
}
