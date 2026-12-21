#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
check="${root}/scripts/ci/scope.sh"

# expect RUST FRONTEND WORKFLOWS PATH...
expect() {
  local want="rust=$1 frontend=$2 workflows=$3"
  shift 3
  local got
  got="$(printf '%s\n' "$@" | "${check}" | paste -sd ' ' -)"
  if [[ "${got}" != "${want}" ]]; then
    echo "scope: expected '${want}', got '${got}' for: $*" >&2
    exit 1
  fi
}

expect false false false docs/design.md README.md .github/REPOSITORY.md
expect false false false .coderabbit.yaml .github/ISSUE_TEMPLATE/bug_report.yml CODEOWNERS
expect false true false pnpm-lock.yaml package.json
expect false true false scripts/test-semantic-cdp-action.mjs
expect true false false docs/design.md crates/zephium-core/src/lib.rs
expect true false false Cargo.lock crates/zephium-host/src/lib.rs
expect true true true .github/workflows/ci.yml
expect true true true scripts/ci/scope.sh
expect true true true packaging/release.json
expect true true false crates/zephium-agentic/assets/semantic-runtime-v1.js

# Release policy and its regressions must reach the workflows job.
expect true true true scripts/release/check_tag_ref.sh scripts/release/test_tag_ref.py

# Markdown under a crate is a build input too.
expect true false false crates/zephium-ui/assets/icons/LICENSE-hugeicons.md
expect true false true scripts/perf-report.py

for file in check_quit check_windows quit_windows test_check_app test_check_windows; do
  expect true true true "scripts/${file}.py"
done
