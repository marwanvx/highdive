#!/usr/bin/env bash
# The window tests, each alone on one of several private X screens. Arguments pick tests by name.
# Needs the bar built: cargo build --locked --workspace --bins --tests
set -euo pipefail
cd "$(dirname "$0")/../../.."
screens=${SCREENS:-$(nproc)}
bin=$(cargo test --locked --workspace --no-run --test ui 2>&1 | tee /dev/stderr | sed -n 's|.*tests/ui.rs (\(.*\))$|\1|p')
export bin work=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null; rm -rf "$work"' EXIT
for ((i = 0; i < screens; i++)); do
  Xvfb -displayfd 3 -screen 0 1280x1024x24 -nolisten tcp 3>"$work/$i" 2>/dev/null &
done
for ((i = 0; i < screens; i++)); do
  until [[ -s $work/$i ]]; do sleep 0.1; done
done
"$bin" --ignored --list "$@" 2>/dev/null | sed -n 's/: test$//p' >"$work/tests"
echo "$(wc -l <"$work/tests") tests on $screens screens"
[[ -s $work/tests ]]
xargs -P "$screens" --process-slot-var=slot -n 1 bash -c '
  if said=$(DISPLAY=:$(<"$work/$slot") XDG_SESSION_TYPE=x11 HIGHDIVE_TEST_XVFB=1 "$bin" --ignored --exact "$1" 2>&1); then
    echo "ok     $1 (${SECONDS}s)"
  else
    echo "FAILED $1 (${SECONDS}s)"
    echo "$said"
    exit 1
  fi' _ <"$work/tests"
