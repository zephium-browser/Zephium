# Contributing to Zephium

Zephium is a native Rust browser with a GPUI interface. Windows and
macOS are supported with equal priority. Linux is not supported; Linux CI
runners handle platform-neutral checks, not browser builds.

Keep a contribution focused on one problem. Small fixes and documentation
changes can go straight to a PR. Discuss larger features, default changes,
new dependencies and architectural changes in an issue first. Read the
[architecture](docs/architecture.md) and the guide for the subsystem you touch.
Coding agents also follow [AGENTS.md](AGENTS.md).

## Setup

Use the versions recorded in [rust-toolchain.toml](rust-toolchain.toml),
[.node-version](.node-version) and the root
[packageManager field](package.json). Install Rust through rustup with the
pinned rustfmt and Clippy components, Node.js, and that exact pnpm version.
The native CI jobs also install cargo-nextest; policy checks use cargo-deny.
Their versions are pinned in [ci.yml](.github/workflows/ci.yml).

| Host | Native prerequisites |
| --- | --- |
| Windows | Windows 10/11, MSVC C++ Build Tools with the Desktop development with C++ workload and Windows SDK, and the Evergreen WebView2 runtime. Use a normal user session for native storage qualification. |
| macOS | Xcode Command Line Tools and a supported macOS/Safari combination. Published macOS releases currently target Apple Silicon. Startup checks both the OS and the installed system WebKit; see [macOS admission policy](crates/zephium-core/src/macos.rs). |

Keep supported systems and engines updated. The
[WebView2 admission policy](crates/zephium-core/src/webview2.rs) distinguishes
unsupported runtimes from update recommendations. Do not override these checks
to make a development build start.

Run commands below from the repository root, unless a directory is stated:

```sh
pnpm install --frozen-lockfile
```

## Build and run

Build the native shell and use a temporary profile for manual checks.

```sh
cargo build --locked -p zephium-shell
cargo run --locked -p zephium-shell -- --temporary
```

See [native interface design](docs/design.md) for interaction and motion.

Do not test against an installed Zephium application or its personal profile.
Native tests must identify their own checkout, executable and isolated data.
Do not change system settings, sign into accounts or trigger password prompts
as part of routine automated checks.

## Checks matching CI

[CI](.github/workflows/ci.yml) classifies pushes to `next` and pull requests
into it. Documentation-only changes can skip native jobs. Markdown embedded
in a crate is a build input. Semantic scripts have separate runtime checks.

### Workflow checks

To reproduce the Workflows job on Ubuntu 24.04, run these commands from the
repository root with Ruby, Bash, Python 3 and actionlint on your PATH.
Use the Linux x86-64 actionlint version and checksum in [ci.yml](.github/workflows/ci.yml).

```sh
ruby scripts/ci/check_action_pins.rb
bash scripts/ci/test_macos_blocker_seed_probe.sh
bash scripts/ci/test_scope.sh
python3 -m unittest discover -s scripts/ci -p 'test_*.py'
python3 -m unittest discover -s scripts -p 'test_check_*.py'
python3 -m unittest discover -s scripts/release -p 'test_*.py' -v
actionlint -color
```

The blocker seed policy check inspects source files and the workflow.
Compiling the seed in WebKit still requires macOS.

### Native checks on macOS and Windows

Run these from the repository root in an isolated desktop session. The last
command launches the shell once and requires an interactive frame and clean
shutdown. Use `python` on Windows.

```sh
cargo fmt --all -- --check
python3 -m unittest discover -s scripts -p 'test_check_*.py'
scripts/lint-ui.sh
cargo run --locked -p xtask -- bundle-cli
cargo build --locked -p zephium-shell --bin zephium-shell
python3 scripts/ci/packages.py clippy
python3 scripts/ci/packages.py test
cargo build --locked -p zephium-shell --bin zephium-shell --features measure
python3 scripts/perf-report.py --smoke
```

With no `CHANGED_DIRS`, the package checks cover the whole workspace.
For a scoped run, set it to a JSON array such as `["crates/zephium-store","xtask"]`.
Clippy checks the shell and changed packages with warnings denied. Tests add
the shell's native workspace dependencies. CI also runs updater tests,
Windows logging tests and the macOS WebKit blocker probes.

### Policy and nightly checks

Run `cargo xtask check-layers` before changing crate boundaries. The fast
policy job checks direct dependencies on all targets, including optional and
build dependencies. It reports development edges separately and applies the
same rules. Add new workspace members to [the table](xtask/layers.toml)
with a rank and the lower crates they may use. Prefix test-only grants with
`dev:`. See [the architecture](docs/architecture.md#1-the-shape).

Each line in [the exception list](xtask/layer-exceptions.txt) gives the
dependency kind, both package names and the move that removes it. Delete the
line with the dependency. Local checks compare with HEAD and CI compares
with the first parent. Adding or swapping exceptions fails the check.

`cargo xtask sizes` counts physical Rust lines per crate, including tests,
excluding build output and nested packages. Nightly shows signed growth
since [the baseline](xtask/sizes.toml), counting new crates from zero.
Watch `zephium-host` as owners move into it. Growth never fails the job.

CI checks the shipping dependency graphs for both targets and runs
`cargo deny --locked check` across the workspace. Fetch the locked workspace
and standalone vendor graphs before `cargo xtask check-security-fork-locks`.
Run `cargo xtask check-agentic-probe-boundary` with the pinned Node version.

[Nightly](.github/workflows/nightly.yml) resolves one `next` commit for the
scheduled run. Manual runs use the selected ref. The workflow must exist on
the default branch for scheduling and manual dispatch. The full jobs run
`cargo test --locked --workspace --no-fail-fast`, strict review deadlines,
`scripts/check-app.sh` and `scripts/perf-report.sh` on both platforms.
Inspect paired light and dark pictures and the reports in the run artifacts.
Any settled idle redraw fails the performance check.

### Local aggregate and specialized gates

`cargo xtask ci` is a larger local aggregate implemented in
[xtask/src/main.rs](xtask/src/main.rs). It includes boundary checks, fork and
blocker checks, selected feature/release builds, adapter Clippy/tests, native
macOS probes. It uses workspace `cargo test`; it does not
reproduce hosted nextest selection, dependency audits or the shell journeys.

Use the public xtask dispatcher for available gates. For example,
`check-agentic-probe-boundary` includes agent policy, persistence and
resource checks; those modules are not separate CLI subcommands.
For generated assets and vendor changes, follow
[AGENTS.md](AGENTS.md#generated-files-and-forks) and
the owning runbook rather than copying a partial release procedure.

## Branches, commits and review

- Work on a task branch from current next, such as `docs/engineering-guide` or
  `fix/tab-focus`. Preserve other worktrees and unrelated changes. Never commit
  directly to main or use stash/reset to rearrange someone else's work.
- Use scoped conventional commits and PR titles: `docs(architecture): clarify
  native view ownership`. Keep commits focused. Add no authorship trailers,
  generated-by notices or tool attribution.
- Follow the [PR template](.github/PULL_REQUEST_TEMPLATE.md): problem, change,
  reason and actual validation. Link the agreed issue for a larger change;
  attach screenshots for visual changes. Add regression coverage for changed
  behavior, including failure/deny paths at trust boundaries.
- Draft PRs can collect early feedback. Ready PRs receive automated review and
  maintainer review. Resolve findings or explain why they do not apply. Most
  PRs are squash-merged; a maintainer may merge curated atomic commits.
- Merge updated next into your branch before opening the PR and recheck affected
  work. Do not rebase, amend pushed commits or force-push.
- Report commands, host and outcomes accurately. Separate executed checks from
  commands verified against CI. A known failure still needs reporting; complete
  independent checks and do not claim skipped/native tests passed.

Report vulnerabilities privately through [SECURITY.md](SECURITY.md).
Contributions use the project's [MPL-2.0 license](LICENSE).
