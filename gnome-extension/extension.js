// GNOME keeps the code of an extension until the next login. This file only loads the real one, shell.js, and
// loads it again when an update replaces it. Keep this file small: a change here does need a login.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

// An update replaces several files: wait until it is done with them.
const SETTLED_MS = 1000;
const CODE = ['shell.js', 'overlay.js', 'windows.js'];

export default class Highdive extends Extension {
    enable() {
        this._enabled = true;
        this._timer = 0;
        this._monitor = this.dir.monitor_directory(Gio.FileMonitorFlags.WATCH_MOVES, null);
        this._monitor.connect('changed', () => {
            if (this._timer)
                GLib.source_remove(this._timer);
            this._timer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, SETTLED_MS, () => {
                this._timer = 0;
                this._load();
                return GLib.SOURCE_REMOVE;
            });
        });
        this._load();
    }

    disable() {
        this._enabled = false;
        this._monitor.cancel();
        if (this._timer)
            GLib.source_remove(this._timer);
        this._running?.disable();
        this._monitor = this._running = this._loaded = null;
        this._timer = 0;
    }

    async _load() {
        try {
            const version = CODE.map(name => this.dir.get_child(name)
                .query_info('etag::value', Gio.FileQueryInfoFlags.NONE, null).get_etag()).join('-').replaceAll(':', '.');
            if (version === this._loaded)
                return;
            // GJS keeps modules by their whole address, so another query is another module; the code that ran before stays in memory, unused.
            const {default: Windows} = await import(`${this.dir.get_child(CODE[0]).get_uri()}?v=${version}`);
            if (!this._enabled || version === this._loaded)
                return;
            this._running?.disable();
            this._running = null;
            const next = new Windows();
            next.enable();
            this._running = next;
            this._loaded = version;
        } catch (error) {
            // A half-written or removed file: what runs keeps running.
            console.error('Highdive could not load its extension', error);
        }
    }
}
