#!/usr/bin/env bash
# Exercise the interactive launcher's decisions without opening a browser.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
sandbox=$(mktemp -d)
trap 'rm -rf -- "$sandbox"' EXIT
export HOME="$sandbox/home" PATH="$sandbox/bin:$PATH"
mkdir -p "$HOME" "$sandbox/bin"
export DISPLAY=:99 XDG_RUNTIME_DIR="$sandbox/runtime"
unset WAYLAND_DISPLAY
cat > "$sandbox/bin/uname" <<'EOF'
#!/usr/bin/env bash
echo Linux
EOF
cat > "$sandbox/bin/pkg-config" <<'EOF'
#!/usr/bin/env bash
if [[ $1 == --modversion ]]; then
  echo 2.54.2
else
  [[ $* == *"webkit2gtk-4.1 >= "* && -z ${OLD_WEBKIT:-} ]]
fi
EOF
cat > "$sandbox/bin/bwrap" <<'EOF'
#!/usr/bin/env bash
[[ -z ${BWRAP_FAIL:-} ]]
EOF
cat > "$sandbox/bin/pnpm" <<'EOF'
#!/usr/bin/env bash
set -eu
[[ $* == dev && $XDG_RUNTIME_DIR == "${HOME%/*}/runtime" ]]
for dir in "$XDG_DATA_HOME" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME" "$XDG_STATE_HOME"; do
  [[ $dir == "$HOME"/zephium-dev.*/* && -d $dir ]]
done
echo "$XDG_DATA_HOME" >> "$HOME/launches"
EOF
chmod +x "$sandbox"/bin/*

refuses() {
  if bash scripts/linux-dev.sh "$@"; then
    echo "Unexpected launch success" >&2
    exit 1
  fi
}
refuses --unknown
DISPLAY= refuses
OLD_WEBKIT=1 refuses
BWRAP_FAIL=1 refuses
bash scripts/linux-dev.sh --check
[[ ! -e $HOME/launches ]]
shopt -s nullglob
profiles=("$HOME"/zephium-dev.*)
(( ${#profiles[@]} == 0 ))
bash scripts/linux-dev.sh
WAYLAND_DISPLAY=wayland-0 DISPLAY= bash scripts/linux-dev.sh
[[ $(sort -u "$HOME/launches" | wc -l) -eq 2 ]]
echo "Linux development launcher checks passed."
