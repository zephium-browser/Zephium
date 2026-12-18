# Architecture

Zephium is a native Rust browser and work environment. The interface is drawn with GPUI; pages are system web views (WebKit on macOS, WebView2 on Windows). This document decides who owns what, in which crate, and how that is enforced. It describes the target. Section 7 is the path from `next` at `fef9c669d`; what is not yet true is marked **today**. Read from source only: nothing here was built, run or measured, on either system.

**Verdict on today's code.** The base is right and stays: the product types in `zephium-core::product`; one writer thread per profile (`ProductService`) with scope and revision checked inside the SQLite transaction and conflicts only for overlapping edits; the page engine and `zephium-page-surface`; the canvas and its pure model; the run service with its `Host` and `Checkpoints` ports and effects classified by the host, never by a page or model; outside-agent grants; a component crate with no product dependency. Three things are wrong, and this document exists to fix them.

1. **The window is a second product.** `zephium-shell/src/model.rs` repeats spaces, workspaces, cards, intents and operations with ids the window invents. A worker in the shell translates both ways, clones its whole state for every commit, and the view rebuilds every card face and the spatial index from it on the main thread. The root cause is small: the canvas and sidebar key by `u64` while real ids are 128-bit, so a translation table (`Keys`) grew into a model. The host then identifies cards by those window-made numbers.
2. **Work lives only while a window shows it.** A run ends when its window changes workspace (`Runs::current`). Scheduled workflows fire from a window timer, only while that window is in front, idle and on the canvas. Downloads, run events and search results are folded into state inside views.
3. **The product is a tenant in 1.0's crates.** Roughly ten thousand lines of `zephium-app` (`product`, `work_lead/workspace`, tests included) and five thousand of `zephium-host` (`cards`) are 2.0. The other 265,000 or so lines of those two crates, and the crates only they use, are the 1.0 application: never started, always compiled and linked.

## 1. The shape

```text
shell         windows, menus, screens, focus, motion                         GPUI
├─ ui         the look and every reusable control; only user of the component kit
├─ canvas → canvas-model      painting and input → pure geometry and layout
├─ page-surface               a web view inside a GPUI window → engine
└─ host       Host → Profile → Window: owners, feeds, the one door           no GPUI
   ├─ product     the writer, records, runs, answers, placement, authority rules   no engine, no network
   │  └─ store → core
   └─ capabilities: engine, search, workflows, blocker*, webext*, account, credentials,
                    agents, control, public-fetch, model client, import, updater
```

| Crate | Owns | Must never know |
|---|---|---|
| `zephium-core` | Ids, product types, validation, navigation and permission rules, the command registry, preferences. Pure. | Any I/O, runtime, toolkit or other Zephium crate |
| `zephium-store` | SQLite: the product database per profile, the browser database (history, bookmarks, settings, permissions, downloads), every migration and the 1.0 reader | Who is asking, pages, agents, the interface |
| capabilities | One mechanism each, behind its own types: web views, search client and map data, workflow record and replay, blocking, extensions, account vault, outside sessions, the control wire | The product writer's internals, each other (except the listed edges), the interface |
| `zephium-product` (new, from `zephium-app`) | The single writer of product truth, its records, run and answer logic, card placement, the pure authority rules | The engine, the network, windows, GPUI |
| `zephium-host` (cut down to `cards`) | A running profile: live pages, runs, searches, downloads, prompts, settings, schedules; each window's scope and feeds; the door every change passes | GPUI, pixels, layout of screens, the component kit |
| `zephium-canvas-model`, `zephium-canvas` | Camera, culling, spatial index, the one layout function; the canvas element | What a card is, the product, the host |
| `zephium-page-surface` | Placing, clipping, scaling and focusing a web view in a GPUI window; the reveal acknowledgement | The product, why a page exists |
| `zephium-ui` | Tokens, materials, motion, controls, lists, sheets, the field and sidebar as plain view-models | Any Zephium crate; what a workspace or a run is |
| `zephium-shell` | Windows, menus, screens built from `ui`, one model entity per feed, interface-only state (hover, selection, focus, springs, drag previews) | The store, the product writer, the engine, the search client, any rule about what is allowed |

Dependencies point down only. Each rule is held by the compiler or a check, not by care:

- **Layers.** `cargo xtask check-layers` reads `cargo metadata` and a table of every workspace crate with its rank and allowed edges. It fails on an upward or sideways edge, on GPUI below the top row, on the kit outside `ui`, on a crate missing from the table, and when the list of known exceptions grows. Today's exceptions go in on day one and only shrink: `store → agents, agentic, ipc, private-fs`; `engine → agentic`; `workflows → app`; `host → ` the 1.0 crates. It runs in the per-change gate, beside the boundary checks `xtask` already has.
- **The shell cannot reach around the host.** Its manifest lists only `core`, `host`, `ui`, `canvas`, `canvas-model`, `page-surface` and GPUI. A crate that is not in the manifest cannot be named, so the compiler refuses `ProductService`, `SqliteStore` or `WebviewEngine` in a screen. The host re-exports contract types only. **Today** the shell lists `app`, `engine`, `search` and both kit crates, and imports the kit in eleven files.
- **Main thread.** Calls that must run on it take `&MainThread`, a `!Send` token made once in `main`. The host has no blocking function at all.
- **Nothing is silently unhandled.** Matches on `CardKind`, `Ask`, `Outcome` and `Change` have no `_` arm; `clippy::wildcard_enum_match_arm` is denied in the modules that hold them. **Today** `Keys::card` filters six card kinds out of the canvas with `_ => return None` and three of them are tracked in a side table.
- **One product in release.** Cargo features and environment variables never select product behaviour (**today**: `work-runtime`, `ipc-types`, `ZEPHIUM_SEARCH_ORIGIN`). Only `gallery`, `check-app` and `measure` remain, all for tools.
- **Look.** `scripts/lint-ui.sh` rejects raw colours, sizes and durations outside `ui`.

## 2. One owner for each truth

The owner is the only writer. The interface reads a feed and asks through `Window::ask` (section 3); it keeps no copy it could act on.

| Truth | Owner | Interface reads | Interface asks | Refusal or failure | Crash and quit |
|---|---|---|---|---|---|
| Saved pages: address, title, scroll, zoom, signed-in or anonymous | Product store, written only by host `pages` from engine events | `canvas` cards | `Ask::Page(card, Navigate)` | Address not allowed: `Refused(Invalid)`, the field keeps the text | Restored from the store. At quit the host reads scroll and zoom from live pages first. A page's own back and forward list is lost (section 8) |
| Live views: the web views, loading, arrows, crashed, sound, picture | Host `pages`, one set per profile, keyed by `CardId` | `pages` feed; `Window::page` to place one | `Window::visible` (what the canvas wants live, in order); `Ask::Page` | Over the limit: the card keeps its picture. Renderer death: `gone` in the feed with one reload action | Rebuilt lazily from saved pages, never all at once |
| Spaces and apps | Product store | `places` | `Ask::Edit(SaveSpace, SaveApp, …)` | Same thing changed since the frame shown: `Refused(Stale)`, notice, nothing applied | Committed or absent. First-run seeding is one product transaction (**today** in the shell) |
| Workspaces, Today, order, names | Product store; day change by a host timer | `places`, `canvas` | `Ask::Edit(CreateWorkspace, RenameWorkspace, Move, …)` | As above | As above |
| Cards, groups, connections, places | Product store. New cards are placed inside the transaction by one function in `canvas-model`. A card the person placed is never moved (guard in SQL) | `canvas` | `Ask::Edit(Open, Place, Remove, …)`, `Ask::Undo` | A refused drag returns with a notice | Undo steps are stored per workspace and survive both |
| Runs | Product store (task, checkpoint with generation) and host `runs` for the live driver. Lifetime is the profile's, never a window's | `runs` | `Ask::Run` | Not set up, busy, stale selection: `Refused`. Model or tool failure: the run's state in the feed, in words | Crash: resumes paused, with Continue. An action whose result is unknown is never replayed. Quit: pause and checkpoint inside the deadline |
| Answers | Product: the stored document and the one evaluator | `runs` (document with outputs). While a control is dragged, pure `Document::recalculate` | `Ask::Run(Adjust)` | Out of range: `Refused(Invalid)`, the control returns | Stored with the run |
| Search maps | Host `search` owns each running search and its laid-out geometry; the finished archive is in the product store | `searches` | `Ask::Search` | No search service: opens as a page and says so | The archive restores the map without the network. A search in flight is dropped |
| Settings | Browser store, typed by `core::preferences`; host `settings` | `settings` | `Ask::Set` | Invalid: `Refused(Invalid)`. No setting lives in memory only | Committed or absent |
| Downloads | Engine owns transfers, browser store their records; host `downloads` joins them | `downloads` | `Ask::Download` | Dangerous or insecure files are held until the person keeps or discards | Engine recovery resumes or marks interrupted; nothing opens by itself |
| Prompts: site access, sign-in, certificate, file panel, page dialog, download, other app, agent action, outside-agent access | Host `prompts`: one queue; each has an id, origin, authority class and expiry | `prompts` | `Ask::Answer(id, answer)` | Dropped, expired or orphaned means denied | Never stored; all pending are denied |
| Shortcuts and commands | `core::commands` plus overrides in settings, resolved once by the host | `settings.keymap` becomes GPUI bindings, menus and field commands; the host gives the engine its page-focus table | `Ask::Set(Keymap)` | Reserved or clashing key: `Refused(Invalid)` | As settings |
| Window state: frame, sidebar, shown workspace, open card | Host `Window`, stored per window id | Returned by `Profile::window` | `Ask::Show` | A scope the window may not enter: `Refused(Scope)` | Restored per window. Hover, menus, selection, focus, springs and drag previews are the interface's and are never stored |

## 3. The contract

Everything the interface may name is in `zephium_host::contract`, with the product types from `zephium_core::product` (`Scope`, `Card`, `Intent`, `Query`, `View`, `Operation`, `Error`, `Revision`), which stay as they are.

```rust
pub struct Host;     // the process: one engine, the data root, the profile registry
pub struct Profile;  // one open profile: product writer, pages, runs, search, downloads, prompts, settings
pub struct Window;   // one window's link to one Profile; holds the Scope the host issued for it
pub struct MainThread(PhantomData<*const ()>);            // !Send; made once in main

impl Host {
    pub async fn start(root: DataRoot, dispatch: MainThreadDispatch) -> Result<Host, Error>;
    pub async fn profile(&self, which: Which) -> Result<Profile, Error>;   // Named(ProfileId) | Private
    pub async fn quit(self, deadline: Instant) -> Quit;                     // Clean | Unsaved(Vec<Pending>)
}
impl Profile { pub fn window(&self, id: WindowId) -> (Window, WindowState); }
impl Window {
    pub fn feeds(&self) -> &Feeds;                                          // read
    pub fn ask(&self, ask: Ask) -> Asked;                                   // change: never blocks, never drops
    pub fn read(&self, q: Query) -> impl Future<Output = Result<View, Error>> + Send;  // content on demand
    pub fn visible(&self, main: &MainThread, wanted: &[CardId]);            // pages the canvas wants live, in order
    pub fn page(&self, main: &MainThread, card: CardId) -> Option<PageHandle>;   // None: draw its picture
    pub fn shown(&self, main: &MainThread, drawn: &[(CardId, NavigationPresentationId)]);  // reveal acknowledgement
}

pub type Feed<T> = tokio::sync::watch::Receiver<Arc<T>>;   // latest value only
pub struct Feeds {
    pub places: Feed<Places>,        // spaces, the space's workspaces, apps
    pub canvas: Feed<CanvasView>,    // workspace, cards: Arc<[Arc<Card>]>, groups, connections
    pub pages: Feed<PagesView>,      // per live page: address, title, loading, back, forward, gone, audible
    pub runs: Feed<RunsView>,        // per run: state, plan, activity, answer document with outputs
    pub searches: Feed<SearchesView>,// per search card: subject and its geometry
    pub attention: Feed<Attention>,  // tasks, what needs you, learned lines, workflows
    pub downloads: Feed<Downloads>,
    pub prompts: Feed<Prompts>,
    pub settings: Feed<Settings>,    // preferences and the resolved keymap
    pub pending: Feed<PendingView>,  // asks not yet settled, and those that failed
}

pub enum Ask {
    Edit(Intent), Undo,
    Page(CardId, PageAsk), Run(RunAsk), Search(SearchAsk), Workflow(WorkflowAsk), Download(DownloadAsk),
    Answer(PromptId, Answer), Set(SettingChange), Show(WindowChange),
}
pub struct Asked { pub ticket: Ticket, pub settled: oneshot::Receiver<Outcome> }
pub enum Outcome { Done(Done), Refused(Refusal), Failed(Error) }
pub struct Done { pub revision: Revision, pub card: Option<CardId>, pub workspace: Option<WorkspaceId> }
pub enum Refusal { Scope, Stale, Invalid, Busy, NeedsYou(PromptId) }
pub struct Pending { pub ticket: Ticket, pub target: Target, pub state: PendingState }  // Queued | Writing | Failed(Error)
```

- **Reading.** A feed value is immutable, shared, carries its revision, and holds no file bytes or note text; those come from `read` when a card is on screen. The host builds values on its own worker. A section that did not change keeps its pointer, and each card is its own `Arc`, so a commit that changes one card allocates one card. No patch type crosses the boundary: every `Card` carries `changed`, and a view finds what to redo by comparing with the revision it last drew. Ordered streams (run events, search results, download progress) are folded into state by their owner, never by a view, so a late or second window sees the same thing.
- **Asking.** `ask` only enqueues. Asks for the same `Target` where only the newest matters (a note's text, the camera, one card's place, one page's address) replace the queued one. The queue is bounded; when full, `settled` yields `Refused(Busy)` at once and the view keeps what the person typed. `settled` resolves only after the feeds have published that revision, so the asking view can act on the new card without a continuation enum (**today** `After`). Everything unsettled is in `pending`; any view can show "not saved", and `Host::quit` returns what is left.
- **Optimistic display.** Three things may be drawn before they are saved, because the person's hand is on them: text in the editor being typed in, a card being dragged, the camera. Each is interface state tied to a ticket and dropped on its outcome: `Done` means the feed now says the same; anything else puts the confirmed value back with a notice, and an editor keeps its text marked unsaved. Nothing else is shown early. A new card, a removal, "sent", "running" and "done" come only from a feed.
- **Frames.** The shell holds one model entity per feed. A feed is applied at most once per frame, and the entity notifies only when the pointer changed, so download progress never redraws the sidebar. View-models for `ui` are cached per pointer. The canvas updates only cards whose `changed` moved.
- **Second window.** Another `Window` on the same `Profile`: its own scope, its own `canvas` feed, the same profile-wide values. A web view shows in one window at a time; the other draws its picture.
- **Private window.** `Which::Private`: the same code over a product database and an engine partition that exist only for that session, with history and durable grants refused at the store. No second model. (**Today** `--temporary` already does this with a throwaway directory.)
- **Profiles.** One `Profile` each, with its own writer thread, product database and partition, under one `Host` and one engine.
- **Tests and the gallery.** Contract values are plain data with public fields. The gallery and screen tests build `Places`, `CanvasView`, `RunsView` values and hand them to the same screens through `Feeds::fixed`. Behaviour tests open a real `Profile` on a throwaway directory. The only stand-in in the tree is for a web view, at the engine port. `Memory` and the `Store` trait are deleted: they serve one example (`examples/shots`) and cost twenty-one branches in the shipped shell.

## 4. How a feature is added

A surface, with History as the example:

1. `zephium-host/src/history.rs`: the owner. Its `HistoryAsk`, its read (`impl Window { pub async fn history(&self, after: Cursor) -> Result<HistoryPage, Error> }`), its admission rule and its apply, all in this file, over the store port. Never through the 1.0 actor.
2. `zephium-host/src/contract.rs`: one line, `History(HistoryAsk)` in `Ask`. The compiler then demands the arms.
3. `zephium-core/src/commands.rs`: one `CommandSpec`. Menu, field, shortcut and page-focus key follow from it.
4. `zephium-shell/src/screens/history.rs`: the screen, from `ui`'s collection view; one arm in `screens::Screen`.
5. `zephium-shell/src/gallery/history.rs`: every state from fixed values.

A card kind: (1) the variant in `core::product::CardKind` and its record in `store/hub/product/canvas.rs`; (2) in `zephium-product`, how it is made, read, and what an agent may read of it; (3) `zephium-shell/src/cards/<kind>.rs` implementing `CardView` (far face, full view, open view, sidebar line) and one arm in `cards::view`; (4) its gallery states. The compiler names every other place, because no match hides it.

## 5. Agents and pages

- **One door.** Every change, from anyone, is an `Ask` with a `Caller`: `Person(WindowId)`, `Agent(run Key)`, `Outside { client, grant }`, `Workflow(id)`. `Profile::admit(caller, &ask)` in `zephium-host/src/door.rs` decides with the pure rules in `zephium-product/src/authority.rs`: allowed, refused, or `NeedsYou` with a prompt. Only the door holds the product writer and the engine's action calls, so nothing can go around it. **Today** the same decision is made in three places (the shell worker, `runs::Visible`, `WorkspaceControl::target`); they share the writer but not the rule.
- **What each caller may do.** A person: anything in their window's scope. Zephium's agent: its run's workspace, the cards it opened or was given at the revision the person saw. An outside agent: what its grant names (space, change, pages, workflows), ended the moment the grant is. A workflow: its reviewed steps; a step that sends or changes stops unless that step was allowed.
- **Checked twice.** Admission decides; then, just before the native act, the host re-checks the document epoch, that the page is still shown, that the person has not touched it, and that the offer is under two minutes old. An effect class (`Local`, `Send`, `Publish`, `Pay`, `Delete`, `Irreversible`) comes from the host's own fresh reading of the page. Anything but `Local` asks the person, in plain words, once. A lost receipt is "unknown", never retried.
- **Page content is data.** Pages have no message channel to the application. Their text enters only through the isolated reader: bounded, refused on sensitive sites, with recognised secrets removed, and typed as a reading. A reading cannot become an `Ask`; only a model's tool call can, and it enters the door as `Caller::Agent`. Page-supplied strings are never command names, never opened without `navigation::is_allowed`, and never logged.
- **Outside agents use the same path.** The control server (command line and MCP) is mounted when a profile opens and turns each call into an `Ask` from `Caller::Outside`. **Today** nothing mounts it in the running application.

## 6. Performance rules

- **Main thread: layout, paint, input, applying feed values.** Never SQLite, files, network, image decoding, parsing results, model calls, a blocking receive or a lock held over I/O. **Today** every commit clones the snapshot twice and every note's text once on the main thread (`Shell::sync`).
- **One redraw per frame per feed**, and none at rest: zero frames and zero processor time when nothing changes, held by `scripts/perf-report.sh` in the gate.
- **Nothing is made in paint.** Paint places web views that exist; the host creates and discards them from `Window::visible`. **Today** the canvas painter calls `pages.open`.
- **Pages off screen are pictures.** Two live pages on a canvas besides the open one; thirty-two resident per profile; above ten, hidden pages are probed and discarded oldest first, never one that is playing, capturing, holding unsaved input or being used by a run. Memory pressure discards sooner. These are today's numbers; they change only by measurement.
- **Bounded memory.** Every queue has a length, every cache a byte budget and an owner whose end frees it: 96 MB of decoded pictures per window, pictures decoded off the main thread at no more than 1,600 pixels. No intent carries file bytes: media enters the media store as a stream and is named by digest (**today** `ImportMedia` carries up to 48 MB through two queues, and the window state holds every image's encoded bytes).
- **The window first.** It opens from its stored state at once; the profile connects behind it; no page loads before protection is ready.

## 7. The path

Each move lands alone with the application running. Moves on one line of the list can run in parallel: they own different files.

| # | Move | Deletes |
|---|---|---|
| 0 | Nothing a person did is lost (running as B3): combined and kept edits, one quit deadline, scroll and zoom preserved | Silent refusals |
| 1 | `xtask check-layers` with today's exceptions listed. `xtask` only; parallel with everything | — |
| 2 | Delete the preview store. `examples/shots` runs on a real throwaway profile with stand-in pages | `Memory`, trait `Store`, 21 branches, the shell's own undo stack, `arrange_cards` (it never worked on the real product) |
| 3 | Real ids everywhere: `canvas-model::Id` and `ui` row keys become 128-bit; host pages and bindings key by `CardId`. Touches `ui` key types: agree it with the look lane | `Keys`, both translations, `Shell::local` |
| 4 | Extract `zephium-product` from `zephium-app` (`product*`, `work_lead/workspace`, the model call, `work_sites`); cut `zephium-host` down to `cards` and what it uses; move two value types from `ipc` to `core` and step planning from `work-composition` to `page-assist`. Mostly file moves; do it when the other lanes have merged | From the build: the rest of `zephium-app` and `zephium-host`, and `agent-controller`, `agent-runtime`, `agent-provider-transport`, `agent-model-catalog`, `decision`, `mcp`, `github`, `notes`, `import`, `voice`, `updater`, `work-composition`, `ipc` |
| 5 | The `Window` link: the shell's worker moves into the host and publishes feeds; `ask`, `Asked`, `pending` | `shell/host/product.rs`, the rest of `model.rs`, `After`, `Job`, `Update`, the per-commit state clone |
| 6 | In parallel: (a) pages into the host; (b) runs and answers, with run lifetime moved to the profile; (c) workflow schedule and state; (d) downloads; (e) search geometry | (a) most of `shell/host/mod.rs`, `PageInfo`, the 30-method `Pages` trait; (b) the state machine in `connect/agent.rs`, `answer.rs`'s second calculator; (c) the window timer; (d) the join in `connect.rs`; (e) the second layout in `search.rs`, results found again by address |
| 7 | The door: `Caller`, `admit`, control server mounted per profile, writer private to the host | Three separate scope checks |
| 8 | Shared parts on the contract: settings and keymap from `core::commands`, one prompt queue, the collection view. Then features, one by one, as in section 4 | Both hard-coded key tables, `pull_questions` polling |
| 9 | Split the shell by screen and by card kind; the kit leaves its manifest. After the look lane | The `#[path]` includes, 2,000-line files |
| 10 | Window records, second window, private window, profile switch. After the engine trial in section 8 | The single fixed window |
| 11 | Delete what 1.0 left, in the order below | See below |

What happens to the old code. Tag the commit before move 4; 1.0 also remains on `main`. Port from there; do not keep a second application alive in the tree to borrow from.

| Crate | When and what |
|---|---|
| `agent-controller`, `agent-runtime`, `agent-provider-transport`, `agent-model-catalog`, `decision`, `mcp`, `github`, `work-composition`, `ipc`, `terra-macos-probe` | Deleted right after move 4. Nothing in the product document needs them |
| `import`, `updater`, `update-transport`, `voice`, `notes`, `cli` | Kept. They are capabilities (browser import readers, signed updates, dictation, Markdown files, the command line), out of the build until a host owner reconnects each |
| `zephium-app` remainder (`actor`, `shell`, `home`, `system`, `work_*`) | Deleted right after move 4. Its history, bookmark and settings logic is ported in move 8 as host owners over the store port |
| `zephium-host` remainder (`startup`, `browser`, `home`, `work*`, `page_assist`, `desk_agent*`, `control` mount) | Deleted right after move 4. `keymap`, `default_browser`, `login_item`, `diagnostics`, `data_export` are kept and rewired in move 8 |
| `zephium-agentic` | After 6b: keep the model client, secret recognition and semantic page types (the last move into `engine`); delete controller policies and probes. Removes `engine → agentic` |
| `zephium-engine` | After the expired engine review is redone, not mixed with it: qualification harnesses and probes move to a crate outside the product; unused Work ports and the `agentic-browser` paths go |
| `zephium-store` | Last, and only after `product/migrate.rs` carries over what a 1.0 profile holds: the desk, agent-work, chat, old task and Work tables' code and the desk maintenance at startup. All migrations and the 1.0 reader stay for good. Removes `store → agents, agentic, private-fs` |
| `zephium-core` | With the store: old tab and desk state, `specta` derives |
| `map`, `map-driver`, `page-assist` | After 6e: keep query reading, result extraction, page identity, picture transport and the step vocabulary; delete map sessions, the legacy driver and the assistant conversation |

## 8. Where I am not sure

- **One engine, several windows and profiles.** `zephium_engine::install` takes one parent window and one data root. 1.0 ran several profiles and mini windows on it, but through another host. Settle before move 10: two GPUI windows, each with a live page of one profile, then of two, on both systems.
- **A run with no window on it.** Runs become the profile's, but the agent deliberately reads signed-in pages only while they are on screen. Whether such a step waits as "needs you" or may proceed under a stated grant is a product and safety decision for the founder; the door makes either a one-place change.
- **Move 4 is not purely mechanical.** `webext::restore_cards` reuses a 1.0 actor command value, and `account` uses `zephium_app::work_models`. I traced the imports, not the compile. Settle by doing the move on a branch; the compiler lists the seams.
- **Quitting from the system.** GPUI gives quit callbacks 200 ms. `Host::quit` must run before `cx.quit()`, which the application controls for its own menu and keys; I did not confirm GPUI lets it delay a quit from the Dock or log-out. Settle by reading the platform quit path; it may need a small vendored patch.
- **Reveal.** That an address is on screen before its page is shown rests on a frame counter, not on a proven presentation. Settle with the hostile probe the migration plan describes.
- **Back and forward after restart**, and **which note is the truth** (product note records, or Markdown files through `zephium-notes`): both exist; neither is decided here.
- **Every cost in section 6 is reasoning, not measurement.** Settle with the performance report at 500 and 5,000 cards while a run commits.
- **Windows.** Nothing here was run there.

## 9. The case against this design

In two years the host is the crate that hurts. Everything that is neither drawing nor storage lands in it: history, bookmarks, settings, account, billing, extensions, import, updates. `zephium-app` reached 241,000 lines exactly this way. `Ask` grows with it, and every feature edits one enum in one file. The layer check cannot see inside a crate, so "owners do not reach into each other" is held by review alone: the one rule here that is discipline.

I keep the design, because splitting now would mean choosing seams for features that do not exist. The guard is the shape of an owner: one file or folder with its own ask type, admission and apply, reached only through `Profile`. When the host passes the size where its build slows the interface loop, an owner becomes a crate by moving a folder, and the layer check gains a rank for owners that may not depend on each other. Watch the host's line count and build time in the nightly report, and split at the first owner that needs a capability no other owner uses.

A second cost is accepted knowingly: reaching 1.0's features is slower than "connect the window to the existing services", because those services (`zephium-host/src/browser.rs`) are about fifty dispatches into the 1.0 tab actor, and starting it would bring back a second owner of tabs and spaces. Each feature gets a small owner over the store port instead.
