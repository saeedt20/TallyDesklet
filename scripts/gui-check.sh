#!/bin/sh
set -eu
PROJECT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$PROJECT_DIR"
TARGET_DIR=${CARGO_TARGET_DIR:-target}
case "$TARGET_DIR" in /*) ;; *) TARGET_DIR="$PROJECT_DIR/$TARGET_DIR" ;; esac
cargo build --quiet --locked --target-dir "$TARGET_DIR"
export CARGO_TARGET_DIR="$TARGET_DIR"
export TALLYDESKLET_TEST_BINARY="$TARGET_DIR/debug/tallydesklet"
export GTK_USE_PORTAL=0 GIO_USE_VFS=local NO_AT_BRIDGE=1
TALLYDESKLET_COMPOSITOR=off
TALLYDESKLET_TEST_SCREEN=1600x1000x24
while [ "$#" -gt 0 ]; do
  case "$1" in
    --composited) TALLYDESKLET_COMPOSITOR=on ;;
    --hidpi) export GDK_SCALE=2; TALLYDESKLET_TEST_SCREEN=3200x2000x24 ;;
    *) break ;;
  esac
  shift
done
export TALLYDESKLET_COMPOSITOR
# All desktop operations run against a private bus and fresh X server.
exec dbus-run-session --config-file="$PROJECT_DIR/tests/session.conf" -- xvfb-run -a -s "-screen 0 $TALLYDESKLET_TEST_SCREEN" sh -ec '
    profile=$(mktemp -d)
    xfwm4 --compositor="$TALLYDESKLET_COMPOSITOR" --vblank=off >"$profile/window-manager.log" 2>&1 &
    wm=$!
    trap '"'"'kill "$wm" 2>/dev/null || true; rm -rf "$profile"'"'"' EXIT
    for attempt in 1 2 3 4 5 6 7 8 9 10; do
      if xprop -root _NET_SUPPORTING_WM_CHECK | grep -q "window id"; then break; fi
      sleep 0.2
    done
    XDG_CONFIG_HOME="$profile" XDG_STATE_HOME="$profile/state" TALLYDESKLET_GUI_TESTS=1 \
      timeout 30s cargo test --quiet --locked --lib app::tests::gtk_settings_and_notifications -- --ignored --exact
    /usr/bin/python3 tests/gui_smoke.py "$@"
  ' sh "$@"
