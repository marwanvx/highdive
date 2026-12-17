// Run: gjs -m gnome-extension/test.js
import {XML, captured, find, isTrusted, listing, snapshot} from './windows.js';

const eq = (a, b, what) => {
    if (JSON.stringify(a) !== JSON.stringify(b))
        throw new Error(`${what}: ${JSON.stringify(a)} != ${JSON.stringify(b)}`);
};
const r = (x, y, width, height) => ({x, y, width, height});
const win = (id, frame, extra = {}) => ({
    get_id: () => id, get_pid: () => 100 + id, get_monitor: () => 0, get_window_type: () => 0,
    get_frame_rect: () => frame, get_client_content_rect: () => r(frame.x + 1, frame.y + 30, frame.width - 2, frame.height - 31),
    get_buffer_rect: () => r(frame.x - 20, frame.y - 20, frame.width + 40, frame.height + 40), ...extra,
});
const actor = (meta_window, visible = true) => ({meta_window, visible, opacity: 255});

const [a, b, c, hidden] = [win(1, r(10, 20, 300, 200)), win(2, r(50, 60, 100, 100)), win(3, r(-5, 0, 40, 40)), win(4, r(0, 0, 9, 9))];
const display = {
    get_focus_window: () => b,
    // Stacking differs from actor order on purpose.
    sort_windows_by_stacking: ws => [...ws].sort((x, y) => [c, a, b].indexOf(x) - [c, a, b].indexOf(y)),
    get_n_monitors: () => 2,
    get_monitor_geometry: i => (i ? r(1920, 0, 1280, 800) : r(0, 0, 1920, 1080)),
    get_monitor_scale: i => (i ? 2 : 1),
};
const [gen, overview, notifications, monitors, windows] = snapshot({
    display, actors: [actor(a), actor(b), actor(c), actor(hidden, false)], overview: false, banner: r(1, 2, 3, 4), generation: 9,
});
eq(gen, 9, 'generation');
eq(overview, false, 'overview');
eq(notifications, [[1, 2, 3, 4]], 'banner');
eq(monitors, [[0, 0, 1920, 1080, 1], [1920, 0, 1280, 800, 2]], 'monitors');
eq(windows.map(w => w[0]), [3, 1, 2], 'bottom to top, hidden window dropped');
eq(windows.map(w => w[6]), [false, false, true], 'focus');
eq(windows[1], [1, 101, [10, 20, 300, 200], [11, 50, 298, 169], [-10, 0, 340, 240], 0, false, 255, 0], 'rects');

// Switching: Alt+Tab order across workspaces, and an id the Shell did not list is not found.
const named = (id, cls, title) => ({get_id: () => id, get_wm_class: () => cls, get_title: () => title});
const [n1, n2, n3] = [named(7, 'firefox', 'Inbox'), named(8, null, null), named(9, 'org.gnome.Nautilus', 'Downloads')];
const tabs = {get_tab_list: (type, workspace) => (type === 0 && workspace === null ? [n2, n1, n3] : [])};
eq(listing(tabs), [[8, '', ''], [7, 'firefox', 'Inbox'], [9, 'org.gnome.Nautilus', 'Downloads']], 'listing');
eq(find(tabs, 7), n1, 'listed window');
eq(find(tabs, 1234), null, 'unlisted window');

// Failure proof: only the current owner of the Highdive name is trusted.
eq(isTrusted(':1.5', ':1.5'), true, 'owner');
eq(isTrusted(':1.6', ':1.5'), false, 'other peer');
eq(isTrusted(':1.5', null), false, 'nobody owns the name');
eq(isTrusted(null, null), false, 'no sender');
eq(isTrusted('', ''), false, 'empty sender');
// Escape: only a fresh press is reported, nothing else is read, and no event is ever consumed.
const C = {
    EventType: {KEY_PRESS: 1, KEY_RELEASE: 2, MOTION: 3},
    EventFlags: {FLAG_REPEATED: 4, FLAG_SYNTHETIC: 1},
    KEY_Escape: 0xff1b, EVENT_PROPAGATE: false, EVENT_STOP: true,
};
const touched = [];
const key = (type, symbol, flags = 0) => ({
    type: () => type,
    get_key_symbol: () => { touched.push(symbol); return symbol; },
    get_flags: () => flags,
});
const run = event => {
    let reported = 0;
    const out = captured(event, C, () => reported++);
    eq(out, C.EVENT_PROPAGATE, 'the app still gets the event');
    return reported;
};
eq(run(key(1, 0xff1b)), 1, 'Escape press');
eq(run(key(1, 0xff1b, 4)), 0, 'held Escape repeats');
eq(run(key(1, 0xff1b, 1)), 0, 'synthesized Escape');
eq(run(key(2, 0xff1b)), 0, 'Escape release');
for (const symbol of [0x61, 0x20, 0xff0d, 0xffe3, 0xff1c])
    eq(run(key(1, symbol)), 0, `key ${symbol} is not reported`);
const pointer = {type: () => 3, get_key_symbol: () => { throw new Error('read a pointer event'); }};
eq(run(pointer), 0, 'pointer events are not looked into');
eq(touched.length, 8, 'the key of a key press only');

// The interface declares the signal with no arguments, so nothing but "Escape was pressed" travels.
eq(/<signal name="EscapePressed"\/>/.test(XML), true, 'EscapePressed has no arguments');
print('ok');
