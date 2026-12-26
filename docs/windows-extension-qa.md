# Windows Extensions QA

Follow the [Windows setup](../CONTRIBUTING.md#setup). From the repository
root, use non-administrator PowerShell to run the shell with a fresh profile.

```powershell
cargo run --locked --release -p zephium-shell --bin zephium-shell -- --temporary
```

Each launch uses new storage. Record restart and persistence cases as untested
unless a harness can reopen the same isolated data. Keep installed profiles
out of these checks. If WebView2 reports a runtime-root mismatch, keep the
startup gate intact and record the failure.

The [Windows extension lab](../crates/zephium-webext-windows/README.md)
exercises individual scenarios. Record its results separately from checks
in the foreground browser.

## Daily-use acceptance

Record each result individually, including build revision, extension version,
WebView2 version and the exact failing step. Do not share credentials or complete
authentication callback URLs. Use disposable accounts for credential tests.

1. Install Bitwarden or Dark Reader using the sidebar **Add to Zephium** control.
   The store's Add to Chrome control should be hidden. Review permissions and
   check installation settles without an error.
2. On an ordinary webpage, open Utilities and the action. Check title/icon/badge,
   anchoring and close/reopen. Rapidly switch tabs, then open it again: state and
   target must belong to the current tab. Internal pages intentionally omit tiles.
   Check the borderless popup with Bitwarden, 1Password, Dark Reader and Grammarly
   at 100% and 150% display scaling: short/tall content, no initial white flash,
   placement near the screen edge, and keyboard focus. Dismiss with Esc, outside
   click, the same action button, tab switch/navigation, and browser move/resize/
   minimize. A second-monitor check remains separate from single-monitor scaling.
3. Check account workflows separately: Grammarly login and persistence after
   restart; 1Password setup, sign-in, fill, repeat click and extension-tab restore;
   Bitwarden sign-in, fill, and its right-click submenu on a login field.
   A visible menu or welcome popup alone does not qualify filling.
4. Disable, reload and check new content-script injection stops. Re-enable and
   reload; it should resume. Existing script effects can remain until reload.
5. Change All sites to Specific sites with one allowed host. Reload that host
   and another; only the allowed host should receive content scripts. Switch back
   and verify extension settings/sign-in persist.
6. Open Options in a normal tab. Disable the extension and verify reload is
   refused. A profile without that enabled install must also refuse its document.
7. Repeat enablement/storage checks in a second profile. Remove from only one,
   reload and restart: it should stay removed there and work in the other.
   Private profiles do not support extensions.
8. Try the invalid-CSP fixture: native load should show **Couldn't start / Retry**,
   affecting only that install. Existing tabs/extensions must remain usable.
   A package rejected during preparation can instead stop at review.

The keyed fixture at `crates/zephium-webext-windows/fixtures/storage` can be
installed via **Install from file > Unpacked folder**. Save its value, switch
All -> Specific -> All, restart and recheck without account data. Remove test
fixtures when finished.

The `fixtures/popup` folder provides short/tall content and `window.close()`
buttons without account data. It shares the storage fixture's public test key:
use only one of those fixtures in a session. It must not be enabled in the
three-extension memory comparison.

## Performance checks

Use a release build and the same resident tabs, package versions, permissions
and active page. Separate initial loading, steady use and idle. Restarting can
leave tabs unloaded and reduce memory without a code improvement.

For each condition, restart QA, load and reload every fixed tab in the same
order, and leave the same page active. Allow at least two minutes to settle
before recording. Keep the laptop plugged in, awake and unlocked with its lid
open; temporarily extend display/sleep timeouts past the run and restore them
afterward. Do not compile, run native labs or use QA during the capture.
Close the popup and leave the browser untouched during sampling.

Repeat with extensions disabled and the same tabs resident. Sample the shell
process tree without a debugger. Record private memory, summed working sets,
process count and CPU as a percentage of one core.
Divide CPU by logical processor count for whole-machine percent. Working sets
double-count shared pages; short-lived processes can undercount sampled CPU.
Interrupted/user-active samples are observations, not controlled idle qualification.
Check for at least 21 samples over ten minutes and no gap longer than 45 seconds.
Verify that the sampler preserves fractional CPU deltas and excludes unrelated
processes after parent PID reuse. The former QA sampler addressed both issues
in revision `6cc490ed`.

Record cold/warm startup and fixed simple/complex public-page loads, then repeat
install/remove and popup open/close cycles. Allow caches and workers to settle
before comparing memory. Battery claims need a controlled power test.

## Management view tradeoff

Each installed extension keeps a persistent hidden management view so that
asynchronous action notifications (badge, title, icon) keep arriving. A shared
view parked on `about:blank` was measured as an alternative:

| Extensions | Persistent manager per extension | Shared manager parked on about:blank | Processes |
| --- | ---: | ---: | ---: |
| 1 | 227.0 MiB | 233.2 MiB | 9 / 9 |
| 3 | 352.8 MiB | 341.3 MiB | 11 / 11 |
| 5 | 405.5 MiB | 361.7 MiB | 13 / 12 |

Means cover the final 30 seconds of 120-second minimal-lab trials, not the full
browser (Intel i3-1115G4, Windows 11, WebView2 154). Sharing saved about 44 MiB at
five extensions but loses asynchronous action notifications while parked, so
persistent observers stay until a replacement preserves correctness. The
extension admission budget is a QA limit, not a WebView2 limit.

## Limits

Eight enabled extensions process-wide remains
provisional. Dark Reader's per-site popup controls are not qualified. On-click
access, runtime permission UI, native messaging/desktop companions and MV2 are
unavailable or unqualified. Work remains separate. Fixture passes do not
establish compatibility with every store extension.
