#!/bin/sh
# Compile the shaders after editing one (needs qt6-shader-baker). The .qsb files are committed, so a
# build needs no extra tool; version 64 is what Qt 6.4 can still read.
cd "$(dirname "$0")" || exit 1
qsb=${QSB:-/usr/lib/qt6/bin/qsb}
for f in *.vert *.frag; do
    batch=; [ "${f##*.}" = vert ] && batch=-b
    "$qsb" $batch --qsbversion 64 --glsl "100 es,120,150" --hlsl 50 --msl 12 -o "$f.qsb" "$f" || exit 1
done
