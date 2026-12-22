#!/bin/sh
# Draws every character again and packs its pictures for the app. Needs a Mac
# with the Swift compiler; `creatures.metal` holds the shapes and the light,
# `main.swift` how each one stands and moves.
set -eu
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp creatures.metal "$work"
swiftc -O main.swift -o "$work/creatures"
for who in ${*:-pip pip-robin pip-tit pip-finch puff pebble kite}; do
    "$work/creatures" pack "$who" "../../crates/zephium-shell/assets/creatures/$who.zcr"
done
