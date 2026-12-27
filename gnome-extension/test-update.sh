#!/bin/sh
# Replaces the extension's files in a private, headless GNOME Shell, as an update does, and checks that the new
# code runs without a login, that a broken file changes nothing and that turning it off leaves nothing behind.
# Needs gnome-shell and gjs.
set -eu
cd "$(dirname "$0")"
n=$(mktemp -d)
mkdir -p "$n/home" "$n/data/gnome-shell/extensions" "$n/config/glib-2.0/settings"
mkdir -m 700 "$n/run"
extension=$n/data/gnome-shell/extensions/highdive@marwanvx.github.io
cp -r . "$extension"
printf '[org/gnome/shell]\nenabled-extensions=["highdive@marwanvx.github.io"]\nwelcome-dialog-last-shown-version="999"\n' \
    >"$n/config/glib-2.0/settings/keyfile"
# A caller that owns Highdive's name, as the daemon does.
cat >"$n/off.js" <<'EOF'
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

const bus = Gio.DBus.session;
const loop = new GLib.MainLoop(null, false);
const call = (name, path, iface, method, args) => new Promise((resolve, reject) =>
    bus.call(name, path, iface, method, args, null, Gio.DBusCallFlags.NONE, 10000, null, (c, res) => {
        try {
            resolve(c.call_finish(res).deepUnpack());
        } catch (e) {
            reject(e);
        }
    }));
const windows = (method, args) => call('org.gnome.Shell', '/io/github/marwanvx/Highdive/Windows',
    'io.github.marwanvx.Highdive.Windows1', method, args);
const extensions = method => call('org.gnome.Shell', '/org/gnome/Shell', 'org.gnome.Shell.Extensions', method,
    new GLib.Variant('(s)', ['highdive@marwanvx.github.io']));
const wait = ms => new Promise(resolve => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => (resolve(), GLib.SOURCE_REMOVE)));

async function run() {
    const commit = windows('CommitText', new GLib.Variant('(s)', ['x']));
    await wait(500);
    const off = GLib.get_monotonic_time();
    await extensions('DisableExtension');
    await commit;
    if (GLib.get_monotonic_time() - off > 2000000)
        throw new Error('the waiting commit was answered by its timer, not when the extension was turned off');
    await extensions('EnableExtension');
    await wait(500);
    // Sent together, so the Shell turns off before it has learned who called.
    const late = windows('PointerAt', new GLib.Variant('(ii)', [10, 10]));
    const gone = extensions('DisableExtension');
    const answer = await late.then(() => 'ran', e => e.message);
    await gone;
    if (!answer.includes('the extension is off'))
        throw new Error(`a call ran in an extension that is off: ${answer}`);
}

let failure = null;
Gio.bus_own_name_on_connection(bus, 'io.github.marwanvx.Highdive', Gio.BusNameOwnerFlags.NONE,
    () => run().catch(e => (failure = e)).finally(() => loop.quit()), null);
loop.run();
if (failure)
    throw failure;
EOF
cat >"$n/check.sh" <<'EOF'
gnome-shell --headless --wayland --virtual-monitor 1280x800 --wayland-display=nested >"$1/shell.log" 2>&1 &
shell=$!
trap 'kill $shell' EXIT
expect() {
    for _ in $(seq 40); do
        now=$(gdbus call --session --dest org.gnome.Shell --object-path /io/github/marwanvx/Highdive/Windows \
            --method org.freedesktop.DBus.Properties.Get io.github.marwanvx.Highdive.Windows1 Version 2>&1 || true)
        case $now in *"uint32 $1>"*) return ;; esac
        sleep 0.5
    done
    echo "expected version $1, got: $now" >&2
    exit 1
}
replace() {
    sed "$2" "$extension/$1" >"$extension/new"
    mv "$extension/new" "$extension/$1"
}
extension=$2
expect "$3"
# Through an imported file, which has to be read anew too.
replace windows.js 's/^export const PATH/export const TEST = 1001;\n&/'
replace shell.js "s/return $3;/return TEST;/; s/const {IFACE/const {TEST, IFACE/"
expect 1001
replace shell.js 's/^export default/broken here/'
sleep 3
expect 1001
replace shell.js 's/^broken here/export default/; s/return TEST;/return 1002;/'
expect 1002
# Turned off with calls under way. A text field and a slow app are faked, so the commit is still waiting.
replace shell.js 's/!!Main.inputMethod.currentFocus/true/; s/^const COMMIT_MS = 30;/const COMMIT_MS = 5000;/; s/return 1002;/return 1003;/'
expect 1003
gjs -m "$1/off.js" || exit 1
echo ok
EOF
version=$(sed -n 's/.*"version": \([0-9]*\).*/\1/p' metadata.json)
env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$n/home" XDG_DATA_HOME="$n/data" XDG_CONFIG_HOME="$n/config" \
    XDG_RUNTIME_DIR="$n/run" GSETTINGS_BACKEND=keyfile XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME \
    dbus-run-session -- sh "$n/check.sh" "$n" "$extension" "$version"
