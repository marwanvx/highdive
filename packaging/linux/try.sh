#!/usr/bin/env bash
# Installs the package in this folder on a clean Ubuntu as a user would, starts it and removes it. For a
# throwaway container, as root: docker run --rm -v "$PWD:/src:ro" ubuntu:24.04 /src/packaging/linux/try.sh /src/target/package
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq "$(realpath "$1")"/highdive_*.deb >/dev/null
# What only this check needs.
apt-get install -y -qq --no-install-recommends xvfb xauth x11-utils dbus-daemon desktop-file-utils >/dev/null

highdive --version
desktop-file-validate /usr/share/applications/io.github.marwanvx.highdive*.desktop
status=0
highdive doctor || status=$?
# 1: a check failed, as it must without a desktop. Anything else is a crash.
[[ $status -le 1 ]]

useradd -m person
cat >/tmp/start.sh <<'EOF'
export XDG_RUNTIME_DIR=$(mktemp -d) XDG_SESSION_TYPE=x11
said=$XDG_RUNTIME_DIR/said
highdive >"$said" 2>&1 &
for _ in {1..60}; do
    sleep 0.5
    windows=$(xwininfo -root -tree)
    [[ $windows != *'"Highdive welcome"'* ]] || logo=shown
    if [[ $windows == *'"Highdive settings"'* ]]; then
        [[ ${logo-} ]] || { echo "the logo of a first start did not appear"; exit 1; }
        # A missing part of Qt only leaves a hole in the bar, so it must be looked for.
        if grep -iE 'not installed|cannot load|not a type' "$said"; then exit 1; fi
        exit 0
    fi
done
cat "$said"
echo "the setup guide did not appear"
exit 1
EOF
su person -c 'xvfb-run -a dbus-run-session -- bash /tmp/start.sh'
pkill -u person || true
apt-get remove -y -qq highdive >/dev/null
[[ ! -e /usr/bin/highdive && ! -e /usr/lib/highdive ]]
echo "installed, started and removed"
