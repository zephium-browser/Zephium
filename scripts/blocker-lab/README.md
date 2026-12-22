# Measuring page protection

Run `cargo xtask blocker-lab` from the repository root on macOS or Windows.
`--only bbc,youtube` picks sites, `--modes off,on` picks modes, `--jobs 1`
runs the modes one after another and `--repeat 3` visits every case three
times (`name`, `name.2`, `name.3`). The default runs the three modes at once,
each a process with one page and its own temporary store. The Mac launcher
refuses to start without the extension lab's Keychain sandbox and no window
of it can be seen or take the keyboard. No sign-in, no new windows, no
camera, microphone or location.

The modes are off, on (the nine bundled lists plus the built-in rules) and
lite (the signed Lite extension with its requested grants). Before any public
page a mode must pass a local page: a useful script runs, the document is not
hidden and animation frames arrive, the rejection button is pressed, and an
ad script is blocked except when off. On must also hide a generic, a
site-specific and a late element and run a scriptlet, and off must do none of
that. Lite compiles its rules after loading, so its page is asked again.
The lists are compiled by a separate `prepare` process. The measured process
only reads that result back, as the app does from its second start.

A public page may answer a consent notice only with a button whose whole label
is a plain rejection, inside a notice (`reject.js`). Nothing is accepted and
pay-or-accept walls stay. Choose another well known site where a wall hides
the ads. Pages stay on the listed sites' own domains; their frames may also
load large ad and consent vendors. Every other navigation is refused and
named in `<mode>.stderr.log`.

A visit waits for load and quiet, takes a picture, scrolls a viewport twice
and pictures each, within about 15 seconds. The watch cases stay on the
player for 40 seconds with pictures at 5, 15 and 36, and seek halfway through
long videos after six seconds of content. An ad is one continuous player ad
state with a presented frame. A seek samples possible mid-rolls and cannot
rule out ads elsewhere.

Each run creates a private directory in `target/blocker-lab`. Keep the
pictures local. Set `LAB_CRX` to a previous run's `lite.crx` to pin the
reference. Only a package with the expected extension identity is installed.
Look at all three pictures of each case at full size across the modes and
count in `review.csv`; leave obstructed or unseen cases blank.

Read the per-mode JSON lines alongside the table. Durations are ms.
- Paint comes from Paint Timing. Idle is the first observed 500 ms gap
  after load and the last finished resource. Outstanding requests can
  span a gap. Missing entries remain unknown.
- Requests and bytes are main-document Resource Timing lower bounds.
  An ad response matches a fixed ad-host family and has timing evidence
  or a corresponding image/script load. Opaque entries stay separate.
  Console counts cover explicit errors. No message text is retained.
- Boxes, empty boxes and dialogs are hints. Check `batches`, `pressed`,
  `refused`, `status`, `scrolled`, `consentHost`, `watch`, `seek` and
  `resumed` before using a row.
- CPU is the process-family delta during the visit including sampling and
  capture work. A process that exited can be missed. Memory is the ending
  family footprint on macOS or private bytes on Windows. The host polls for
  style batches and keeps one warm store per mode.
  Use `--release --jobs 1 --repeat 3` for timing. The default is a debug
  host. Release runs require an optimised native host on both platforms.
  The summary gives per-page medians and signed differences from off.
  First paint and first contentful paint are separate and may be absent.
  These numbers do not establish app startup, idle cost or per-tab memory.
  Keep tracing and the Fox control off for performance comparisons.

## Verifying the lab

From the checkout on a Windows machine with WebView2, use the same signed
package as on the Mac. Set `$env:LAB_CRX` in PowerShell to its absolute
path. Run `cargo xtask blocker-lab --only bbc,watch-long` first. Check for
six visits, three pictures per visit, a successful content frame and a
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
LAB_MODE=prepare LAB_OUT=$(mktemp -d "$PWD/target/compile.XXXXXX") target/debug/examples/blocker_lab
cargo test --locked -p zephium-engine -j 3 --example blocker_lab
cargo test --locked -j 3 -p xtask blocker_bench::lab
node --check scripts/blocker-lab/observe.js
node scripts/blocker-lab/observe.test.cjs
node scripts/blocker-lab/reject.test.cjs
cargo clippy --locked --no-deps -p zephium-engine -p xtask --all-targets -j 3 -- -D warnings
cargo clippy --locked --no-deps --target x86_64-pc-windows-msvc -p zephium-engine --features agentic-browser --tests -j 3 -- -D warnings
cargo fmt --all -- --check
scripts/lint-ui.sh
target/debug/xtask check-layers
target/debug/xtask sizes
target/debug/xtask check-page-reader-boundary
```

The example's prepare mode is macOS specific. The Windows target
check requires the Windows cross-build environment on a Mac.

## Diagnosing a difference

Set `LAB_TRACE=1` for a **separate diagnostic run**. Use the same signed
package, order and visits in each mode. The extra observation can affect
timing. Leave it unset for performance comparisons. There are no extra
requests or clicks. The native host accepts up to 192 rows of a fixed
event name, milliseconds from navigation and up to four unsigned 16-bit
numbers. A missing trace is unknown. A final `cut` means the trace filled.
Never infer an ad or a wall from one signal. Check the pictures too.

Read `trace` in the mode's JSON lines. Bit numbers start at zero, in the
order of the flag or selector arrays in `trace.js`. For numbered choices
zero means unknown and one means the first choice.

- On watch pages, `player` gives the client marker, player state (unstarted,
  ended, playing, paused, buffering, cued), flags and media ready state.
  Bits 5, 6 and 7 indicate an edited response tag, zero buffer and zero
  resolution. Compare `snackbar`, calls to `reload`, player requests,
  media events and the existing `motion` and `content` measurements.
  The listener can miss events before the first successful sample.
- `request` gives the resource kind, start, end and initiator type. Kinds
  are player, video data, player code, next, shortcut config, other config
  and feed. These are completed Resource Timing entries only.
- On Fox, `script` and `failed` give the resource family, element kind
  (script, image, other), registered and direct callback flags. Load uses
  the low five bits and error the next five. A family above 1000 is the
  line number in the bundled EasyPrivacy Admiral section. `listener` and
  `timeout` report registration attempts. An inline initiator is 100 plus
  the script signature bits. `globals` tracks presence, without reading
  values. `error` gives source family, error kind, referenced globals and
  message categories. `location` gives line and column. `wall` samples the
  centre element for a frame, the frame count and a warning text match.
- On MSN and Le Monde, `match` gives selector bits, shadow and pseudo-element
  bits, width and height. `label` follows a sponsor label up six levels,
  giving distance, selectors, structural flags and height. `layout` gives
  scroll, open shadow count and whether traversal or output limits were hit.
  `config` reports a shortcut response the page itself parsed, with shape
  (missing, tiles, rejected), sample size, true ad flags and present ad keys.

Run `node scripts/blocker-lab/trace.test.cjs` to check attribution offline.
