#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."

rust=false
frontend=false
workflows=false
while IFS= read -r path; do
  [[ -z "${path}" ]] && continue
  case "${path}" in
    docs/* | .github/*.md | .coderabbit.yaml | .github/ISSUE_TEMPLATE/* | CODEOWNERS | LICENSE*) ;;
    package.json | pnpm-lock.yaml | .node-version | scripts/test-semantic-cdp-action.mjs | scripts/compact-semantic-runtime.mjs)
      frontend=true
      ;;
    crates/zephium-agentic/*)
      rust=true
      frontend=true
      ;;
    crates/* | xtask/* | vendor/* | \
      Cargo.toml | Cargo.lock | rust-toolchain.toml | deny.toml | .cargo/* | .config/*)
      rust=true
      ;;
    scripts/perf-report.* | scripts/check-app.* | scripts/lint-ui.*)
      rust=true
      workflows=true
      ;;
    .github/* | scripts/ci/* | scripts/release/* | packaging/* | \
      scripts/check_quit.py | scripts/check_windows.py | scripts/quit_windows.py | scripts/test_check_*.py)
      rust=true
      frontend=true
      workflows=true
      ;;
    *.md) ;;
    *)
      rust=true
      frontend=true
      ;;
  esac
done
echo "rust=${rust}"
echo "frontend=${frontend}"
echo "workflows=${workflows}"
