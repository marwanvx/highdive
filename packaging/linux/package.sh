#!/usr/bin/env bash
# Builds target/package/highdive_<version>_<system>_<arch>.deb and its SHA-256 file, for the Ubuntu
# version it runs on: Qt ties a program to its exact release. Needs the build packages from the README
# and dpkg-dev.
set -euo pipefail
umask 022
cd "$(dirname "$0")/../.."
id=io.github.marwanvx.highdive
uuid=highdive@marwanvx.github.io
cargo_home=${CARGO_HOME:-$HOME/.cargo}

# No paths of the building machine inside the programs.
export RUSTFLAGS="--remap-path-prefix=$cargo_home=cargo --remap-path-prefix=$PWD=highdive"
export CFLAGS="-ffile-prefix-map=$cargo_home=cargo -ffile-prefix-map=$PWD=highdive" CXXFLAGS="-ffile-prefix-map=$cargo_home=cargo -ffile-prefix-map=$PWD=highdive"
cargo build --locked --release -p highdive-cli -p highdive-ui
release=$(cargo metadata --no-deps --format-version 1 --locked | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/release
version=$("$release/highdive" --version | awk '{print $NF}')
arch=$(dpkg --print-architecture)
system=$(. /etc/os-release && echo "$ID$VERSION_ID")

out=$PWD/target/package
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root=$work/debian/highdive
mkdir -p "$out"

# The two programs find each other by folder; /usr/bin holds only the command.
install -Dsm755 -t "$root/usr/lib/highdive" "$release/highdive" "$release/highdive-ui"
mkdir -p "$root/usr/bin"
ln -s ../lib/highdive/highdive "$root/usr/bin/highdive"
install -Dm644 -t "$root/usr/share/applications" "packaging/linux/$id.desktop"
install -Dm644 -t "$root/usr/share/metainfo" "packaging/linux/$id.metainfo.xml"
install -Dm644 packaging/icons/highdive.svg "$root/usr/share/icons/hicolor/scalable/apps/$id.svg"
for size in 48 64 128 256; do
    install -Dm644 "packaging/icons/$size.png" "$root/usr/share/icons/hicolor/${size}x$size/apps/$id.png"
done
for file in metadata.json extension.js overlay.js windows.js; do
    install -Dm644 -t "$root/usr/share/gnome-shell/extensions/$uuid" "gnome-extension/$file"
done
install -Dm644 -t "$root/usr/share/doc/highdive" LICENSE README.md CHANGELOG.md
printf 'Copyright (c) 2026 highdive contributors The above copyright notice and this permission notice shall be included in all AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER\nLicensed under Apache-2.0. The full text is in LICENSE in this folder.\n' >"$root/usr/share/doc/highdive/copyright"
python3 packaging/linux/rust-licenses.py | gzip -9n >"$root/usr/share/doc/highdive/rust-licenses.gz"

if grep -qaF -e "$PWD" -e "$cargo_home" "$root"/usr/lib/highdive/*; then
    echo "a program holds a path of this machine" >&2
    exit 1
fi

printf 'Source: highdive\n\nPackage: highdive\nArchitecture: any\n' >"$work/debian/control"
libraries=$(cd "$work" && dpkg-shlibdeps -O debian/highdive/usr/lib/highdive/highdive{,-ui} | sed 's/^shlibs:Depends=//')
mkdir "$root/DEBIAN"
cat >"$root/DEBIAN/control" <<EOF
Package: highdive
Version: $version+$system
Architecture: $arch
Maintainer: Highdive contributors <marwanvx@users.noreply.github.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $libraries, xkb-data, qt6-qpa-plugins, qml6-module-qtquick, qml6-module-qtquick-window, qml6-module-qtquick-shapes, qml6-module-qtqml-workerscript, xclip, wl-clipboard
Recommends: tesseract-ocr, tesseract-ocr-eng
Section: utils
Priority: optional
Homepage: https://github.com/marwanvx/highdive
Description: Desktop assistant that works in any app
 Type or say what you want. Highdive looks at the window you are working in and
 uses the mouse, keyboard and files to do it, planned by the AI provider you
 choose. It asks before risky actions and stops when you press Escape twice.
EOF
deb=highdive_${version}_${system}_$arch.deb
dpkg-deb --root-owner-group --build "$root" "$out/$deb"
(cd "$out" && sha256sum "$deb" >"$deb.sha256")
