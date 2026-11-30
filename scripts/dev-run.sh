#!/bin/sh
set -eu
PROJECT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$PROJECT_DIR"
TARGET_DIR=${CARGO_TARGET_DIR:-target}
cargo build --quiet --locked --target-dir "$TARGET_DIR"
exec "$TARGET_DIR/debug/tallydesklet" "$@"
