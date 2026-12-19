#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$PWD/target"
cargo build --locked -j 4 --profile app -p zephium-shell --features check-app --bin zephium-shell
if command -v python3 >/dev/null 2>&1; then
    exec python3 scripts/check-app.py
fi
exec python scripts/check-app.py
