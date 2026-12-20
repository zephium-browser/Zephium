#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$PWD/target"
jobs=${CARGO_BUILD_JOBS:-4}
if [ "${ZEPHIUM_CHECK_SAVE_SEARCHES:-}" = 1 ]; then jobs=2; fi
cargo build --locked -j "$jobs" --profile app -p zephium-shell --features check-app --bin zephium-shell
if command -v python3 >/dev/null 2>&1; then
    exec python3 scripts/check-app.py
fi
exec python scripts/check-app.py
