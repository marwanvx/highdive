#!/bin/sh
# Replaces the extension's files in a private, headless GNOME Shell, as an update does, and checks that the new
# code runs without a login and that a broken file changes nothing. Needs gnome-shell.
set -eu
cd "$(dirname "$0")"
n=$(mktemp -d)
mkdir -p "$n/home" "$n/data/gnome-shell/extensions" "$n/config/glib-2.0/settings"
mkdir -m 700 "$n/run"
extension=$n/data/gnome-shell/extensions/highdive@marwanvx.github.io
cp -r . "$extension"
printf '[org/gnome/shell]\nenabled-extensions=["highdive@marwanvx.github.io"]\nwelcome-dialog-last-shown-version="999"\n' \
    >"$n/config/glib-2.0/settings/keyfile"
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
echo ok
EOF
version=$(sed -n 's/.*"version": \([0-9]*\).*/\1/p' metadata.json)
env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$n/home" XDG_DATA_HOME="$n/data" XDG_CONFIG_HOME="$n/config" \
    XDG_RUNTIME_DIR="$n/run" GSETTINGS_BACKEND=keyfile XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME \
    dbus-run-session -- sh "$n/check.sh" "$n" "$extension" "$version"
