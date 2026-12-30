#!/usr/bin/env bash
# Builds target/package/highdive_<version>_<arch>.deb and its SHA-256 file. The package carries its own Qt and
# ICU, whose versions differ between systems, and runs on the Ubuntu it is built on and later ones: build a
# release on the oldest supported one. Needs the build packages from docs/DEVELOPMENT.md, dpkg-dev, patchelf,
# qt6-qpa-plugins and the QML modules copied below.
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

out=$PWD/target/package
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root=$work/debian/highdive
mkdir -p "$out"

# The two programs find each other by folder; /usr/bin holds only the command.
install -Dsm755 -t "$root/usr/lib/highdive" "$release/highdive" "$release/highdive-ui"
mkdir -p "$root/usr/bin"
ln -s ../lib/highdive/highdive "$root/usr/bin/highdive"
install -Dm644 -t "$root/usr/share/applications" "packaging/linux/$id.desktop" "packaging/linux/$id.voice.desktop"
install -Dm644 -t "$root/usr/share/metainfo" "packaging/linux/$id.metainfo.xml"
install -Dm644 packaging/icons/highdive.svg "$root/usr/share/icons/hicolor/scalable/apps/$id.svg"
for size in 48 64 128 256; do
    install -Dm644 "packaging/icons/$size.png" "$root/usr/share/icons/hicolor/${size}x$size/apps/$id.png"
done
for file in metadata.json extension.js shell.js overlay.js windows.js; do
    install -Dm644 -t "$root/usr/share/gnome-shell/extensions/$uuid" "gnome-extension/$file"
done
# The library itself is not shipped: the user's computer downloads it, and its licence asks for this.
install -Dm644 -t "$root/usr/share/doc/highdive" LICENSE README.md CHANGELOG.md packaging/licenses/OpenH264-BINARY_LICENSE.txt packaging/licenses/models.dev-MIT.txt
printf 'Copyright 2026 Highdive contributors\nLicensed under Apache-2.0. The full text is in LICENSE in this folder.\nQt and ICU in /usr/lib/highdive/qt come from Ubuntu, unchanged but for their search path. Their licences are in\nlicenses/, and their source is in Ubuntu'"'"'s archive.\n' >"$root/usr/share/doc/highdive/copyright"
python3 packaging/linux/rust-licenses.py | gzip -9n >"$root/usr/share/doc/highdive/rust-licenses.gz"

if grep -qaF -e "$PWD" -e "$cargo_home" "$root"/usr/lib/highdive/*; then
    echo "a program holds a path of this machine" >&2
    exit 1
fi

# Qt, its plugins and QML modules, and ICU. qt.conf and the run paths make the bar use only these.
qt=$root/usr/lib/highdive/qt
qmake=$(command -v qmake6 || echo /usr/lib/qt6/bin/qmake)
plugins=$("$qmake" -query QT_INSTALL_PLUGINS)
modules=$("$qmake" -query QT_INSTALL_QML)
for file in platforms/libqxcb.so xcbglintegrations/libqxcb-egl-integration.so xcbglintegrations/libqxcb-glx-integration.so \
    platforminputcontexts/libcomposeplatforminputcontextplugin.so platforminputcontexts/libibusplatforminputcontextplugin.so; do
    install -Dm644 "$plugins/$file" "$qt/plugins/$file"
done
for module in QtQml QtQml/Models QtQml/WorkerScript QtQuick QtQuick/Window QtQuick/Shapes QtQuick/Templates Qt/labs/platform; do
    [[ -e $modules/$module/qmldir ]] || continue
    install -Dm644 -t "$qt/qml/$module" "$modules/$module"/qmldir "$modules/$module"/*.so
done
mapfile -t loaded < <(find "$qt" -name '*.so')
ldd "$root/usr/lib/highdive/highdive-ui" "${loaded[@]}" | awk '$1 ~ /^lib(Qt6|icu)/ { print $3 }' | sort -u | while read -r library; do
    install -Dm644 -t "$qt/lib" "$library"
done
printf '[Paths]\nPrefix = qt\nLibraries = lib\nPlugins = plugins\nQmlImports = qml\n' >"$root/usr/lib/highdive/qt.conf"
patchelf --set-rpath '$ORIGIN/qt/lib' "$root/usr/lib/highdive/highdive-ui"
find "$qt" -name '*.so*' | while read -r library; do
    patchelf --set-rpath "\$ORIGIN/$(realpath --relative-to="$(dirname "$library")" "$qt/lib")" "$library"
done
# Whose they are: LGPL libraries the user may replace, and their licences.
for library in "$qt"/lib/*; do
    owner=$(dpkg-query -S "*/$(basename "$library")" | head -1 | cut -d: -f1)
    install -Dm644 "/usr/share/doc/$owner/copyright" "$root/usr/share/doc/highdive/licenses/$owner"
done

# Before the search for libraries, which only then knows the ones in here as the package's own.
mkdir "$root/DEBIAN"
printf 'Source: highdive\n\nPackage: highdive\nArchitecture: any\n' >"$work/debian/control"
mapfile -t programs < <(cd "$work" && find debian/highdive/usr/lib/highdive -type f \( -name 'highdive*' -o -name '*.so*' \))
libraries=$(cd "$work" && dpkg-shlibdeps -O --ignore-missing-info -ldebian/highdive/usr/lib/highdive/qt/lib "${programs[@]}" | sed 's/^shlibs:Depends=//')
if grep -qE 'qt6|libicu' <<<"$libraries"; then
    echo "the package still needs the system's own Qt or ICU: $libraries" >&2
    exit 1
fi
cat >"$root/DEBIAN/control" <<EOF
Package: highdive
Version: $version
Architecture: $arch
Maintainer: Highdive contributors <marwanvx@users.noreply.github.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $libraries, ca-certificates, xkb-data, xclip, wl-clipboard, pkexec
Section: utils
Priority: optional
Homepage: https://github.com/marwanvx/highdive
Description: Desktop assistant that works in any app
 Type or say what you want. Highdive looks at the window you are working in and
 uses the mouse, keyboard and files to do it, planned by the AI provider you
 choose. It asks before risky actions and stops when you press Escape twice.
EOF
deb=highdive_${version}_$arch.deb
dpkg-deb --root-owner-group --build "$root" "$out/$deb"
(cd "$out" && sha256sum "$deb" >"$deb.sha256")
