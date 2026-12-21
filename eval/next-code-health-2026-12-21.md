# Zephium 2.0 test and code review

21 December 2026 · [Source at 610b30777](https://github.com/zephium-browser/Zephium/tree/610b30777736e97cfb08e2873aa3b98446ba5eb4)

## Decisions

Windows ran **5,306 cases across 34 of 36 packages**. All passed. Nextest reported 16 skipped cases and 571.839 seconds elapsed. Two test threads shared the machine with other builds. The three longest cases protect erasure and recovery of stored assets. Keep those guarantees.

Start with small changes in the crates that own the code. Remove a duplicate dependency in `zephium-import`, limit the previous-generation loader in `zephium-blocker-update` to its test callers and remove a repeated version bound in `zephium-update-transport`. In tests, keep the ordering checks in `zephium-public-fetch` and all native configuration assertions in `zephium-webext-macos`. Review the scheduler and legacy public surfaces with their owners before removing them. Defer shell, UI, search, canvas and agent cleanup during the rebuild.

## How to read the inventory

Counts are executed test cases in the Windows nextest JUnit output, grouped by the package prefix of each suite. An integration target counts toward its owning package. Zero means no case from that package appeared in this run. Platform tests in the source review can include cases not built on Windows. The figures exclude Mac-only executions, ignored cases and doctests. The JUnit file contains the executed cases. The nextest summary gives the 16 skips for the run as a whole.

The third column names examples of contracts worth protecting. The fourth records specific findings and reasons to retain similar-looking cases. File references are relative to the named crate, usually its `src` directory. Names without a production caller are candidates for review. Public APIs, subprocesses, examples, compatibility readers, feature gates and native hosts can all be valid consumers.

| Package | Ran | Coverage to protect | Finding or reason to keep |
| --- | ---: | --- | --- |
| zephium-account | 53 | Origin-scoped sign-in and held changes tied to the correct account (`tests.rs:338,725`). | `checkout_open` and `plan_change_open` in `service.rs` appear to have test-only callers. Neither justifies removing the account transition checks. |
| zephium-agentic | 1089 | Context capacity, cancellation and retention of execution authority (`context_registry.rs:1043,1178`). | Two evidence reviewers repeat a symlink rejection test. Keep both entry points. The nightly job uses `probe-harness`. |
| zephium-agents | 32 | Scoped child configuration, history limits and discovery (`host/tests.rs:145,208`, `discovery.rs:928`). | No activation found for `ipc-types` in the shipped graph. `fixture` supplies the agent for `tests/sessions.rs`, and `record` has debug callers. |
| zephium-blocker | 201 | Malformed domain exceptions, cache durability and resource caps (`tests.rs:542,1063`). | The worker shares test bodies with the updater. They protect separate subprocesses. Retain the slow domain-input case. |
| zephium-blocker-service | 51 | Candidate expiration, repair admission and activation failures (`lib.rs:3212`). | `release_seed.rs:317–398` and the updater both parse dates. They accept different formats. Keep the day conversion boundaries. |
| zephium-blocker-update | 35 | Metadata rollback, provenance and interrupted commits (`tests.rs:1459,1728–1837`). | `storage.rs:262` allows a dead `load_previous` in production. Its six callers are tests. Keep all six cases and gate only the helper. The worker tests still need independent execution. |
| zephium-canvas | 7 | Clipping, zoom, return from a page, drag placement and motion (`tests.rs:39,122`, `travel.rs`). | The `From<&model::Layout> for Scene` adapter has no identified shell caller. The shell still consumes `PagePlacement`. |
| zephium-canvas-model | 9 | Zoom anchoring, detail thresholds, result growth and expanding a row without moving its neighbours (`tests.rs:4,17,78,268,280`). | The legacy `layout.rs` types have few references outside tests. `search.rs::free_place` has one live caller and handles nontrivial geometry. |
| zephium-cli | 26 | Argument transport, stdin, existing skill files and single-line structured output (`browser.rs:399,512`, `render/tests.rs:30`). | `control.rs::session_lookup` has one live caller and a separate wire-format test. `Session` also supports the test server. |
| zephium-control | 61 | Withdrawal of authority, disconnect during a queued commit and separate opt-ins (`tests.rs:1615`, `scopes.rs:288`). | Preset lists occur in protocol and catalog tests. These check separate exposed surfaces. Keep both. |
| zephium-core | 613 | Navigation bounds and download decisions (`navigation.rs:631,847`, `permissions/downloads.rs:63`). | The command title checks in `commands.rs:1242` mirror literal strings. Keep the ID and grouping contracts. The old layout and window registry are public. |
| zephium-credentials | 6 | Names across environments, invalid identity and failed native replacement (`name.rs`, `macos.rs:193`). | The Windows count omits native macOS cases. Do not treat platform differences as duplication. |
| zephium-engine | 782 | Native view creation before first navigation, geometry, permits and retained presentation (`host/construction/tests.rs:122`, `host/permits/tests.rs`). | Several `host/tests/mod.rs` assertions count source strings or check statement order. Preserve guarantees until runtime tests cover both insertion paths. |
| zephium-host | 138 | Settlement before delivery, workspace authority and profile isolation (`contract/tests.rs:98–425,1044–1161`). | `cards.rs:254` looks like an empty test. The subprocess at line 283 runs it to prepare its fixture. Preserve the shutdown race tests. |
| zephium-import | 44 | Oversized inputs, account-only bookmarks, timestamps and failure versus empty imports (`chromium.rs:388–623`, `safari.rs:193`). | The regular and development entries for `tempfile` are identical. Keep the ordinary dependency. `snapshot.rs` controls both SQLite and the temporary directory lifetime. |
| zephium-map | 339 | Size refusal before parsing, address identity and saved engine fixtures (`tests/doc.rs:147`, `tests/key.rs`, `tests/engine_health.rs`). | The reference corpus and engine health checks use similar inputs. Icon provenance and snippet checks are distinct. |
| zephium-map-driver | 69 | Fetch admission, redirect and document limits (`media/tests.rs`, `page.rs`). | Only the declaration of `work_page` was found in the workspace Rust code. Check external consumers before deleting it. The `legacy-map` feature is still enabled by `xtask/Cargo.toml`. |
| zephium-notes | 56 | External edits, stale writes, restart-safe renames, byte order and line endings (`library/tests.rs:142–423`). | `service.rs::NoteService` has no established product caller. Retain the debounce helper used by the product watcher and the real file tests. |
| zephium-page-assist | 87 | Typed page actions, step requests and consent consumed by the host in `cards/runs/{browser,pages,door}.rs`. | `suggest.rs:158` lists the variants of a fixed match to check that each literal is nonempty. Review with the legacy suggestion stack when it retires. Preserve the live action and permission path. |
| zephium-page-surface | 6 | Scaled clipping without document reflow and refusal to release superseded frames (`lib.rs:503,541,567`, `reveal.rs:148`). | A divider drag preserves the old viewport until release. Native examples are qualification tools. |
| zephium-private-fs | 24 | Independent pathname identity, lock corruption, size limits and mutation during reads (`tests/private_namespace.rs`). | Four tests have identical bodies across Unix and Windows. Each executes a different native implementation. Keep both sets of cases. |
| zephium-product | 83 | Grant isolation, rollback, spending limits and account redirects (`tests.rs:76,614,676`, `workspace/run/flow_tests.rs:888,1270`). | `persistence.rs` tracks committed state for rollback. Old watch fields are deserialized from saved data. Keep both. |
| zephium-public-fetch | 102 | Cancellation, address admission, bounded decompression and cookie isolation (`guard.rs:250,403`, `decode.rs:649`). | `source.rs:406` rebuilds the exact cadence constant. Retain independent ordering, deadlines and behavioral checks. |
| zephium-search | 37 | Uncertain queries, typed destinations, shortcuts and independent language and region (`tests/journeys.rs:285–433`). | `instant.rs::answer_at` also serves `instant()` at line 59 alongside tests and examples. The shell check enables `check-pages`. |
| zephium-session-records | 0 | The store tests the persisted records and ownership boundary. `agents` also consumes the schema. | No local unit test entry. `AreaReplyV1::Projects` has a real downstream byte-budget and profile test in `store/src/hub/resources/system_tests.rs:1035`. |
| zephium-shell | 118 | Placement during writes, rollback, keyboard focus and stale page events (`shell/tests.rs:43,86,119,219`). | The focus tests exercise different event orders. One settlement test was intermittent on Windows. The platform-specific quit path remains live. |
| zephium-store | 772 | Session recovery, private history refusal, writer bounds and a completion that panics (`actor/tests.rs:1050,1366,1501,4965`). | A cancelled task must still be on the board after reopen (`hub/product/tests.rs:1936`). Both zoom entry points have independent callers. Preserve them. Audit the private legacy writer below. |
| zephium-ui | 14 | Accessible sibling names, keyboard navigation through visible rows and motion (`parts/sidebar/values.rs:405,437`, `motion.rs:257`). | `lib.rs` names three legacy modules, `canvas`, `card` and `list`. Modern `parts::ListRow` is separate. Older `motion::Spring` still has consumers. |
| zephium-update-transport | 11 | Exact origins and ports, framing and private diagnostics (`lib.rs:517–602`). | `chrome_store.rs:122–128` checks the same 32-byte limit twice. Keep the early return and the other validation rules. `fetch_bounded_conditional` has no verified in-tree caller. Check external users before retiring it. |
| zephium-updater | 13 | Reopen, corruption, truncation and the final pre-install read (`artifact.rs:250–334`). | `read_payload` serves installation and the legacy verification fallback. The similar byte checks occur at different trust boundaries. |
| zephium-voice | 27 | Silence, waveform and speech boundaries. On-device mode keeps no audio (`lib.rs:353–383`, `meter.rs:190–225`). | `Conversation` has a real native implementation and scripted test implementations. Preserve each. |
| zephium-webext | 73 | Proof validation, tampered packages, truncation and paths (`crx.rs:477–522`, `archive.rs`). | The old store XML helpers have no identified live in-tree consumer. Keep malformed input and package validation tests. |
| zephium-webext-macos | 1 | Clipboard denial and gated cookie changes (`bridge.rs:305`, `cookies.rs:254`). | `socket.rs:370` repeats the same native configuration checks three times. The label is unused. Preserve the assertions and verify the actual configurations on macOS. |
| zephium-webext-windows | 0 | The lab exercises WebView2 permissions, extension storage and live pages under an optional feature. | No native unit test entry. The lab executable, scripts and fixture consumers are real. Its empty default library is intentional. |
| zephium-workflows | 5 | Filters without stored credentials, ambiguous capture and schedule replay (`address.rs:162`, `capture.rs:306`, `schedule.rs`). | `Clock::due` and its in-memory `fired` set have only test callers. The host uses persisted history through `due_since`. Check compatibility before retiring the old path. |
| xtask | 322 | Source inventories, policy boundaries and evidence dates (`adblock_provenance.rs:2784`, `agentic_evidence.rs:896–981`). | Boundary tests and the `ci` command invoke some identical checks. Removing either would drop a supported entry point. |
| **Total** | **5,306** | | |

## Slow cases and repeatability

These are all 10 cases at or above 10 seconds in this run. The cutoff is a listing aid only. No test timeout or repository threshold changed. Times are elapsed per case from the test report, and concurrent durations overlap.

| Seconds | Package | Test |
| ---: | --- | --- |
| 58.322 | zephium-store | `hub::work_document::desk_store::tests::adversarial_tests::fix3_review_tests::a_full_live_ledger_of_opaque_fetch_aliases_allows_a_fresh_managed_import` |
| 56.960 | zephium-store | `hub::work_document::desk_store::tests::adversarial_tests::fix3_review_tests::fix5_rule_tests::rotated_unsigned_and_signed_alias_replays_keep_the_asset_erased` |
| 54.625 | zephium-store | `hub::work_document::desk_store::tests::adversarial_tests::fix3_review_tests::fix5_rule_tests::rotating_unsigned_aliases_refuses_unsigned_replays_for_that_asset_across_reopen` |
| 31.638 | zephium-blocker | `authored_invalid_domain_inputs_are_deterministic` |
| 30.264 | zephium-store | `actor::tests::checked_history_pages_distinguish_queue_refusal_timeout_and_storage_errors_from_eof` |
| 30.158 | zephium-store | `actor::tests::blocker_preference_reconciliation_rejects_terminal_and_full_queue_admission` |
| 30.045 | zephium-store | `actor::tests::chats::a_listing_is_never_asked_for_more_than_the_cap` |
| 24.354 | zephium-shell | `shell::tests::everything_fits_cards_whose_new_places_are_still_being_saved` |
| 15.942 | zephium-shell | `shell::tests::forty_page_previews_survive_a_round_trip_without_holding_every_full_frame` |
| 11.276 | zephium-store | `hub::session::qa_settings_recovery_tests::expiry_write_failure_at_open_preserves_session_availability_and_retries` |

Three store cases run close to the 30-second test timeout in `actor.rs`. The explanations below follow from the source. The run did not time individual phases.

- `actor/tests.rs:4791` keeps a request pending on purpose to check the history timeout. Preserve the refusal and the public deadline.
- `actor/tests/chats.rs:133` leaves the receiver idle until after `chats()` returns. An answering fixture could verify the actual command and cap without relying on a timeout.
- `actor/tests.rs:1279` sets the terminal flag on a running actor to test refusal. Its destructor can then wait for a shutdown that was never enqueued. Use an isolated sender fixture or restore the flag after the refusal assertions.

One case showed mixed outcomes in the runs reviewed. `everything_fits_cards_whose_new_places_are_still_being_saved` failed with `did not settle` on an earlier combined branch, including two retries. It passed on both upstream revisions. On an earlier shell branch it failed in a parallel run and passed both alone and in a serial run of all 113 shell library tests. The 20-second check in `shell/bench.rs::settle` covers part of the test. The total time above includes setup. Keep the geometry and persistence assertions. Capture outstanding writes and the final acknowledgement on the next failure before assigning a cause.

Neither this run nor the 5,289 passing cases on the preceding revision recorded a retry. The two revisions do not cover the same cases. No reliable flake rate can be inferred.

The app check is separate. On `610b30777`, it recorded 321 passes and 32 failures. Six foreground checks failed. Six interrupted journeys and 20 missing observations account for the rest. The run did not identify which window was in front. On `f3a563194` a temporary Windows run completed the agent journey but exceeded the browser-process shutdown wait. A second run quit cleanly and reported one uncategorized diagnostic. A third completed 26 checks without a failure. The harness deliberately strips page text. There is no basis to suppress that diagnostic or change the timeout.

## Code with no established production caller

- `zephium-store/src/hub/compatibility.rs` contains a private, explicitly allowed dead `save_profile` writer. Its helpers `owns_placement` and `section_to_str` serve it. Keep the distinct `load_profile` and `import_legacy` readers. Retiring a writer requires reviewing its compatibility contract separately.
- `zephium-core/src/{layout,windows}.rs` implement the earlier two-view chrome and window registry. The registry still refers to the layout module. No live GPUI owner was found using these public exports. Preserve the coordinate and size boundary tests during any transition.
- The extension store helpers in `zephium-webext/src/store.rs` still have tests. The product path uses `ChromeStoreTransport` in `zephium-update-transport`. Check downstream use of the public helpers before removing any surface. Preserve XML, signature, archive, hash and malformed-input cases.
- The old notes service, page-assist conversation code and map-driver alternate reader need an owner decision. The product watcher, consent checks and map qualification commands remain live.
- The legacy card types and UI modules in the inventory are deferred. The live shell projects its own scene, uses the new list parts and still depends on the motion primitives.

## Duplicates, single callers and comments

- The private filesystem tests in `namespace.rs` at 3835, 3857, 3878 and 4366 match the Windows cases at 178, 157, 136 and 70 in `namespace/windows_tests.rs`. Both operating systems must execute identity, quarantine, deletion-race and ambiguous-completion checks. The two agent evidence readers likewise each need their symlink refusal.
- Both blocker workers have `lock_until` and `worker_exit_proven_until` with three matching tests. These cover separate process lifetimes. Consolidate only if both paths still exercise the same failures.
- A native socket configuration test iterates over three unused principal names. The security assertions must stay. Verify distinct owners through the actual broker if extending it. The cadence test repeats the literal construction of a product constant. Preserve independent ordering and route behavior.
- Both ignored `answers_from_pages_that_were_read` tests serve a purpose. The product test uses saved pages with a local model or optional recordings (`workspace/run/flow_tests/fixtures.rs:131–201`). The host test calls `check_live_answers` on the live web (`cards/runs/network.rs:86–99`). Keep both. The host enables the product’s `test-support` feature. That explains why `tempfile` is both an optional dependency and a development dependency in `zephium-product`.
- One caller can justify a helper. The CLI wire builder, import snapshot owner, deterministic search clock and free-placement geometry each isolate a real contract. No whole test was confirmed to exercise only a third-party library.
- The historical actor and IPC explanation above `MIN_SIDEBAR_WIDTH` in `zephium-core/src/layout.rs:40–46` describes the prior owner. The comment on the old store writer should distinguish writing from reading. Long shutdown and socket notes document race and privacy constraints. Keep that rationale. No safe bulk removal of comments emerged.
- The `ipc-types` features in `zephium-core`, `zephium-agents` and `zephium-map-driver` have no activation in the reviewed workspace manifests and build scripts. The agent feature would enable it in `zephium-session-records`. Other core modules use `specta` unconditionally. The map driver’s `legacy-map`, shell’s `check-pages`, agent fixtures and diagnostic harnesses have actual build or qualification callers.

## Reproduction

Windows 11 Pro build 26300, AMD Ryzen 5 7500F, 32 GB RAM. Rust 1.100.0 and cargo-nextest 0.9.137. Node.js 24.18.0. The JUnit path below is the default when no target override is set. Commands below use a fresh checkout of the linked revision with the pinned tools available.

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
export CHANGED_DIRS='["*"]' RUST_TEST_THREADS=2 NEXTEST_TEST_THREADS=2
cargo fmt --all -- --check
bash scripts/lint-ui.sh
cargo run --locked -p xtask -- check-layers
cargo run --locked -p xtask -- bundle-cli
python -B scripts/ci/packages.py test
python -B scripts/ci/flaky-summary.py target/nextest/ci/junit.xml
cargo build --locked -p zephium-shell --bin zephium-shell
python -B scripts/ci/packages.py clippy
```

The commands above passed on this revision. The separate temporary app run used `USERNAME=Alex CARGO_BUILD_JOBS=2 bash scripts/check-app.sh` in a clean checkout. It recorded the interruptions described above. The UI lint reported 66 raw values against a baseline of 85 and zero new values. The dependency check covered 36 packages with eight temporary edges. No native macOS run, exhaustive feature matrix, downstream API audit or statistical estimate of flakiness is included. This report changes no code, tests, budgets or checks.
