#!/usr/bin/env bash
# Interactive Linux check. Keep the real desktop session and use fresh app data.
set -euo pipefail

if (( $# > 1 )) || [[ $# == 1 && $1 != --check ]]; then
  echo "Usage: bash scripts/linux-dev.sh [--check]" >&2
  exit 2
fi

cd -- "$(dirname -- "$0")/.."
if [[ $(uname -s) != Linux || $EUID == 0 ]]; then
  echo "Run from a normal Linux desktop account." >&2
  exit 1
fi
if [[ -z ${DISPLAY:-} && -z ${WAYLAND_DISPLAY:-} ]]; then
  echo "Open a terminal in a Wayland or X11 session." >&2
  exit 1
fi

# pkg-config describes the development files. Rust checks the loaded engine.
floor=$(sed -n 's/^pub const SECURITY_FLOOR_TEXT: &str = "\([0-9.]*\)";$/\1/p' \
  crates/zephium-core/src/webkitgtk.rs)
if [[ -z $floor ]]; then
  echo "Could not read the WebKitGTK security floor." >&2
  exit 1
fi
pkg-config --print-errors --exists gtk+-3.0 "webkit2gtk-4.1 >= $floor"
webkit=$(pkg-config --modversion webkit2gtk-4.1)
echo "WebKitGTK development version: $webkit"
if ! bwrap --unshare-user --ro-bind / / -- /bin/true; then
  echo "The Linux CI bubblewrap probe failed. Check your distribution's sandbox setup." >&2
  exit 1
fi
if [[ ${1:-} == --check ]]; then
  exit 0
fi

umask 077
profile=$(mktemp -d "$HOME/zephium-dev.XXXXXXXX")
echo "Zephium Dev profile: $profile"
export XDG_DATA_HOME="$profile/data"
export XDG_CONFIG_HOME="$profile/config"
export XDG_CACHE_HOME="$profile/cache"
export XDG_STATE_HOME="$profile/state"
mkdir -p "$XDG_DATA_HOME" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$XDG_STATE_HOME"
exec pnpm dev
