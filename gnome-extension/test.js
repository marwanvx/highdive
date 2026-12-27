// Run: gjs -m gnome-extension/test.js
import {MAX_LABEL, MAX_MS, POINTER_BOX, STROKE, at, bounds, clip, lifetime, paint, paintPointer, parse, place} from './overlay.js';
import {XML, atTarget, captured, clientRect, covered, find, isTrusted, listing, physicalPointer, seat, snapshot} from './windows.js';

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
const modes = {NONE: 0, NORMAL: 1, OVERVIEW: 2, SYSTEM_MODAL: 32, POPUP: 128};
eq(['NONE', 'NORMAL', 'SYSTEM_MODAL', 'POPUP'].map(m => covered(false, modes[m], modes)), [false, false, true, true],
    'a Shell popup or modal dialog covers the windows');
eq(covered(true, modes.OVERVIEW, modes), true, 'the overview covers the windows');
eq(notifications, [[1, 2, 3, 4]], 'banner');
eq(monitors, [[0, 0, 1920, 1080, 1], [1920, 0, 1280, 800, 2]], 'monitors');
eq(windows.map(w => w[0]), [3, 1, 2], 'bottom to top, hidden window dropped');
eq(windows.map(w => w[6]), [false, false, true], 'focus');
eq(windows[1], [1, 101, [10, 20, 300, 200], [11, 50, 298, 169], [-10, 0, 340, 240], 0, false, 255, 0], 'rects');

// Shell 45 and 46 have no get_client_content_rect: the same rectangle as mutter 47 gives.
const old = (frame, {x11 = false, decorated = false} = {}) => ({
    get_frame_rect: () => frame, get_client_type: () => (x11 ? 1 : 0), is_client_decorated: () => decorated,
    frame_rect_to_client_rect: f => r(f.x + 1, f.y + 30, f.width - 2, f.height - 31),
});
eq(clientRect(old(r(10, 20, 300, 200))), [10, 20, 300, 200], 'wayland window: the frame');
eq(clientRect(old(r(10, 20, 300, 200), {x11: true})), [11, 50, 298, 169], 'X11 window with a server frame');
eq(clientRect(old(r(10, 20, 300, 200), {x11: true, decorated: true})), [10, 20, 300, 200], 'X11 client-decorated window: its shadow never counts');
eq(clientRect(win(1, r(10, 20, 300, 200))), [11, 50, 298, 169], 'Shell 47 and later answer for themselves');
// One seat on every Shell.
const backend = {get_default_seat: () => 'seat'};
eq(seat({context: {get_backend: () => backend}}, {}), 'seat', 'Shell 47 and later');
eq(seat({}, {get_default_backend: () => backend}), 'seat', 'Shell 45 and 46');

// Switching: Alt+Tab order across workspaces, and an id the Shell did not list is not found.
const named = (id, cls, title) => ({get_id: () => id, get_wm_class: () => cls, get_title: () => title});
const [n1, n2, n3] = [named(7, 'firefox', 'Inbox'), named(8, null, null), named(9, 'org.gnome.Nautilus', 'Downloads')];
const tabs = {get_tab_list: (type, workspace) => (type === 0 && workspace === null ? [n2, n1, n3] : [])};
eq(listing(tabs), [[8, '', ''], [7, 'firefox', 'Inbox'], [9, 'org.gnome.Nautilus', 'Downloads']], 'listing');
eq(find(tabs, 7), n1, 'listed window');
eq(find(tabs, 1234), null, 'unlisted window');

// Only the current owner of the Highdive name is trusted.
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
// Annotations: only well-formed drawings pass, and drawing is what the Rust side asked for.
const shapes = [
    {kind: 'circle', x: 100, y: 50, w: 80, h: 40},
    {kind: 'arrow', x: 20, y: 20, tx: 100, ty: 50},
    {kind: 'highlight', x: 300, y: 300, w: 60, h: 20},
    {kind: 'text', x: 120, y: 200, text: 'Click here'},
];
eq(parse(JSON.stringify(shapes)), shapes, 'a drawing parses');
const refused = [
    '[]', '{}', 'null', '[1]', '[{"kind":"line","x":1,"y":2}]',
    JSON.stringify(Array(5).fill(shapes[0])),
    JSON.stringify([{...shapes[0], w: 0}]),
    JSON.stringify([{...shapes[0], x: 1.5}]),
    JSON.stringify([{...shapes[0], x: 1e9}]),
    JSON.stringify([{kind: 'text', x: 0, y: 0, text: ''}]),
    JSON.stringify([{kind: 'text', x: 0, y: 0, text: 'a\nb'}]),
    JSON.stringify([{kind: 'text', x: 0, y: 0, text: 'x'.repeat(MAX_LABEL + 1)}]),
];
for (const bad of refused) {
    let threw = false;
    try { parse(bad); } catch { threw = true; }
    eq(threw, true, `refused ${bad.slice(0, 40)}`);
}
eq([lifetime(8000), lifetime(0), lifetime(-5), lifetime(NaN), lifetime(1e9)], [8000, 1, 1, 1, MAX_MS], 'lifetime');

// An actor never exceeds the stage: a ring a hundred thousand pixels wide is cut to the screen.
const stage = [1920, 1080];
eq(clip([10, 20, 30, 40], stage), [10, 20, 30, 40], 'inside stays');
eq(clip([-500, 20, 100000, 40], stage), [0, 20, 1920, 40], 'cut to the stage');
eq(clip([1900, 1000, 500, 500], stage), [1900, 1000, 20, 80], 'cut at the far edge');
for (const outside of [[1920, 0, 10, 10], [-20, 0, 20, 10], [0, 1080, 5, 5], [5000, 5000, 1, 1]])
    eq(clip(outside, stage), null, `outside ${outside}`);

// The Shell 50 chrome takes only these options and adds the actor before it checks them.
const chrome = () => {
    const stage = [];
    return {
        stage,
        addChrome(actor, params = {}) {
            stage.push(actor);
            for (const key of Object.keys(params))
                if (!['trackFullscreen', 'affectsStruts'].includes(key))
                    throw new Error(`Unrecognized parameter "${key}"`);
        },
    };
};
const marker = () => ({destroyed: false, destroy() { this.destroyed = true; }});
{
    const layout = chrome(), actor = marker();
    place(layout, actor);
    eq([layout.stage.length, actor.destroyed], [1, false], 'a drawing is placed once and kept');
    // A Shell that refuses leaves no actor behind: the one it was given is destroyed and the error is raised.
    const refusing = {addChrome: (a, p) => { throw new Error('refused'); }};
    const lost = marker();
    let threw = false;
    try { place(refusing, lost); } catch { threw = true; }
    eq([threw, lost.destroyed], [true, true], 'a refused drawing is destroyed');
}

const recorder = () => {
    const calls = [];
    const cr = new Proxy({}, {get: (_t, name) => name === 'textExtents' ? t => ({width: t.length * 10}) : (...args) => calls.push([name, ...args])});
    return {cr, calls};
};
eq(bounds([shapes[0]], () => 0), [74, 27, 132, 86], 'a circle grows past its stroke');
eq(bounds([shapes[2]], () => 0), [295, 298, 70, 24], 'a highlight is a little larger than its rectangle');
// Whatever the hand does, the ink with its glow stays inside what is reported (and masked).
for (const s of [shapes[0], shapes[1], {kind: 'circle', x: 0, y: 0, w: 1800, h: 900}, {kind: 'arrow', x: 900, y: 10, tx: 5, ty: 700}]) {
    const [x, y, w, h] = bounds([s], () => 0);
    let inside = true;
    for (let i = 0; i <= 64; i++) {
        const [px, py] = at(s, i / 64);
        inside &&= px - 6 >= x && py - 6 >= y && px + 6 <= x + w && py + 6 <= y + h;
    }
    eq(inside, true, `the ink of ${JSON.stringify(s)} is inside its bounds`);
}
eq(at(shapes[1], 1), [100, 50], 'an arrow ends exactly at its tip');
eq(bounds([shapes[3]], t => t.length * 10), [120, 200, 120, 42], 'a label is as wide as its text');
const [bx, by, bw, bh] = bounds(shapes, t => t.length * 10);
eq([bx, by, bx + bw, by + bh], [-9, -9, 365, 322], 'the union of all shapes');

const {cr, calls} = recorder();
paint(cr, shapes, [bx, by]);
const got = n => calls.filter(c => c[0] === n);
eq(got('arc').length, 4, 'the round corners of the label');
eq(got('rectangle').map(c => c.slice(1)), [[304, 307, 70, 24]], 'highlight, relative to the drawing origin');
eq(got('showText')[0][1], 'Click here', 'label text');
eq(got('lineTo').length, 4 * 64 + 2, 'glow and stroke of a loop and an arrow, and two head strokes');
eq(got('setSourceRGBA').some(c => c.slice(1).join() === [...STROKE, 1].join()), true, 'stroke colour');
const half = recorder();
paint(half.cr, shapes, [bx, by], 0.5);
eq(half.calls.filter(c => c[0] === 'lineTo').length, 2 * 64, 'half drawn is half the strokes, and no arrow head yet');
eq(half.calls.find(c => c[0] === 'rectangle').slice(1), [304, 307, 35, 24], 'half a highlight');

// Our pointer: the tip exactly at the spot, and all its ink (with the widest stroke) inside what is masked.
for (const [ring, arcs] of [[1, 0], [0.999, 1]]) {
    const own = recorder();
    paintPointer(own.cr, [100, 200], ring);
    const points = own.calls.filter(c => c[0] === 'moveTo' || c[0] === 'lineTo');
    eq(points[0].slice(1), [100, 202], 'the shadow lies under the tip');
    eq(points.some(c => c[1] === 100 && c[2] === 200), true, 'the tip is at the spot');
    eq(own.calls.filter(c => c[0] === 'arc').length, arcs, 'a ring only while it grows');
    const [left, top, width, height] = POINTER_BOX;
    const reach = [...points.map(c => [c[1] - 100, c[2] - 200, 4.5]),
        ...own.calls.filter(c => c[0] === 'arc').flatMap(c => [[-c[3], -c[3], 2.25], [c[3], c[3], 2.25]])];
    eq(reach.every(([x, y, m]) => x - m >= left && y - m >= top && x + m <= left + width && y + m <= top + height), true, 'ink inside the box');
}

// The drawing never asks for input: the interface has no input or event method, only draw, clear and where.
eq(/<method name="Annotate">/.test(XML) && /<method name="Overlays">/.test(XML) && /<method name="ClearAnnotations"\/>/.test(XML), true, 'drawing methods');
// The model cannot draw our pointer: it is no shape, it has calls of its own. The user's pointer is never
// hidden, and no call takes input.
let drewPointer = true;
try { parse('[{"kind":"pointer","x":100,"y":50}]'); } catch { drewPointer = false; }
eq(drewPointer, false, 'no pointer shape');
eq(['Point', 'HidePointer', 'RemovePointer'].every(name => XML.includes(`<method name="${name}"`)), true, 'pointer methods');
eq(/<method name="Redraw"\/>/.test(XML), true, 'redraw method');
eq(/<method name="PointerAt">/.test(XML) && /<method name="PointerRelease"\/>/.test(XML), true, 'pointer use methods');
eq(/<signal name="PointerTakeover"\/>/.test(XML), true, 'takeover signal');
eq(/<method name="CommitText">/.test(XML), true, 'text method');
eq(/inhibit/.test(XML), false, 'nothing hides the native pointer');

// Takeover is physical input only: EIS devices have no device node. Restoring is only for a pointer left where it was put.
const E = {MOTION: 1, BUTTON_PRESS: 2, SCROLL: 3, KEY_PRESS: 4};
const ev = (type, node) => ({type: () => type, get_source_device: () => (node === undefined ? null : {get_device_node: () => node})});
eq(physicalPointer(ev(E.MOTION, '/dev/input/event3'), E), true, 'a real mouse is a takeover');
eq(physicalPointer(ev(E.BUTTON_PRESS, '/dev/input/event3'), E), true, 'a real button too');
eq(physicalPointer(ev(E.SCROLL, '/dev/input/event3'), E), true, 'and the wheel');
eq(physicalPointer(ev(E.MOTION, null), E), false, 'the agent\'s virtual device is not');
eq(physicalPointer(ev(E.MOTION), E), false, 'no source device is not');
eq(physicalPointer(ev(E.KEY_PRESS, '/dev/input/event0'), E), false, 'keys are not the pointer');
eq([atTarget([100, 50], [100, 50]), atTarget([101, 49], [100, 50]), atTarget([103, 50], [100, 50])], [true, true, false], 'put back only when still where the agent left it');
print('ok');
