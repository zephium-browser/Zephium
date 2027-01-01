# Zephium security model

Zephium renders hostile, attacker-controlled code by design. This document describes
the guarantees implemented in the current tree, not planned product features. Clearly
labelled product-disabled contracts define additional gates that must hold before their
feature can be enabled; they are not current guarantees. If code and this document
disagree, the code is the evidence and the mismatch is a release blocker.

Zephium is a browser shell over OS WebViews. The application can harden its own
boundaries, data lifecycle, and native API surface, but it cannot turn WKWebView,
WebView2, or WebKitGTK into the same engine or promise controls that an engine does not
expose. In particular, a multi-process WebView is not automatically equivalent to
Chromium's full site-isolation model.

## Trust zones

1. **Rust/native process (trusted).** It owns authoritative application state,
   persistence, native windows, and the WebView lifecycle. A compromise here has the
   current user's OS privileges.
2. **Application WebViews (privileged, semi-trusted).** The `main` chrome and `panel`
   load bundled application assets and can invoke a deliberately small Rust command
   surface. Both are created as incognito/non-persistent WebViews so the application
   origin does not intentionally retain cookies, cache, service workers, or web storage
   between launches. An XSS in either view is still a security event; CSP and ephemeral
   storage are defense in depth, not reasons to trust its input.
3. **Tab WebViews (untrusted).** Raw Wry child WebViews render arbitrary web content.
   They receive no Tauri command bridge, no Wry IPC handler, and no Zephium custom
   protocol handler. The application injects fixed cosmetic CSS plus protected
   page-world bootstraps for discard-safety observation, bounded HTML extraction, and
   scripted-print denial. Those scripts expose no native bridge or application
   authority; all injected page-world code has exactly the page's trust level.
4. **Extension execution (unprivileged; managed ordinary profiles).** Ordinary startup
   attempts to restore the installed, enabled cohorts of persistent profiles through
   their managed native adapters. Successful native admission enables those cohorts;
   unsupported profiles, unavailable interfaces or failed admission keep them
   unavailable. Private and agent contexts do not inherit an ordinary cohort. Each
   installed extension uses one non-reusable native principal. Content scripts may run
   only in engine-provided isolated worlds scoped to that principal. Extension-owned
   background and UI surfaces do not inherit application-WebView privilege and receive
   neither generic Tauri/Wry IPC nor a generic custom protocol. Any enabled native
   registration must bind the profile, install, principal, and generation and never
   accept identity from a JavaScript payload; only capability-specific,
   permission-checked brokers may cross into zone 1. These are the current managed
   adapter boundaries. Platform admission and additional compatibility/provisioning
   paths remain separately gated and require platform-native qualification. A
   manifest-declared extension sandbox is
   not itself a fifth trust zone on macOS: the live WKWebExtension gate proves such a
   page retains its `webkit-extension` origin and `chrome` API, even when its extension
   URL is placed in an explicit `sandbox="allow-scripts"` iframe. A separate live gate
   proves the permitted replacement primitive: an authenticated content script fetches
   a public inert payload and instantiates it through a Blob-backed `allow-scripts`
   frame whose message origin is `null`, whose extension APIs are absent, and whose DOM
   is inaccessible to the parent. This separate sandbox-compatibility provisioning
   path remains disabled until its pinned package deterministically adopts that
   topology and its authenticated message
   flow passes hostile tests. Native naming, CSP text, or the `sandbox` attribute alone
   is never accepted as isolation evidence.

   The explicit macOS staging build uses an isolated bundle identifier and fixed
   embedded catalog transport for its additional provisioning/qualification paths.
   Extension
   action popups and settings views are native WKWebExtension surfaces with no
   application bridge. An options view admits only its exact extension origin;
   programmatic remote navigation is cancelled, while a user-activated HTTP(S)
   link may request one ordinary Shell tab through the bounded browser-request
   broker. Opening options consumes the existing popup-class native resource
   lease rather than allocating outside the process ceiling. If its WebContent
   process terminates, the weak navigation delegate schedules a later main-turn
   teardown and releases only the options owner whose exact context and
   WKWebView still match; a delayed callback cannot close a replacement.
   A same-principal `tabs.create()` request for an internal extension page uses
   a separate native extension-document host. The exact retained context and
   URL stay inside the controller delegate; Shell receives only a typed request
   to authorize the foreground profile, and `webkit-extension:` never enters
   the ordinary URL or persistence model. Presentation rejoins the context,
   principal, controller and the one foreground-extension resource lease before
   constructing a WKWebView from the context's own configuration. The bounded
   logical window/tab pair is visible only to that controller. Foreign
   principals, inactive or unselected configurations, invalid window/index
   targets, parent tabs, pinning, muting and reader mode fail closed. Internal
   navigation remains exact-origin only. A user-activated external link opens
   an ordinary Shell HTTP(S) tab; an allowed programmatic top-frame transition
   does the same and then retires the privileged extension page, while external
   subframe navigation is denied. Window close, renderer termination, context
   retirement and shutdown detach delegates on a later main-queue turn where
   necessary, balance WebKit close notifications and return the same lease.
   An opt-in compatibility receipt may select WebKit's nonpersistent document
   background for an authenticated module worker when the worker resource
   transport cannot complete. Manifest admission binds that environment into
   compatibility identity, and the transform retains no hidden `WKWebView`.
   The document receives only two service-worker-shaped failure facades: a
   frozen empty `clients.matchAll()` cohort, and native-messaging calls that
   disconnect or reject without resolving a host, serializing a payload, or
   contacting a process. Existing native-messaging functions make adaptation
   fail closed. The receipt discloses the missing WindowClient inventory,
   absent host, and callback denial without `runtime.lastError`; none of these
   facades grants native or page-world authority.
   WebKit's document-background fallback receives one additional native wake
   hint for an exact provisional top-level URL. The host first rejoins the
   physical view's event permit, current navigation epoch and canonical target,
   its profile partition, the complete published runtime fingerprint, and the
   exact retained native owner. It calls the public background-load API only
   when the authenticated manifest selected the document environment and
   WebKit reports injected content for that URL. Redirect replacement and
   per-view coalescing cannot move an old target forward. The hint grants no
   host permission, script execution, page-world channel, view allocation or
   persistence, and service-worker runtimes keep WebKit's native event path.
   Failure degrades the extension request without changing ordinary browsing.
   Native extension keyboard commands use no startup monitor. The observer
   exists only while a context is loaded, gives browser-menu accelerators first
   refusal, and accepts only the focused resident regular tab's WKWebView. It
   resolves every canonical context without executing, reauthenticates matches
   against published runtime ownership, and rejects collisions. An exact
   `_execute_action` match carries no geometry or native object across the
   engine boundary: Shell rejoins the current action revision and privileged
   chrome may return only its already-rendered browser-owned button rectangle
   through the ordinary action command. Actor revision ordering, a one-second
   gesture deadline, exact one-shot consumption, and the existing native
   revalidation prevent delayed or replayed shortcuts from minting popup
   authority. Monitor-removal failure poisons clean
   shutdown rather than leaving an untracked input observer.
   Extension page-menu integration runs only in Wry's native `menuForEvent:`
   callback for a controller-bound content view. The default `NSMenu` and
   extension `NSMenuItem` objects remain opaque; page context is never copied
   into Rust. Exact view/tab/runtime checks precede a fixed-cap merge, and the
   full submenu tree has identity, depth, count, and title-byte ceilings.
   Malformed or stale native inventory returns the unchanged default menu and
   poisons extension-controller integrity rather than presenting partial items.
   The opt-in long-duration alarm classifier uses only a Zephium-owned fixture
   and extension-local storage. It proves live `alarms.onAlarm` delivery, then
   verifies that current WebKit discards the next alarm when the exact context
   unloads/reloads before its deadline; this limitation is disclosed rather
   than repaired with a hidden view or an unbounded background worker.
   The native WebKit contract also exercises both sides of web-accessible
   resources from the same hostile product page: one declared dynamic script
   loads and executes, while an exact present-but-undeclared extension script
   is rejected and leaves no execution marker. A package file is never treated
   as page-readable merely because an isolated extension principal can derive
   its private URL.
   `unlimitedStorage` is product-prohibited on both native macOS grant schemas.
   WebKit exposes per-extension data-size records and deletion, but no quota
   setter; reactive inspection cannot prevent a granted extension from filling
   disk between observations. Feature-only probes retain the native permission
   enum for platform evidence, while product activation fails before removing
   WebKit's finite default quota.
   Manifest support for file URLs or private browsing does not imply product
   availability. The current management projection marks both unavailable and
   Shell rejects a forged grant selection before Store admission; those flags
   stay closed until their native data-isolation and execution gates pass.
   On macOS, three post-WebView contexts accept and read back an exact file
   match-pattern grant but do not execute their declared isolated script in a
   real local document. That negative live gate prevents permission metadata
   from being mistaken for usable file authority.
   A replacement adding required API/host authority or a new compatibility
   degradation cannot silently retire the old runtime. Shell retains an exact
   catalog-set/package/install/grant-bound review and gives chrome only an
   opaque echo token. Approval is freshly reauthenticated and Store advances
   package plus required grants atomically; optional, file, and private grants
   are never inferred from update consent. Closing the review leaves the old
   package live, and stale tokens cannot authorize a later replacement.
   Uninstall reauthenticates the stable Chromium identifier, retires matching
   runtimes, removes only that identifier's bounded WebExtension data record,
   and proves persistent readback zero before deleting the Store install. A
   timeout is not absence and prevents later management writes in the process;
   peer extension records are never included in the removal array.

The structural boundary between zones 2 and 3 is the most important application-owned
control. A tab is a separate raw WebView, never a navigation of the privileged chrome.
The boundary between zones 1 and 2 is caller-labelled IPC, Rust validation, and Tauri
capabilities.

Profiles are a **web-data privacy boundary**, not a separate OS principal or a defense
against a compromised Rust process, engine sandbox escape, or local account. Native
engine cookie/storage contexts are separated per persistent profile. History and the
favicon cache use per-profile databases, while the profile registry, settings, and
complete restorable session for all non-private profiles share `meta.sqlite`. There is
currently no application-level encryption at rest.

## Enforced invariants

Any change that breaks one of these invariants must fail review and release:

1. A raw tab WebView is built without privileged IPC or a content-reachable custom
   protocol. Page script cannot invoke Zephium commands.
2. `main` and `panel` are constructed at exact `about:blank`, receive all mandatory
   native hardening, and only then navigate to the bundled application origin. Debug
   builds additionally allow the exact local Vite origin. A bundled Windows first run
   serves onboarding from its own custom-protocol host, `zephium-onboarding.localhost`,
   which only `main` may load, and only until handover. It serves that exact document and
   the bundle's non-page files, the same bytes `main` already reads from its app origin,
   and no other page. The browser that replaces it is then a cross-site navigation;
   this is a memory measure, not an isolation boundary, and WebView2 does not guarantee
   a new renderer process for it. Other navigation is rejected.
   On Windows the same policy is installed on WebView2's separate subframe-navigation
   event, and the native launch of an OS-registered URI scheme is always cancelled.
   `main` and `panel` cancel it silently. Only a person's tab routes the request on,
   to Zephium's own app-link card, which names the app and asks; nothing opens
   without the person's answer.
3. Application-requested tab navigation is checked in core and again before the native
   load; page-initiated navigation is checked by Wry's navigation handler. Only `http`,
   `https`, and exact `about:blank` are allowed. URLs are limited to 8 KiB; credentials,
   reserved application hosts, `file:`, `javascript:`, external app schemes, and other
   `about:` pages are rejected. Explicit malformed or forbidden URL-like omnibox input
   (including local path-shaped input) is not converted into a search request, and the
   final percent-encoded search URL must fit the same native limit. Rust records a tab's
   URL only from the native committed-source observer, including same-document History
   API changes; a stale explicit-navigation failure cannot cancel a newer request.
4. Privileged commands authorize the Tauri-injected caller label and validate or clamp
   IDs, URLs, strings, and coordinates in Rust. The panel has no generic Tauri
   capabilities; the main view has only its required window controls. Rust projections
   are delivered directly to a fixed target label, so the panel cannot select the main
   view as a generic event-listener target. The macOS browser-credential query is
   main-only, on-demand, and reads authorization state without enumerating credentials
   or relying parties. Passkey authorization requires a trusted UI request, is
   process-single-flight, executes on the native main thread, and settles only to the
   fixed main label.
5. Raw content permissions are denied by the pinned Wry permission callback.
   Privileged and agent downloads/new windows remain denied. Human macOS and
   Windows tabs opt into the native download and new-tab brokers described below;
   Linux retains denial. No new window is forwarded to an unmanaged OS browser.
   Linux additionally cancels file-chooser requests from both raw and privileged
   WebViews. macOS raw foreground views opt into a native upload picker bound to
   the exact view/navigation and labelled with WebKit's initiating-frame origin;
   privileged and agent views retain file-selection denial. macOS also denies
   privileged media capture and device motion natively.
6. Both privileged WebViews are created with incognito mode and their platform-native
   store is checked to be InPrivate/ephemeral/non-persistent. That check and every
   platform hardening hook must succeed before bundled application assets or page script
   load, or startup aborts. Release WebViews have developer tools disabled; macOS also
   explicitly clears `inspectable`. Privileged responses receive a restrictive CSP plus
   `Permissions-Policy`,
   `Referrer-Policy: no-referrer`, and `X-Content-Type-Options: nosniff`.
7. Incognito profiles are excluded from session snapshots, history, and persistent
   favicon records. A private tab may keep its fixed-size favicon raster in process
   memory for the current run; the persistent store rejects an incognito profile again
   at its adapter boundary.
8. Shutdown is an ordered durability barrier: commands already accepted by the shell
   precede the final session snapshot and SQLite flush. A flush failure occurs before
   native shutdown is invoked and leaves the reusable shell component available for a
   host-controlled retry. The desktop close path is still terminal: the same eight-second
   deadline covers storage admission, durability, native teardown, blocker
   compiler/updater/service termination, acknowledgment, and UI exit, so an unproven
   flush exits non-zero instead of leaving an unclosable window. The blocker service
   passes that unchanged absolute deadline through its layers and gives each worker only
   the remaining duration; it does not restart the timeout per layer.
   Once native shutdown is invoked, a negative native result, rejected main-thread
   dispatch, unproved blocker-worker exit/join, or missing acknowledgment is likewise
   terminal. On Windows that outer deadline contains the separate five-second WebView2
   process-group proof plus bounded private-UDF removal. An unproven outcome is never
   reported as clean teardown.
9. Page-derived values remain untrusted and bounded before crossing into application
   state. Titles are stripped of control characters and limited to 512 characters, and
   HTML extraction has character and serialized-result limits. A Home map's results
   page is read the same way from a background tab of its own profile, only for the
   engine address its search names, and only while that document is still committed;
   the markup goes to the map host and is never logged or sent to the frame. The map
   reads the sites it lists through the anonymous public reader, which takes the
   Zephium or system proxy and refuses a setting it cannot follow. The Wry adapter accepts
   only primitive-string IPC and enforces a shared 64-KiB UTF-16/UTF-8 ceiling before
   constructing a Rust `String`; raw tabs have no IPC handler at all. Privileged local
   protocol requests independently cap method, header count/name/value/aggregate size,
   and stream at most 64 KiB of request body before invoking Tauri. Native engines may
   materialize their own request objects first, but Wry does not duplicate an oversized
   value into Rust. Favicon fetching and image decoding stay in the untrusted page
   renderer. Candidate scanning and polling are bounded, including at most one fresh
   pass after the exact document reaches load completion. Rust accepts only an exact,
   canonical 32-by-32 RGBA raster for the current navigation epoch and origin; chrome
   paints that fixed raster without parsing a page-controlled image container.
10. Linux is not a supported platform at launch: `run()` in `desktop/src/lib.rs` prints
    that Zephium isn't available on Linux yet and exits with status 1 before any
    runtime is touched. The Linux engine code stays in the tree and keeps the
    admission described here, but none of it is exercised by a shipped build. On
    Linux, browsing requires WebKitGTK 2.54.4 or newer. Older builds,
    odd-minor development builds, and unrelated major lines fail closed. A
    newer stable even-minor WebKitGTK 2.x line is admitted with a visible
    unreviewed-runtime advisory rather than a numeric-version kill switch.
    Every Wry context, persistent or ephemeral, is constructed with top-level
    cross-site process swapping enabled. The
    requested Web-process sandbox flag and the construct-only swap policy are read back
    and asserted before the context can own a WebView. Those properties alone are
    configuration invariants, not confinement attestation; no in-renderer or
    equivalent-credential filesystem probe exists.
11. On Windows, privileged native hardening requires `ICoreWebView2Environment10`, and
    every privileged or raw view requires `ICoreWebView2_18` so external URI schemes can
    be cancelled natively. Raw views additionally require `ICoreWebView2Settings7` to
    hide PDF Save, Save As, and Print controls. Construction fails unless WebView2
    confirms all three flags before navigation. Before any view is created, startup
    rejects every documented loader/browser-argument/channel and script-debugger
    environment override, including empty values, and the reported runtime must be a
    parseable Stable Evergreen build. A runtime below the reviewed security floor is
    admitted with an update-recommended advisory; preview-channel, overridden and
    unparseable runtimes are refused with a native alert and exit status 78. Startup
    aborts if privileged hardening cannot install; an individual raw view is rejected before its first load if any
    mandatory setting, navigation, external-URI, or process-failure handler cannot install.
12. On macOS, startup occurs before any WebView construction and refuses only an
    unsupported system: macOS older than 14, Safari older than major 26, or an
    unparseable version, with a native alert and exit status 78. The canonical
    system Safari bundle and the framework actually supplying `WKWebView` must have
    the expected identifiers. Supported releases below the reviewed Sonoma, Sequoia,
    Tahoe or macOS 27 recommendation (including Safari for that line), a Safari/WebKit build mismatch (typically Safari
    updated without a restart), and a newer stable OS/Safari major are admitted with
    an update-recommended or unreviewed-runtime advisory.
13. The content-policy lifecycle never treats absence as allow-all. Every profile must
    install an exact process-local generation—an explicit allow-all artifact while
    disabled, or a validated blocking artifact—before its first raw view/navigation is
    admitted. Compile and native callbacks are generation-checked; a replacement becomes
    authoritative only after native cohort installation succeeds. A clean failure may
    retain the exact previous generation, while an initial failure leaves raw navigation
    held. Unsupported or all-omitted rule sets cannot be published as enabled protection.

## Implemented controls

**Chrome/content wall.** The chrome and panel are Tauri-managed local-asset WebViews;
tabs are independently constructed raw Wry WebViews. No Tauri API is injected into a
tab. The privileged CSP has no remote script source, no object source, no form target,
and no release `unsafe-eval`. This reduces an application XSS's exfiltration options,
but its real blast radius remains the commands and data available to that caller. Both
privileged views request an incognito/non-persistent engine store; authoritative UI
state still lives in Rust and is persisted only through the validated store commands.

**Navigation.** Omnibox input is normalized by the core policy and every native load is
checked again. Explicit forbidden URL-like input is rejected locally rather than leaked
to the configured search engine; search expansion is bounded before admission.
Page-initiated top-level navigation uses the same allowlist. On Windows, raw subframe
navigation also uses that allowlist, privileged subframes remain on the app origin, and
WebView2's external-URI event is cancelled for every view. No blocked scheme is
automatically opened through the OS shell. A link for another application, a scheme
outside a fixed list that excludes content, script, file, share and handler schemes,
never loads in a tab. It goes to an app-link card on the tab that names the
application, and the host opens the application only after the person's answer. A
page that acts by itself with no registered application is ignored. A frame from
another site (WebKit's source frame, WebView2's `InitiatingOrigin`) is heard only when
the person clicked in it, and the card then names that frame's site rather than the
tab's. A WebKit subframe whose site cannot be named is refused. A link whose source
cannot be named at all (one reaching the new-window path, or a WebView2 origin that is
no site) is asked about with a card that names no site and never opens by a kept
answer. An Always allow answer is kept per profile, canonical site origin and scheme in
the profile database (`app_link_sites`, profile migration 41, at most 512) and listed
under Links to apps in Site settings; a private profile keeps it in memory until the
session ends. Human macOS/Windows new windows require
native user-activation admission and become host-owned tabs as described below. The
one exception is a site the person allowed to open pop-ups, from the blocked-pop-up
card or Site settings: its canonical origin is kept in the profile database
(`popup_sites`, at most 512) and never for a private profile. On Windows a request
from a document committed at that origin is admitted without a click. On macOS WebKit
blocks script windows itself, so the host opens WebKit's
`javaScriptCanOpenWindowsAutomatically` gate on a view only while its committed
document is an allowed origin, and while the gate is open it believes a request only
when that is still true, reading the gate from WebKit because a native popup shares
its opener's preferences. The per-second burst limit still applies.
Back, forward, and stop use native WebView operations instead of page-overridable
JavaScript history/window calls. Native URL/history observers are mandatory on all three
platforms. They deduplicate bounded state and close the view if an engine source escapes
the URL policy, so chrome never presents a pre-navigation URL over a forbidden document.

**Permissions and downloads.** Permissions routed through Wry's permission
callback are denied in every agent, Work, extension and privileged view. Display
capture uses separate native paths: ordinary human OS-picker consent is not a
camera/microphone grant, and a deny callback alone does not prove agent display
capture containment. That boundary still requires native qualification. Ordinary
human tabs are the only exception. On Windows, a location request from a
human card follows the document across windows. The requesting origin must match
the committed site. Private and public-preview cards, hidden pages and saved
refusals cannot grant access. An explicit one-time grant also requires the same
live document, the current permission catalog and the current foreground window.
The answer is never saved in the native profile. Camera and microphone use
deferred requests with native saving disabled. New remembered choices live in
the profile catalog. Before admitting pages on first open of a persistent Windows
profile, Zephium copies each older native camera and microphone decision into
the catalog, preserving a denial on either side. Each write precedes its
native reset to Ask. Verification precedes the completion marker, so an
interruption replays safely. First requests wait for the foreground page or
the live card with the keyboard. Windows holds up to four waiting native
requests per view, bound to the committed document. Other requests from
the foreground tab of the foreground window for clipboard read, MIDI system-exclusive messages, sensors, local fonts or multiple automatic
downloads go to WebView2's own origin-labelled prompt (`PermissionResponse::Prompt`).
File-system access, window management, autoplay and unknown kinds stay denied. Only
the person's answer to that prompt is saved, in the WebView2 profile of a non-private
tab (`SetSavesInProfile(true)`); a denial the handler itself sets, including every
background or hidden request, is never saved, and private tabs save nothing. A saved
answer then applies without the event being raised, as in Edge, so it also covers that
origin's background tabs. Agent and Work views use their own named WebView2 profiles
(`agent-…`, `work-…`), so they never inherit a human tab's saved answers. New notification
requests require the installed handler, a matching committed origin and a
foreground window at both question and acceptance. Wry disables native saving
for this deferral. In `host/notices/win.rs` the handler marks
`NotificationReceived` handled before checking the current HTTPS origin and
navigation epoch. The handler closes stale events. This does not revoke a
previously saved native decision. On macOS, Zephium replaces Wry's
permission callback with a browser-owned broker that is on by default (the
`macos-page-permission-prompts` desktop feature). It uses WebKit's structured
security origin for camera and microphone and, for geolocation, WKUIDelegate's
geolocation callback (public on macOS 27, the underscored spelling of the same
selector before it; WebKit calls either only when the delegate responds to it). Agent,
extension and privileged views do not install the broker and deny geolocation. The
bundle declares location usage and the hardened-runtime location entitlement;
CoreLocation still asks the person once for Zephium itself. The broker retains the
native completion on the main thread, and binds it to the
exact profile, item, physical view generation and committed navigation. It admits only
the focused resident tab, loads no catalog at startup, serializes one browser-owned
prompt, and has independent exact Shell, navigation, close/retirement, 25-second Shell
and 30-second native timeout paths. Malformed origin data, unsupported capabilities,
overflow, stale identities, callback panic, navigation, focus loss, window hide and
shutdown all deny. The two answers apply to the open document unless the
person selects Remember. Only an explicit remembered answer is written to
the profile's revision-checked page-permission catalog. A saved refusal
blocks a combined request and both permissions must be granted for a saved
allowance. Private profiles never read or write this catalog. A document
can renew a granted device in the background. The exception is bound to the
view, origin and committed document, never to the next page or to a different
kind of device. Stopping capture clears document grants and cancels pending
device requests. A saved refusal still applies. Restarting each device in
that document requires a fresh answer even with a saved allowance. Muting
preserves the grant. Screen sharing still requires the system picker.

On macOS capture indicators observe macOS capture indicators observe native Active/Muted
state and stop the exact resident document through WebKit; provisional navigation
does not hide ongoing capture. WebKit has no public equivalent for display
capture. WebView2 can veto a screen request before the picker but gives no
equivalent verified capture state. The browser observes main-frame media
tracks for screen sharing and for camera and microphone on Windows. These
untrusted hints can miss bypasses and lost tracks. Windows frame grants
and frame screen requests leave an unknown sign until navigation, including
when a picker is later cancelled. WebKit reports native camera and microphone
state across frames. For screen sharing, a frame script can only flag a
successful picker to the top document. This page-world hint can be forged
or missed. These reports can only add uncertainty. They cannot grant
permission or confirm a requested stop. On Windows a separate host Stop
call checks the original ready-state getter immediately after stopping each
tracked live track, including clones. For main-frame camera and microphone
the original track counts must match the native grants for that view and
document. A lost reference, a new grant during Stop or an uncertain frame
prevents confirmation. This checks the tracked objects only. It cannot
attest hardware state or detect every bypass of the page-world hooks.
Unconfirmed stops offer to close the resident page. Packaged device-permission,
stop and iframe-lifetime checks remain required. Extension pages and offscreen documents deny media
capture. The bundle carries camera and microphone usage descriptions and the matching
`desktop/Entitlements.plist` entries; those grant no authority by themselves.
[WebKit requests system validation before its UI-client policy
decision](https://github.com/WebKit/WebKit/blob/main/Source/WebKit/UIProcess/UserMediaPermissionRequestManagerProxy.cpp),
so even a native Deny can first prompt or wait on device consent, and the
[mock-capture setting used by WebKit tooling](https://github.com/WebKit/WebKit/blob/main/Tools/MiniBrowser/mac/WK2BrowserWindowController.m)
is not a shipping WKWebView API. The feature-only loopback probe is therefore compiled
and linted in macOS CI but not executed there. On macOS, privileged views use a retained
deny-only UIDelegate for media capture, device orientation/motion and file selection;
optional dialog and popup methods are omitted so WebKit takes its cancel/no-dialog
defaults. Privileged responses deny ambient features through `Permissions-Policy`
where the engine supports each directive. Clipboard writes are allowed for the
privileged origin itself so explicit Copy controls can work; clipboard reads
remain denied. This policy is not applied to, or delegated to, page WebViews. A signed packaged
WKWebView/TCC check on the supported OS lines remains a release gate for the macOS
broker. Foreground human macOS tabs
use the native download broker described below. Foreground human Windows views
now opt into the WebView2 download adapter described below; privileged and agent
downloads remain denied (Linux code also denies them, but Linux does not start). Windows Attachment Services and Mark-of-the-Web
are implemented but await native Windows qualification. Linux also cancels privileged file-picker requests. Stable WebView2 exposes no supported file-chooser interception event, so a
raw Windows file input remains an engine-owned, user-selected native upload surface and
privileged Windows views have no equivalent native denial hook. This is an explicit
platform limitation, not a broker Zephium has implemented. Raw Windows views disable
browser accelerator keys and initially disable default context menus. Human views
re-enable native menus only after installing a bounded command allowlist and a
mandatory SaveAsUIShowing handler that cancels every Save As except the one the
browser itself requests with Save Page As (a gate open only while that call is in
flight, present only on views a person reads); privileged/agent views retain
menu denial and cancel every Save As. Native edit/copy, link opening and download save actions remain;
print, document Save As, sharing and unknown commands are removed. Built-in PDF
Save, Save As, and Print controls remain hidden before the first load. WebView2 likewise exposes no event that can cancel page-initiated scripted
printing. Zephium locks the page and `Window`-prototype print functions and wraps and
locks both `Document.prototype.execCommand` and the document's own `execCommand` before
any page-owned script. The wrapper coerces a command exactly once and delegates
other commands using that same primitive. In a regular foreground browser page,
`print` raises a host confirmation on both systems. A page may request this same
question directly. The request returns no approval to script. Only the person's
Print button can request the system dialog, bound to that visible navigation.
Privileged views keep scripted printing disabled. This renderer-layer
guard is defense in depth, not a native denial guarantee; packaged hostile-page testing
(including `window.print()` and `execCommand('print')`) and explicit acceptance or a
future native broker remain stable-release gates.

`HiddenPdfToolbarItems(PRINT)` hides WebView2's built-in PDF toolbar control; it does
not document a denial of embedded PDF actions. A PDF `/Named /Print` or clickable print
action can bypass the DOM guard through the PDF viewer. Until Zephium can disable or
broker the built-in viewer with a supported native API, packaged malicious-PDF testing
and an explicit risk decision are separate Windows stable-release gates. Zephium does
not claim that the current source tree denies this path.

**Local PDF pages.** A profile stores a local reference separately from the page
address. A fresh ephemeral view shows one file the person chose. On macOS WebKit
reads it itself, with read access to that file alone, and does not hold a large
one whole in memory; its `file:` address is accepted only by the view showing
it. On Windows a controller-specific resource response streams the open file.
A URL alone grants no file access. Neither adapter mounts a directory. Both
disable page JavaScript. The browser process has no sandbox and takes no
document apart: only the page's process and the system's thumbnail service do.
On macOS a file is called damaged when the viewer stays one flat colour and
that service has no picture of it; on Windows the viewer says so itself. This setting gives no assurance about actions internal
to the native PDF viewer. Links reported as user clicks can open ordinary web
pages. Native PDF scripts, attachments, form submission and launch actions need
packaged tests on both platforms. A local copy contains the original file.
A focused viewer records only an edit revision for typing, paste or cut.
Leaving asks about that revision. Mouse-only changes can go undetected.
A saved copy preserves the source quarantine attribute or zone stream.

**Human native new tabs.** On macOS and Windows, native user-initiated links,
modifier clicks and script-created windows use the original native opener and
request. macOS disables automatic JavaScript windows in WKPreferences; Windows
requires NewWindowRequested.IsUserInitiated. Admission additionally checks the
source generation, navigation activity, presentation, foreground window, profile
lifetime, resource limits and a bounded burst of eight requests per second.
Raw page IPC cannot mint this authority. Unsupported URLs and construction or
adoption failures deny the request. macOS uses WebKit's supplied configuration
with a fresh per-view script controller; Windows uses the same environment and
profile and registers request filters after SetNewWindow, before completing its
deferral. The host never retries a POST/blob/navigation as a plain URL GET.

Rust owns each child through an exactly-once adoption lease. Abandoned adoption
retires the native controller. Foreground requests select their child only after
its exact committed-document presentation is admitted, and a newer user tab
selection cancels that deferred focus. Background requests keep the source
selected. The first native download chain has a one-shot, 30-second admission
allowance while its child is hidden; all destination consent and filesystem
checks still apply. Acceptance or terminal cancellation removes an uncommitted
transient child, including after a space switch. A child that committed a real
document is retained. Native script-close notifications only close host-owned
children; ordinary browser tabs remain host controlled.

macOS native image/link context-menu downloads use the optional private WebKit
`_webView:contextMenuDidCreateDownload:` callback to receive the original public
WKDownload. This is not a public API stability guarantee: supported macOS/WebKit
versions require native qualification, including the minimum OS. Without this
callback the browser does not synthesize a replacement network request. Native
context-menu wording is retained. A host-rejected new-tab request projects a
bounded popup-blocked status; popups rejected inside WebKit before delegate
invocation may have no host status event.

**Human file uploads on macOS.** Raw content construction opts into Wry's
native upload callback. The default remains denial before request metadata is
read. The engine retains one process-main-thread NSOpenPanel reservation, labels
it with the canonical HTTP(S) origin supplied by WebKit for the initiating
frame, and requires a live, presented, visible view in the key window before
opening it. WebKit owns input user activation and the original input/frame
association; Zephium does not infer authority from a recent generic click.
Single/multiple/directory modes come from native parameters. Selected NSURLs
stay native and are returned only to the original WebKit completion, with at
most 1024 selected entries and no filesystem paths in frontend IPC or storage.
A non-cloneable, non-Send responder cancels on drop. A unique request identity
prevents a late sheet callback from settling a newer request. Navigation start,
renderer exit, removal from the presented layout and view teardown cancel the
panel. Settlement rechecks the view permit, committed navigation, navigation
activity (including failed attempts), visibility and exact window attachment,
including after native sheet dismissal. There is no persistent filesystem grant.
The public pinned WKOpenPanelParameters API exposes selection modes but not
HTML accept filters; this adapter does not invent those filters with page JS.
Linux upload selection remains disabled; Windows selection retains the engine-owned
behavior described above. macOS human views opt into native WebKit file drops with
a 128-item bound, URL bounds, and document/presentation checks at entry and drop.
Privileged and agent views retain default denial.

**Website sign-in (HTTP authentication).** Tabs a person reads answer HTTP
Basic, Digest, NTLM and Negotiate challenges through a card under the address
field; agent, extension, bootstrap and privileged views keep cancelling every
challenge, and client-certificate selection stays cancelled everywhere. Only a
challenge whose protection-space scheme, host and port match the tab's in-flight
or committed main-frame address asks; subresource and cross-origin challenges are
cancelled. A proxy challenge asks and is labelled as the proxy; WebView2 names
only the address that asked, so it is one only when that plain-http address is the
profile's chosen proxy or one the system has named. What the person types for a
proxy in an ordinary profile is also kept in memory for this run, so the browser's
own requests can pass the same proxy; it is never stored or logged, and is dropped
as soon as the proxy refuses it. The prompt carries a per-view request id,
the host, whether the connection is plain http and whether an earlier attempt
failed; the server's realm text is never read. The native completion (WebKit's
completion block, WebView2's deferral with Cancel set first) stays with the
exact view; at most one waits per tab, a newer challenge cancels it, and
navigation start, commit or failure, view close, discard, renderer exit and a
five-minute deadline cancel it. After three wrong passwords the next challenge
is cancelled without asking. Credentials travel once from the card to the
engine in memory wiped on drop, are never logged, persisted or projected, and
reach WebKit as a session-only `NSURLCredential` or WebView2's response user
name and password; an empty username cancels so WebView2 cannot fall back to its
own dialog.

**Certificate errors.** A refused server certificate keeps the engine's hard fail.
The error page says whether it expired or is not valid yet, is not trusted
(self-signed or unknown issuer), names another host, was revoked, or other; macOS
classifies by evaluating a copy of the presented chain with network fetches off, so
it never waits on a page-chosen URL, Windows from WebView2's error status, and
no native error text is shown. Only an https address whose host is loopback, an
RFC 1918, CGNAT, ULA or link-local literal, a single-label name, or under `.local`,
`.lan`, `.internal`, `.home.arpa`, `.test` or `.localhost` gets "Continue (unsafe)",
behind Show details and a warning; public names, including lookalikes such as
`local.example.com` or `192.168.1.1.nip.io`, never do. Continuing records an
exception keyed by scheme, host, port and the SHA-256 of the leaf the engine itself
refused (chrome never supplies it), in memory for that profile only until quit;
private-profile exceptions never reach another profile and are dropped, with
WebView2's remembered decisions (`ClearServerCertificateErrorActions`), when its
session ends. On macOS a server-trust challenge is accepted with that trust only
when the exception matches the presented leaf and system evaluation still fails;
otherwise default handling applies. On Windows a matching leaf gets AlwaysAllow and
anything else stays Cancel. WebView2 remembers AlwaysAllow per host and certificate,
so another port on the same host with the same certificate may load without asking
until the exception is dropped. A page from an excepted origin keeps a warning
glyph in view at the end of the address field, and its site panel says the
certificate is not trusted. Agent, extension and bootstrap views are built
without exceptions and keep the hard fail.

**Human downloads on macOS.** Raw human views explicitly opt into a WKDownload
broker; the native network request retains its WebKit profile, cookies, POST body,
and blob ownership. No URL is replayed through a separate HTTP client. At most
eight transfers run; an accepted transfer survives source-tab closure. Destination
panels share the main-thread upload reservation. Pending decisions are bound to
the initiating view, navigation activity, intended presentation and key window.
A direct attachment response may arrive before a document commit; that download
intent does not grant permission to reveal page content.

Rust owns transfer state, bounded profile history and native paths. The trusted
UI receives typed metadata and issues ID-scoped actions. Private-profile records
remain in memory. A clicked download saves straight to the Downloads folder by
default; asking for a destination first is an opt-in preference. A native directory
selection records its filesystem identity before automatic saves are permitted.
Same-volume private staging is journaled before native bytes are admitted.
Publication applies and checks quarantine, synchronizes the file, and uses an
exclusive rename with collision suffixes. Open/Reveal verify the recorded file
identity; interrupted staging cleanup requires the original directory receipt
and removes only the fixed payload and empty staging directory. Shutdown and
profile erasure drain native cancellation, filesystem work and Store replies.
Recovery marks abandoned transfers Interrupted; it does not claim resumability.
Migration 21 separates cleanup ownership from visible history, so forget/pruning
cannot discard a pending receipt. Startup enumerates active and deletion-pending
profiles without a history view. Recovery is paged, profile-scoped, identity-checked
and retriable. Tombstoned profiles permit only internal cleanup and terminal saves.
Private receipts stay in memory and drain on orderly closure; abrupt process death
can leave an incomplete hidden staging directory at the selected destination.
Quarantine is OS provenance, not malware scanning.

**Human downloads on Windows.** The adapter retains the original WebView2
DownloadStarting event/deferral and operation. Default cancellation and hidden
native download UI precede host admission. Cookies, POST bodies and blob/data
payloads remain native. Pending destination selection requires the exact live
view/navigation/presentation and foreground parent. The default saves into the
system Downloads directory; a custom directory requires its picker-issued identity.
The optional ask-first preference opens the native save dialog. A page's second
automatic download asks through WebView2's multiple-automatic-download prompt
described above, and every download it admits still passes this adapter. Once the
site is allowed, this admits a download from a foreground document without claiming
initiating-frame activation, which DownloadStarting does not expose. HTTP origins
are displayed without URL secrets; origin-less data downloads label their top
page origin as context, not an initiating-frame assertion.

Directory handles pin canonical ancestors; the WebView2 destination uses verified
ordinary Win32 spelling because verbatim paths fail in its download writer.
A protected staging DACL admits only
the current user and SYSTEM. File identities retain all 128 Windows file-ID bits.
Publication invokes Attachment Services with the proposed filename/source origin,
requires an Internet zone stream, flushes the payload and moves it without a
replace/cross-volume-copy flag. Protection failure cannot produce Completed.
Recovery never recursively deletes and refuses an open native writer. Uncertain
shutdown preserves the writer PID plus creation time and its durable receipt.
Closing the logical tab revokes page authority, hides/disables scripts and parks
the retained controller at about:blank until its transfer ends. Native process
exit proof joins download drain during shutdown/profile retirement. These Windows
paths have been cross-checked, not yet qualified on a native Windows runtime.
See [Windows qualification and implementation notes](file-workflows-windows-qa.md).

**Site download permission.** On macOS and Windows a site needs the person's
permission before it may save files. Decisions are kept per profile and canonical
top-level site origin in the profile database (`download_sites`, at most 512 sites;
1 allows, 0 blocks, no row asks). A private profile never reaches the store: an Allow
lasts only until the private session ends. The engine keeps a mirror per profile. At
admission a blocked site's download is refused before any record exists. For a site
with no decision the native download is held (on macOS before its destination is
chosen, on Windows on the existing `DownloadStarting` deferral) and the shell shows a
card under the address field with the file name. Allow keeps the site allowed; Not
now cancels that download only. Further downloads from the same tab and site join the
waiting card, and a different request while one card waits on that tab is cancelled.
The wait ends after five minutes, when the page that started it navigates away or its
view goes (switching to another tab does not end it), or when another card (a sign-in,
an app link, a blocked pop-up, a hung page) takes the slot, which refuses the download.
An Allow that arrives after the wait, or for a site blocked while the card waited, is
taken as Not now and keeps nothing. Each card answer carries the per-tab serial of the
request it showed, and the shell refuses one that does not match the request waiting. Block is set from Settings ▸ Privacy ▸ Site settings
or the address field's site panel. Downloads the person starts from the browser itself
(WebKit's context-menu download, WebView2's Save link/image as, extension downloads)
skip the question. A download that a native new tab starts at once is asked about on
the tab that opened it, keyed by that tab's site.

**Downloads nobody clicked.** On macOS 15.2 and later a download that WebKit does not
report as user-initiated (`WKDownload.isUserInitiated`) is confirmed on the same card
even on an allowed site. The card says the site wants to download a file and that
nothing the person clicked starts it; the choices are Download and Cancel, and the
answer is never remembered. A download from a cross-origin subframe
(`WKDownload.originatingFrame`) that nobody clicked in is refused outright. macOS 14.0
to 15.1 have neither API, so neither check runs there: the download is keyed to the
tab's site, a site with no decision still gets the site question, and every download
not just allowed on that card goes through the save sheet, which names the file and
its folder before anything is written. Refusing every unattributed download there
would refuse them all. On Windows
`DownloadStarting` reports neither the click nor the frame, so the site permission is
the guard there, together with WebView2's multiple-automatic-download prompt.

**Held downloads.** A download of a type that can run, install or carry a script or
macro (programs, installers, disk images, help, shell and installer formats, macOS
location files) is received in full and then held, not placed among the person's
files, until the person chooses Keep or Delete. The list is `is_dangerous_file`. A
download whose response URL (macOS, after redirects) or download URI (Windows) is
plain `http` to a host outside the person's own network, or on macOS cannot be read, by the same local-host rule
as certificate exceptions, is held the same way, and the card says the file came over
a connection that isn't encrypted. The record stores that flag only when it is true.
A hold is a prompt, not a scan, and no download reputation check runs on macOS.

**Profiles and storage.** Persistent profiles use distinct native engine data
partitions: profile paths/contexts on Windows and Linux and named WKWebsiteDataStore
identifiers on macOS. Windows also reuses one WebView2 environment per profile rather
than spawning an unrelated browser process group for every tab. SQLite runs in WAL
mode with `synchronous=FULL`; every opened connection also enables SQLite's defensive
mode and cell-size checking, disables trusted-schema behavior and double-quoted string
literals, and keeps temporary storage in memory. The complete restorable non-private
session is committed as one meta-database transaction. History is capped at 50,000 rows
per profile and the favicon cache at 1,024 origins per profile.

**Upgrade from 1.0.** Stable keeps the OS registration. Databases, notes,
settings, control endpoints and application secrets stay separate. Review and
confirmation each copy a fresh snapshot into private staging. The owner checks
the source directory identity, profile IDs and counts again before publishing.
The registry, report and extension suggestions commit together. The journal
tracks file identities including the notes directory. No old extension package,
access grant, script or authority to clean up a download is imported.

The packaged stable shell tries to reserve the launch endpoint of 1.0 before restoring
shared profiles. The lockfiles for v1.0.3 through v1.0.5 pin single-instance
2.4.2. These releases do not use a file lock. Once acquired, the 2.0 receiver lives
until process exit, through the last controller and browser process shutdown.
Debug and temporary runs never claim the released endpoint.

A build with the development identity goes on with its own folder from build to
build, and `launch::development()` is the one place that decides what differs.
On macOS it installs no credential identity, so every vault call fails closed
before the Keychain: its signature changes with each build, and the system would
ask for the login password. Saved passwords, own model keys and the account are
off, and what an earlier build saved of them is neither read nor changed. WebKit gets its page-cryptography key from `page-key` in the profile folder,
readable by this account only. The model and search origins are accepted only as
`http://127.0.0.1:8787`. Before any store opens, all databases are read for their
version: a newer one refuses the start, an older one is first copied to
`before-upgrade`, three copies at most and none older than 14 days at a start.
Clearing history of a site or a time, cookies, cache, site data, downloads or all
memories, and erasing a profile, remove every copy once the clearing succeeded.
A single visit, bookmark or file taken off a list stays in them until then.

On macOS check this user’s other applications with the same bundle identifier
and the 1.0 executable before and after binding `/tmp/app_zephium_si.sock`.
Only replace a refused socket owned by this user after checking its identity
again. Verify the peer UID and limit a frame to one second and 64 KiB.
On Windows create the hidden top-level `app.zephium-sic` window named
`app.zephium-siw` before publishing `app.zephium-sim`. An existing mutex
also means busy without a window. Only accept bounded WM_COPYDATA frames
with the 1.0 tag. Both transports accept only activation and HTTP(S) links
through the external navigation checks. Ignore working directories, file
paths and switches. The bounded launch channel supplies no agent authority.

Only a running 1.0 belonging to this user holds startup. Keep the ordinary
opening screen for the first two seconds, then offer retry and quit if a
new check still finds it. Retry automatically until it closes. On macOS
verify the process owner as well as the bundle and executable. Leave
another user’s socket untouched. On Windows check the session mutex even
if a matching window exists.

When the endpoint cannot be reserved and no such process is found, log
one path-free diagnostic and open all profiles normally. A later 1.0 may
then start independently and use the same site data concurrently. Even
with the guard there is a short race during simultaneous launch. In
particular, 1.0 can unlink a new socket after a failed connect or continue
if forwarding fails. The launch protocol cannot guarantee exclusion.

Honor an existing `.store-lock` during the snapshot and retain the final
lock in the registry, native host and asynchronous cleanup. Never create it
for 1.0. If the import report or lock cannot be read or verified on restart,
open all profiles without attaching a shared folder. Ignore unavailable
imported display preferences. Keep checking local permissions and proxy
settings. Deferral and review never open the original website stores.

After confirmation WebKit uses the original profile bytes and the original v1
Work identifier. WebView2 uses the roaming application data known folder and
`app.zephium/web-content/profiles/<profile ID>` with the unnamed, non-private
human profile. Resolve redirected ancestors above the app root once. Refuse
redirection at or below it, verify the environment folder, controller identity,
profile name and privacy mode, and fail closed on native errors. Work keeps its
separate native key. New and private profiles retain their own storage.
These are live stores. A return to 1.0 sees subsequent site changes and sign-outs.
Deleting a shared profile erases its site data for both versions. Cookies can
expire and credentials can be OS-bound. Losing the 1.0 application directory
does not affect WebKit. When a Windows store is missing, moved or fails
folder validation, keep the affected profile in its own local store and
warn once. Record this choice in the 2.0 import report before use so returning
the old folder cannot silently change sessions. Native failures after folder
admission still refuse the controller.

Both versions start with WebView2 password autosave and general autofill off
and read back both settings in `platform/windows/mod.rs`. After hardening,
1.0 enabled both for ordinary persistent human pages. In 2.0 those pages
still enable general autofill subject to the profile's extension preferences.
Once Zephium manages passwords in a profile, construction and extension
changes both keep native password saving off, even when offers are disabled.
[WebView2's profile setting](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2profile6#get_ispasswordautosaveenabled)
stops save and update prompts. Previously saved passwords can still be
suggested and filled by the runtime. They are outside the Zephium list and
its press-to-fill guarantee. A successful sign-in can offer a copy. Only a
confirmed action in an admitted shared profile clears PASSWORD_AUTOSAVE.
Private and agent stores keep both switches off.

**What was copied.** With the clipboard history on, everything kept is sealed on
disk and only what is on screen is in memory. The key is in the system's password
store. A profile that is thrown away keeps its key in memory only, and its folder
goes when it quits, or at the next start after a crash. What an app marks as secret
or passing is never kept, and what looks like a secret is held in memory for ten
minutes. Pictures are read off the clipboard, made small and searched for words by
a helper process of ours on this computer; it asks the system for no permission.
A few words on each side of text copied from a page are sealed with it, so that the
place can be found again.

**Password forms.** Only a person's own site views in enrolled profiles
receive the form observer. A submission and disappearance of the form are
hints for a question, never authorization. A fill requires a choice in
browser UI, the same visible card, the observed document and its exact
origin (HTTPS or loopback HTTP). The page can read what is filled. A
document under agent control cannot be filled. Mark it private to the
page reader before handing over the secret.

WebKit supplies the content world, view, main frame and security origin
with each message. On WebView2, page reads share the DevTools session.
[V8's disable](https://github.com/v8/v8/blob/main/src/inspector/v8-runtime-agent-impl.cc#L1267-L1304)
stops context events and removes saved binding registrations. It does
not clear the map of [active bindings](https://github.com/v8/v8/blob/main/src/inspector/v8-runtime-agent-impl.cc)
or cancel pending promise replies. Passwords never enable or disable
Runtime, install a binding, or accept page messages. One pending promise
in a [fresh isolated world](https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/core/inspector/inspector_page_agent.cc#L1733-L1816)
returns the next report to the call that asked for it. We request no
universal access. Each callback checks the live committed document.

A numeric context can be reused across renderers. Only the first, secret-free
call uses it. Its arguments are the intended origin and a random document
name. It checks the global receiver's location.origin and top before any
page-replaceable property. It returns an unpublished, null-prototype object
to the inspector. We check the root frame, loader and security origin before
world creation and again after obtaining the handle. Only then can that
[V8 object ID](https://github.com/v8/v8/blob/main/src/inspector/v8-inspector-session-impl.cc#L262-L278)
address an observer or a fill. V8 checks the isolate and resolves the object
in its original context. We reject missing, redacted or unfamiliar IDs.
Each call checks the origin and random property before using the observer.

- Another site fails the first origin comparison. At worst a debugger sees
  the setup arguments. No account data is sent by number.
- The same site's main world could pass that comparison in a replacement
  renderer. It would produce only the inert handle. The new document fails
  the loader or epoch check. Nothing is installed on its global object.
- A sandboxed child can have the expected URL origin but fails the top
  check. An opaque top-level document fails the native security-origin
  check. Neither gets a password.

Late installation can miss a submission. A process swap, setup timeout,
or unavailable isolation metadata can prevent offers and fills. There is
no main-world fallback. The script rechecks the target after synchronous
page handlers.

File review binds the parsed selection to one revision of one vault.
A replacement requires an explicit choice and unambiguous change dates.
Other conflicts keep both. Export requires recent system proof and an
exclusive new file. Spreadsheet-sensitive fields carry a leading apostrophe
and a reversible marker. Other importers may retain that apostrophe.
The selected CSV is plaintext. A write failure triggers truncation and
identity-checked cleanup. A process or power failure during a direct write
can interrupt cleanup. Moving the original to the bin requires a separate
press and a fresh file identity, size and modification time check.

WebView2 can briefly start an extension previously approved in 1.0 when it
first opens the shared environment, before enumeration is possible. The empty
controller checks the environment and profile, enumerates registrations and
disables every third-party entry before admitting content. Fail closed if
that fails. Only a separate 2.0 review can install a package in its own
library. [AddBrowserExtension](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2profile7)
replaces a matching ID with the later package. Enable only the handle returned
for the verified path and ID. On rollback 1.0.5 restores enabled packages
from its own registry (`desktop/src/webext/imp/mod.rs`, `restore` and
`prepare_profile`, and `host/webext_windows.rs`, `load_windows_extension`).
On macOS only reviewed packages can enter the controller through explicit
extension context loading. Engine-owned service workers and saved site decisions
can survive. The Windows per-view filter still covers documents only, as in
1.0.5 (`platform/windows/content_filter.rs`, `FILTER_SOURCE_KINDS`). It does
not intercept background worker traffic. No additional bridge, grant or worker
exception is installed for shared profiles. Test persisted permissions,
background activity, notifications, extension startup, erasure and rollback on
signed builds with the actual runtimes before release.

`user_version` is not treated as sufficient schema identity. Before migration DML and
after every committed migration step, the store compares a bounded inventory of every
`sqlite_schema` object (including indexes, triggers, FTS shadow objects, and their DDL)
with a reference manifest generated from the same immutable migration prefix. Unknown,
replaced, oversized, future-version, and non-boundary schemas fail closed before normal
writes begin. Settings admission likewise reserves each new key atomically before
reporting success, so the 128-key durable limit cannot accept an operation that the
storage actor later drops.

Database paths are derived from one canonical application-data root. Existing files
must be regular single-link files; new files are created exclusively with owner-only
permissions; SQLite opens the final component with `NOFOLLOW`; and the path's platform
file identity is checked again after open. These checks reject symlink and hard-link
aliasing present at admission. They do not create an OS security principal: another
malicious process already running as the same user can still race directory components,
SQLite WAL/SHM sidecars, or later filesystem operations. Eliminating that stronger
same-UID attacker requires descriptor-relative directory handles and durable ownership
identity throughout the store and erasure paths, and remains outside the current
website-threat guarantee.

A valid authoritative session is not held hostage by one damaged ancillary profile
database. Each existing registered profile file is first opened through the protected
read-only path and matched to an exact shipped schema before any read-write setup. A
future, altered, or unreadable schema is left untouched. Any profile that fails that
preflight—or later fails bounded migration/configuration/budget enforcement—is reported
in a sorted bounded degraded cohort and disabled for the rest of the process; it is not
retried, recreated, or used for reads or writes. The exact session and healthy sibling
profiles continue. A forged, duplicate, or foreign degradation report stops bootstrap,
while a profile without an authoritative session still fails closed instead of guessing.
The ordinary two-phase deletion journal may later remove that exact degraded file only
after the user-authorized profile deletion and native erasure proof.

The focused window's profile and space are an authorization scope for runtime tab,
split, popup, and native-layout operations. A same-profile favorite may appear across
that profile's spaces; ordinary tabs and every split leaf must belong to the focused
space. Restored state is checked against the same rule before any native view or engine
partition is created.

Session loading distinguishes a genuinely absent snapshot from corruption or I/O
failure. Failure leaves the shell uninitialized and unable to overwrite the recoverable
state. Authoritative JSON first passes an allocation-free lexical preflight that bounds
individual strings, scalar tokens, nesting, and total structural tokens. Schema-aware
visitors then bound profile, space, item, and split-tree allocation while rejecting
unknown fields. The decoded value must already equal its exact canonical form; Zephium
never uses canonicalization to silently drop damaged rows. A malformed, oversized,
noncanonical, or registry-mismatched snapshot preserves the source row, records a sticky
recovery marker (and the exact corrupt bytes when they fit the outer snapshot bound),
and leaves the store read-only until an explicit recovery flow exists. Profile-file
reconciliation or deletion is authorized only after an exact snapshot and its complete,
canonical, non-duplicate profile registry agree.

Incognito means no intentionally durable Zephium session, history, favicon record, or
privileged-UI website data. Each privileged WKWebView receives a newly created
non-persistent store, and each privileged WebKitGTK view receives a newly created
ephemeral context. Raw private tabs in the same profile share one retained
nonpersistent `WKWebsiteDataStore` on macOS and one explicitly ephemeral WebKitGTK
context on Linux; different private profiles cannot share either object. Every macOS
tab still receives a fresh configuration, and post-build attestation proves its
WebView uses the exact profile-owned store. The vendored Wry patch rejects a durable
supplied context when incognito mode is requested.

WebView2 requires a user-data directory even for an InPrivate controller. Each run uses
a fresh, non-guessable generation below Zephium's dedicated
`web-content/private-runtime` root. Privileged `main` and `panel` controllers use
separate UDFs in a fresh generation below `privileged-runtime`, so the less-capable
panel does not share the main view's cookies, storage profile, or WebView2 session. For
raw content and privileged chrome, cleanup of the current generation follows an exact
Environment5/PID/process-HANDLE proof. The privileged registry retains both environment
guards after its windows are destroyed, requires the exact `main`/`panel` label set and
two distinct browser PIDs, and gives apartment-affine exit callbacks a bounded two-second
message-pump tail after `run_return`. Missing, invalid, aliased, late, or HANDLE-
contradicted proof leaves the generation quarantined and makes a clean exit unsuccessful.

Both runtime roots use the same generation manager. It holds an exclusive root lease,
writes a versioned exact-generation marker, and creates a matching per-generation key
below a volatile HKCU registry key. [Windows discards volatile registry data when the
system shuts down](https://learn.microsoft.com/en-us/windows/win32/api/winreg/nf-winreg-regcreatekeyexw),
so a correctly marked generation whose volatile key is absent has crossed a reboot
boundary and may be reclaimed without inferring process death from filesystem access.
Pre-provenance Zephium directories are first bounded, marked, and classified as
same-boot; they cannot be reclaimed until a later reboot. Malformed or unowned objects
are never adopted or deleted. Successful exact cleanup removes its volatile subkey, so
clean relaunches do not grow HKCU for the rest of the boot.

Each generation also keeps a versioned, append-only process record of every WebView2
browser process its data belongs to. Before anything that may start a browser there, the
record gains a `pending` entry; once that browser is recorded, its id and creation time
and a `resolved` entry follow. The privileged root expects both of its browsers when
it is prepared; the private root expects one each time a private browser may start:
for a new environment, and for a reused one whose browser has exited. A same-boot
generation whose run never proved its exit is reclaimed by the next launch, before any
environment or view exists, only when that record proves it safe. A recorded process
is gone only when its id names no process at all, or names one created at another
time; a process that cannot be opened or queried for any other reason is never taken
for gone, and keeps the generation. Surviving children also keep the generation.
A private browser must be a live child of this desktop using the expected
executable and exact private data directory before Zephium records it. Before
ending a live browser, recovery checks its id, creation time and generation
directory against the volatile registry key. A copied record in another root
cannot authorize termination or retire the original key. An older record
without that witness waits for the browser to exit. If every recorded process and its
children are gone, the data is deleted. The exclusive root lease means no live
Zephium instance owns anything in that root, so a recorded browser that still
runs is an orphan of an earlier launch. If it
is an `msedgewebview2.exe`, every one of its direct child processes created after it
is checked first: if the children cannot be listed, or one is not WebView2, cannot be
opened to be ended, or does not itself name the browser as its parent, nothing is ended
and the generation stays until reboot. The browser stays open while its children are
checked, so its id cannot be reused meanwhile. Otherwise all of them are ended, and the
data is deleted once every exit is proven within two seconds and a fresh listing shows
no child of the browser still running. Ending is not all or nothing once it starts:
a process that does not exit in time keeps the generation until reboot, though the
others may already be gone. A generation holding nothing but its own marker and a whole
record with nothing pending and no browser is deleted outright. Every other generation
keeps the reboot-only rule: one from a build that predates the record, one whose record
is missing, still has a `pending` entry or is malformed in any way, including a torn
last line, and one whose record was invalidated. A browser in any of those may still
be starting with no files of its own yet. A boot key whose invalidation mark cannot
be read keeps its generation, reported as unchecked. Any failure to expect or record
a browser, or to confirm it is outside the private root, invalidates the record: it
is marked on the generation's volatile boot registry key first, where a record file
that cannot be changed cannot contradict it, and the file is then removed or made
unreadable. If neither holds when a browser is expected, a private window fails to
open; privileged chrome still starts, and its generation may be cleared at the next
same-boot launch. Each outcome is logged as one line.

Startup budgets are 32 same-boot generations, 128 total, 2 GiB of quarantined logical
file bytes, and 250,000 inspected entries. A budget never blocks a launch. Over a budget,
or when a leftover cannot be inspected, removed or recognised, has no complete record,
or keeps an orphan that cannot be ended, that leftover stays in place and the launch
goes ahead with only its own new generation, logging the overdue cleanup and its
reason. Privileged chrome receives the closed `cleanup_overdue` advisory, as it does
when one of its own browsers starts uncovered by the record. It asks for a restart,
names the manual step below for data a restart cannot clear, and carries no path or
reason. Opaque data that remains after reboot requires the runtime directory to be
moved aside manually while Zephium is closed.

The desktop takes the private runtime lease and starts recovery before opening
its first window. It waits up to two seconds for old data. A slow operation can
finish only against an older generation, with the lease still held. Each launch
uses a fresh directory, including for private windows' temporary files. Leftovers
are checked again at every start. Incomplete cleanup gives the first window one
notice, “Some private data could not be erased yet. Zephium will try again at the
next start.” Neither the notice nor the cleanup report identifies a page or path.

On macOS, a private window's ad blocker scriptlets also touch disk. WebKit loads a
WebExtension only from files, so the program a private profile runs, with the sites
paused in that private profile and no others, is written to
`private-scriptlets/<launch>/packages/<profile>` below the engine's data root, readable by its owner
alone. It exists only while that private profile lives: the profile's files are removed
when its data is erased. Shutdown clears the packages. The same bounded startup
pass clears previous launches and older private packages. Normal profiles' packages
are kept apart and never shared with a private one. The sweep accepts only
canonical launch names and legacy package names. It removes one child relative
to a parent opened without following links. Private scratch cleanup checks
the original directory identity on macOS and holds handles denying delete
sharing on Windows. The desktop reports scratch failure separately from the
engine's erasure result.

Separate UDFs cost an additional WebView2 browser session/process set and must remain in
resource benchmarks. Consequently, "incognito never writes a byte to disk" is **not** a
guarantee on Windows or, for a private window's scriptlet program, on macOS. Crash,
power loss, swap, filesystem snapshots, and engine defects remain relevant to private
data on every OS. Windows does not provide the Unix directory fsync durability used by
Zephium's deletion journal. The cross-restart completed tombstone prevents the
application from forgetting cleanup authorization after a single acknowledged unlink,
but packaged NTFS power-cut erasure testing remains a release gate rather than an
asserted guarantee.

The engine now exposes a narrow, asynchronous profile-retirement primitive. It
tombstones the profile before teardown, rejects later view/navigation/spare work, drops
every known view and context, and invokes an exactly-once `Verified`, `Failed`, or
`TimedOut` completion. Linux captures and deduplicates strong website-data-manager
handles immediately after native construction and retains them across last-tab close
and failed post-build steps. It clears every retained manager and fetches all record
types afterward before removing the canonical profile directory. Opaque native-build
failure, manager mismatch, or failed clear/fetch creates sticky process-lifetime proof
debt; no later empty retry may authorize disk deletion, and successful handles are
released only for the exact attempt that verified disk absence. macOS clears and
fetch-verifies ephemeral stores and removes each named store (the profile's own, then
Work's own website data store for the profile) before re-enumerating identifiers; a
removed identifier still listed fails the erasure. Windows erases Work's own store
folder for the profile through the same process-exit-proven path. Windows closes the profile's controllers, requests an opportunistic
`ICoreWebView2Profile2` all-data clear, and waits for the matching
`Environment5.BrowserProcessExited` event and the original signalled process handle.
If the event is missing, a signalled handle, a fresh check for surviving children
and a readable exit code can also prove the drain. An invalid event still vetoes
deletion. The clear callback alone proves nothing.

Four seconds into private window erasure, Windows can force the recorded private
browser and its direct children to exit. The original handle stays open. The
browser's creation time must match, and each child's creation time and parent
are checked again on its open handle just before termination. The same exit
proof and a check for surviving children gate removal of both UDF roots.
A failed file removal after proven exit is reported as an unclean close and
retried at startup. It releases that partition's process watchdog. A forced exit
counts as unclean even if a normal event arrives later. A temporary launch alone
grants no force authority. The WebKit interfaces in use offer no supported
equivalent, so macOS continues waiting for store verification.

A caller-visible timeout does not authorize an overlapping retry while native work might
still be running; the process-lifetime tombstone remains. Public attempts are admitted
once per profile before either the watchdog or native host queue is allocated, and both
the retirement/attempt maps and host tombstone/attempt maps are capped at the maximum
64 session profiles without eviction. Main-thread refusal, host-erasure refusal, or the
eight-second public timeout cannot stop an already-running page by changing Rust state,
so each reports its exactly-once outcome, seals event/content authority, and invokes a
mandatory composition-root fatal callback. On a private window timeout the erasure
watchdog first requests the final notes, writers and session layout of normal
windows. A responsive desktop releases the writers before routing queued links
to their profiles. The Windows fallback can save only the captured layout and
edits already handed to writers. During quit, private windows drain concurrently.
The desktop exits once after the save reply, successful or failed, or after two
more seconds even if the main thread is stuck. Other fatal failures remain immediate.

`Verified` covers only the engine-owned native store and canonical engine directories;
it is not forensic RAM/media erasure. The application now coordinates this proof with
the SQLite phase for deletion of an inactive named profile. It first atomically commits
the exact canonical survivor session and a bounded authorization-journal row, then
applies the in-memory tombstone and starts native retirement. A deadline-ambiguous
authorization is reconciled against that journal. If reauthorization is legal, the
coordinator rebuilds the survivor snapshot from current aggregates and records a
process-local session revision, so mutations accepted while the earlier result was
unknown cannot be overwritten by stale deletion state; a newer survivor revision is
scheduled for a post-barrier persist.

After native `Verified`, finalization durably records that proof before scrubbing and
unlinking the exact journal-authorized profile database. Unix orders the unlink with a
directory durability barrier before clearing the row. Windows instead durably marks a
completed local tombstone and retains the authorization until a fresh process start,
after filesystem recovery, re-observes the canonical database plus WAL/SHM sidecars as
absent. Any observed artifact resets only the local phase while preserving native
proof. Startup resumes native retirement or local finalization from the same journal.
Profile deletion emits its correlated disposition only after the current process has
definitively completed both native and SQLite phases; retryable uncertainty remains
pending rather than being reported as success. Arbitrary orphan-shaped files are never
treated as authorized deletion work.
Packaged native tests across all engine data types and crash points remain a release
gate, so this coordinator is not yet evidence of complete real-OS erasure.

**Lifecycle and resource bounds.** Shell commands and engine events share one bounded,
ordered queue. Normal dispatch from native/UI callbacks is non-blocking. Replaceable
renderer-state events may be coalesced, displaced, or rejected under overload; ordinary
coalescing cannot cross a command or shutdown barrier. Normal work is capped at 960
entries. Native URL/failure/crash/profile-exit/split transitions use a reserved band up
to entry 4,095 and may replace an older fact for the same bounded native object or
displace ordinary work at that ceiling rather than leave Rust out of sync with native
state. Entry 4,096 is reserved for shutdown. Admitting that barrier
atomically seals further dispatch, so work behind it is rejected rather than falsely
reported as accepted and later drained. A failed pre-teardown store flush reopens
admission for a safe retry.

Native host work has a second bounded queue for main-thread reentrancy, notably when
WebView2 construction pumps the native event loop. Tasks are typed `Normal`,
`Maintenance`, `Observation`, `Lifecycle`, `Close`, `ProfileErasure`, or `Shutdown` and
keyed where one newer native fact subsumes another. Normal work is capped at 960;
lifecycle work has a bounded reserved band, one additional non-coalescible erasure slot
is reserved per maximum live profile, and entry 4,096 is a non-droppable shutdown slot.
Higher-priority keyed work may replace or displace lower-priority work, but the shutdown
barrier never evicts accepted lifecycle or erasure work. This gives teardown and
authoritative native state priority without permitting hostile callbacks to grow memory
or deadlock the active host borrow.

Every accepted privileged mutation reserves a slot in a separate 1,024-entry,
process-local result ledger before entering the shell FIFO. Pending and processed
entries are not evicted; capacity exhaustion rejects a new command before exposing an
operation id. The desktop records the actor's first disposition before fallible WebView
delivery. `Processed` means the shell actor made the named decision; it is not a claim
that WebKit/WebView2 finished later native work. Deferred dispositions name that
remaining boundary explicitly. Main-chrome-only status, reconciliation, and
acknowledgement commands let a reloaded UI subscribe first, recover missed dispositions,
and explicitly release them; acknowledgement is retried after transient IPC failures.
This ledger is not durable across process death. Only workflows with their own journal
have cross-restart continuation: profile deletion and the bounded extension
native-ownership ordering seam. The latter must durably enter `NativeMayOwn` before an
ownership-changing native call, treats both `NativeMayOwn` and `NativeOwned` as possible
ownership after restart, and clears only after definite native absence plus subordinate
resource release. An observed macOS or WebView2 owner identifier is durably attached by
exact CAS, is immutable for that native incarnation, and is mandatory before a native
row can claim `NativeOwned`; an identityless `NativeMayOwn` remains possible ownership
and must be reconciled conservatively. Its rows are profile-independent shared-meta state, so unresolved or
unreadable ownership blocks both profile deletion authorization and local purge. The
bounded extension coordinator now owns the Store projection, authenticated repository,
native-host authority, and bounded profile-retirement/shutdown drains. It refuses clean
extension-service evidence while a worker-owned runtime or attached authority remains
unresolved or the accepted/completed command counters differ. Production native
backends and product activation remain disabled and are release-blocking work.
`StoreShutdownOutcome::Clean` proves storage durability and actor/resource shutdown
only. Extension-service shutdown evidence proves its worker/resource drain and command
settlement; neither evidence proves durable rows or possible native owners absent.
Journal reconciliation must establish that native-absence claim separately.

The subordinate repository package pin is representation-exact as well. Its
durable identity includes browsing context, exact catalog-set record, historical
active/rollback role, exact package record, and the Store-native incarnation;
repository generation is an independent transition clock. Pin acquisition must
join a freshly product-verified package snapshot to the exact
`Acquire/NativeAbsentPreparing` Store row and currently rejects private context.
Idempotent replay requires equality of every persisted field. Same owner with a
different tuple is an ordinary owner conflict; a duplicate non-zero Store
incarnation or a missing/mismatched set row is corruption and fails recovery.
Removal compares the complete persisted identity, so a later acquisition of
the same package cannot satisfy a stale release. Owner pins retain their full
authenticated catalog set, and at most one exact set may exist outside the
candidate/current/previous slots. The 1,024-row durable ceiling covers bounded
reconciliation of both browsing contexts and does not authorize private
execution. Materialization schema v3 deliberately rejects the unreleased,
under-bound schema-v2 live-pin shape rather than guessing missing authority.
Post-reopen cleanup accepts only a Core-minted
`Release/NativeAbsentReleasePending` binding and grants no package or runtime
access. It first excludes a live same-open owner. After a classified frontier
preflight rejects in-memory or physical object-stage residue, it treats owner
absence as an idempotent crash-before-pin result without consulting a set
object. A present owner requires the complete persisted identity plus exact
set-row/package/backend join before the exact removal transition. A stale
incarnation, role, context, set, package, or backend is never approximated.
Bundled package settlement is source-free and precedes every fresh package
callback. A package-record final is the last-published commit marker. An intent
may be aborted only after repository-minted proofs establish that its marker
and every exact build stage are absent, with marker absence revalidated in the
abort transition. A present marker can never take the abort path, including in
the same process before its runtime map has been refreshed. Instead, stored
catalog and manifest bytes must pass current product admission and the complete
active or rollback object closure must verify from repository-owned bytes.
There is no source-backed repair after commitment. Missing or corrupt closure
members, a corrupt marker, or an unrooted package-record final fail closed with
path-free public errors. Tests cover no-build, pre-marker abort, active and
rollback completion, source-callback counts, publication/completion crash
frontiers, stale same-process state, missing closure members, corrupt markers,
and unrooted markers.
Bitwarden source acquisition is not delegated to the build adapter. The
offline source-admission command requires the exact reviewed commit and tag, a
clean non-sparse checkout, and exact SHA-256 plus marker cardinality for every
compatibility preimage. It emits no package or authority. Git output and source
file reads are bounded, and canonical file paths must remain beneath the
admitted root. This protects release operators from building a drifted or
partially inspected tree; it is not confinement against a malicious process
running as the release user.
Chrome-package acquisition is likewise separate from archive materialization.
The pure CRX3 boundary bounds the signed header, protobuf fields, proof count,
proof components, and total payload before cryptography; verifies every
recognized RSA/ECDSA proof; and requires one unambiguous developer proof whose
key digest derives both the signed CRX identifier and the catalog-expected
identifier. A valid unrelated publisher proof cannot substitute for that
developer identity. The legacy 1024-bit RSA verifier is selected only for that
identity-deriving developer proof; unrelated RSA proofs retain the 2048-bit
minimum. The offline probe materializer consumes only the verified
ZIP payload and preflights the complete central-directory inventory before
writing: encryption, links, special entries, nonportable names, duplicate or
case-colliding paths, file/directory shape conflicts, and file/tree expansion
budget violations fail closed. A deflated empty directory must declare zero
expanded bytes, contain at most 64 compressed bytes, reach decompressor EOF,
and emit no byte. Its private output retains an incomplete marker
until every bounded ordinary file is durably written. These commands remain
diagnostic and cannot mint a catalog release, materialization receipt, lease,
grant, or runtime authority.
Release-side CRX assembly uses the same verifier rather than a second trust
definition. Its preceding release-preparation boundary first verifies an exact
closed MV3 tree, rewrites the manifest to the external public-key identity,
removes upstream update authority, and removes only two named Store-generated
metadata files; an unknown Store metadata member is a refusal rather than a
silently unbound transform. It rebuilds the closed-tree index and a
platform-independent deterministic ZIP, then cross-checks the ZIP's CRX3
signing identity against the rewritten manifest before publishing. Publication
reserves a new private directory without replacement and keeps a durable
incomplete marker until the tree, index, ZIP, and non-authorizing evidence are
settled. A source race, malformed MV3 manifest, unsupported key shape, output
race, or size violation cannot produce a completed artifact.

The encoder accepts only one canonical P-256 public SPKI and a bounded ZIP,
retains no private key, and exposes a scatter/gather signature preimage so
release infrastructure may sign outside the repository process.
Finalization accepts only a raw ASN.1 ECDSA signature, constructs exactly one
developer proof, verifies the complete result through `VerifiedCrx3Package`,
then applies the hostile-ZIP preflight before no-replace publication. A wrong
key, signature, archive, output race, or unsupported key shape returns no CRX.
This proves package integrity only; it does not authorize distribution or
substitute for manifest-key, tree, catalog, license, compatibility, Store, or
runtime admission.
The first macOS vertical-slice overlay is deliberately non-product. It fixes
the absent `ExecutionWorld` enum and offscreen fallback, but removes public
inline-menu pages and forces that UI path closed because WebKit does not enforce
their sandbox. Its atomic output metadata records both the Chrome MV3 build
target and `product_authority=false`; package authority must reject any artifact
derived from this probe overlay. It is evidence-gathering infrastructure, not a
temporary permission bypass.
The corresponding artifact finalizer is also non-authoritative. It admits only
the reviewed build inventory, strips the exact debug and disabled privileged
outputs, adds explicitly identified diagnostics/canaries, and writes an atomic
closed tree plus canonical path/length/SHA-256 index. It records
`build_toolchain_attested=false` and cannot mint catalog, install, grant, or
runtime authority. The debug native consumer distrusts even that output: it
requires exactly two bounded root files plus one extension directory, reparses
the canonical index, rejects links/special files/path escapes, and reads and
hashes each bounded regular file before WebKit receives the root. Probe failure
at popup startup therefore cannot be converted into product authority, and
probe diagnostics can never enter a release package unnoticed.
The repository can recover at most eight sealed catalog-set finals. Production
reaches its bounded collector only through the serialized service worker, at
most one batch per existing one-minute Shell heartbeat. Collection runs after
interrupted-build settlement and preserves every candidate/current/previous
and owner-pin closure; an atomic permit coalesces duplicate wakeups, and
neither `more_garbage` nor transient pre-commit filesystem failure creates a
hot retry. Integrity failures fail closed and disable later periodic turns for
that process. Repository mutation/recovery and authenticated service admission
are automated gates; repeated-catalog endurance at the physical ceiling
remains required release evidence.
The Core acquisition and release bindings prove only a complete structural
join; they are not Store freshness capabilities. Acquisition is linear at the
repository boundary: the move-only binding is consumed into the live lease and
cannot be replayed after conversion to cleanup-only release. The extension
service exclusively owns the Store journal and repository, freshly revalidates
the exact row and CAS in the same serialized actor turn before each repository
call, and exposes neither bindings nor raw repository mutation over its
mailbox. Internal-only authenticated tests exercise that boundary through
activation, exact retirement, profile retirement, shutdown, and post-drain
Store/repository reopen while denying stale authority. They use a bounded
native fake. These structural tests do not qualify ordinary native adapters;
release enablement still requires the platform and lifecycle evidence described
below.

Logical content views have a warm set and two watermarks. The most recently used hidden
pages (four by default, two to save memory, ten to keep tabs ready) stay resident; every
older hidden page becomes a discard candidate after the chosen idle grace, whatever the
tab count. Above the pressure watermark of 24, under critical OS memory pressure, or while
a foreground page waits for a slot, the least recently used eligible page is probed
without waiting. A system memory warning shortens the grace to two minutes. Kept-awake
sites never sleep, and with sleeping off only critical pressure discards. The absolute
application admission ceiling is 64 live views, a backstop rather than a memory budget:
a foreground create waits briefly for a verified close, and an unsafe page is never
force-discarded to make room. A discard probe protects only state a reload would lose: a
page that is itself a POST result, audible media, capture, a child frame the user has
focused, and, once the user has entered input or drawn in that document, dirty forms,
edited rich text, beforeunload handlers, and any inspection that could not prove those
clean. The
engine independently caps native resources at 75 (83 with agentic contexts, plus nine
extension pages on Windows) while counting live views, a warm
spare, in-construction reservations, and WebView2 cleanup debt that may still own a
controller. These are deterministic resource bounds, not evidence that the resulting
RSS, CPU, wakeup, or battery budgets have passed.
The non-shipping `measure-macos-extension-product` gate now captures optimized
authenticated-path latency plus main-process `RUSAGE_SELF` evidence, but it
explicitly excludes WebKit helper processes, idle/battery behavior, tab-scale
campaigns, and endurance and therefore does not close those release gates.
The separate non-shipping `measure-macos-process-family` command attaches to one
unambiguous LaunchServices application coalition and samples the app plus its
re-parented WebKit XPC services through kernel resource counters. It rejects
identity drift, duplicate or oversized coalitions, unreadable live members, and
counter rollback. Its local JSON evidence still does not establish release
budgets until signed builds run the named clean-machine scenarios and endurance
matrix.

Every item-attributed native callback, native error, navigation observation, accelerator,
and asynchronous JavaScript result carries the immutable permit identity of its native
WebView generation plus the outer item token. A warm spare may bind its permit once;
revocation is terminal and the permit cannot be rebound to a later same-id view. Each
native generation also owns a non-wrapping navigation epoch. Adoption and explicit
loads pre-arm a fresh epoch; main-frame load URLs and queued source/history observations
must match both the native generation and the exact current epoch. Thus late
`about:blank` callbacks from a spare cannot be attributed to its adopted item. The host
also compares queued observation/crash work with the currently installed native permit.
For renderer crashes it revokes and physically removes the exact native view before
emitting `Crashed`; the shell therefore never sends a delayed id-only cleanup close that
could destroy the replacement generation.

URLs are policy facts, not navigation identities. The Wry adapter now carries one opaque
native identity across provisional start, every HTTP redirect, commit, finish, and failure:
WebView2 preserves `NavigationId`, WebKitGTK owns a bounded non-wrapping load-sequence id,
and WKWebView binds the exact returned `WKNavigation` (or the exact page-driven commit)
without a mutable global pending URL. At native commit, Wry first revokes a per-physical-view
atomic presentation permit and hides/makes transparent the raw surface before calling Rust.
The host accepts the final allowed redirect destination under that identity, then sends the
URL fact through the shell's reserved critical band before a matching opaque presentation
token. A fresh tab retains its real privileged New Tab UI and native frame during provisional
loading; there is no painted native placeholder. The exact presentation eval atomically applies
the URL/title projection, removes and verifies the active New Tab surface, and returns its
fixed-width monotonic revision. The actor accepts that callback only while it remains the last
emitted revision for the same item, then queues privileged-frame/content geometry before raw
reveal. A later same-tab or full projection invalidates an already-queued success callback;
unrelated-tab churn does not. Native finish idempotently re-drives the same fact if queue
coalescing replaced the commit notification. A two-second absolute bound applies only to
callback/native-dispatch retries and retires an unproven hidden view; page loading never creates
an intentional blank delay or timeout reveal.

Every native reveal revalidates both that exact atomic permit and the latest tab/split layout
revision immediately before and after re-entrant AppKit, COM, or GTK visibility calls. A
superseded pass hides first and retries only the newest retained model. Titles do not have a
portable native navigation id, so a cross-origin URL commit first replaces the old title with
a neutral host label; the finished document title is then queried from the native view only
after exact URL/epoch attribution. This is the browser-chrome anti-spoof boundary for redirects
and overlapping loads; packaged hostile redirect/re-entry tests on all three engines remain a
release gate.

Event delivery and profile/close retirement share a writer-preferring lifecycle barrier.
A waiting retirement writer blocks later events, waits for every earlier caller-sink
delivery to return, installs the tombstone, and only then lets delivery resume. The
caller sink must enqueue lifecycle commands rather than synchronously invoke `close` or
profile erasure. Same-thread lifecycle reentry is detected without waiting on itself,
seals the engine, and invokes the mandatory fatal callback instead of deadlocking.
Ordinary non-lifecycle engine calls may still be made by the sink because no retirement
mutex is held while external code runs.

Main-thread dispatch returns whether scheduling succeeded. Shutdown converts a rejected
dispatch into an immediate negative native result instead of waiting for a callback
that cannot arrive. After the durable store barrier, the composition root waits at most
eight seconds for native teardown. Windows spends at most five seconds of that budget
on its internal whole-process-group proof before bounded private-root cleanup. A
negative result or timeout is logged and permits forced process exit with a non-zero
status; the sealed actor never resumes. On Windows, a failed cleanup leaves that
generation quarantined. A later startup never reuses it. The shared bounded generation
manager reclaims exact marked prior-boot data, and same-boot data once its recorded
browser processes are proven gone or have been ended. It baselines legacy data for one
reboot and keeps unrecorded or opaque state quarantined. A crash-loop budget never stops
a launch; it is logged as overdue cleanup.
Store worker queues are also bounded. Page-controlled history growth and extraction
results are capped. These are denial-of-service controls, not proof that arbitrary web
pages cannot exhaust an engine renderer.

**Page-derived native networking and images.** Pages the person did not open are read by
`zephium-public-fetch` with no cookies, credentials, referrer, or profile state. It admits
named public HTTPS hosts on port 443, re-checks every redirect hop (at most three), and on a
direct connection refuses a DNS answer holding any non-public address. Reads are capped at 30
seconds, 8 MiB decoded, and 16 at once (4 per host). They go through Zephium's HTTP or SOCKS
proxy, else by the system's setting asked for each address: its exceptions, proxy script and
discovery, with the script told the origin only. A per-domain or per-interface proxy and an
unreadable setting send nothing. A system script that cannot be fetched or asked is passed
over, as the pages pass over it: these reads take the proxy set beside it, else go direct.
That never holds for a proxy set in Zephium, a script that answered with a proxy, or a proxy
that refuses. A proxy script is the network's code and never runs in Zephium's process:
Windows is asked to use its own service only, without signing in to fetch the script, and on
macOS CFNetwork runs it in the system's `CFNetworkAgent` (measured on macOS 27.2;
also [WebKit 174320](https://bugs.webkit.org/show_bug.cgi?id=174320)). These reads and Work's public image and YouTube title fetches take their route from one shared source
that reads the system setting on a blocking thread at start, every 30 seconds and after a
failed connection. Until the route is known, or while a system read exceeds 2 seconds,
nothing is sent; a change refuses page reads in flight. Work's fetches connect only directly
and refuse while any proxy is in force.

The browser's other requests (updates, filter lists, account, search service, extension
downloads, the model, the voice socket and extension sockets) take the same proxy. Those
that belong to no one profile follow the original profile's. Where the system's setting
cannot be followed they connect directly, so that a network is never cut off from updates.
Server trust for all of them is the operating system's, so a company root installed there
is accepted. No native client
can share the exact profile's proxy, DNS, cookie, partition, and shutdown policy, so
network access for the page the person is viewing remains inside
the exact profile-scoped native engine session. Favicon network access and codec parsing
run inside the exact sandboxed site renderer. The host polls an asynchronous,
same-origin image load under the current immutable WebView generation and navigation
epoch, then accepts only a canonical base64 encoding of exactly 32x32 RGBA pixels
(4,096 bytes). Rust validates and stores only that fixed raster; privileged chrome
paints it with `ImageData` on a canvas and never invokes an `<img>` decoder or custom
protocol. Persistent caches are capped at 1,024 decoded origins; private-profile icons
are bounded in memory and never sent to SQLite. A page can choose or forge its own
pixels, but malformed containers, SVG/ICO/PNG parsers, cross-origin late results, and
unbounded payloads do not cross into the privileged renderer. Candidate discovery
considers at most 32 declared icon links, fetches at most four same-origin candidates
plus the same-origin `/favicon.ico` fallback, and uses seven timed polls. If that budget
expires while the document is still loading, the application retains one bounded marker
and makes one final discovery pass at the authoritative load-complete edge before
caching a negative result. Cross-origin/CDN-declared icons are intentionally unsupported
until a profile-scoped network broker can preserve the exact proxy, cookie, DNS, and
shutdown policy; such sites may still show a fallback icon.

**Home icons and pictures.** A Home map's icons and pictures for sites the person did
not open come through the same anonymous reader as a raster read: an image-only
`Accept`, a declared PNG, JPEG, GIF, WebP or ICO type confirmed by its leading bytes,
and at most 2 MiB, where a longer body is refused rather than cut. The map host asks
only for addresses the reader admits and the site's robots rules allow, re-checking the
address a redirect lands on. A search reads at most one icon per host for at most 10
hosts (its two places and eight listed results), two addresses per host (the page's
declared icon, then `/favicon.ico`), at 256 KiB and 5 seconds each, and one picture per
place (`og:image`, else `twitter:image`) at 2 MiB and 8 seconds; at most four such reads
run at once across all maps. A private profile makes none of these reads: its nodes wear
only icons the window already holds in memory for pages it opened, and its pictures come
only from its own tab captures. These images are decoded natively in the application
process on a blocking thread, unlike page favicons. An icon decodes as PNG, ICO, GIF,
WebP, JPEG or BMP within 1,024 pixels per side and a 16-MiB decoder allocation, and only
the canonical 32x32 RGBA raster is kept, filed like a page favicon and never persisted
for a private profile. A picture decodes as PNG, JPEG, WebP or GIF; its header
dimensions are checked first (at most 8,192 per side and 3,840x2,400 pixels), decoding
is capped at 48 MiB, and only a re-encoded JPEG of at most 480 pixels per side and
80 KiB is kept. Pictures, including Home's captures of a search's results and opened
pages, are held only in application memory, 4 MiB in all, and dropped with their search
or profile. They are served on `zephium-preview` to the main frame only, for a canonical
`GET` naming profile, search, node and revision, with `Cache-Control: no-store`,
`nosniff` and a `sandbox` CSP. As for Work record media, the shell answers only when
the key's profile is the focused window's profile and its search is that window's;
any other well-formed key returns nothing.

Future application-owned downloads, including maintained filter lists and signed update
metadata, are distinct from browsing traffic. They require purpose-built bounded
components with explicit source, redirect, proxy, integrity, retention, and shutdown
policies; they must not restore a generic fetch capability for page-controlled URLs.

**Native network blocker (release seed active; TUF unprovisioned).** The tree contains a
bounded authenticated source updater, network-rule compiler, persistent caches,
coordinator, and native enforcement adapters. The desktop embeds exact immutable EasyList,
EasyPrivacy, uBlock filters and uBlock quick-fixes snapshots whose compressed/raw bytes,
upstream revisions, approved CC-BY-SA-3.0 or GPL-3.0-only metadata, and compiler reports
are authenticated by the signed application
release. It deliberately embeds no production TUF root or repository origins/identity, so
bundled mode performs no source-network request and exposes distinct `release_bundle`
provenance. Profile preferences remain disabled by default. Disabled profiles install an
explicit allow-all generation; enabling requires the exact authenticated and installed
non-empty catalog and does not let an initial profile browse under a fictitious enabled
state.

The compiler worker accepts only pre-authenticated immutable source material, applies
source/rule/line/artifact budgets, rejects mutation and cosmetic capabilities outside the
audited network-only scope, and records platform omissions. Core admits a blocking artifact
only when its coverage equations hold and its explicit post-control native blocking-rule
entry count is nonzero; this structural count does not claim every entry remains reachable
after exceptions, and exceptions/platform omissions are not counted. Partial coverage is
typed separately for resource contexts, native request-source kinds, and document
attribution, while the aggregate counts each affected source rule once. Windows publishes a
precompiled frozen matcher to document-sourced WebView2 request contexts. Service- and
shared-worker requests remain unsupported until one profile/environment owner can avoid
WebView2's per-view callback fanout. The synchronous callback
performs no I/O or actor dispatch and fails open on malformed/oversized native data, lock
contention, matcher failure, or the per-request filter-evaluation ceiling. WebView2 does
not supply the initiating frame URL, so each request is matched against the view's
last-committed HTTP(S) main document: domain and party options are judged against that
page, never the frame. The source changes at commit, not at navigation start, so a
document's requests during a navigation keep their own source; its unload-time
requests can be judged against the next page. Without a committed HTTP(S) document,
only source-independent blocks apply and a potentially applicable source-sensitive
exception makes a normal generic block fail open. macOS and Linux install digest-exact
native WebKit declarative filters and validate native cache identities. The application
holds first raw navigation until native installation settles, retains a proved previous
generation on replacement failure, and exposes only a trusted in-process typed status and
bounded exact-generation retry seam. Declarative compiler timeouts fail logical waiters and
queued jobs. Linux also cancels its retained `GCancellable`, but releases the one physical
slot only at the exact GLib callback; macOS has no native cancellation handle and keeps that
slot quarantined until its exact callback.

The release-seed loader verifies deterministic gzip identity and performs bounded lazy
inflation plus exact raw length/digest/header validation after a compiled-cache miss. It
drops inflated source strings after compilation. The catalog's earliest source-refresh
time is reported as advisory `source_refresh_due` for release-bundle provenance; it cannot
invalidate the signed release's immutable policy or degrade an exactly installed native
generation. Bundles install the exact attribution notice and license legal text.

The optional `tuf` feature admits only a fixed-origin licensed TUF package, persists a
monotonic rollback/clock high-water and content-addressed current/previous/candidate state,
and keeps the durable candidate distinct from current until its exact compiler artifact is
prepared. The feature, including HTTP/TLS transport, update worker, timers, and source
cache, is absent from the desktop release-bundle dependency graph; an independent CI
feature matrix prevents that retained implementation from rotting.
Its redirect-free HTTPS boundary is shared through
`zephium-update-transport`, which owns no trust root or package policy and
exposes only untrusted streams. Both origins are exact HTTPS directories;
credentials, redirects, compressed responses, queries, fragments, encoded
paths, and cross-origin finals are refused, and diagnostics retain only the
origin. The ordinary desktop graph still links no network updater through that
extraction.

Curated acquired extensions reuse that network boundary without inheriting its
TUF adapter. `zephium-extension-distribution` cannot be constructed until the
compiled product extension authority is valid. It authenticates the exact
fixed-name catalog before any secondary request, requires a complete ordered
runtime projection, and derives immutable CRX/legal object paths only from the
authenticated package key, revision, inner-ZIP digest, or legal digest; the
catalog's provenance URL and legal target path are never fetch authority.
Bounded object reads require one nonzero canonical `Content-Length`, refuse
transfer encoding, allocate fallibly, and check the observed length. The client
then independently verifies the CRX signature, developer key, inner ZIP
length/digest, and legal bytes before constructing the existing path-free
move-only service request. The service reauthenticates the same evidence before
private staging and source-free catalog activation. No endpoint or package is
currently provisioned. The separately audited worker contains no endpoint or
automatic polling policy, and the ordinary desktop graph excludes the worker,
distribution client, and HTTPS transport. No generic network capability is
reachable from pages or extensions.

The distribution coordinator is a one-run, one-request-at-a-time state
machine. Network execution talks to Shell only through non-blocking move-only
submission callbacks. The Shell ingress is an opaque shared one-shot solely so
its cloneable command vocabulary cannot duplicate move-only authority. Only the
first actor consumer can extract the request; later copies are inert. Refusal
before mailbox admission drops the callback without claiming it, while an
admitted command receives an explicit unavailable or failed-closed settlement
if Shell cannot reach the lifecycle. Product callbacks are invoked outside the
one-shot lock and panic-contained. The service drops the admitted request's exact byte
charge before invoking settlement, and the coordinator never fetches a later
package before observing that settlement. Only one exact retry follows a
completed outcome-unknown result. A missing or late accepted callback is not a
retry signal: it quarantines the coordinator until restart because the prior
request may still own memory or mutation authority. Async cancellation during
that interval follows the same quarantine path. Submission panics,
repeated unknown outcomes, service invariant failures, and accounting failures
also quarantine. This bounds overlap and prevents a transport retry loop from
amplifying memory, disk, or network work under uncertain durable state.
The dormant worker adds one bounded command slot and a dedicated current-thread
async runtime only when product composition explicitly constructs it. Shutdown
cancels network acquisition or settlement observation before joining the
thread; it does not claim service cleanup, which remains ordered under Shell.
The worker binds one immutable runtime selection derived from product-sealed
manifest profiles at launch. Refresh admission carries no caller-selected
package, backend, profile, endpoint, or catalog bytes, so a compromised UI
command cannot retarget the authenticated transport.
The process launch claim survives shutdown and quarantine, preventing in-process
replacement from clearing a restart-required coordinator state.
Run completion publishes its terminal status before admission can reopen, and
the worker settles that admission under the same gate used by cancellation. A
shutdown that wins the gate cannot be overwritten by a late success or
retryable failure; any other contradictory state quarantines fail-closed.
Status is a fixed-size generation-checked value, coalesced by Shell and mapped
to a closed privileged-UI vocabulary without URLs, package identities, error
strings, or native authority.
The optional desktop composition graph owns the unique worker only after a
suspended Shell callback exists and before startup admission becomes
irrevocable. Terminal shutdown consumes one absolute deadline: it cancels and
joins distribution first, then submits Shell's extension-service, Store,
native, and blocker teardown with the remaining time. The sealed endpoint slot
is empty, and the default desktop graph excludes the worker and its HTTP/TLS
dependencies entirely. Only privileged main chrome may request a refresh, and
that request carries no caller-controlled endpoint, package, profile, runtime,
or selection. Unique-owner removal and refresh admission share one lock, while
terminal intent is rechecked inside it, so shutdown cannot lose or bypass an
admitted worker request.

The blocker update coordinator then durably commits its candidate before
activation revalidates the exact prepared recovery state. A stale identity or
newly unavailable candidate leaves compiler authority unchanged; interrupted
transitions remain explicit and recoverable. Compiled/source caches and native
WebKit namespaces have bounded identity-safe garbage collection.

Only privileged main chrome receives the revisioned focused-profile diagnostics and bounded
enable/disable and exact-generation retry controls; refresh is exposed only for TUF
provenance. The DTO contains aggregate coverage and bounded public package
revision/SHA-256 identities, never profile IDs, URLs, request decisions, filter text, or
native/parser strings. Raw pages have no blocker command surface. Before claiming stable,
continuously maintained blocker protection, Zephium still needs production TUF trust
material, packaged hostile enforcement tests on every supported OS, legal approval,
external review, and recorded resource/endurance budgets. Full capability and failure
details are in `docs/adblock.md`.

**Dependency policy.** Tauri, Tauri Runtime Wry, Wry, Tao, and adblock-rust are vendored from
the immutable upstream revisions recorded in their respective
`vendor/*/UPSTREAM.md` files. The Tauri patch preserves pathless ephemeral storage for
implicit Linux incognito WebViews and rejects contradictory explicit persistent storage
before touching the filesystem. The runtime patch acknowledges native construction
before publishing a detached handle and propagates the exact failure instead of creating
ghost runtime state. Relative to Wry's recorded revision, its patch covers constructing
WebKitGTK contexts with process swapping, enabling/asserting the sandbox before WebView
creation, allowing an incognito view to use only an explicitly ephemeral supplied
context (including related-view construction), and the documented Windows staged-
construction/IPC/callback hardening. The Tao copy is the published package plus one
Windows fullscreen fix (a maximized undecorated window keeps its whole rectangle while
fullscreen) that stays until the upstream release carrying it is adopted.
The direct Tauri and Wry dependencies are exact-versioned, and Cargo source policy
rejects unknown registries/git sources and requires revision-pinned git
dependencies. CI treats frontend high-severity audits and Cargo
license/advisory/source policy as gates. Every external GitHub Action is pinned to a
40-character commit and weekly action updates are configured. This reduces supply-chain
risk; it does not make upstream code trusted or mean the graph has no known advisories.
`deny.toml`
explicitly allowlists exact, currently unavoidable GTK3 and Tauri/Specta transitive
advisory IDs with reasons. Unmaintained and unsound advisories otherwise fail, every new
advisory fails until reviewed, and an obsolete ignored ID also fails the policy so the
exception must be removed. The allowlist is accepted debt tied to the GTK4/WebKitGTK 6
and upstream-dependency release gates, not a declaration that those dependencies are
safe.

## Inherited engine properties and non-guarantees

Same-Origin Policy, CORS, CSP enforcement, cookie semantics, certificate validation,
HSTS, mixed-content behavior, renderer sandboxing, and process allocation are supplied
by the installed native engine. Zephium does not reimplement them and must not disable
them. Its only certificate bypass is the per-profile exception for hosts on the person's
own network described under Certificate errors.

On macOS, `desktop/Info.plist` enables `NSAllowsArbitraryLoadsInWebContent`
so WebKit can render HTTP pages already admitted by the navigation policy. This
is application-wide across web views, not a human-tab-only exception. It does
not enable `NSAllowsArbitraryLoads` for native networking. Privileged application
views still use the exact navigation lock and CSP; agent/Work views still use
their exact navigation grants; extension views retain their origin and permission
gates. None of those gates delegates authorization to ATS. The exception does
not add a certificate challenge override or change HSTS or mixed-content policy.

Validation of this setting must distinguish the source plist, the final packaged
plist, and live engine behavior. Check the final bundle's `NSAppTransportSecurity`
dictionary for only `NSAllowsArbitraryLoadsInWebContent = true`. With synthetic
fixtures, verify HTTP rendering in WKWebView, ATS rejection of disallowed HTTP
through native URLSession, and rejection of an untrusted HTTPS certificate
without an existing user-approved local certificate exception. HSTS and
mixed-content checks remain native-engine qualification, not claims established
by the source-configuration regression test.

These inherited properties must not be overstated:

- Zephium does **not** guarantee a renderer process per origin or Chromium-equivalent
  full site isolation. WebView2, WKWebView, and WebKitGTK have different process models,
  and their behavior can change with the installed runtime. Profile data partitioning
  is not proof of renderer/site isolation.
- TLS errors fail with the engine's default evaluation. Zephium's error page names
  the problem where the engine can tell, and offers a way past only for a host on the
  person's own network. A top-level page asked for over plain `http` with a public
  DNS name on the default port is tried over `https` first and loads over `http`
  only when that fails: on macOS 15.2 and later through WebKit's own
  `preferredHTTPSNavigationPolicy` (automatic fallback) for every top-level
  navigation, elsewhere by the browser for the pages it opens itself (typed
  addresses, bookmarks, history, restored tabs), with a host that failed not tried
  again until Zephium quits. On Windows a page's own links to `http` are not
  upgraded. There is no HTTPS-only mode, certificate pinning, or independently
  tested TLS policy yet.
- Cookies, cache, service workers, storage quotas, and clearing semantics are chiefly
  engine-owned. Per-profile partition construction and a verified engine-store
  retirement primitive are implemented. A crash-resumable coordinator now spans
  full-profile native retirement, the authoritative session/registry, and the
  journal-authorized profile database. Cookie inspection/editing and origin-selective
  clearing are not implemented, and the full-profile coordinator still requires the
  packaged native data-type/crash matrix described in the release gates.
- Zephium has no first-party browsing telemetry client. On Windows, Microsoft
  Edge WebView2 still collects required diagnostic data regardless of the Windows
  optional diagnostic-data setting. Optional collection follows Windows Settings
  → Privacy (Windows 10) or Privacy & security (Windows 11) → Diagnostics & feedback,
  and organization policy.
  Settings → Privacy links to that fixed system pane. Zephium configures custom
  crash reporting to prevent WebView2's automatic crash uploads; that does not
  disable required diagnostics. Microsoft Defender SmartScreen is on by default
  and can send website addresses and download information to Microsoft for reputation
  checks. The Windows-only Privacy switch persists a restart-required choice;
  it does not claim to change required diagnostics. Windows/organization policy
  may independently override SmartScreen. Default ON uses WebView2's native
  default without requiring Settings8. Only explicit OFF is set and read back;
  API failure or refusal keeps browsing available and marks the switch managed.
  Unavailable or slow startup preference reads retain ON for that launch; Settings
  shows read-only ON with a local-read explanation until restart. See [Microsoft's WebView2 data and
  privacy documentation](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/data-privacy)
  and [Settings8's reputation-checking contract](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2settings8).
  These controls do not establish a platform traffic audit.
- A sandbox limits impact; it does not make engine vulnerabilities impossible. Native
  engine security updates are part of the product's security boundary.
- Hard runtime admission, recommended maintenance, and review age are separate
  states. An unsupported or unparseable engine (macOS older than 14, Safari
  older than 26, a preview, development or overridden runtime), a
  security-relevant environment override, or a missing native capability still
  fails before WebView construction; the first group shows a native alert and
  exits 78. Falling below the reviewed security floor, falling behind the
  newest reviewed patch, running a newer stable release line, or crossing the
  review SLA produces an independent sanitized warning, shown as a dismissible
  card in the sidebar, instead of blocking startup. The wall-clock rollback
  checks were removed: no installed build uses the clock as a kill switch. Rust
  carries the closed vocabulary as a canonical allocation-free set, so a
  newer runtime cannot hide an overdue review or update recommendation. CI
  and every release remain fail-closed on an overdue review.
- Runtime assessment is local and bounded. Startup reads only the native
  versions/provenance/capabilities it already needs and performs no vendor or
  Zephium network request, timer, or background task. Vendor HTML and release
  pages are human/build-review evidence, never client policy inputs. A future
  remotely refreshed policy must arrive through Zephium-signed,
  rollback-resistant update metadata and may update advisories
  asynchronously; it must not delay first paint or weaken the embedded hard
  floor.

## Platform-specific posture

### Windows / WebView2

- Persistent human profiles, including imports, bootstrap with extensions
  enabled and all persisted third-party registrations disabled before content.
  Only the reviewed registry can restore them. Private and agent views
  do not inherit ordinary extension grants.
  A direct `browser_extensions_enabled(true)` request and every unmanaged
  extension path fail before COM/HWND construction. The enabled path is
  an engine-owned Wry startup gate invoked after exact controller retention but
  before WebView initialization or initial navigation. It pointer-attests the
  controller environment through canonical `IUnknown` identity, the exact UDF,
  and a non-private `ICoreWebView2Profile7`.
- The first enabled environment uses a short-lived 1x1 hidden controller with
  no IPC, DevTools, focus, autoplay, download, permission, popup, or arbitrary
  navigation authority. It is explicitly closed before the lifecycle call
  continues. Construction and close failures retain the exact process and
  controller cleanup obligations and make admission fail closed. The extension
  service's durable journal and authenticated package state must already have
  selected this native operation: WebView2 can make persisted extensions
  available when the environment starts, before an embedder can enumerate the
  profile, so the bootstrap controller is deliberately page-inert and no raw
  content controller is admitted at that point.
- An allocation-free, eight-slot engine-owned mode registry records every captured Windows profile
  environment as ordinary disabled or extension preparing/ready/failed. The
  extension profile object is published only after native hardening, explicit
  controller close, cleanup-debt collection, and deadline checks succeed. A
  configure failure, close failure, late deadline, interrupted preparation, or
  mismatch between mode/environment/profile maps leaves a sticky refusal; the
  captured enabled environment can never fall through the ordinary gate-less
  content path. Only exact browser-process exit or process restart removes that
  generation's mode state.
- Content inventory comparison includes exact published owners from both fresh
  activation and restart recovery bindings. A Windows recovery binding must
  resolve its catalog and prior adapter identity to one owner and its published
  evidence must match. Conflicting, identityless, duplicate, or over-capacity
  recovered cohorts fail the registry invariant and admit no content view.
- Before any later extension-enabled content controller initializes, the host
  enumerates the complete bounded native extension snapshot and requires exact
  equality with the published runtime-owner cohort. Activation, removal, and
  recovery consume callback HRESULTs and native objects under one absolute
  deadline and a reentrancy-bounded UI message pump. Missing or duplicate
  identities, late callbacks, inventory overflow/mismatch, cleanup debt, or a
  changed environment/profile identity blocks new content views and prevents a
  clean shutdown claim.
- WebView2 fixes extension enablement at environment creation. If a profile
  already owns an extension-disabled browser-process generation, Zephium does
  not attempt to change it in place or enable all profiles preemptively. The
  current Windows adapter returns a retryable native pre-entry
  `RestartRequired` refusal. That reason is projected through typed management
  settlement and bounded IPC into restart copy in the Extensions Center; it
  does not trigger automatic teardown or weaken tab/session ownership.
  Restart re-enters cleanup-first authenticated startup. Exact live-profile
  reconstruction and live Windows validation remain release gates.
- No reviewed Windows catalog/classification profile is currently sealed. The
  macOS staging and private-lab feature graphs remain macOS-only at the desktop
  build boundary, and non-macOS target configuration is empty. Windows must not
  reinterpret a macOS compatibility digest as WebView2 evidence; enabling the
  target requires an atomic reviewed profile plus native-runner proof.

- Raw persistent and private-content controllers use profile-specific WebView2
  contexts; the privileged Tauri user-data folder is not reused by raw content.
- The main and panel are InPrivate and use distinct UDFs inside a fresh per-run
  generation. Native hardening requires Environment7 and Environment10, verifies that
  each environment's
  reported UDF canonically equals its assigned direct (non-reparse-point) directory,
  admits that environment's own browser-version string, disables default script dialogs
  and context menus, verifies the resulting profile is actually InPrivate, disables
  password autosave/general autofill, and installs permission denial. Any failure aborts
  startup.
  Raw views disable host objects and web messages before navigation. Construction
  fails if WebView2 cannot confirm that both are off.
  Raw content requires Settings4, disables password autosave and general autofill, and
  reads both values back before navigation. Only a constructed human view in a
  persistent profile then enables general autofill as allowed by extensions.
  The password manager keeps native saving off as described above.
  Private and agent stores keep both off. It also disables browser accelerator keys
  and default context menus and requires Settings7 to hide PDF Save, Save As, and Print.
  Privileged downloads remain denied; raw human views use the native download adapter. Both view classes replace Wry's
  broader default browser arguments with only the `msWebOOUI`/`msPdfOOUI` suppressions,
  so browser arguments do not disable SmartScreen. One preference is captured
  before controller construction; changing it requires restarting Zephium.
  Default ON keeps WebView2's own default without querying Settings8. Only explicit
  OFF requests `IsReputationCheckingRequired = false` and reads it back on raw,
  agent, extension-host, extension-popup and privileged controllers. Missing API
  support, readback failure or policy refusal keeps browsing available and marks
  the switch managed. Applying OFF to every controller matters because a shared
  UDF keeps SmartScreen on while any controller requires it. Readback verifies the
  requested controller value; Windows/organization policy governs the effective
  service.
- Every view also requires CoreWebView2_18. Raw and privileged subframe navigations are
  checked by native handlers, and the native launch of OS-registered external URI
  schemes is always cancelled. The privileged main and panel views cancel it silently;
  only a person's tab sends the request on to the app-link card, which names the app
  and asks. Client-certificate selection is also cancelled before WebView2 can fall
  back to its native certificate dialog, and HTTP authentication is cancelled
  except on tabs a person reads, which defer it to the sign-in card described above. A
  missing interface or failed registration rejects the raw view or aborts
  privileged startup before the window is shown. Raw process-failure event registration
  is also mandatory rather than a best-effort observability hook.
- Raw handlers install before the first content load. Privileged views start at the
  browser-generated exact `about:blank`; Tauri's IPC/document-start plumbing is already
  registered, but no bundled application asset or page script loads until all native
  handlers install and the backend explicitly navigates to the validated app URL.
- Every raw-controller build attempt creates a construction proof obligation before Wry
  can allocate native state. The fork exposes the selected environment before controller
  creation; at that boundary the engine retains an exact browser-process handle and
  installs the Environment5 observer. A Wry construction guard owns the parent-window
  subclass registration, controller, and child container HWND through every fallible
  step. It attempts all outstanding releases on failure and returns a typed, retryable
  cleanup debt if any detach, `Controller::Close`, or `DestroyWindow` contract remains.
  Ordinary drop also retains bounded fallback debt instead of forgetting native
  ownership. The engine associates debt with the exact profile, retries it, counts any
  still-owned controller against the native-resource ceiling, and quarantines/fails
  closed rather than creating around unproven teardown. The engine then verifies
  Environment7 before any content load. Its actual
  reported UDF must canonically equal the engine-owned per-profile directory, every
  path component must be a direct directory rather than a symlink, junction, mount
  point, or other Windows reparse point, and its environment-local browser-version
  string must independently parse as an admissible Stable build. Only complete
  attestation clears the construction obligation. A failure before environment creation
  has no native process obligation; a later failure retains exact provenance and can
  retry only the controller. Missing or contradictory environment/process proof remains
  terminal and prevents an empty in-memory map from being mistaken for native absence.
- Before Tauri creates a view, the runtime version must parse as a stable four-component
  WebView2 version. The reviewed security floor and latest recommendation are
  `159.0.4402.78`, published December 21, 2026. An older Stable runtime is admitted
  with an update-recommended advisory. A newer stable major receives
  an unreviewed-runtime advisory. Preview-channel and malformed strings are
  refused (exit 78 with a native alert).
  The process also rejects documented WebView2
  environment overrides that
  can replace runtime/UDF selection, append browser flags such as `--no-sandbox`, select
  another channel, or attach script debuggers. CI and release publication
  expire this review after January 8, 2027; runtime reports an overdue-review
  advisory instead. Per-view Environment7/UDF/runtime, Environment10, Settings7, and
  CoreWebView2_18 checks remain independent capability gates.
- Microsoft acknowledged on July 14 that additional Chromium security fixes
  were not yet available in Edge/WebView2 Stable. Stable `150.0.4078.80`
  incorporated the update on July 16. Microsoft listed CVE-2026-85046 as
  exploited in the wild in Stable `152.0.4191.62` on September 2, then published
  Stable security updates through `156.0.4314.58` on October 30. It listed
  CVE-2026-125350 as exploited in the wild in `157.0.4341.46` on November 9.
  Microsoft publishes no WebView2-specific per-CVE applicability matrix;
  Zephium therefore treats the shared runtime release as a conservative floor
  rather than claiming each listed CVE applies to WebView2. The October 2 review
  independently confirmed matching x86, x64, and ARM64 WebView2 packages in the
  Microsoft Update Catalog and raised both the floor and recommendation; the
  October 6 review raised them to `154.0.4258.62`. On October 6 Microsoft
  again acknowledged a pending Chromium security fix. The October 24 review
  found no such notice remaining and four later Stable security releases, and
  raised both to `156.0.4314.42`, clearing the publication blocker. The
  November 2 review raised the floor to `156.0.4314.56`, the newest release
  with Update Catalog packages, and the recommendation to `156.0.4314.58`
  ([evidence](windows-webview2-security-review-2026-11-02.md)). The January 1,
  2027 review raised both to `159.0.4402.78`, with Catalog packages for x86,
  x64, and ARM64; its evidence is recorded beside the constants.
  The release gate preserves the
  historical notice and requires both a cleared blocker and a floor published
  after it, so changing a boolean cannot turn a known vendor patch gap into
  release evidence. That gate is a CI and release check; it does not stop a
  user's machine from starting.
- Every retained raw WebView2 environment owns one deduplicated RAII
  `NewBrowserVersionAvailable` registration. The first callback sets a sticky,
  queryable backend `restart_required` state, emits one typed engine event, and is
  replayed to reloaded privileged chrome through the typed `zephium:runtime-status`
  event. It does **not** recycle raw profiles or claim that the newer runtime was
  adopted: Tauri's privileged environments still run the old generation, so the only
  valid transition is the ordinary ordered whole-application shutdown followed by a
  restart. Automatic restart remains deliberately outside this callback path.
- A warm spare is admitted only while its profile still owns a real live
  controller. Closing the profile's final real view synchronously closes a
  matching spare as well, including typed cleanup-debt capture. WebView2 then
  performs normal process-group shutdown; Zephium retains the Environment5
  observer and exact process HANDLE until `BrowserProcessExited` and the
  signalled HANDLE agree on the same PID/generation, at which point the idle
  environment stops counting toward the eight-group ceiling. A new profile is
  rejected during that asynchronous overlap rather than briefly exceeding the
  native process/RAM bound. Packaged Windows tests must still measure exit
  latency and rapid close/open behavior under load.
- Main and panel Tauri environments install the same update event through a bounded
  UI-thread-local registry keyed by their fixed window labels. Each entry retains its
  exact environment, Environment5 exit observer, process HANDLE, and update token. Window
  destruction removes only the update handler; the exit observer remains on the same
  apartment through `run_return` and the bounded callback pump. Cleanup requires exactly
  both labels, distinct PIDs, matching exit events, and signalled exact HANDLEs before
  registrations are released. Each hardening call also verifies its Environment7
  `UserDataFolder` against the distinct assigned `main` or `panel` directory; a runtime
  that aliases those environments/processes therefore fails closed. COM references never
  cross apartments and no token is leaked.
  A sticky pre-shell bit replays a callback that fires during privileged hardening into
  the engine's global dedupe gate once startup reaches the shell. Queue saturation is
  repaired from that queryable gate on the bounded maintenance tick.
- InPrivate still creates runtime files. Raw and privileged current-generation cleanup
  is explicit and uses the same Environment5/PID/HANDLE gate. A failed generation stays
  quarantined and is never reused. Volatile per-boot provenance permits bounded
  prior-boot reclamation; same-boot state cannot be deleted and exceeding its budget
  requires a full Windows restart. Exact markers, root leases, reparse rejection, and
  byte/entry/count budgets apply equally to `private-runtime` and `privileged-runtime`.
- Engine profile retirement releases every controller and environment and arms the
  authoritative Environment5 exit continuation independently of Profile2's
  opportunistic all-data-clear callback. At that exit event the exact browser-process
  handle captured while the process was alive must already be signalled; the engine
  then verifies the persistent and private UDF directories are absent. An
  unproven process identity or process-exit timeout remains fail-closed for the process.
  Every engine-owned UDF root and typed profile directory rejects Windows
  `FILE_ATTRIBUTE_REPARSE_POINT` objects (including junctions/mount points), not only
  symbolic links. Every existing ancestor, root, and profile component must be a direct
  directory. Root/profile identity and that condition are read again immediately before
  every recursive-deletion retry, including engine shutdown cleanup and
  privileged-runtime cleanup after exit.
- **Release gates:** keep the expiring security floor aligned with Microsoft's current
  Stable security release, handle adoption of a newly downloaded runtime for long-lived
  processes, test InPrivate and native navigation-denial behavior for raw and privileged
  views, test privileged main/panel exact exit proof and separate-UDF cleanup after
  crashes/restarts/power loss on packaged Windows, and make an explicit ship/withhold or
  documented-risk decision for WebView2's missing supported file-picker interception
  surface. Environment-local UDF and runtime postconditions cover
  those registry/group-policy overrides, but neither they nor environment-variable
  rejection prove the absence of policy-injected browser arguments such as
  `--no-sandbox`: a native hostile-startup test must inspect the actual spawned
  browser/renderer command lines, tokens, job membership, and process mitigations before
  Zephium claims sandbox attestation. The current stable WebView2 COM
  surface has no supported file-chooser interception/cancellation event; do not replace
  this gate with DOM monkey-patching or experimental DevTools-protocol interception.

### macOS / WKWebView

- Persistent content profiles use named website-data stores; private content profiles
  and both privileged WebViews use non-persistent stores. Bundle metadata requires
  macOS 14.0 or newer.
- Before Tauri constructs any WebView, runtime admission requires macOS 14 or newer
  with Safari 26 or newer. The reviewed recommendation is Sonoma 14.8.10 with
  Safari 26.6.1, Sequoia 15.8.5 or Tahoe 26.7.5 with Safari 27.3.1, or macOS
  27.3.1 (December 21 security releases, reviewed January 1). Sonoma is offered
  no newer Safari and lacks the WebKit fixes of Safari 27.3. A supported system
  below that, or one whose canonical Safari bundle
  build differs from the loaded `com.apple.WebKit` framework build, starts with
  an update-recommended advisory. Newer major lines (macOS 28, Safari 28)
  receive an unreviewed-runtime advisory. The review expires for CI/release
  after January 8, 2027, while runtime
  keeps starting and reports review age to privileged chrome.
- Overlay configuration keeps Tao's allocated `TaoWindow` class and instance layout
  intact. Zephium does not use `object_setClass` to turn that live object into an
  unrelated `NSPanel`; true non-activating panel behavior remains deferred until an
  allocation-time Tao/Tauri constructor seam exists.
- Privileged chrome layout no longer stores an unretained global native pointer. The
  main thread owns a retained `WKWebView` with a non-reusable generation. Queued layout
  work resolves that retained state only when it executes, rechecks the generation and
  window attachment, and the destroy/drop path unpublishes the generation before
  releasing the retain. Chrome-coordinate state carries the same generation, so an old
  adapter cannot publish geometry for a replacement view.
- Raw content has the pinned Wry native permission denial. For each privileged view,
  Zephium verifies that the native website data store is non-persistent and immediately
  replaces Wry's permissive delegate with a retained native UIDelegate that denies media
  capture, device motion, and file selection. Optional dialog/popup delegate methods are
  omitted to retain WebKit's cancel/no-dialog default. `Permissions-Policy` remains an
  independent script-facing layer.
- Raw content also sets Wry's macOS fullscreen and Picture-in-Picture private
  preferences to false per view. Tauri's `macos-private-api` feature may enable the
  compiled fullscreen path for privileged chrome through Cargo feature unification;
  that compile-time availability is not inherited as authority by raw child views.
- Native delegate/inspector hardening must complete for the main and panel or startup
  aborts. Both views contain only the browser-generated blank document while the
  delegate is attached; application navigation occurs afterwards. Attachment is still
  not atomic with native construction.
- WKWebView does not expose Safari's complete browser UI or Safari-only Safe Browsing
  behavior to Zephium.
- Arbitrary relying-party passkey registration and assertion require Apple's
  managed `com.apple.developer.web-browser.public-key-credential` entitlement.
  The credential boundary reads the current task's exact signed Boolean before
  constructing AuthenticationServices state. Without a grant we cannot
  request authorization. The optional [Developer ID profile](https://developer.apple.com/documentation/technotes/tn3125-inside-code-signing-provisioning-profiles)
  must authorize this team, app, signer and Boolean entitlement. Apple
  approval and packaged tests are release gates.
- [WebKit](https://github.com/WebKit/WebKit/blob/main/Source/WebKit/UIProcess/WebAuthentication/Cocoa/WebAuthenticatorCoordinatorProxy.mm#L1411-L1508)
  asks the OS about access for each relying party. Denied access makes
  conditional mediation and the user-verifying platform authenticator
  probes return false. Client capabilities also come from the OS.
  [WKWebView owns WebAuthn](https://developer.apple.com/documentation/authenticationservices/passkey-use-in-web-browsers).
  The presence of PublicKeyCredential alone does not promise a platform
  passkey. Do not mask the API or override security-key support. Verify
  the OS decision in builds with and without the grant.
- [WebView2 handles Windows Hello and FIDO2](https://learn.microsoft.com/en-us/entra/msal/dotnet/advanced/webview2).
  The native authenticator is separate from site permissions and popup
  windows. A site opening a separate login window still needs a permitted
  human gesture. Card and full views use the same controller. Private
  browsing disables password saving, without altering WebAuthn.
- Engine profile retirement clear/fetch-verifies retained non-persistent stores, removes
  the profile's named store only after releasing its WKWebViews, and re-enumerates data
  store identifiers before reporting native-store verification.
- **Release gates:** attach the deny-only UIDelegate during privileged WebView
  construction rather than immediately post-build, define migration/purge behavior for
  any legacy default WK data store, and test permission/file-panel denial, data-store
  isolation, and deletion on supported macOS versions.

### Linux / WebKitGTK

- The loaded library must be WebKitGTK 2.54.4 or newer. Odd-minor
  development builds, older versions, and unrelated major lines are rejected.
  Newer stable even-minor WebKitGTK 2.x lines are admitted with an
  unreviewed-runtime advisory until the review catches up. The raw content WebContext sandbox
  flag and top-level cross-site process-swap policy are enabled and read back during
  context construction, before any WebView can launch a Web process. A rejected or
  disabled configuration therefore fails closed, but the public property is not an
  attestation of the confinement actually applied to a spawned process. The newest
  stable release reviewed in this pass is 2.54.6 (December 23, a bug-fix
  release); the enforced 2.54.4 boundary is the first release fixed for all of
  WSA-2026-0007 (November 18) and WSA-2026-0008 (December 18). The official
  advisory index and release feed were re-reviewed on January 1, 2027; 2.55 is
  an odd-minor development line. CI/release review expires after January 8,
  2027; runtime reports that expiry without disabling an otherwise admitted
  engine.
- Both privileged WebViews request non-persistent contexts. Their native permission and
  file-chooser denial handlers must install successfully, and the native context is
  checked to be ephemeral, or startup aborts. The vendored Wry adapter separately
  cancels file-chooser requests from raw tabs as well; file upload remains disabled
  until Zephium has an origin-labelled broker.
- Persistent profiles have separate on-disk contexts. Private tabs in one profile share
  a single verified in-memory context, so their cookies/storage form one process-lifetime
  incognito session without sharing across profiles.
- Download denial is installed once on each raw WebContext before its first load;
  opening and closing tabs does not accumulate context-global denial callbacks.
- The current integration uses the GTK3/WebKit2GTK 4.1 bindings. Top-level cross-site
  process swapping reduces process reuse but is not WebKit full site isolation, does not
  promise a process per origin/frame, and remains engine-controlled. Other WebContext
  callbacks are context-global and require explicit single-owner lifetime management.
- No Linux package is built or published: the release workflow produces macOS and
  Windows installers only, and CI compiles and tests the Linux code on Ubuntu as a
  source gate. The earlier Fedora RPM path and its real-WebProcess confinement CI
  were removed with Linux support, so nothing here is runtime sandbox attestation.
  A future Linux release must restore a package that carries a
  `webkit2gtk4.1 >= 2.54.4` dependency, with runtime admission as the final gate, and
  re-establish confinement evidence.
- **Release gates:** rerun the confinement probe through the packaged application on
  supported hosts and inspect its actual process tree. Add an in-renderer or
  equivalent-credential host-file denial probe and identify the filter policy before
  claiming filesystem confinement or filter provenance. Also validate private-context and
  context-global-handler lifetime. Native erasure tests must write
  cookies, local storage, IndexedDB, Cache API data, and cacheable responses; destroy
  every view/context; clear and drain GLib callbacks; reopen the exact profile; and prove
  both API-level absence and that delayed processes do not recreate the directory. Keep
  distro/runtime floors synchronized with WebKit advisories and define a supported
  portable package path.
  The GTK4/WebKitGTK 6 migration must retire the explicitly allowlisted GTK3 advisories
  and re-audit the vendored Wry patch.

### Offline macOS extension adaptation

The package-neutral macOS compatibility materializer is offline and
non-authorizing. It accepts only an already authenticated closed MV3 tree plus
its canonical index, rejects source drift and reserved-path collisions, and
emits a distinct closed tree and metadata with `product_authority=false`. It
cannot mint a catalog row, install, profile grant, runtime witness, controller,
or redistribution decision. Generated resources live under a reserved
namespace; source and output manifest/tree/index identities are all rebound.

Compatibility release preparation must consume that complete artifact, not an
extension directory detached from its receipt. The release boundary requires
the exact root inventory, revalidates the receipt's non-authorizing header and
closed output identity, copies the captured receipt without re-reading it, and
binds its digest, target, and input identity into deterministic CRX3 release
evidence. It also inserts those exact bytes at a digest-derived reserved path
before re-indexing and zipping the release tree. This closes receipt-loss and
tree-substitution seams but still grants
no signature, legal, catalog, install, runtime, or product authority.

Catalog authority is a separate mandatory transition. Schema 2 signs a
strictly ordered, unique compatibility-receipt cohort per package and binds
each receipt's exact bytes and adapted pre-signing
manifest/tree/index/count/size identity. The containing package row separately
binds the post-rewrite release tree. Receipts are capped at 64 KiB and eight
targets per package. Schema 1 cannot carry them, and schema-2 inventory hashing
uses a new domain that covers every receipt field. Brokered macOS manifest
admission fails closed unless the catalog contains its exact versioned target
and the canonical release tree contains its exact digest-derived resource. The
product gate verifies those embedded bytes before repository activation; a
digest-only row cannot stand in for the receipt body. These checks authenticate
reviewed adaptation evidence but do not make that evidence a signature,
redistribution decision, user grant, live lease, or native controller
capability.

The adapter preserves native extension principals and namespace objects. It
does not expose a generic page-world API, fetch port, or native-message channel,
and it leaves upstream `MAIN` scripts unchanged. File match patterns are
removed until a separate per-extension file-URL grant exists; exact removals
are part of the sealed surface contract. The webNavigation endpoint is injected
only into an isolated content world and supplies only two absent same-document
event objects to that extension's own worker. Messages have a fixed channel and
kind, bounded URL, validated native tab/frame identities, and a restricted URL
scheme; reported changes come from the endpoint frame's actual location. A
hostile page may dispatch the fixed DOM signal, but it cannot supply a URL or
cross the isolated-world runtime boundary, and unchanged locations are ignored.
The authenticated macOS product gate independently serves a hostile raw page
before its document-end content script. The page requires Tauri, Wry,
principal-handler, and privileged extension APIs to be absent, then installs
forged `chrome`/`browser` objects and poisons its own DOM setter. WebKit's raw
page does expose the restricted external-messaging
`browser.runtime.connect/sendMessage` pair. The lower live gate has both that
raw page and a separate extension address the exact known extension context
through message and port APIs, then has a delayed isolated content script read
the target worker's delivery counter. Only exact zero passes; no timeout is
interpreted as refusal. Zephium preserves any `externally_connectable`
declaration as unmodeled authority and cannot classify it runnable.
Extension execution must still settle through its isolated world without
touching either forgery. This is real product-path boundary evidence, not a
claim against a native WebKit sandbox escape.
The production History API signal may originate only from Zephium's native
committed-URL observer. The macOS host emits the constant, payload-free event
only after the exact current main-frame epoch accepts a changed same-origin
URL, and does so independently of extension presence. It evaluates the event
in WebKit's default client world so page code cannot replace the constructors
used to dispatch it. The authenticated product gate proves both the native URL
observation and cross-world DOM delivery in the native and brokered runtimes.
Same-URL `pushState`/`replaceState` calls remain unsupported: allowing a
page-dispatchable event to report an unchanged location would let hostile
content manufacture extension navigation events. Subframe History API changes
that do not update the top-level WKWebView source remain limited to native
`hashchange`/`popstate` delivery inside the injected frame.

Installed optional-authority edits are browser-owned transactions, not a
generic permission bridge. Privileged chrome echoes only a bounded optional
declaration index and exact install/catalog/grant revisions from its current
authenticated projection. The serialized extension service resolves that
index from a freshly authenticated manifest and refuses required, missing, or
stale declarations. A changed edit first retires every native context for the
install, commits one grant CAS only after the Store proves native ownership
absent, and reactivates only the contexts that were live. A no-op does not
touch WebKit or durable state. Store uncertainty quarantines management until
restart; a definite pre-commit refusal restores the old runtime. Page content
cannot name a permission, package, profile, runtime, or native object through
this path.

Profile-wide safe mode and site denials are a separate revisioned Store
authority, never implicit grant mutations. The complete policy is loaded in
the same profile transaction as installs/grants and is bound into runtime and
native-plan identity. A changed write cannot commit while any native ownership
row for the profile exists; the serialized service retires the whole bounded
profile cohort before CAS and restores only the exact previous live keys on a
definite refusal. Outcome uncertainty closes management until restart.
Privileged IPC carries only the exact policy revision and booleans. Shell alone
derives a canonical HTTP/HTTPS DNS-or-IPv4 whole-host scope from the focused
committed URL, so page/chrome JavaScript cannot submit a URL or pattern.
Core document witnesses and transient `activeTab` redemption independently
reject a profile-denied site before any engine scripting permit is issued.

The macOS live gate proves that an explicit exact-host denial overrides a
broader granted host pattern while a different host remains granted, and that
content-script execution follows the effective denial and later restoration.
The probe applies and exactly reads back both native dictionaries. Authenticated
native and brokered product gates then prove the durable policy transaction,
native rebind, denied execution, restoration, uninstall erasure, and clean
restart. File, wildcard, path-specific, userinfo, and IPv6 scopes remain
unavailable rather than being approximated.

### Extension compatibility broker

The macOS native extension compatibility broker is a narrow zone-1 service,
not native-messaging authority for installed extensions. It accepts only the
fixed internal identifier `app.zephium.extension-broker.v1`, a canonical
versioned string request, and a loaded context belonging to the exact retained
controller. Product authority must have admitted the distinct brokered
compatibility profile, and the published runtime must consume an operation-
specific witness proving the effective API grant before Shell sees a request.
The closed operations are read-only recent history, browser-default search in
the current or a new tab, and restoration of the newest closed current-space
tab. They carry no SQL, path, provider, arbitrary URL, hostname, window/native
tab identity, arbitrary application identifier, generic fetch, or page-world
payload.

Native, Shell, and Store enforce independent bounds: 1,536 request bytes, a
1,024-byte search query, 64 KiB response bytes, 100 history rows, 32 durable
recently-closed regular tabs, a five-second native deadline, 8 pending requests
per profile, and 32 process-wide. History reads remain profile-scoped, reject
degraded/recovery-required storage, inspect only a bounded recent window,
deduplicate URLs, validate navigation schemes, and sanitize titles. Search
passes only through the browser's default-provider classifier and existing
navigation lifecycle. Restore requires the exact focused profile and space,
excludes incognito state, validates the durable record again, and creates a
fresh item/native identity. Retirement and shutdown cancel retained callbacks;
late Store results can settle only the exact runtime generation and request
identity. The ordinary
`macos.wkwebextension.v1` profile still prohibits `nativeMessaging` and cannot
mint broker witnesses. Persistent ports and arbitrary native hosts remain
unsupported.

This boundary has a source-free live product gate for both sides of the policy
split. The ordinary native profile proves that its denied broker-only grants do
not reach the channel. The distinct brokered profile proves authenticated
repository selection, durable grants, native controller/context binding, exact
runtime-witness consumption, a real profile-scoped Store read, bounded JSON
delivery back to extension JavaScript, runtime retirement, repository cleanup,
and clean Store restart. The non-shipping gate coordinator uses a dedicated
bounded reader rather than the product Shell's fair read queue; Shell settlement
and queue fairness remain independently tested. No extension compatibility
claim may rely on these operations until an exact reviewed adapter, packaged-app
coverage, and release-build resource/endurance measurements also pass.

## Features deliberately not claimed

Public extension metadata parsing, store-listing recognition, original CRX
authentication, and upstream checkpoint comparison are non-authorizing
boundaries. Neither a parsed policy nor a recognized store URL may mint an
existing Verified manifest witness. The new conditional metadata transport
replays only content-derived ETags; an HTTP 304 does not authenticate cached
bytes, advance trusted time, or extend signed policy expiry. Production Beta
installation remains disabled until separate admission authority, signed
policy receipt consumption, repository/transform reauthentication, and native
recovery are composed and tested. Store now commits bounded source provenance
and monotonic publisher history atomically with installation and grants;
complete expected provenance is rechecked on cohort reads, and native grant
reads validate its output-manifest and high-water joins. Neither these rows nor
their constructors authenticate package bytes or mint native ownership.
Uninstall retains upstream history; profile erasure scrubs it.

The opt-in public-policy client now verifies the complete TUF chain and exact
shared target, then compares role/policy/time high-water marks and preserved
publisher revocations. It only accesses fixed versioned metadata and the one
content-addressed policy target. Every response has a hard byte ceiling before
duplicate-key parsing; remote lengths cannot override it. Delegated roles and
extra targets are rejected before following them. Root keys require 2-of-3,
and decoded public keys cannot be shared across signing roles.

Durable acceptance uses one private-file record for checkpoint and target,
exact prior-state comparison, synced atomic replacement, and fail-closed
recovery. An unsettled mutation returns no accepted receipt. Old receipts are
invalidated on replacement or owner teardown; monotonic time also prevents a
wall-clock change from extending their lifetime. Disk contents alone cannot
recreate an accepted receipt: reopening recovers structural high-water state,
then fresh signature verification is required. No production root is compiled,
no desktop loop consumes these receipts, and Windows private-cache support is
still absent. There is no remote revocation-reversal authority in this client;
a reviewed reversal requires a separate explicit client contract.

The separate Beta source authority now consumes complete authenticated CRX/tree
receipts and fresh durably accepted policy. It requires an exact compiled
target/version opt-in, rejects revoked publisher keys/original CRX digests,
checks supplied upstream high-water state, and applies a closed declaration
policy to required and optional authority and nested execution semantics.
An absent upstream manifest key is permitted only on the structural source
entry point; a supplied key must match the original CRX publisher. The existing
Verified parser entry point still requires its exact reviewed manifest key.

`ProductAdmittedBetaSource` cannot be cloned, deserialized, or passed to a
Verified native plan. It owns the original tree receipt and rechecks policy
expiry/supersession when read. Its local package revision and previous upstream
checkpoint must still be rejoined with Store at commit. It grants no provider,
transformation, output-tree, permission, filesystem, or native execution authority;
those subsequent authorities must bind its exact source identity. In particular,
copying authenticated input to a sink is sufficient to analyze source but never
proves durable materialization. No public Beta installation is enabled by this
new source witness.

The separate prepared-artifact boundary now authenticates exact on-device
output for the initial key-identity transformation. It rechecks original CRX
identity and length, uses the authenticated developer SPKI (never a co-signer
or metadata-supplied replacement), preserves other file bytes and the complete
admitted permission/execution declarations, and seals/re-hashes the closed
filesystem tree. Stored JSON is only evidence: reopening recomputes it from
fresh admitted source and the original CRX. No path is exposed by the artifact
type. Provider eligibility, user grants, installed-repository authority, and
native ownership remain independent; structural provenance cannot supply them.
Interrupted prepublication stages are removed only within a known bounded
namespace. Published output survives reopening but must pass full verification.
Mutations are single-flight and invalidate prior receipts before they begin;
unknown settlement keeps the owner poisoned until recovery.

**Site settings.** Settings ▸ Privacy ▸ Site settings lists the focused profile's
saved decisions per kind and changes or removes them. On macOS they come from the
page-permission catalog through the same revision-checked patch path as the prompt;
on Windows from the human WebView2 profile (`GetNonDefaultPermissionSettings`,
`SetPermissionState`), reached through a live human view of that profile, so the list
reports itself incomplete when none is open. Pop-ups come from `popup_sites` and Downloads from `download_sites` on both.
The actor chooses the profile; chrome supplies only a canonical origin, a closed kind
and a decision. A private profile lists nothing and every change to it is refused. The
same two commands (`site_permissions`, optionally for one origin, and
`site_permission_set`) are what the address field's site panel uses for the page in
front. It reads them only while open, and a private window shows no permissions to
change.

The following are roadmap items or disabled backends, not current security guarantees:

- on macOS, website notifications and any permission beyond camera, microphone and
  geolocation. WKWebView delivers the Notification API to a non-Safari app only through
  WebKit's C notification-provider SPI or its built-in notifications, which are an
  internal feature that is off by default and depend on Safari's push daemon and
  private entitlement; neither is a stable path, so `Notification` stays denied;
- on Windows, Zephium-branded notifications that focus their tab when clicked;
- Linux as a supported platform: the code stays in the tree, but the app refuses to
  start there;
- native Windows release qualification of downloads/protection,
  guaranteed malware detection (macOS runs no download reputation check), and
  automatic transfer resumption;
- Chrome/Firefox extension compatibility beyond the subset in
  `docs/extension-release-scope.md`;
- signed blocker-list publication or full filter-list semantics: the release seed is
  bundled and the official lists update over HTTPS from their publishers, but TUF
  publication is unprovisioned, so no list update carries a Zephium signature, and
  packaged enforcement/endurance proof is still a release gate;
- an anti-phishing service, or any way past a certificate error for a public site;
- rollback-resistant update metadata: the updater (`desktop/src/updates.rs`) verifies a
  minisign signature on artifacts referenced by HTTPS `latest.json`, including the
  exact bytes consumed at installation. Metadata is not independently signed, and
  there is no durable highest-accepted-sequence beyond comparing versions. Payloads
  are size-bounded and held through anonymous owned files. Windows retains a bounded
  checkpoint before shutdown; recovery requires fresh HTTPS release metadata and
  payload verification with the embedded key. The macOS installer
  restores the original on failed publication, retains its backup if rollback
  fails, and requires manual installation when app-folder write access is denied;
- application-level encryption of profiles or session data;
- Chromium-equivalent full site isolation on every platform.

Keeping a feature disabled is the required safe posture until its complete broker and
tests exist. Documentation and marketing must not present these items as implemented.

## Production release gates

Before describing Zephium as a production-hardened privacy browser, all of the following
need an explicit implementation, native integration tests, or a documented accepted
risk. The recurring engine-floor, advisory, and fork-review procedure is defined in
`docs/security-maintenance.md`:

1. Close the platform integration gaps above: independently test the blank-bootstrap
   privileged construction path and native deny handlers, attach the macOS privileged
   UIDelegate at construction, decide and document the Windows file-picker and
   page-initiated print limitations, obtain and verify the macOS browser public-key
   credential managed entitlement before enabling browser-native passkeys,
   establish privileged process-group teardown seams, continuously refresh all three
   engine security floors, provide a release/update SLA before their review expiries,
   and handle WebView2 runtime replacement for long-lived processes.
2. Run packaged hostile-page tests on real supported Windows and macOS systems
   for IPC absence, custom-protocol absence, navigation/popup/download/permission denial,
   privileged file-picker policy, scripted print denial (top-level, initial blank,
   `srcdoc`, dynamic, and cross-origin frames), malicious PDF `/Named /Print` and
   clickable print actions, cross-profile cookies and storage, privileged-view
   non-persistence, renderer crashes, queue overload, process mitigations/confinement,
   and ordered shutdown. Source-level/unit CI is not a substitute for these tests.
3. Exercise the implemented crash-resumable profile-deletion coordinator through native
   engines. Write and then verify removal of cookies, cache, service workers, IndexedDB,
   local storage, WebSQL where present, HTTP authentication state, and engine caches for
   persistent and incognito profiles. Inject crashes and ambiguous storage outcomes at
   every authorization, native-proof, filesystem, and journal-finalization boundary.
4. Keep unsupported download adapters disabled until their brokers are complete and
   adversarially tested. Qualify the macOS file broker
   on signed release artifacts. The ad blocker ships on by default with the bundled
   seed; calling its protection stable and continuously maintained additionally
   requires provisioning and exercising the production trust domain and exact
   licensed list package, plus the packaged cross-platform enforcement, external-review,
   and endurance gates in `docs/adblock.md`.
5. Rehearse the production workflow with protected publisher credentials and verify
   its signed/notarized artifacts, SBOM attestations, encrypted symbols, and signed
   rollback-resistant metadata on real installer hosts. Exercise the updater's
   background download and relaunch-to-install path on both signed platforms, and decide
   whether a durable sequence check is needed beyond version comparison. Track every
   explicit Cargo advisory exception to removal; adding one is a reviewed risk
   acceptance, not a routine way to make CI green.
6. Pass recorded 1/10/50/100-tab and 24-hour endurance budgets for RSS, process/handle
   growth, crash loops, database growth, CPU wakeups, battery use, startup, and shutdown
   latency under adversarial workloads. Queue and view-count bounds alone are not a
   performance or denial-of-service proof.
7. Audit network traffic and native-engine policy on each OS before making stronger
   privacy or telemetry claims.
8. Obtain an independent audit of the native/Wry/OS boundary and remediate its release
   blockers before calling the browser stable or trusted for a large daily audience.

## Threat model

In scope are hostile pages attempting to reach native APIs, privileged-view XSS,
cross-profile data leakage, malicious navigation and protocol handling, permission and
download abuse, page-controlled resource exhaustion, persistence of private state, and
unsafe teardown/recovery.

The shared extension native-ownership journal remains cleanup-authoritative
during session recovery. Recovery mode rejects every new ownership `Begin` and
every acquire-directed `Transition`, but it must continue accepting exact-CAS
release-directed `Transition` and `Clear` mutations for already-journaled rows;
otherwise recovery could permanently strand a native owner and block safe
profile deletion.

Native-ownership clock and phase validation detects internally inconsistent,
torn, or corrupted journal histories before reconciliation. It is not an
external anti-rollback mechanism: an attacker who coherently restores the
entire shared database to an older valid state is outside that guarantee.

Not defeated by this architecture are a native engine sandbox escape, compromise of
the Rust process or shipped bundle, an already-compromised OS/user account, physical
access, swap/hibernation/backup forensics, traffic analysis, fingerprinting, or an
upstream supply-chain compromise. Runtime floors, dependency policy, signing, and rapid
updates mitigate some of these risks but do not remove them.

## Per-PR security checklist

- [ ] No raw tab gains Tauri IPC, a Wry IPC handler, a privileged initialization
      object, or a content-reachable custom protocol.
- [ ] Every new privileged command has an explicit caller policy, Rust-side input
      validation/bounds, and the smallest Tauri capability set.
- [ ] Every new navigation path uses the core and native scheme policy; no blocked URL
      is forwarded to the OS without a separate, user-gesture-aware broker.
- [ ] Page-derived strings and bytes stay tainted, bounded, and out of privileged HTML,
      command strings, filesystem paths, and in-process decoders.
- [ ] Profile context changes include cross-profile cookie/storage tests and document
      exactly which data remains shared in `meta.sqlite`.
- [ ] Incognito changes prove that session/history/favicon persistence is rejected and
      that privileged UI storage is non-persistent; tests account for engine-created
      temporary files and abnormal termination.
- [ ] Permission, download, popup, extension, content-blocking, and favicon code preserves
      its documented boundary behavior unless its complete policy and native tests land
      together; do not call a fail-open per-request blocker decision “fail-closed.”
- [ ] Release devtools remain disabled; privileged navigation lock, CSP, response
      headers, incognito construction, retained fail-closed native delegates/handlers,
      mandatory hardening installation, and label-scoped projection delivery remain
      intact.
- [ ] Queue producers remain non-blocking, memory remains bounded, overload behavior is
      tested, and accepted work cannot reorder across lifecycle barriers.
- [ ] Mutating IPC reserves the process-local result ledger before FIFO admission;
      pending/processed dispositions remain queryable until main chrome acknowledges them,
      and no process-local operation result is described as cross-restart durable.
- [ ] View lifecycle changes preserve the warm set, the 24/64 application watermarks, the separate
      75-resource native ceiling (83 with agentic contexts), visible-leaf protection, exact discard probes, and the
      rule that unsafe pages are not force-discarded to admit new work.
- [ ] Reentrant native work keeps typed normal/maintenance/observation/lifecycle/close/
      shutdown priority, keyed displacement rules, and a reserved non-droppable shutdown
      barrier.
- [ ] Linux WebKitGTK, macOS/Safari/WebKit, and Windows WebView2 capability/version floors
      remain aligned with supported packages and current security advisories; their
      review deadlines fail CI when stale.
- [ ] Profile-erasure changes preserve process-lifetime tombstones, exactly-once public
      completion, native in-flight state after a caller timeout, symlink-safe typed
      paths, and platform-specific post-clear verification. Do not call engine-only
      verification a complete profile deletion.
- [ ] Shutdown changes preserve command ordering, the durable snapshot/flush barrier,
      result-bearing main-thread dispatch, the eight-second outer application deadline
      around Windows' five-second process-group proof and bounded UDF removal, terminal
      post-teardown behavior, and fresh per-run private generations. Unproven older
      generations are never reused; only exact marked prior-boot data is reclaimed.
      Same-boot budget exhaustion remains recoverable by restarting Windows, and unknown
      objects require explicit manual remediation rather than inferred ownership.
- [ ] Dependency/source-policy and full frontend/build lockfile audits remain blocking CI
      gates; exact advisory exceptions stay justified, reviewed, and tied to removal work.
- [ ] This document is updated when a guarantee or accepted platform limitation
      changes.

### Person-started desk agent sessions

The main frame admits a session for the active regular profile and Space, a linked task area, and a trusted local folder. The installed provider runs with the operating-system user’s authority, including project hooks. Full access requires explicit confirmation. Each session grant scopes task writes to its linked area. Browser access starts off and the person can revoke it while the session runs. Control requests to start or stop a session and proposed handoffs wait for the person’s decision. Stop, profile deletion and shutdown revoke the session grant.

### Work Computer capability gate

Bounded file text, tool arguments, copied review inputs and command output are also checked for recognized credential and private-key shapes before model disclosure or evidence persistence. Matching content is withheld with a fixed refusal; matching names are excluded from listings and searches. This heuristic does not identify arbitrary secrets.

Computer inspects granted folders and proposes file writes and edits that the
person approves one diff at a time. A shared
path policy excludes `.env*`, named credential stores, private-key extensions and
browser credential files from reads, listings and searches, including Unicode case aliases
(such as long-s ſ) and alternate-stream/trailing-dot spellings. Regular files with multiple hard links
are refused. Unix inspection opens components relative to held directory descriptors
with `O_NOFOLLOW`; Windows inspection retains its directory/reparse checks and adds
handle-based hard-link checks. Search loads local ignore files through the same
bounded reader and does not load parent or global ignore configuration. Project
descriptions use those same guarded readers/listings; their Git state is explicitly
unavailable and does not launch an independent Git process.

Arbitrary commands and coding-agent hand-offs fail before spawning, regardless of
prior approval. Legacy Connection CLI execution, login-shell discovery and automatic `gh` status probes are also gated; service consent cannot enable that path. Configured MCP servers remain separately authorized service capabilities, not Computer subprocess grants. Narrow Git status/diff/check execution and public-only gh reads use the independently owned private guard on the measured macOS build. The separate `review_changes` implementation reviews only the current part's
approved before/after edits in a private copy, with a synthetic Git baseline. It
refuses intervening file changes and never reports original repository status or
history. Native profile qualification is limited to Apple silicon macOS build `25G83`: its tested Seatbelt profile denies
network access, fork and child spawning and permits writes only to generated Git
metadata and scratch. System startup requires read access to the literal `/` directory;
there is no recursive root grant. User-home/private-root and symlink probes use
open-only helpers that never consume secret bytes or directory names; absent
real targets are reported separately from denial evidence. Windows LPAC token,
ACL and job adapters remain gated pending physical Windows qualification. Darwin
spawn closes all non-stdio descriptors atomically; child reap and shutdown share
the process registry lock. Qualified single-process cleanup signals only its exact unreaped child, so a group change cannot evade Stop or cause an unrelated group member to be killed; independently reaped legacy children remain group-only. Stop is reported as confirmed only after exit is observed.

`git_changes` compares 1–64 selected ordinary text paths with their current SHA-1 Git index content. A typed no-follow broker reads only index v2/v3 and selected loose or pack-v2/idx-v2 objects; it never reads source configuration, hooks, alternates or HEAD. Protected-path object IDs (including aliased IDs and delta bases) are refused. Checksums, CRCs, offsets, delta cycles/depth, input/output budgets and source identities are checked, and the index plus selected working files are revalidated before disclosure. Only validated text copies enter the qualified runner. This is a content comparison, excluding staged-versus-HEAD, untracked files, modes and filter transformations; unsupported layouts and `.gitattributes` inputs fail closed. Both current-index inspection and approved-edit review send only validated before/after text maps to the private current-executable guard; original grants and repository metadata never cross that protocol. The guard owns snapshot creation through verified close and runs five closed Git stages with a 90-second independent operation clock and 15-second per-child clock starting before spawn. Host EOF and Stop terminate the exact owned child; no cleanup receipt is accepted before its reap and snapshot close. Native host-death and Stop fixtures plus connected ComputerTools receipts qualify this narrow route, not a model or durable Store end-to-end flow. The broker has a cooperative 5-second processing budget. Review, Git-index, Python and gh workers each have four process-wide custody slots, a 10-second filesystem-phase bound and respective 90/100/40/30-second caller bounds. Slots belong to the physical worker through acknowledged cleanup; a bounded caller timeout or Stop cannot release an unsettled worker or advertise clean shutdown. Windows implementation is source-checked but runtime-gated pending native qualification.

`python_tests` runs selected stdlib unittest modules and explicitly supplied supporting text files in a read-only copy. The qualified Apple silicon macOS class enters a private current-executable guard before app initialization. Its single bounded request carries only filtered relative filenames, text and module names, never source grant paths or credentials. The guard owns private snapshot creation and cleanup, rejects incomplete/unknown requests, and requires a fresh Prepared challenge before launch. It directly launches the actual Apple Command Line Tools Python 3.9 framework executable with a 256 MiB fatal active/inactive footprint limit. Its fixed isolated bootstrap seals Seatbelt before any project import and emits one private readiness prefix; that prefix is consumed and withheld from model evidence, and duplicate/malformed prefixes fail closed. The executable, framework and complete stdlib/extension/bytecode closure are pinned; the private Apple spawn SPI and custom profile require requalification after OS/runtime changes and fail closed when unavailable. The profile permits only metadata at literal `/`, selected copied inputs and fixed system/runtime reads; it permits no exec, fork, network or regular-file writes. Request intake is bounded to 10 seconds and the guard has an independent 35-second operation clock. The child’s 15-second wall clock starts before spawn; status writes cannot postpone it. Host control EOF and Stop cause exact owned-child termination, and the guard retains custody until reap and verified snapshot close before acknowledging cleanup. Shutdown closes the control channel synchronously without killing the guard. Target processes inherit no control/status descriptors. Combined output is held and capped at 64 KiB. No hard CPU-seconds or thread-count guarantee is made. Recognized secrets are withheld before any live output or evidence, including values split across pipe reads. Source contents are rechecked before accepting the result; empty suites and missing summaries never count as a test pass. Windows has shared typed requests and read-only LPAC/Job dispatch source, but requires a pinned packaged runtime and physical qualification before availability. This class does not run pytest, install dependencies or perform general project builds.

`github_cli_repository`, `github_cli_issue` and `github_cli_pr` provide bounded public GitHub reads only after an explicit “Use GitHub CLI (gh)” choice. That choice is distinct from cached generic service consent. The Apple silicon macOS `25G83` implementation executes a digest-pinned private copy of the installed Homebrew gh `2.96.0` image (this is a local runtime pin, not production distribution support), with a private home and exact generated read-only `http_unix_socket` config, fixed argv/environment, closed inherited descriptors and no provider credential. Seatbelt permits only its exact private AF_UNIX endpoint (no IP grants), fixed system/runtime reads and a read-only private copy; it denies regular-file writes, fork/spawn and other network access. Literal `/` data access remains necessary for startup; the only extra sysctl is `hw.pagesize_compat`. The one-use local route forwards no child-selected resource, headers or credentials: the app captures a fixed public repository/issue/PR GET, uses vetted public DNS addresses at the connector, disables proxies and redirects, caps the full body and checks decoded credential shapes before any child/model disclosure. Execution is capped at 15 seconds and 64 KiB combined output, with a separate 10-second preparation bound and 12-second broker bound. The private guard owns the pinned image, socket and child through reap and verified copy removal. It has a 30-second independent clock; host EOF stops the exact owned child. Only a fresh guard challenge issued after the validated native socket request admits one bounded public response from the app; no remote URL or credential enters this protocol. Privacy and limit failures retain their typed reason after cleanup. Four separate DNS-worker slots remain occupied until blocking resolution actually returns, even after the requesting future is cancelled. The broker nonce is transient and never enters receipts. Private repositories, account reads, arbitrary API paths and writes remain unavailable. Windows implements the same typed request and AF_UNIX broker transport, with a digest-pinned official gh 2.96.0 image, no-capability LPAC/Job launch, and one no-delete-handle-pinned `IO_REPARSE_TAG_AF_UNIX` endpoint ACL exception. Generic reparse points remain denied. Endpoint names are limited to 100 UTF-8 bytes and local drive paths on Windows. Its packaged runtime, endpoint ACL/LPAC interoperability, denial/Stop/cleanup matrix and physical machine qualification remain outstanding, so Windows availability stays closed. These are controlled native/local-socket qualification results, not live GitHub account proof.

An approved write or edit resolves through the same path policy, writes
atomically after checking the prior digest. Unix creation, publication and cleanup
are relative to held directory descriptors; Windows guard markers are created
relative to the held parent before pathname-based publication. These checks reject
observed changes; they are not a compare-and-swap against hostile same-user writers.
Generic moves and deletes remain unavailable. The qualified macOS `trash` tool
accepts regular text files up to 64 KiB, matching the approved restore contract.
It binds source identity and digest across approval, durably stores a private
saved copy and receipt before same-volume staging, then requires NSFileManager's
returned Trash item to match the original inode. No permanent fallback exists.
A dropped or cancelled queued request cannot start a later removal; a native
request already dispatched is settled from its actual acknowledgment. Uncertain
results retain recovery and are never replayed automatically. `recoveries` is
profile- and current-grant-scoped; `restore_saved` requires ordinary file approval
and exclusive creation at the original path. It restores saved text, not original
metadata. Recovery storage is protected from all Computer paths and snapshots.
The journal admits at most 64 active/incomplete records per profile and retains 256 verified completed/restored records. Older eligible history expires only after acknowledged native completion and empty staging/backup directories; active copies, staged originals and OS Trash are untouched. A durable expiration marker permits exact-entry metadata cleanup after a crash without replaying a file operation. Unknown contents are preserved, and missing/expired receipt IDs always fail closed. New completion markers order retention; legacy markers remain readable.
Binary files, directories and cross-volume Trash remain refused. Windows has a
handle-bound staging and IFileOperation backend requiring recycle pre-admission,
exact returned-item acknowledgment and no abort; its runtime gate stays closed
until the private namespace and Recycle Bin matrix pass on Windows.

The qualified macOS `move_file` tool uses the same text, approval, grant and
same-volume bounds. It stages the verified original, requires native Trash
acknowledgment for a separate recovery copy, then publishes the original with an
exclusive handle-relative rename into the approved destination directory. The
original identity and permissions survive. Durable receipts distinguish backup
acknowledgment from confirmed publication; cancellation, destination conflicts or
unknown native results retain recovery without replay or overwrite. Restoring a
saved copy is a separate approved action and does not undo a completed move.
Windows contains the matching pinned-handle implementation but remains runtime-gated.

Process groups, Windows JobObjects and command classification are lifecycle/approval
mechanisms, not a sandbox. The retained runner uses a fixed environment and no Unix
login shell. Native Windows runtime qualification remains outstanding. This policy
cannot identify secrets stored in arbitrary ordinary file contents and is not a
claim of complete secret detection or same-user process isolation.

Profile deletion removes the exact extension registry, its temporary file and
profile-owned staging through the existing deletion journal. Cleanup failures
retain that journal entry for retry. Package preparation does not hold a profile
lifetime lease. Shared package collection remains with the extension cache prune.

Startup compatibility rebuilding runs on the blocking worker pool, using
profile-independent temporary package directories. Prepared registry commits
compare the exact captured registry bytes under a short commit/unlink guard;
profile deletion, uninstall and newer access choices win over stale work.
That guard never covers package preparation or native work and does not lease a
profile lifetime. Shutdown seals background admission, and the shell rejects
late results for missing, deleting or private profiles. Bounded preparation
failures join the existing per-profile extension status readback; Retry carries
the displayed profile and installation identity in one native request.

Ordinary extension mutations cannot recreate a missing registry. A fresh install
registers a bounded, revocable ticket before final native profile validation;
Store deletion cancels matching live tickets under the registry guard. A ticket
holds no deletion lease and dead tickets leave no profile history. Once startup
restore finishes, a missing runtime status is a visible failure even if bounded
actor admission rejected the startup delivery.
