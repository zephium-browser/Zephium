#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$PWD/target"
# The local fixtures and --check-app are gated on debug_assertions.
python=python3
if ! command -v python3 >/dev/null 2>&1; then python=python; fi
"$python" scripts/release/build_shell.py cargo build --locked --release -p zephium-shell --bin zephium-shell --features measure,check-app \
    --config profile.release.package.zephium-shell.debug-assertions=true \
    --config profile.release.package.zephium-host.debug-assertions=true \
    --config profile.release.package.zephium-product.debug-assertions=true \
    --config profile.release.package.zephium-engine.debug-assertions=true \
    --config profile.release.package.zephium-page-surface.debug-assertions=true
exec "$python" scripts/perf-report.py
