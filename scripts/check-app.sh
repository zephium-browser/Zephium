#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="$PWD/target"
jobs=${CARGO_BUILD_JOBS:-4}
features=check-app
if [ "${ZEPHIUM_CHECK_ONLY:-}" = documents ]; then set -- documents; fi
if [ "${ZEPHIUM_CHECK_ONLY:-}" = asks ]; then set -- asks; fi
# A conversation, its restart in between. The model behind it costs money.
if [ "${1:-}" = talks ]; then
    export ZEPHIUM_CHECK_TALKS="${ZEPHIUM_CHECK_TALKS:-first}" ZEPHIUM_CHECK_ASK=talks
    set -- asks
fi
if [ "${1:-}" = asks ]; then
    # Real questions, one on each line. The model behind the local service costs money.
    : "${ZEPHIUM_CHECK_ASK:?a question on each line}"
    unset ZEPHIUM_CHECK_SAVE_SEARCHES ZEPHIUM_CHECK_SEARCHES ZEPHIUM_SEARCH_ORIGIN
    export ZEPHIUM_CHECK_ONLY=asks ZEPHIUM_CHECK_LIVE_ONLY=1 ZEPHIUM_MODEL_ORIGIN=http://127.0.0.1:8787
    case "${ZEPHIUM_CHECK_TALKS:-}" in made|on) unset ZEPHIUM_MODEL_ORIGIN ;; esac
    export ZEPHIUM_CHECK_ROOT="${ZEPHIUM_CHECK_ROOT:-$PWD/target/asks-check}"
    jobs=2
elif [ "${1:-}" = documents ]; then
    unset ZEPHIUM_MODEL_ORIGIN ZEPHIUM_SEARCH_ORIGIN ZEPHIUM_CHECK_LIVE_ONLY ZEPHIUM_CHECK_SAVE_SEARCHES ZEPHIUM_CHECK_SEARCHES
    export ZEPHIUM_CHECK_ONLY=documents ZEPHIUM_CHECK_ROOT="${ZEPHIUM_CHECK_ROOT:-$PWD/target/documents-check}"
    jobs=2
elif [ "${1:-}" = memory ]; then
    unset ZEPHIUM_CHECK_ONLY ZEPHIUM_MODEL_ORIGIN ZEPHIUM_SEARCH_ORIGIN ZEPHIUM_CHECK_LIVE_ONLY ZEPHIUM_CHECK_SAVE_SEARCHES ZEPHIUM_CHECK_SEARCHES
    export ZEPHIUM_CHECK_MEMORY=1 ZEPHIUM_CHECK_ROOT="$PWD/target/memory"
    features=measure,check-app
elif [ "${1:-}" = watch ]; then
    unset ZEPHIUM_MODEL_ORIGIN ZEPHIUM_CHECK_LIVE_ONLY ZEPHIUM_CHECK_SAVE_SEARCHES ZEPHIUM_CHECK_SEARCHES
    export ZEPHIUM_CHECK_ONLY=watch ZEPHIUM_CHECK_ROOT="$PWD/target/w1"
    jobs=2
elif [ "${1:-}" = outside ]; then
    unset ZEPHIUM_MODEL_ORIGIN ZEPHIUM_CHECK_LIVE_ONLY ZEPHIUM_CHECK_SAVE_SEARCHES ZEPHIUM_CHECK_SEARCHES
    export ZEPHIUM_CHECK_ONLY=outside
elif [ "${1:-}" = services ] || [ "${1:-}" = pages ] || [ "${1:-}" = places ] || [ "${1:-}" = morning ] || [ "${1:-}" = talk ] || [ "${1:-}" = voice ] || [ "${1:-}" = migration ] || [ "${1:-}" = import-photo ]; then
    unset ZEPHIUM_MODEL_ORIGIN ZEPHIUM_CHECK_LIVE_ONLY ZEPHIUM_CHECK_SAVE_SEARCHES ZEPHIUM_CHECK_SEARCHES
    export ZEPHIUM_CHECK_ONLY="$1"
    folder=q2
    if [ "$1" = services ]; then folder=g5-check; fi
    if [ "$1" = pages ]; then folder=g1-check; fi
    if [ "${1:-}" = morning ]; then folder=h5-check; fi
    if [ "$1" = places ]; then folder=g3-check; fi
    if [ "$1" = voice ]; then folder=v2; fi
    if [ "$1" = migration ]; then folder=migration-check; fi
    if [ "$1" = import-photo ]; then folder=import-check; fi
    export ZEPHIUM_CHECK_ROOT="${ZEPHIUM_CHECK_ROOT:-$PWD/target/$folder}"
    jobs=2
fi
if [ "${ZEPHIUM_CHECK_ONLY:-}" = feel ]; then features=measure,check-app; fi
if [ "${ZEPHIUM_CHECK_SAVE_SEARCHES:-}" = 1 ]; then jobs=2; fi
if [ "${ZEPHIUM_CHECK_ONLY:-}" = outside ] || [ "${ZEPHIUM_CHECK_ONLY:-}" = evening ]; then
    export ZEPHIUM_CHECK_ROOT="${ZEPHIUM_CHECK_ROOT:-$PWD/target/outside-check}"
    cargo build --locked -j "$jobs" --profile app -p zephium-cli
fi
python=python3
if ! command -v python3 >/dev/null 2>&1; then python=python; fi
"$python" scripts/release/build_shell.py cargo build --locked -j "$jobs" --profile app -p zephium-shell --features "$features" --bin zephium-shell
exec "$python" scripts/check-app.py
