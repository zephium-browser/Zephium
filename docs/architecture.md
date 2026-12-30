# Architecture

Zephium is a native Rust browser and work environment. The interface is drawn with GPUI; pages are system web views (WebKit on macOS, WebView2 on Windows). This document decides who owns what, in which crate, and how that is enforced. It describes the target. Section 7 is the path from `next` at `fef9c669d`; what is not yet true is marked **today**. Completed moves are marked in the table.

**Verdict on today's code.** The base is right and stays: the product types in `zephium-core::product`; one writer thread per profile (`ProductService`) with scope and revision checked inside the SQLite transaction and conflicts only for overlapping edits; the page engine and `zephium-page-surface`; the canvas and its pure model; the run service with its `Host` and `Checkpoints` ports and effects classified by the host, never by a page or model; outside-agent grants; a component crate with no product dependency. These were the three issues at the start of the migration.

1. **Window data and identity (moves 2, 3 and 5 complete).** The window reads the product worker's projection and submits edits. The product owns undo per workspace and reports the last removed workspace in each sidebar space. The shell keeps pending words and gestures until edits settle. Cards, pages, workspaces and spaces keep their typed product ids. Geometry and sidebar controls take the full 128 bits. GPUI opaque ids pair the key with a four-byte role. Canvas paint order follows the product's card sequence, and the sidebar follows workspace positions and canvas reading order. The host worker publishes shared values. Only the view knows what to do when an edit settles.
2. **Work belongs to the profile (moves 6a–c).** The host keeps resident pages, drives agent runs and starts scheduled workflows. A workspace change filters what the window receives. Downloads and search results still have window owners.
3. **Product ownership (move 4 complete).** `zephium-product` owns the profile writer and workspace logic. The host retains card services and the parked platform helpers. The former application is available at `before-1.0-removal`.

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
| `zephium-product` | The single writer of product truth, its records, run and answer logic, card placement, the pure authority rules | The engine, the network, windows, GPUI |
| `zephium-host` (`cards` and `contract`) | A running profile: live pages, runs, searches, downloads, prompts, settings, schedules; each window's scope and feeds; the door every change passes | GPUI, pixels, layout of screens, the component kit |
| `zephium-canvas-model`, `zephium-canvas` | Camera, culling, spatial index, the one layout function; the canvas element | What a card is, the product, the host |
| `zephium-page-surface` | Placing, clipping, scaling and focusing a web view in a GPUI window; the reveal acknowledgement | The product, why a page exists |
| `zephium-ui` | Tokens, materials, motion, controls, lists, sheets, the field and sidebar as plain view-models | Any Zephium crate; what a workspace or a run is |
| `zephium-shell` | Windows, menus, screens built from `ui`, one model entity per feed, interface-only state (hover, selection, focus, springs, drag previews) | The store, the product writer, the engine, the search client, any rule about what is allowed |

Dependencies point down only. Each rule is held by the compiler or a check, not by care:

- **Layers.** `cargo xtask check-layers` reads `cargo metadata` and a table of every workspace crate with its rank and allowed edges. It fails on an upward or sideways edge, on GPUI below the top row, on the kit outside `ui`, on a crate missing from the table, and when the list of known exceptions grows. See [the remaining exceptions](../xtask/layer-exceptions.txt) for each edge and its removal step.
- **The shell cannot reach around the host.** Its manifest lists only `core`, `host`, `ui`, `canvas`, `canvas-model`, `page-surface` and GPUI. A crate that is not in the manifest cannot be named, so the compiler refuses `ProductService`, `SqliteStore` or `WebviewEngine` in a screen. **Today** the window worker is in the host. Profile setup and fixture code can still reach the product service. The shell lists `engine`, `search` and both kit crates, and imports the kit in eleven files.
- **Main thread.** Calls that must run on it take `&MainThread`, a `!Send` token made once in `main`. The host has no blocking function at all.
- **Nothing is silently unhandled.** Matches on `CardKind`, `Ask`, `Outcome` and `Change` have no `_` arm; `clippy::wildcard_enum_match_arm` is denied in the modules that hold them. **Today** the worker explicitly excludes six kinds from ordinary card faces. Answers, agent sessions and workflow boards have their own views. Tables, objectives and artifacts still have no face.
- **One product in release.** Cargo features and environment variables never select product behaviour (**today**: `ipc-types`, `ZEPHIUM_SEARCH_ORIGIN`). Only `check-app` and `measure` remain, both for tools.
- **Look.** `scripts/lint-ui.sh` rejects raw colours, sizes and durations outside `ui`.

## 2. One owner for each truth

The owner is the only writer. The interface reads a feed and asks through `Window::ask` (section 3). The table includes target owners for later moves. **Today** native navigation uses scoped methods on the host’s main-thread token. The host samples scroll and zoom on hide and at quit. The product checks the document address.

| Truth | Owner | Interface reads | Interface asks | Refusal or failure | Crash and quit |
|---|---|---|---|---|---|
| Saved pages: address, title, scroll, zoom, signed-in or anonymous | Product store, written only by host `pages` from engine events | `canvas` cards | `Ask::Page(card, Navigate)` | Address not allowed: `Refused(Invalid)`, the field keeps the text | Restored from the store. At quit the host reads scroll and zoom from live pages first. A page's own back and forward list is lost (section 8) |
| Live views: the web views, loading, arrows, crashed, sound, picture | Host `pages`, one set per profile, keyed by `CardId` | `pages` feed; `Window::page` to place one | `Window::visible` (what the canvas wants live, in order); `Ask::Page` | Over the limit: the card keeps its picture. Renderer death: `gone` in the feed with one reload action | Rebuilt lazily from saved pages, never all at once |
| Spaces and apps | Product store | `places` | `Ask::Edit(SaveSpace, SaveApp, …)` | Same thing changed since the frame shown: `Refused(Stale)`, notice, nothing applied | Committed or absent. First-run seeding is one product transaction (**today** separate host writes during `Window::connect`) |
| Workspaces, Today, order, names | Product store; day change by a host timer | `places`, `canvas` | `Ask::Edit(CreateWorkspace, RenameWorkspace, Move, …)` | As above | As above |
| Cards, groups, connections, places | Product store. New cards are placed inside the transaction by one function in `canvas-model`. A card the person placed is never moved (guard in SQL) | `canvas` | `Ask::Edit(Open)`, `Ask::Place`, `Ask::Remove`, `Ask::Undo` | A refused drag returns with a notice | Undo steps are stored per workspace and survive both |
| Runs | Product store (task, checkpoint with generation) and host `runs` for the live driver. Lifetime is the profile's, never a window's | `runs` | `Ask::Run` | Not set up, busy, stale selection: `Refused`. Model or tool failure: the run's state in the feed, in words | Crash: resumes paused, with Continue. An action whose result is unknown is never replayed. Quit: pause and checkpoint inside the deadline |
| Answers | Product: the stored document and the one evaluator | `runs` (document with outputs). While a control is dragged, pure `Document::recalculate` | `Ask::Run(Adjust)` | Out of range: `Refused(Invalid)`, the control returns | Stored with the run |
| Workflows | Product stores the reviewed steps and results. The profile clock and manual playback share one execution slot with agent workflows. | `attention` for definitions and tasks, `runs.workflow` for playback and decisions | `Ask::Run(RunAsk::Workflow(…))` | Each outward step requires its own permission. Busy schedules stay due. | After sleep, catch up once per workflow. Firing times live for the profile session. |
| Search maps | Host `search` owns each running search and its laid-out geometry; the finished archive is in the product store | `searches` | `Ask::Search` | No search service: opens as a page and says so | The archive restores the map without the network. A search in flight is dropped |
| Settings | Browser store, typed by `core::preferences`; host `settings` | `settings` | `Ask::Set` | Invalid: `Refused(Invalid)`. No setting lives in memory only | Committed or absent |
| Downloads | Engine owns transfers, browser store their records; host `downloads` joins them | `downloads` | `Ask::Download` | Dangerous or insecure files are held until the person keeps or discards | Engine recovery resumes or marks interrupted; nothing opens by itself |
| Page permissions, sign-in, dialogs and file panels | Host page owner and window queue | `prompts` | `Window::answer` on the issuing foreground link | Hidden, expired or orphaned requests are denied | Never stored |
| Shortcuts and commands | `core::commands` plus overrides in settings, resolved once by the host | `settings.value.keymap` becomes GPUI bindings, menus and field commands; the host gives the engine its page-focus table | `Ask::Set(Bind / ResetKeys)` | Reserved or clashing key: `Refused(Invalid)` | As settings |
| Window state: frame, sidebar, shown workspace, open card | Host `Window`, stored per window id | Returned by `Profile::window` | `Ask::Show` | A scope the window may not enter: `Refused(Scope)` | Restored per window. Hover, menus, selection, focus, springs and drag previews are the interface's and are never stored |

## 3. The contract

**Today** `zephium_host::contract::Window::connect(&cards::Profile)` returns a link and its `Writer`. The host chooses the initial workspace, restores field drafts, checks reads and edits against the issued frame and follows product changes. A missed revision causes a fresh snapshot. External opens go to Today. At quit the host signals the drivers to pause before final position sampling. Driver checkpoints, `Writer::finish` and profile close share the quit deadline. On interrupted startup the host pauses unfinished agent tasks before issuing a frame. Continue checks both the journal generation and the in-flight action marker.

The live feeds are immutable latest values.

- `places` holds the sidebar space, spaces, ordered workspace rows, last removal, apps and known last visits. The host records a visit on leaving a workspace and on quit.
- `canvas` holds the current scope and workspace, shared cards, groups, connections, page addresses and positions, and file sizes. Card locations, workflow boards, pieces and search subjects remain here. A live or restored `SearchView` carries a shared `SearchPlaces`. The view measures text and pictures and passes a `SearchPlan` to `place`. The host keeps the latest plan and shares its `SearchMap` until the measurements change. `CanvasView::kept` joins saved pages and pictures by their parent search and result key, even after navigation. Earlier cards with only a search origin have no recorded key.
- `pages` maps resident cards in this workspace to shared address, title, loading, history arrows, sound, failure, crash and navigation state. The host sends pictures separately with the stage and navigation that produced them. Only GPUI surfaces and decoded display images live in the shell.
- `runs` holds shared run rows with state, plan, activity, page readings, requests for permission and the answer with its calculated outputs. The profile keeps live drivers and up to sixteen recent rows. Completed checkpoints share a 16 MiB payload budget. The most recently opened document stays visible even if it alone exceeds the budget. Opening an older answer loads its checkpoint. Workflow playback carries the workspace, step and single-use question id.
- `attention` holds tasks with workspace and space labels, knowledge in scope and workflows. A single query includes the profile’s latest twenty unseen results and twenty waiting runs, ordered by product revision. The window can request the picture referenced by an issued result. Page content and picture bytes stay out of this feed.
- `settings.value` holds typed preferences and a shared `keymap`. The catalog in `core::preferences` defines each type, default, platform and validation rule. `Ask::Set` goes to one serial profile owner. All windows see the confirmed value or the previous value with an error.
- `sites.value` holds the saved blocking switch, exceptions and grants. `SiteAsk::List` loads grants and `Revoke` checks the exact row again before changing it. The saved switch can precede native policy installation.
- `downloads.value.preferences` is read by asking for `Preferences`. Only `ChooseDirectory` may select a folder. `SetAskDestination` changes the per-download question. `extensions.value` carries the installed list and review state.
- `credentials` reports native capabilities and passkey approval. The foreground link offers saved-password suggestions through `Window::password_suggestions` only in the same native field and document. `updates` reports signed staging for an installed session. `Ask::CheckUpdates` settles when checking starts. Installation requires clean shutdown.
- `prompts.entries` contains current site questions for this window. `Window::answer` consumes the response directly on the foreground thread. Neither the queue nor a feed holds a password. `Window::credential` also requires this window’s foreground handle.
- `history`, `bookmarks`, `profiles`, `bringing` (what another browser or 1.0 has) and `memory` (what the field knows of pages) are asked with `Ask::History`, `Bookmarks`, `Profiles`, `Bring` and `Memory`. The door refuses a memory of another scope and profiles that did not come from the import. `Refusal::Said` carries an owner's own words to the window.
- `pending` holds each outstanding ticket, target and write state, failed words and the save warning. The words themselves stay with the editor and queue.

`Window::changes` wakes the shell. Once per frame `advance` takes the shared pointers and the latest product revision. Individual feeds keep the revision at which their content changed. The shell applies the frame before resuming the asking view. `Window::content` reads visible note and picture resources on demand. The shell keeps display helpers and ticketed gestures in `model.rs`.

The clock follows scheduled workflows in all spaces. A scheduled run uses the last run’s workspace if it is still active and undated, otherwise Today in that space. The clock reads the local date again on wake. It keeps only one missed occurrence and admits a run only after checking the stored workflow again.

Each ordinary profile also owns one watch reader. The person starts and changes watches with `Ask::Watch` and lists the current space with `Window::watches`. Agents propose a watch for approval. Place reads use the anonymous partition unless the person allows sign-in for that watch. Search and price reads stay public. The reader sleeps until the earliest deadline or a task change and has no timer when empty. Product commits the next deadline, bounded history and any new Today review together, rejecting a late reply if the generation or deadline changed.

The profile exposes the window link without a product writer. The app check and gallery can obtain a small fixture interface only on a throwaway profile. A window id stays with the issued frame and its queue. A run given the workspace can read cards up to the revision the person saw, plus its own new cards.

The following sketch shows the full target, including the services in moves 6 and 8 and window records in move 10. Product types come from `zephium_core::product`.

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
    pub fn visible(&self, main: &mut MainThread, wanted: &[CardId]);            // pages the canvas wants live, in order
    pub fn page(&self, main: &MainThread, card: CardId) -> Option<PageHandle>;   // None: draw its picture
    pub fn shown(&self, main: &mut MainThread, drawn: &[(CardId, NavigationPresentationId)]);  // reveal acknowledgement
}

pub type Feed<T> = tokio::sync::watch::Receiver<Arc<T>>;   // latest value only
pub struct Feeds {
    pub places: Feed<Places>,        // spaces, the space's workspaces, apps
    pub canvas: Feed<CanvasView>,    // workspace, cards: Arc<[Arc<Card>]>, groups, connections
    pub pages: Feed<PagesView>,      // per live page: address, title, loading, back, forward, gone, audible
    pub runs: Feed<RunsView>,        // per run: state, plan, activity, answer document with outputs
    pub searches: Feed<SearchesView>,// per search card: subject and its geometry
    pub attention: Feed<Attention>,  // tasks, what needs you, learned lines, workflows
    pub downloads: Feed<State<Downloads>>,
    pub prompts: Feed<Prompts>,
    pub sites: Feed<State<SiteState>>,
    pub extensions: Feed<State<Extensions>>,
    pub credentials: Feed<Credentials>,
    pub updates: Feed<Status>,
    pub settings: Feed<State<Settings>>,    // preferences and the resolved keymap
    pub pending: Feed<PendingView>,  // asks not yet settled, and those that failed
}

pub enum Ask {
    Edit(Intent), Undo,
    Page(CardId, PageAsk), Run(RunAsk), Search(SearchAsk), Workflow(WorkflowAsk), Download(DownloadAsk),
    Site(SiteAsk), Extension(ExtensionAsk), CheckUpdates, Set(SettingChange), Show(WindowChange),
}
pub struct Asked { pub ticket: Ticket, pub settled: oneshot::Receiver<Outcome> }
pub enum Outcome { Done(Done), Refused(Refusal), Failed(Error) }
pub struct Done { pub revision: Revision, pub card: Option<CardId>, pub workspace: Option<WorkspaceId> }
pub enum Refusal { Scope, Stale, Invalid, Busy, NeedsYou(PromptId) }
pub struct Pending { pub ticket: Ticket, pub target: Target, pub state: PendingState }  // Queued | Writing | Failed(Error)
```

- **Reading.** A feed value is immutable, shared, carries its revision, and holds no file bytes or note text; those come from `read` when a card is on screen. The host builds values on its own worker. A section that did not change keeps its pointer, and each card is its own `Arc`, so a commit that changes one card allocates one card. No patch type crosses the boundary: every `Card` carries `changed`, and a view finds what to redo by comparing with the revision it last drew. Ordered streams (run events, search results, download progress) are folded into state by their owner, never by a view, so a late or second window sees the same thing.
- **Asking.** `ask` only enqueues. A newer note edit, field draft, camera, placement of the same cards, page address or scroll position for the same document can replace its queued predecessor. The old ticket settles as `Refused(Superseded)`. A write in progress and an intervening ordered edit both stop replacement. The queue is bounded; when full, `settled` yields `Refused(Busy)` at once and the view keeps what the person typed. `settled` resolves only after the feeds have published that revision, so the asking view can act on the new card in its own callback. Everything unsettled is in `pending`; any view can show "not saved", and `Host::quit` returns what is left.
- **Optimistic display.** Three things may be drawn before they are saved, because the person's hand is on them: text in the editor being typed in, a card being dragged, the camera. Each is interface state tied to a ticket and dropped on its outcome: `Done` means the feed now says the same; anything else puts the confirmed value back with a notice, and an editor keeps its text marked unsaved. Nothing else is shown early. A new card, a removal, "sent", "running" and "done" come only from a feed.
- **Frames.** The shell holds one model entity per feed. A feed is applied at most once per frame, and the entity notifies only when the pointer changed, so download progress never redraws the sidebar. View-models for `ui` are cached per pointer. The canvas updates only cards whose `changed` moved.
- **Second window.** Each link has its own scope, camera, front card, drafts and save queue. The profile shares card revisions and a run book. A deliberate open transfers the live item and its navigation to a fresh native stage. Automatic previews cannot take it. Page prompts follow the item. A run waiting for a page goes to the most recently active window in its workspace, falling back to the last window in that profile.
- **Private window.** A new profile owns in-memory browser and product stores and an ephemeral engine partition. It has no history, scheduled work, run service or outside bridge. Closing it retires the native partitions and removes the temporary directory. Files the person downloaded stay. The development flag `--temporary` exercises durable storage inside a throwaway directory and uses an ephemeral engine partition. The host names only the ordinary startup profile for the agent’s page reader. Private windows never receive it. This opt-in expires on profile erasure or engine shutdown and grants no workflow or watch access.
- **Profiles.** Named profiles share a locked browser store and have separate settings, product writers, engine partitions and runs. Drafts are keyed by window slot, workspace and page. Existing drafts belong to slot zero. At quit, `session.windows` records each regular window’s slot, scope, camera, front card, display UUID and bounds relative to its work area. A missing display falls back to the primary work area. No native page state is serialized.
- **Tests and the gallery.** Contract values are plain data with public fields. The gallery and screen tests will hand `Places`, `CanvasView` and `RunsView` to the same screens through `Feeds::fixed`. **Today** behaviour tests and `examples/shots` open a real `Profile` on a throwaway directory. The example seeds the product service, uses stand-in pages and closes the profile before removing the directory. It also covers crowd sizes and slowed transitions outside the app check.

## 4. How a feature is added

A surface, with History as the example:

1. `zephium-host/src/history.rs`: the owner. Its `HistoryAsk`, its read (`impl Window { pub async fn history(&self, after: Cursor) -> Result<HistoryPage, Error> }`), its admission rule and its apply, all in this file, over the store port. Never through the 1.0 actor.
2. `zephium-host/src/contract.rs`: one line, `History(HistoryAsk)` in `Ask`. The compiler then demands the arms.
3. `zephium-core/src/commands.rs`: one `CommandSpec`. Menu, field, shortcut and page-focus key follow from it.
4. `zephium-shell/src/screens/history.rs`: the screen, from `ui`'s collection view; one arm in `screens::Screen`.
5. `zephium-shell/src/gallery/history.rs`: every state from fixed values.

A card kind: (1) the variant in `core::product::CardKind` and its record in `store/hub/product/canvas.rs`; (2) in `zephium-product`, how it is made, read, and what an agent may read of it; (3) `zephium-shell/src/cards/<kind>.rs` implementing `CardView` (far face, full view, open view, sidebar line) and one arm in `cards::view`; (4) its gallery states. The compiler names every other place, because no match hides it.

## 5. Agents and pages

- **One door.** `Profile::admit(caller, &ask)` in `zephium-host/src/door.rs` applies `zephium-product/src/authority.rs` to a window id, run key, authenticated client and grant, or workflow id. A caller and request without an explicit rule are refused. The door owns the profile writer and constructs the run, workflow and control services. Only the door holds the engine's page action handle. The shared engine can read a document but cannot dispatch a semantic step.
- **What each caller may do.** A person: anything in their window's scope. Zephium's agent: its run's workspace, the cards it opened or was given at the revision the person saw. An outside agent: what its grant names (space, change, pages, workflows), ended the moment the grant is. A workflow: its reviewed steps; a step that sends or changes stops unless that step was allowed.
- **Checked twice.** Admission decides; then, just before the native act, the host re-checks the document epoch, that the page is still shown, that the person has not touched it, and that the offer is under two minutes old. An effect class (`Local`, `Send`, `Publish`, `Pay`, `Delete`, `Irreversible`) comes from the host's own fresh reading of the page. Anything but `Local` asks the person, in plain words, once. A lost receipt is "unknown", never retried.
- **Page content is data.** Pages have no message channel to the application. Their text enters only through the isolated reader: bounded, refused on sensitive sites, with recognised secrets removed, and typed as a reading. A reading cannot become an `Ask`; only a model's tool call can, and it enters the door as `Caller::Agent`. Page-supplied strings are never command names, never opened without `navigation::is_allowed`, and never logged.
- **Outside agents use the same path.** An ordinary profile watches the Outside agents setting in What Zephium knows. The default is off. A temporary profile has no listener. A local command line or MCP client pairs for the current space with the person's approval. The setting persists. Grants end on revocation, disable or profile close. The worker checks the same grant generation again before committing or releasing content. Revocation interrupts a pending read, watch or workflow. Opening a second endpoint for the same identity fails.
- **Native dispatch.** The host pins the displayed document before asking. A fresh semantic reading must still resolve the target. A single-use guard checks the presentation, input serial, document, age and cancellation at the native handoff. On macOS this happens when the page pulls the action. On Windows it happens immediately before invoking it.

## 6. Performance rules

- **Main thread: layout, paint, input, applying feed values.** Never SQLite, files, network, image decoding, parsing results, model calls, a blocking receive or a lock held over I/O. **Today** `Shell::sync` compares card revisions and placement previews, replaces changed faces and updates the existing spatial index. Group outlines still use the full card list. Note edits share the editor rope until the host serializes it.
- **One redraw per frame per feed**, and none at rest: zero frames and zero processor time when nothing changes, held by `scripts/perf-report.sh` in the gate.
- **Nothing is made in paint.** The canvas places existing surfaces. Missing ones are requested on the next frame through `Window::visible` and attached with `Window::page`. After drawing, `Window::shown` checks the card, issued address and pending navigation against the resident document before revealing it.
- **Pages off screen are pictures.** Two live pages on a canvas besides the open one; thirty-two resident per profile; above ten, hidden pages are probed and discarded oldest first, never one that is playing, capturing, holding unsaved input or being used by a run. Memory pressure discards sooner. These are today's numbers; they change only by measurement.
- **Bounded memory.** Every queue has a length, every cache a byte budget and an owner whose end frees it: 12 MiB for queued and decoding page snapshots, 64 MiB of decoded card pictures per window, 18 MiB for search previews and 2, 1, 4 and 1 MiB for card, site, tuned and app icons respectively. Page snapshots are reduced to 960 pixels and other pictures to at most 1,600 pixels off the main thread. Workspace previews keep up to five sets of card faces at 2 MiB each. The field caches one scoped generation with at most 4 MiB of input. The resting page index keeps 64 KiB of identities. Page positions allocate working state only while resident. Eviction removes the oldest eligible payload first. These limits exclude live view state, temporary decoder allocations, allocator overhead and native surfaces. No intent carries file bytes: media enters the media store as a stream and is named by digest (**today** `Ask::Media` still takes owned bytes on import. The feeds carry no image buffers).
- **Waiting costs nothing.** No timer looks whether something happened. `zephium-host/src/moments.rs` waits for the next real time on the wall clock and for what the system reports: waking, a changed clock or time zone, the power source, the network and memory pressure. Whoever keeps something for a while asks for one look at its end. Short repeats are for work in progress only, such as an open question, a list that is being prepared or memory that stays short.
- **The window first.** It opens from its stored state at once; the profile connects behind it; no page loads before protection is ready.

## 7. The path

Each move lands alone with the application running. Moves on one line of the list can run in parallel: they own different files.

| # | Move | Deletes |
|---|---|---|
| 0 | Nothing a person did is lost (running as B3): combined and kept edits, one quit deadline, scroll and zoom preserved | Silent refusals |
| 1 | `xtask check-layers` with today's exceptions listed. `xtask` only; parallel with everything | — |
| 2 (done) | Use the product for edits, undo and throwaway screenshot fixtures. Sidebar restore reads removal order from storage | `Memory`, trait `Store`, preview branches, shell undo stacks and `arrange_cards` (the product refused its writes) |
| 3 (done) | Keep typed product ids through pages and host bindings. Pass 128-bit keys to canvas and sidebar, with separate keys for fixed rows | `Keys`, both translations and `Shell::local` |
| 4 (done) | Extract `zephium-product`, retain card services in the host, use core values for access removal and confirmation, and move step planning to `page-assist` | 1.0 application, composition, controller, transport facade, diagnostics specific to those crates and IPC |
| 5 (done) | Host window worker, scoped reads and asks, four feeds and per-ticket settlement | Shell `host/product.rs`, `host/saves.rs`, duplicate product types in `model.rs`, `After`, `Job`, `Update`, the per-commit state clone |
| 6a | Host pages by card, native attachment in the shell | Most of `shell/host/mod.rs`, `PageInfo` and the `Pages` trait |
| 6b | Profile drivers, scoped run feed and calculated documents | Event handling in `connect/agent.rs` and the evaluator in `answer.rs` |
| 6c | Profile clock and workflow playback | Window timer |
| 6d | Downloads | The join in `connect.rs` |
| 6e (host done) | Search geometry and stored result keys. The map view still needs to pass its measurements and use the keys. | Duplicate host layout. The map integration removes address matching. |
| 7 (done) | The door: `Caller`, `admit`, control server mounted per profile, writer private to the host | Three separate scope checks |
| 8 (settings and site prompts done) | Shared settings, keys and profile services. The collection view and other features follow separately. | Duplicate browser shortcut tables and `pull_questions` polling |
| 9 | Split the shell by screen and by card kind; the kit leaves its manifest. After the look lane | The `#[path]` includes, 2,000-line files |
| 10 | Window records, page transfer, private and named windows. Native verification pending on both systems | The single fixed window |
| 11 | Delete what 1.0 left, in the order below | See below |

The old code is available at `before-1.0-removal`. Use that tag when porting a feature.

| Crate | When and what |
|---|---|
| 1.0 controller, runtime, catalog, decision layer, connection brokers, composition, IPC and dedicated probe | Removed in move 4. The 1.0 reader still needs session records. `zephium-session-records` holds the shared types and the project reply size contract. The store uses a dependency alias to preserve its reader unchanged. |
| `import`, `updater`, `voice`, `notes`, `cli` | Kept outside the shell graph until reconnected. `update-transport` remains in use by blocker updates. |
| Former application | Removed in move 4. History, bookmarks and settings have host owners over the store port. |
| Former host adapters | Removed in move 4. `keymap`, `default_browser`, `login_item`, `diagnostics` and `data_export` stay for move 8. |
| `zephium-agentic` | After 6b: keep the model client, secret recognition and semantic page types (the last move into `engine`); delete controller policies and probes. Removes `engine → agentic` |
| `zephium-engine` | After the expired engine review is redone, not mixed with it: qualification harnesses and probes move to a crate outside the product; unused Work ports and the `agentic-browser` paths go |
| `zephium-store` | Last, and only after `product/migrate.rs` carries over what a 1.0 profile holds: the desk, agent-work, chat, old task and Work tables' code and the desk maintenance at startup. All migrations and the 1.0 reader stay for good. Removes `store → agents, agentic, private-fs` |
| `zephium-core` | With the store: old tab and desk state, `specta` derives |
| `map`, `map-driver`, `page-assist` | After 6e: keep query reading, result extraction, page identity, picture transport and the step vocabulary; delete map sessions, the legacy driver and the assistant conversation |

## 8. Where I am not sure

- **One engine, several windows and profiles.** `install` owns one dispatch queue and a root containing separate profile stores. The construction parent can change as windows close. Each page stage attaches to its own host view on macOS or window handle on Windows. The composition controller moves to the destination visual. Both paths need native verification.
- **A run with no window on it.** A signed-in read waits as “needs you” until the selected page is presented in an active window in the run’s workspace. `runs::Visible::wait_for_page` applies that rule. A stale selection or action still fails validation.
- **Quitting from the system.** The macOS delegate defers termination until the shared drain replies. On Windows the GPUI quit observer drives the drain synchronously, before GPUI clears its windows and starts its 200 ms timer. If Windows ends the session while GPUI is already borrowed, its fallback posts a quit message and the OS can terminate first. A failed drain leaves the session marker. Closing the last window keeps macOS running and quits on Windows.
- **Reveal.** That an address is on screen before its page is shown rests on a frame counter, not on a proven presentation. Settle with the hostile probe the migration plan describes.
- **Back and forward after restart**, and **which note is the truth** (product note records, or Markdown files through `zephium-notes`): both exist; neither is decided here.
- **Full frame costs remain unmeasured.** The two `one_move_cost` tests measure publication and spatial index work for 500 and 5,000 projected cards. One moved row is durable because the store caps placements at 4,096. `streaming_across_workspaces_and_recovery` measures switching, synthetic run updates with real product commits, and taking a frame on 500 stored cards. It excludes GPUI layout and drawing.
- **Windows.** Nothing here was run there.

### Private windows and failed opens

Private window scratch files live in the current launch's private directory.
Before opening a window, startup gives recovery of older directories two seconds
and reports incomplete cleanup once. [The security model](security-model.md)
describes the exit proof, Windows force attempt and bounded final save before
an unproven private close stops the desktop.

The launcher keeps the private window that opened it as its only destination.
The clipboard key still shows previously kept items. Private copies stay out
of history. Links open in that private window and fail if it has closed.
Ask, remote suggestions and learned choices are unavailable there.

The window request carries the originating window id. A private window opened from another private window follows the same named owner. The host keeps that owner open. The settings and site feeds are read-only projections in memory. The permission catalog carries the owner’s revision and only refusals. Moving a page transfers the request and its deadline, issues a new ticket in the destination and clears the old window’s prompt.

| Settings in the catalog | Private behavior | Reason |
|---|---|---|
| Appearance, Accent, Material, Motion, Language, Density, Contrast, Theme, CustomTheme, ThemeContrast, Tint, Font, FontSize, CodeFont, Sidebar, Width, resolved keys | Follow owner | Keep the same interface, accessibility choices and shortcuts. |
| Engine, Map, Shortcuts, CustomSearch, Zoom, Position, External, Close, CloseButton, SwitchOpen | Follow owner | Preserve search and page behavior without opening prior pages. External links still go to a regular window. |
| Proxy, ProxyAddress, Protection, Sleep, After, Memory, Exceptions, Blocked | Follow owner | Keep network safeguards, resource limits and site rules. |
| Startup, StartupPages, Home, NewPage, Archive, Models, Retention, Minutes, Goal | Defaults | No personal destinations, restored session, work preferences or time records. |
| Suggestions, History, Pip, Updates, Outside, Agents, Work, Screenshots, Notes, Tasks, Time, Track, Breaks | Off | Keep typing local, avoid surfacing private content elsewhere and leave background services with the named owner. |

| Owners in `Profile::prepare_inner` | Private behavior and reason |
|---|---|
| Settings, keys, proxy and icon routes | Follow the owner. Its public cards and private partitions resolve the same route. An unknown or retired id cannot create a view. WebKit updates existing stores. WebView2 refuses a different route while a matching environment is retained because it would keep using its original arguments. |
| Blocker, policy, lists, sites, controls | Share the compiled catalog, follow the owner’s enabled switch and site preferences, and install rules per partition. The catalog has no further level setting. HTTPS and referrer rules are fixed by the navigation and reader paths. There are no separate preferences for them. |
| Permissions, popup, app link and download decisions | Inherit denials only. No standing grants. Camera and microphone prompts require a live, visible document. Sealing the window withdraws them. Only persistent profiles take over earlier Windows decisions. |
| Browser store, product, profile registry, registration, window slots, saved state, partition, validator, retirement, media, bookmarks, zoom | Fresh local state to separate cookies, content and lifetime. The default zoom follows the owner. Site levels stay behind. |
| Downloads | Separate library. Explicit downloads survive closing. |
| Credentials, history, extensions, migration, updates, jobs, runs | Local empty owners with private access restrictions. No saved fills, visit recording, extension restore, imports, update session, schedules, run service or outside bridge. |

When a proxy script is unavailable, Zephium uses the manual proxy if configured or connects directly, as Windows does.

On macOS, WebKit connects to loopback on the person’s own computer directly, even with a manual proxy. Network.framework’s match and exclusion lists filter hostname suffixes and do not override this behavior. Failover remains off. WebView2 sends loopback through the configured proxy.

The primary process retains the shared store lock. Dropping a failed profile releases its registry reservation. A failed second open drains its writer, releases its slot and shuts down any newly joined profile. A new marker is removed after a clean drain or refusal before joining. A pre-existing interruption marker and an unconfirmed drain keep the recovery signal. Errors go to the requesting window, falling back to the last surviving window. With one profile the shortcut dispatches `ShowPersonMenu`. The sidebar still needs to handle it and offer explicit profile creation.

## 9. The case against this design

In two years the host is the crate that hurts. Everything that is neither drawing nor storage lands in it: history, bookmarks, settings, account, billing, extensions, import, updates. The old application reached 241,000 lines exactly this way. `Ask` grows with it, and every feature edits one enum in one file. The layer check cannot see inside a crate, so "owners do not reach into each other" is held by review alone: the one rule here that is discipline.

I keep the design, because splitting now would mean choosing seams for features that do not exist. The guard is the shape of an owner: one file or folder with its own ask type, admission and apply, reached only through `Profile`. When the host passes the size where its build slows the interface loop, an owner becomes a crate by moving a folder, and the layer check gains a rank for owners that may not depend on each other. Watch the host's line count and build time in the nightly report, and split at the first owner that needs a capability no other owner uses.

A second cost is accepted knowingly: reaching 1.0's features is slower than "connect the window to the existing services", because those services (see `crates/zephium-host/src/browser.rs` at the tag) are about fifty dispatches into the 1.0 tab actor, and starting it would bring back a second owner of tabs and spaces. Each feature gets a small owner over the store port instead.
