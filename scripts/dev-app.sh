#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
exec python3 scripts/release/bundle.py --dev
