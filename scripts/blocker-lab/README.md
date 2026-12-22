# Measuring page protection

Run `cargo xtask blocker-lab` from the repository root on macOS or Windows.
For a short run use `cargo xtask blocker-lab --only bbc,allrecipes,watch-long`.
Use `--jobs 1` for sequential measurements on a quiet machine. The default
runs three processes, each with a single page and its own temporary store.
The Windows controller needs an unshown parent HWND. The Mac uses no window.
The Mac launcher refuses to start without the extension lab's Keychain sandbox.
The hosts deny new windows and camera and microphone requests. No sign-in.
Only an exact rejection on a first-party consent form can be submitted.

The modes are off, the nine bundled lists plus the built-in rules, and the
signed Lite extension with its requested grants. An initial loopback page
requires a useful script to run in all modes and an ad script only when off.
Compare the same engine, OS, region, machine and order across runs. Set
`LAB_CRX` to the previous run's `lite.crx` to pin the reference. Only a
package verified against the expected extension identity can be installed.

Each run creates a private directory in `target/blocker-lab`. Keep the
screenshots local. Inspect both captures at full size and enter counts
in `review.csv`. Leave obstructed, failed or unseen cases blank. Compare
the same position across all modes before attributing a broken page.
The first capture is at least 2.25 seconds into the visit, after load or at
6 seconds. The second follows a scroll of 85% of the viewport. The watch
tests instead stay on the player for 40 seconds and seek halfway through
long videos after six seconds of content. An ad is one continuous player
ad state with a presented frame. Motion and content use the first sampled
video frame and the first outside an ad. A seek samples possible mid-rolls.
It cannot rule out ads elsewhere.

Read the raw per-mode JSON lines alongside the table. Durations are ms.
- Paint comes from Paint Timing. Idle is the first observed 500 ms gap
  after load and the last finished resource. Outstanding requests can
  span a gap. Missing entries remain unknown.
- Requests and bytes are main-document Resource Timing lower bounds.
  An ad response matches a fixed ad-host family and has timing evidence
  or a corresponding image/script load. Opaque entries stay separate.
  Console counts cover explicit errors. Uncaught errors, rejected promises
  and resource failures are counted separately. No message text is retained.
- Boxes, empty boxes and dialogs are hints. A hidden document can suspend
  generic hiding, video and paint. Check `hidden`, `batches`, `refused`
  (navigation refusals), `status`, `overflow`, `consentHost`, `watch`,
  `seek` and `resumed` before using a row.
- CPU is the process-family delta during the visit including sampling and
  capture work. A process that exited can be missed. Memory is the ending
  family footprint on macOS or private bytes on Windows. The debug host
  includes compiler allocations, with one warm store per mode. It polls
  for style batches. These measurements do not establish release startup,
  idle cost or per-tab memory. Use repeated sequential runs for timing.

## Verifying the lab

From the checkout on a Windows machine with WebView2, use the same signed
package as on the Mac. Set `$env:LAB_CRX` in PowerShell to its absolute
path. Run `cargo xtask blocker-lab --only bbc,watch-long` first. Check for
six visits, two captures per visit, a successful content frame and a
process count above one. Check that the Lite package hash and list
revision in `run.json` match the Mac run. Then run `cargo xtask blocker-lab`.
Compare all three modes within Windows before comparing platforms.
On either platform keep partial output if a control, capture or timing
fails. A refused navigation or a hidden page can explain a difference.
In particular, a missing video frame cannot establish ad-free playback.

Offline checks from the repository root, with the shared build wrapper
first on PATH on the development Mac, are:

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3
cargo build --locked -p zephium-engine -j 3 --example blocker_lab
LAB_MODE=on LAB_COMPILE_ONLY=1 LAB_OUT=$(mktemp -d "$PWD/target/compile.XXXXXX") target/debug/examples/blocker_lab
cargo test --locked -p zephium-engine -j 3 --example blocker_lab
cargo test --locked -j 3 -p xtask blocker_bench::lab
node --check scripts/blocker-lab/observe.js
node scripts/blocker-lab/observe.test.cjs
cargo clippy --locked --no-deps -p zephium-engine -p xtask --all-targets -j 3 -- -D warnings
cargo clippy --locked --no-deps --target x86_64-pc-windows-msvc -p zephium-engine --features agentic-browser --tests -j 3 -- -D warnings
cargo fmt --all -- --check
scripts/lint-ui.sh
target/debug/xtask check-layers
target/debug/xtask sizes
target/debug/xtask check-page-reader-boundary
```

The example's compile-only path is macOS specific. The Windows target
check requires the Windows cross-build environment on a Mac.
