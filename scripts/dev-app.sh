#!/bin/sh
# Build and sign only. No Keychain lookup, certificate or launch.
set -eu
cd "$(dirname "$0")/.."
[ "$(uname -s)" = Darwin ] || { echo "macOS required" >&2; exit 1; }
bin=${1:-zephium-shell}
cargo +1.100.0 build -p "$bin" --locked >&2
target=${CARGO_TARGET_DIR:-"$PWD/target"}
app="$target/debug/Zephium Two Dev.app"
mkdir -p "$app/Contents/MacOS"
cp "$target/debug/$bin" "$app/Contents/MacOS/zephium-native"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Zephium Two Dev</string>
<key>CFBundleExecutable</key><string>zephium-native</string>
<key>CFBundleIdentifier</key><string>app.zephium.two-dev</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSPrincipalClass</key><string>NSApplication</string>
<key>LSEnvironment</key><dict><key>MallocLargeCache</key><string>0</string></dict>
</dict></plist>
PLIST
/usr/bin/codesign --force --sign - --timestamp=none "$app"
/usr/bin/codesign --verify --strict "$app"
printf '%s\n' "$app"
