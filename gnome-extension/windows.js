// Pure logic, no Shell imports, so `gjs -m gnome-extension/test.js` can run it.
export const TRUSTED_NAME = 'io.github.marwanvx.Highdive';
export const PATH = '/io/github/marwanvx/Highdive/Windows';
export const IFACE = 'io.github.marwanvx.Highdive.Windows1';

export const XML = `<node><interface name="${IFACE}">
  <method name="Snapshot">
    <arg type="t" direction="out" name="generation"/>
    <arg type="b" direction="out" name="overview"/>
    <arg type="a(iiii)" direction="out" name="notifications"/>
    <arg type="a(iiiid)" direction="out" name="monitors"/>
    <arg type="a(tu(iiii)(iiii)(iiii)ibyu)" direction="out" name="windows"/>
  </method>
  <method name="Windows">
    <arg type="a(tss)" direction="out" name="windows"/>
  </method>
  <method name="Activate">
    <arg type="t" direction="in" name="id"/>
  </method>
  <method name="Annotate">
    <arg type="s" direction="in" name="shapes"/>
    <arg type="u" direction="in" name="milliseconds"/>
  </method>
  <method name="PointerAt">
    <arg type="i" direction="in" name="x"/>
    <arg type="i" direction="in" name="y"/>
  </method>
  <method name="PointerRelease"/>
  <method name="PointerPosition">
    <arg type="i" direction="out" name="x"/>
    <arg type="i" direction="out" name="y"/>
  </method>
  <method name="CommitText">
    <arg type="s" direction="in" name="text"/>
    <arg type="b" direction="out" name="typed"/>
  </method>
  <signal name="PointerTakeover"/>
  <method name="Point">
    <arg type="i" direction="in" name="x"/>
    <arg type="i" direction="in" name="y"/>
    <arg type="u" direction="in" name="milliseconds"/>
    <arg type="b" direction="in" name="click"/>
  </method>
  <method name="HidePointer">
    <arg type="b" direction="in" name="hidden"/>
  </method>
  <method name="RemovePointer"/>
  <method name="Redraw"/>
  <method name="ClearAnnotations"/>
  <method name="Overlays">
    <arg type="a(iiii)" direction="out" name="rects"/>
  </method>
  <signal name="Changed"><arg type="t" name="generation"/></signal>
  <signal name="EscapePressed"/>
  <property name="Version" type="u" access="read"/>
</interface></node>`;

/**
 * The stage's captured-event handler. It looks at the event type, then at the key, and reports only
 * a fresh press of Escape (no key repeat, nothing the Shell synthesized): no other key, text or
 * timing ever leaves it. It never consumes an event, so the focused app still gets every key.
 * `C` holds the Clutter constants, so the logic runs without the Shell.
 */
export function captured(event, C, report) {
    if (event.type() === C.EventType.KEY_PRESS && event.get_key_symbol() === C.KEY_Escape &&
        !(event.get_flags() & (C.EventFlags.FLAG_REPEATED | C.EventFlags.FLAG_SYNTHETIC)))
        report();
    return C.EVENT_PROPAGATE;
}

/** Whether the pointer is still where the agent left it (within a pixel): only then is it the user's to put back. */
export const atTarget = ([x, y], [tx, ty]) => Math.abs(x - tx) <= 1 && Math.abs(y - ty) <= 1;

/**
 * Motion, a button or the wheel from a physical device. EIS virtual devices have no device node, so
 * the agent's own input never counts. `E` holds the Clutter event types, so this runs without the Shell.
 */
export const physicalPointer = (event, E) => [E.MOTION, E.BUTTON_PRESS, E.SCROLL].includes(event.type()) &&
    !!event.get_source_device()?.get_device_node();

/**
 * The one seat. `stage.context` exists from Shell 47; Shell 45 and 46 reach the same backend through
 * `Clutter.get_default_backend()`. `C` is the Clutter module, so this runs without the Shell.
 */
export const seat = (stage, C) => (stage.context?.get_backend() ?? C.get_default_backend()).get_default_seat();

/** Only the process that owns TRUSTED_NAME right now may call. */
export const isTrusted = (sender, owner) => !!sender && sender === owner;

/** Every window of every workspace the user can switch to (Alt+Tab list), most recently used first: id, class, title. */
export const listing = display => display.get_tab_list(0 /* Meta.TabList.NORMAL */, null)
    .map(w => [w.get_id(), w.get_wm_class() ?? '', w.get_title() ?? '']);

/** The window with this id among the switchable ones, or null. */
export const find = (display, id) => display.get_tab_list(0, null).find(w => w.get_id() === id) ?? null;

const rect = r => [r.x, r.y, r.width, r.height];

/**
 * The rectangle AT-SPI window coordinates are relative to: the frame, less the server-drawn border
 * of an X11 window. Shell 47 added `get_client_content_rect`; Shell 45 and 46 get the same answer
 * from `frame_rect_to_client_rect`, but only where mutter 47 would subtract a border (it would
 * enlarge a client-decorated window by its shadow).
 */
export function clientRect(w) {
    if (w.get_client_content_rect)
        return rect(w.get_client_content_rect());
    const frame = w.get_frame_rect();
    const framed = w.get_client_type() === 1 /* Meta.WindowClientType.X11 */ && !w.is_client_decorated();
    return rect(framed ? w.frame_rect_to_client_rect(frame) : frame);
}

/**
 * Whether the Shell draws something of its own over the windows: the overview, a popup menu (panel
 * menus, the notification list, window menus) or a modal dialog (polkit, keyring). The daemon
 * refuses such a frame.
 */
export function covered(overview, actionMode, ActionMode) {
    return overview || (actionMode & (ActionMode.POPUP | ActionMode.SYSTEM_MODAL)) !== 0;
}

/**
 * Windows are bottom to top, visible ones only (other workspaces and minimized
 * windows are hidden actors). Rectangles are global logical pixels. `client`
 * is the content inside decorations, `buffer` the surface including shadows.
 */
export function snapshot({display, actors, overview, banner, generation}) {
    const focus = display.get_focus_window();
    const metas = actors.filter(a => a.visible && a.meta_window).map(a => a.meta_window);
    const opacity = new Map(actors.map(a => [a.meta_window, a.opacity]));
    const windows = display.sort_windows_by_stacking(metas).map(w => [
        w.get_id(),
        w.get_pid(),
        rect(w.get_frame_rect()),
        clientRect(w),
        rect(w.get_buffer_rect()),
        w.get_monitor(),
        w === focus,
        opacity.get(w),
        w.get_window_type(),
    ]);
    const monitors = [];
    for (let i = 0; i < display.get_n_monitors(); i++)
        monitors.push([...rect(display.get_monitor_geometry(i)), display.get_monitor_scale(i)]);
    return [generation, !!overview, banner ? [rect(banner)] : [], monitors, windows];
}
