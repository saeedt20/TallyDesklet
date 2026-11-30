#!/bin/sh
set -eu
PROJECT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$PROJECT_DIR"
TARGET_DIR=${CARGO_TARGET_DIR:-target}
cargo test --locked --target-dir "$TARGET_DIR"
cargo build --release --locked --target-dir "$TARGET_DIR"
exec /usr/bin/python3 scripts/package.py --binary "$TARGET_DIR/release/tallydesklet" "$@"
