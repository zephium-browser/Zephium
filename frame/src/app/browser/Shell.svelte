<script lang="ts">
  const loadWorkWorkspace = () => import("./WorkWorkspace.svelte");
  // Loaded on the first visit to Work, the only place it shows.
  let accountButton: ReturnType<typeof importAccountButton> | null = null;
  function importAccountButton() {
    return import("$features/account").then((account) => account.loadAccountButton());
  }
  const loadAccountButton = () => (accountButton ??= importAccountButton());
  // Prism stays off the startup graph: the button and picker load after.
  // Dynamic like the panel's own path to Notes, so the feature's entry is
  // never a startup request.
  const loadNotesPage = () => import("$features/notes").then((notes) => notes.loadNotesPage());
  import LazyView from "$shared/ui/LazyView";
  import { commands, type TabView } from "$shared/ipc/bindings";
  import { newTabImage } from "$session/newtab-background.svelte";
  import SkyLight from "./SkyLight.svelte";
  import RenderBoundary from "$shared/ui/RenderBoundary";
  import { loadClearSiteData, loadSettings } from "$features/settings";
  import { EssentialTile } from "$features/essentials";
  import {
    AddressField,
    SiteDetails,
    SiteHead,
    findInPage,
    loadDownloadRequestOverlay,
  } from "$features/address";
  import { SidebarPagePermission } from "$features/permissions";
  import { Dock } from "$features/dock";
  import {
    DownloadIndicator,
    DownloadPulse,
    DownloadStatus,
    loadPrismChrome,
  } from "$features/downloads";
  import { loadMediaPlayer } from "$features/media";
  import { mediaPlayer } from "$domain/media-player";
  import { UpdateNotice } from "$features/updates";
  import { EssentialsRail } from "$features/essentials";
  import { chooseFromButtonMenu, ExtensionsSection, PinnedExtensions } from "$features/extensions";
  import { loadWebExtensionManager, StoreInstallRail } from "$features/webext";
  import { sidebarTree } from "$features/tabs";
  import { SidebarBody } from "$features/tabs";
  import { SpaceBar } from "$features/tabs";
  import { TabList } from "$features/tabs";
  import { TabRail } from "$features/tabs";
  import { loadNavigationError, loadTabCapacityState } from "$features/tabs";
  import { selectionGlide } from "$features/tabs";
  import * as tabDrag from "$session/tab-drag.svelte";
  import { requestTab } from "$session/work-tab.svelte";
  import { expanded as sidebarWidth, expandBriefly } from "$session/sidebar-mode.svelte";
  import { uiCommands as ui } from "$domain/ui-commands";
  import { airspaceCut } from "$session/airspace.svelte";
  import { untrack, type Component, type Snippet } from "svelte";
  import { clearRequest } from "$domain/site-data";
  import { BlockerShield, HidingBar, hideElements, toggleSiteProtection } from "$features/blocker";

  import { onDestroy, onMount, tick } from "svelte";
  import Button from "$shared/ui/Button";
  import { events } from "$shared/ipc/native-events";
  import { askSettings, handleNativeSection } from "$features/settings";
  import * as m from "$shared/i18n/messages";
  import { surface as browserPage } from "$domain/surface";
  import { loadToolSlot } from "$features/tools";
  import * as toolHost from "$session/tools.svelte";
  import * as notices from "$session/notice.svelte";
  import { SettingsNavigation } from "$features/settings";
  import { loadLibraryPage } from "$features/library";
  import { loadHistoryPage } from "$features/history";
  import { loadSourcePage } from "$features/source";
  import {
    autofill,
    AutofillIndicatorButton,
    AutofillSavePopover,
    AutofillSuggestionDropdown,
  } from "$features/autofill";
  import {
    bookmarkReveal,
    BookmarksBar,
    BookmarksMenuButton,
    BookmarksMenuPanel,
    BookmarksSidebarSection,
    BookmarkSavePopover,
    StarButton,
    bookmarksChrome,
    bookmarkSave,
  } from "$features/bookmarks";
  import { loadTasksPage } from "$features/tasks";
  import { loadFocusCover, loadTimePage } from "$features/time";
  import { focus } from "$domain/time";
  import { loadNewTabSearch } from "$features/search";
  import { loadNewTab } from "$features/newtab";
  import {
    ModeTabs,
    PrivateBar,
    PrivateReturn,
    Sidebar,
    SidebarSearch,
    SidebarNotice,
    UtilityTray,
  } from "$features/sidebar";
  import { IS_WINDOWS } from "$shared/platform";
  import { installChromeMenu } from "$shared/lib/chrome-menu";
  import { installAirspaceCuts } from "$session/airspace.svelte";
  import IconButton from "$shared/ui/IconButton";
  import Icon from "$shared/ui/Icon";
  import FavIcon from "$shared/ui/FavIcon";
  import { favicons } from "$domain/favicons";
  import {
    Add01Icon,
    ArrowLeft02Icon,
    ArrowRight02Icon,
    Refresh01Icon,
  } from "@hugeicons/core-free-icons";
  import { tabs } from "$domain/tabs";
  import { preferences } from "$domain/preferences";
  /** The new tab field's menu, kept out of the graph the launcher shares. */
  const loadMenu = () => import("$shared/ui/Menu");
  /** New Note, from the menu or its shortcut: a note starts where notes are open. */
  async function newNote() {
    const profile = tabs.profile()?.id;
    if (!profile) return;
    const page = browserPage.currentPage() === "notes";
    if (!page) toolHost.open("notes");
    const { noteSession } = await import("$domain/notes");
    await noteSession(profile, page ? "page" : "sidebar")?.create();
  }
  // Settings opened from a page lands on the section that page asked for.
  function openSettings() {
    handleNativeSection("settings.section.general");
    void browserPage.open("settings");
  }
  function openAccount(intent: "account" | "credits") {
    askSettings(intent === "credits" ? "credits" : null);
    handleNativeSection("settings.section.account");
    void browserPage.open("settings");
  }
  function openSearchSettings() {
    handleNativeSection("settings.section.search");
    void browserPage.open("settings");
  }
  function openAbout() {
    handleNativeSection("settings.section.about");
    void browserPage.open("settings");
  }
  // The sidebar's own menu stands where the engine would offer Reload.
  onMount(() => installAirspaceCuts());
  onMount(() => autofill.init());
  onMount(() =>
    installChromeMenu((event) => {
      if (!(event.target instanceof Element) || !event.target.closest(".browser-sidebar")) return;
      const active = tabs.activeTab();
      const page =
        browserPage.currentPage() === null &&
        (active?.content ?? "web") === "web" &&
        (active?.url ?? null) !== null;
      tabs.openChromeMenu(event.clientX, event.clientY, page);
    }),
  );
  onMount(() => {
    let disposed = false;
    let stop: (() => void) | undefined;
    void events.uiCommand
      .listen((event) => {
        if (event.payload === "note.new") void newNote();
        else handleNativeSection(event.payload);
      })
      .then((unsubscribe) => {
        if (disposed) unsubscribe();
        else stop = unsubscribe;
      });
    // A note chosen in the launcher opens where notes already are: the page
    // if it is showing, the sidebar otherwise.
    const noteListener = events.noteOpenRequested.listen(({ payload: { profile, id } }) => {
      if (profile !== tabs.profile()?.id) return;
      const page = browserPage.currentPage() === "notes";
      if (!page) toolHost.open("notes");
      void import("$domain/notes").then(async ({ noteSession }) => {
        if (disposed || tabs.profile()?.id !== profile) return;
        await noteSession(profile, page ? "page" : "sidebar")?.requestOpen(id);
      });
    });
    return () => {
      disposed = true;
      stop?.();
      void noteListener.then((stop) => stop());
    };
  });
  let splitting = $state(false);
  let splitMaxNotice = $state(false);
  let splitMaxTimer: ReturnType<typeof setTimeout> | undefined;
  function showSplitMax() {
    splitMaxNotice = true;
    if (splitMaxTimer !== undefined) clearTimeout(splitMaxTimer);
    splitMaxTimer = setTimeout(() => {
      splitMaxTimer = undefined;
      splitMaxNotice = false;
    }, 2600);
  }
  let splitCancel = $state<HTMLButtonElement>();
  let releaseSplit: (() => void) | null = null;
  let splitOrigin: HTMLElement | null = null;
  let splitScope = "";
  let splitGeneration = 0;
  let pendingSplit = $state<{ scope: string; page: string } | null>(null);
  const splitTarget = () =>
    JSON.stringify([tabs.profile()?.id, tabs.activeSpaceId(), tabs.activeId()]);
  const splitContext = () =>
    JSON.stringify([splitTarget(), browserPage.currentPage(), toolHost.activeTool()]);

  function chooseSplit() {
    if (splitting || !tabs.activeId()) return;
    const page = browserPage.currentPage();
    if (page !== null) {
      if (!pendingSplit) {
        pendingSplit = { scope: splitTarget(), page };
        void browserPage.open(null);
      }
      return;
    }
    pendingSplit = null;
    const active = document.activeElement;
    splitOrigin =
      active instanceof HTMLElement && active.matches("button, input, textarea, select, a[href]")
        ? active
        : null;
    splitScope = splitContext();
    releaseSplit = expandBriefly({ fullColumn: true });
    splitting = true;
    const generation = ++splitGeneration;
    void tick().then(() => {
      if (splitting && generation === splitGeneration && document.hasFocus())
        splitCancel?.focus({ preventScroll: true });
    });
  }

  function finishSplit(restoreFocus = true) {
    splitting = false;
    releaseSplit?.();
    releaseSplit = null;
    const origin = splitOrigin;
    splitOrigin = null;
    const generation = ++splitGeneration;
    if (restoreFocus)
      void tick().then(() => {
        if (
          generation === splitGeneration &&
          document.hasFocus() &&
          origin?.isConnected &&
          !origin.closest("[hidden], [inert]") &&
          !origin.matches(":disabled") &&
          origin.getClientRects().length > 0
        )
          origin.focus({ preventScroll: true });
      });
  }

  function escapeSplit(event: KeyboardEvent) {
    if (
      (!splitting && pendingSplit === null) ||
      event.key !== "Escape" ||
      event.defaultPrevented ||
      event.isComposing ||
      event.keyCode === 229
    )
      return;
    event.preventDefault();
    event.stopPropagation();
    pendingSplit = null;
    if (splitting) finishSplit();
  }

  $effect(() => {
    const scope = splitContext();
    if (splitting && scope !== splitScope) untrack(() => finishSplit(false));
  });
  $effect(() => {
    const pending = pendingSplit;
    const page = browserPage.currentPage();
    const target = splitTarget();
    const failed = browserPage.navigationFailed();
    if (!pending) return;
    if (pending.scope !== target || failed || (page !== null && page !== pending.page))
      pendingSplit = null;
    else if (page === null) untrack(chooseSplit);
  });
  onDestroy(() => {
    splitGeneration++;
    releaseSplit?.();
  });
  let inWork = $derived(browserPage.currentPage() === "work");
  // Every "Open Downloads" lands on the full page, which hosts the download
  // manager and exists in both chrome shapes; the tool column does not.
  const openDownloads = () => void browserPage.open("downloads");
  // Settings stands beside the rail the way a tool panel does.
  let paneled = $derived(
    toolHost.activeTool() !== null || browserPage.currentPage() === "settings",
  );
  // A tool in full keeps the same rail beside its page, under the window's
  // own head, as Work does.
  let toolPage = $derived(browserPage.toolPage());
  let besideRail = $derived(paneled || toolPage);
  let incognito = $derived(tabs.profile()?.kind === "incognito");
  // The column's body settles in only when the environment changes, never on launch.
  let modeSwitched = $state(false);
  let shownMode: boolean | null = null;
  $effect(() => {
    const next = inWork;
    untrack(() => {
      if (shownMode !== null && shownMode !== next) modeSwitched = true;
      shownMode = next;
    });
  });

  // Kept sites fill the row beside the tool shelf first; the rest stack in
  // rows of even columns above it. The floor is the narrowest a tile may get
  // before a row gives one up; the lead is the shelf, its rule and their gaps
  // (--dock-tile, --dock-shelf-gap), which the row beside it does not have.
  const TILE_FLOOR = 48;
  const TILE_GAP = 6;
  const SHELF_LEAD = 65;
  let sitesWidth = $state(0);
  // Until the row has been measured, the column's own width stands in for
  // it, so the first frame is already split the way the measured one will be.
  let besideRoom = $derived(sitesWidth || Math.max(0, sidebarWidth() - SHELF_LEAD));
  let beside = $derived(Math.max(1, Math.floor((besideRoom + TILE_GAP) / (TILE_FLOOR + TILE_GAP))));
  let dockColumns = $derived(
    Math.max(1, Math.floor((besideRoom + SHELF_LEAD + TILE_GAP) / (TILE_FLOOR + TILE_GAP))),
  );

  // The current tab's plate travels to the next current tab. Measured before
  // the change lands and played after it, across every list in the column.
  // Another space's list is a different sheet, so a plate never crosses to it:
  // the new space simply shows its own current tab.
  let shownActive: string | null = null;
  let shownSpace: string | null = null;
  let glideFrom: ReturnType<typeof selectionGlide.capture> = null;
  $effect.pre(() => {
    const next = tabs.shownActiveId();
    const space = tabs.activeSpaceId();
    untrack(() => {
      if (next === shownActive) return;
      const origin = selectionGlide.capture(shownActive);
      glideFrom = space === shownSpace ? origin : null;
    });
  });
  $effect(() => {
    const next = tabs.shownActiveId();
    const space = tabs.activeSpaceId();
    untrack(() => {
      if (next === shownActive) {
        shownSpace = space;
        return;
      }
      selectionGlide.play(glideFrom, next);
      glideFrom = null;
      shownActive = next;
      shownSpace = space;
    });
  });
  let tree = $derived(sidebarTree(tabs.sidebarNodes(), tabs.tabs()));
  let keptBeside = $derived(tree.favorites.slice(0, beside));
  let keptAbove = $derived(tree.favorites.slice(beside));
  // The rail shows one flat list. Folders and split grouping are shapes that
  // need labels, so they stay in the expanded body.
  let railTabs = $derived(
    tabs.tabs().filter((tab) => !railEssentials.some((essential) => essential.id === tab.id)),
  );
  let railEssentials = $derived(
    tree.favorites.flatMap((entry) => (entry.kind === "tab" ? [entry.tab] : [])),
  );
  // Beside a tool the rail keeps only the current tab; the switcher holds the rest.
  let railCurrent = $derived(railTabs.filter((tab) => tab.id === tabs.activeId()));
  const openSwitcher = () => void commands.tabSwitcherOpen().catch(() => false);
  let railClosable = $derived(
    new Set(tree.today.flatMap((entry) => (entry.kind === "tab" ? [entry.tab.id] : []))),
  );

  function linkCopied(copied: boolean) {
    if (copied) notices.show(m.notice_link_copied());
  }

  // Loaded when a command first asks to clear a site's data, then kept: the
  // dialog closes itself, and a native modal must never be removed while open.
  let ClearSiteData = $state.raw<Component | null>(null);
  let clearProfile = $derived(tabs.profile()?.id);
  $effect(() => {
    const target = clearRequest.pending();
    if (!target) return;
    if (target.profile !== clearProfile) {
      clearRequest.dismiss();
      return;
    }
    if (untrack(() => ClearSiteData)) return;

    let live = true;
    void loadClearSiteData().then(
      (module) => {
        if (live) ClearSiteData = module.default;
      },
      () => {
        if (!live || clearRequest.pending() !== target || clearProfile !== target.profile) return;
        clearRequest.dismiss();
        notices.show(m.surface_render_failed(), "data");
      },
    );
    return () => {
      live = false;
    };
  });

  let handledCommand = 0;
  $effect(() => {
    const command = ui.uiCommand();
    if (command.seq === 0 || command.seq === handledCommand) return;
    handledCommand = command.seq;
    untrack(() => {
      if (command.id === "split.choose") chooseSplit();
      if (command.id === "split.max") showSplitMax();
      if (command.id === "tab.copyLink") void tabs.copyMenuTargetLink().then(linkCopied);
      if (command.id === "page.copyLink") void tabs.copyActiveLink().then(linkCopied);
      if (command.id === "tab.clearSiteData") clearRequest.ask(tabs.takeMenuTargetUrl());
      if (command.id === "page.clearSiteData") clearRequest.ask(tabs.activeTab()?.url);
      if (command.id === "find.show") findInPage.show(tabs.activeId());
      if (command.id === "find.next") findInPage.step(true, tabs.activeId());
      if (command.id === "find.previous") findInPage.step(false, tabs.activeId());
      if (command.id.startsWith("bookmark.added=")) {
        bookmarkReveal.request(command.id.slice("bookmark.added=".length));
        toolHost.open("bookmarks");
      }
      if (command.id === "bookmarks.save") {
        const tab = tabs.activeTab();
        if (
          browserPage.currentPage() === null &&
          tabs.profile()?.kind !== "incognito" &&
          tab?.url &&
          (tab.content ?? "web") === "web" &&
          /^https?:\/\//iu.test(tab.url)
        ) {
          const star = document.querySelector<HTMLElement>(".bookmark-star");
          void bookmarkSave.openPage(star?.getBoundingClientRect() ?? null, {
            url: tab.url,
            title: tab.title || tab.url,
          });
        }
      }
      if (command.id === "bookmarks.changed") bookmarksChrome.changed();
      if (command.id === "extensions.manage") void browserPage.open("extensions");
      chooseFromButtonMenu(command.id, () => void browserPage.open("extensions"));
      if (command.id === "protection.site") void toggleSiteProtection();
      if (command.id === "protection.hide") void hideElements();
      if (command.id.startsWith("focus.shut="))
        notices.show(
          m.focus_shut_notice({ site: command.id.slice("focus.shut=".length) }),
          "focus",
        );
      if (command.id === "focus.alert=finished") notices.show(m.focus_done_title(), "focus");
      if (command.id === "focus.alert=break") notices.show(m.focus_break_title(), "focus");
      if (command.id === "focus.alert=focus") notices.show(m.focus_back_title(), "focus");
    });
  });
  // A load started from the new tab keeps it on screen until the page
  // commits, so the content pane never empties between the two.
  let newTabLoad = $state<string | null>(null);
  let newTabShown = $derived.by(() => {
    const tab = tabs.activeTab();
    if (!tab || tab.url || (tab.content ?? "web") !== "web") return false;
    // A first load that failed stands in the pane instead, and the sky's
    // glass over the window would wash it out.
    if (failedPane(tab)) return false;
    return browserPage.currentPage() === null && (!tab.loading || newTabLoad === tab.id);
  });
  // Beside a new tab the window, whatever it is made of, takes on the
  // sky's light; it gives it back as a page arrives.
  let skyShown = $derived(newTabShown && newTabImage() === null);

  $effect(() => {
    const tab = tabs.activeTab();
    const idle = !!tab && !tab.url && !tab.loading && (tab.content ?? "web") === "web";
    untrack(() => {
      if (idle) newTabLoad = tab.id;
      else if (!tab || tab.url || tab.id !== newTabLoad) newTabLoad = null;
    });
  });
  // A tab with nothing to show (a first load that failed, a restored page
  // that did not load, a crash it could not recover from, a page the engine
  // replaced with an empty error document) says why in its pane.
  function failedPane(tab: TabView): boolean {
    if (!tab.failure) return false;
    if (tab.failure.covers_page) return true;
    return !tab.loading && (!tab.url || tab.availability?.state === "sleeping");
  }
  // A load that failed over a page still showing leaves that page in place;
  // a notice says the new address did not open.
  let failureNoticed: string | null = null;
  $effect(() => {
    const tab = tabs.activeTab();
    const failure = tab?.failure;
    const key =
      failure && tab.url && !failedPane(tab) ? `${tab.id} ${failure.url} ${failure.reason}` : null;
    untrack(() => {
      if (key === null || key === failureNoticed) return;
      failureNoticed = key;
      let host = failure?.url ?? "";
      try {
        host = new URL(host).host || host;
      } catch {
        // The address is shown as given.
      }
      notices.show(m.navigation_error_notice({ host }));
    });
  });
  // A search belongs to the page it runs in; moving to another page ends it.
  $effect(() => {
    const active = tabs.activeId();
    untrack(() => {
      if (findInPage.isOpen() && findInPage.searching() !== active) findInPage.hide();
    });
  });
  let sidebarBody = $state<ReturnType<typeof SidebarBody>>();
  function selectEssential(id: string) {
    sidebarBody?.clearSelection();
    selectTab(id);
  }
  function openNewTab() {
    tabs.open();
  }
  function selectTab(id: string) {
    if (splitting) {
      if (id === tabs.activeId()) return;
      tabs.split(id);
      finishSplit();
      return;
    }
    // In Work a tab opens over the canvas; the work stays where it is.
    if (inWork) requestTab(id);
    else tabs.activate(id);
  }

  // The optional top tab bar: the same chrome state and tab store laid out
  // across the top instead of down the left. Sidebar stays the default.
  let topBar = $derived(preferences.value("ui.tab-layout") === "horizontal");
  // Settings keeps its own navigation rail under the top bar; it never rides
  // the browsing sidebar's hide/show state machine.
  let settingsOpen = $derived(browserPage.currentPage() === "settings");
  let bookmarksBar = $derived(preferences.value("ui.bookmarks-bar") === "true");

  // The chrome's bookmark reads follow the focused profile; private profiles
  // keep nothing, so their star stays empty and their menu says so.
  $effect(() => {
    const profile = tabs.profile();
    bookmarksChrome.setProfile(profile && profile.kind !== "incognito" ? profile.id : null);
  });
  let topPinned = $derived.by(() =>
    tree.pinned.flatMap((entry) => (entry.kind === "tab" ? [entry.tab] : [])),
  );
  function openHistoryMenu(forward: boolean, anchor: DOMRect) {
    const id = tabs.activeId();
    if (id) void commands.historyMenuPopup(id, forward, anchor.left, anchor.bottom);
  }
  function wheelTabs(event: WheelEvent) {
    const target = event.currentTarget;
    if (!(target instanceof HTMLElement) || event.ctrlKey) return;
    if (Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
    const before = target.scrollLeft;
    target.scrollLeft += event.deltaY;
    if (target.scrollLeft !== before) event.preventDefault();
  }
</script>

<svelte:window onkeydowncapture={escapeSplit} />

<!-- The player of a tab playing behind the page in front; its code loads the
     first time there is one. -->
{#snippet player(
  compact: boolean,
)}{#if mediaPlayer.view()}{#await loadMediaPlayer() then { default: MediaPlayer }}<MediaPlayer
        {compact}
      />{/await}{/if}{/snippet}

<!-- The webpage stage, shared by both chrome shapes: the sidebar tucks it
     beside the column; the top bar puts it beneath the two toolbar rows. -->
{#snippet stage()}
  <div class="stage-column" class:settings-stage={topBar && settingsOpen}>
    {#if topBar && settingsOpen}
      <aside class="settings-rail" aria-label={m.settings_title()}>
        <SettingsNavigation lights={false} />
      </aside>
    {/if}
    {#if browserPage.navigationFailed()}<div class="navigation-error" role="alert">
        {m.browser_nav_failed()}
      </div>{/if}
    {#if focus.cover() !== null && browserPage.currentPage() === null}
      <!-- Focus shuts the site this tab shows; native has taken the page off
         the stage, so this stands where it was. -->
      <main class="internal-stage">
        <div class="stage-page">
          <LazyView
            loader={loadFocusCover}
            loadingLabel={m.surface_loading()}
            failureLabel={m.surface_render_failed()}
            retryLabel={m.surface_retry()}
            >{#snippet children(View)}<View site={focus.cover() ?? ""} />{/snippet}</LazyView
          >
        </div>
      </main>
    {:else if (tabs.activeTab()?.availability?.state === "waiting_for_capacity" || tabs.activeTab()?.availability?.state === "blocked_by_capacity") && browserPage.currentPage() === null}
      {@const capacityTab = tabs.activeTab()}
      <main class="internal-stage">
        {#if capacityTab}<LazyView
            loader={loadTabCapacityState}
            loadingLabel={m.surface_loading()}
            failureLabel={m.surface_render_failed()}
            retryLabel={m.surface_retry()}
            >{#snippet children(View)}<View tab={capacityTab} />{/snippet}</LazyView
          >{/if}
      </main>
    {:else if tabs.activeTab() && failedPane(tabs.activeTab()!) && browserPage.currentPage() === null}
      {@const failedTab = tabs.activeTab()}
      {@const failure = failedTab?.failure}
      <!-- A page that could not be shown: the pane says why instead of staying blank. -->
      <main class="min-w-0 flex-1 ps-1.5">
        <div class="content-pane h-full w-full overflow-hidden">
          {#if failedTab && failure}<LazyView
              loader={loadNavigationError}
              loadingLabel={m.surface_loading()}
              failureLabel={m.surface_render_failed()}
              retryLabel={m.surface_retry()}
              >{#snippet children(View)}<View tab={failedTab} {failure} />{/snippet}</LazyView
            >{/if}
        </div>
      </main>
    {:else if newTabShown}
      <!--
      A tab opened straight to an address is loading before it has a URL; it
      goes to its page rather than flashing the new tab first.
      Occupies exactly the rect a content WebView would, so moving between a
      page and the new tab never changes the window's shape. The inline start
      inset matches the core layout gap between chrome and content.
    -->
      <main class="min-w-0 flex-1 ps-1.5" data-zephium-new-tab>
        <!-- New Tab paints its own ground, so its dock can open onto the frame. -->
        <div class="content-pane h-full w-full overflow-hidden" data-ground="own">
          <LazyView
            loader={loadNewTab}
            loadingLabel={m.surface_loading()}
            failureLabel={m.surface_render_failed()}
            retryLabel={m.surface_retry()}
            >{#snippet children(NewTab)}<NewTab
                oncustomize={openSettings}
                onaccount={openAccount}
                ontasks={() => void browserPage.open("tasks")}
                ontime={() => void browserPage.open("time")}
                >{#snippet search()}{#key tabs.activeId()}<LazyView
                      loader={loadNewTabSearch}
                      loadingLabel={m.surface_loading()}
                      failureLabel={m.surface_render_failed()}
                      retryLabel={m.surface_retry()}
                      >{#snippet children(Search)}<Search
                          tabId={tabs.activeId()}
                          {loadMenu}
                          onsettings={openSearchSettings}
                        />{/snippet}</LazyView
                    >{/key}{/snippet}</NewTab
              >{/snippet}</LazyView
          >
        </div>
      </main>
    {/if}
    {#if browserPage.currentPage() !== null}
      <main class="internal-stage">
        <!-- Each destination arrives as its own page: the ground settles in
           while its content rises onto it. -->
        {#key browserPage.currentPage()}<div
            class="stage-page"
            data-page={browserPage.currentPage()}
          >
            <RenderBoundary title={m.surface_render_failed()} retryLabel={m.surface_retry()}>
              {#if browserPage.currentPage() === "settings"}
                <LazyView
                  loader={loadSettings}
                  loadingLabel={m.surface_loading()}
                  failureLabel={m.surface_render_failed()}
                  retryLabel={m.surface_retry()}
                  >{#snippet children(View)}<View />{/snippet}</LazyView
                >
              {:else if browserPage.currentPage() === "extensions"}
                <LazyView
                  loader={loadWebExtensionManager}
                  loadingLabel={m.surface_loading()}
                  failureLabel={m.surface_render_failed()}
                  retryLabel={m.surface_retry()}
                  >{#snippet children(View)}<View />{/snippet}</LazyView
                >
              {:else if browserPage.currentPage() === "work"}
                {#key tabs.profile()?.id}<LazyView
                    loader={loadWorkWorkspace}
                    loadingLabel={m.surface_loading()}
                    failureLabel={m.surface_render_failed()}
                    retryLabel={m.surface_retry()}
                    >{#snippet children(View)}<View />{/snippet}</LazyView
                  >{/key}
              {:else if browserPage.currentPage() === "notes"}
                {#key tabs.profile()?.id}<LazyView
                    loader={loadNotesPage}
                    loadingLabel={m.surface_loading()}
                    failureLabel={m.surface_render_failed()}
                    retryLabel={m.surface_retry()}
                    >{#snippet children(View)}<View
                        profile={tabs.profile()?.id ?? ""}
                        onclose={() => void browserPage.close()}
                      />{/snippet}</LazyView
                  >{/key}
              {:else if browserPage.currentPage() === "tasks"}
                <LazyView
                  loader={loadTasksPage}
                  loadingLabel={m.surface_loading()}
                  failureLabel={m.surface_render_failed()}
                  retryLabel={m.surface_retry()}
                  >{#snippet children(View)}<View />{/snippet}</LazyView
                >
              {:else if browserPage.currentPage() === "time"}
                {#key tabs.profile()?.id}<LazyView
                    loader={loadTimePage}
                    loadingLabel={m.surface_loading()}
                    failureLabel={m.surface_render_failed()}
                    retryLabel={m.surface_retry()}
                    >{#snippet children(View)}<View />{/snippet}</LazyView
                  >{/key}
              {:else if browserPage.currentPage() === "history"}
                <LazyView
                  loader={loadHistoryPage}
                  loadingLabel={m.surface_loading()}
                  failureLabel={m.surface_render_failed()}
                  retryLabel={m.surface_retry()}
                  >{#snippet children(View)}<View />{/snippet}</LazyView
                >
              {:else if browserPage.currentPage() === "source"}
                {#key tabs.activeId()}<LazyView
                    loader={loadSourcePage}
                    loadingLabel={m.surface_loading()}
                    failureLabel={m.surface_render_failed()}
                    retryLabel={m.surface_retry()}
                    >{#snippet children(View)}<View
                        tab={tabs.activeId() ?? ""}
                      />{/snippet}</LazyView
                  >{/key}
              {:else}
                <LazyView
                  loader={loadLibraryPage}
                  loadingLabel={m.surface_loading()}
                  failureLabel={m.surface_render_failed()}
                  retryLabel={m.surface_retry()}
                  >{#snippet children(View)}<View kind="downloads" />{/snippet}</LazyView
                >{/if}
            </RenderBoundary>
          </div>{/key}
      </main>
    {/if}
  </div>
{/snippet}

<!-- The chrome view starts at the window's corner in every shape and draws
     the gutter itself, which stays a place to drag the window by. -->
<div
  class="shell flex h-screen w-screen p-2"
  data-tauri-drag-region
  data-layout={topBar ? "top" : "sidebar"}
  class:pb-0={inWork && !topBar}
  data-caption={IS_WINDOWS || undefined}
  data-zephium-active-tab={tabs.activeId() ?? ""}
  data-zephium-surface={browserPage.currentPage() ?? "browse"}
  data-private={incognito || undefined}
>
  {#if !newTabImage()}<SkyLight shown={skyShown} />{/if}
  {#if topBar}
    <div
      class="top-chrome"
      class:has-bookmarks-bar={bookmarksBar}
      data-tauri-drag-region="deep"
      data-menu-material={IS_WINDOWS ? "opaque" : undefined}
    >
      <!-- Every empty part of both rows moves the window. A bare drag region
           would answer only for itself and shut its children out of that. -->
      <header class="top-toolbar" data-tauri-drag-region="deep">
        <!-- Workspace context: which Space, and Browse or Work. -->
        <div class="toolbar-left">
          <div class="top-space" data-tauri-drag-region="false"><SpaceBar /></div>
          {#if !incognito && preferences.enabled("work")}<div
              class="top-modes"
              data-tauri-drag-region="false"
            >
              <ModeTabs compact standalone />
            </div>{/if}
        </div>
        <!-- Back, forward and reload sit against the address they act on. -->
        <div class="toolbar-main">
          <div
            class="top-nav"
            role="group"
            aria-label={m.ui_navigation()}
            data-tauri-drag-region="false"
          >
            <IconButton
              icon={ArrowLeft02Icon}
              label={m.ui_back()}
              shape="rounded"
              buttonSize={28}
              size={16}
              disabled={tabs.activeTab()?.can_go_back !== true}
              onclick={tabs.backActive}
              onmenu={(anchor) => openHistoryMenu(false, anchor)}
            />
            <IconButton
              icon={ArrowRight02Icon}
              label={m.ui_forward()}
              shape="rounded"
              buttonSize={28}
              size={16}
              disabled={tabs.activeTab()?.can_go_forward !== true}
              onclick={tabs.forwardActive}
              onmenu={(anchor) => openHistoryMenu(true, anchor)}
            />
            <IconButton
              icon={Refresh01Icon}
              label={m.ui_reload()}
              shape="rounded"
              buttonSize={28}
              size={16}
              disabled={tabs.activeTab() === undefined}
              onclick={tabs.reloadActive}
            />
          </div>
          <div class="toolbar-center" data-tauri-drag-region="false">
            <AddressField compact={false} sidebarVisible={true} storeAction={false}>
              {#snippet trailing(page)}
                <AutofillIndicatorButton />
                <StarButton />
                <UtilityTray
                  label={page === null
                    ? m.utilities()
                    : page.warning
                      ? m.site_info_label_status({ status: page.warning })
                      : m.site_info_label()}
                  warning={page?.warning}
                >
                  {#snippet children(open)}
                    {#snippet siteHead(name: string | null, control?: Snippet)}
                      <SiteHead {page} label={name}>{@render control?.()}</SiteHead>
                    {/snippet}
                    <BlockerShield {open} head={page ? siteHead : undefined} />
                    <ExtensionsSection />
                    <SiteDetails {page} {open} />
                  {/snippet}
                </UtilityTray>
              {/snippet}
            </AddressField>
          </div>
        </div>
        <span class="top-drag-gap" aria-hidden="true"></span>
        <div class="toolbar-right">
          <div class="top-extensions" data-tauri-drag-region="false"><PinnedExtensions /></div>
          <div class="top-bookmarks" data-tauri-drag-region="false"><BookmarksMenuButton /></div>
          <div class="top-account" data-tauri-drag-region="false">
            {#await loadAccountButton() then { default: AccountButton }}<AccountButton
                name={tabs.profile()?.name ?? ""}
                direction="down"
              />{/await}
          </div>
          {#if IS_WINDOWS}<span class="caption-reserve" aria-hidden="true"></span>{/if}
        </div>
      </header>
      <div class="top-tabs" data-tauri-drag-region="deep">
        {#if topPinned.length > 0}
          <div class="top-pins" aria-label={m.pinned_tabs()}>
            {#each topPinned as tab (tab.id)}
              <button
                type="button"
                class="top-pin"
                class:active={tab.id === tabs.shownActiveId()}
                title={tab.title}
                aria-label={tab.title}
                aria-current={tab.id === tabs.shownActiveId() ? "page" : undefined}
                onclick={() => selectTab(tab.id)}
                oncontextmenu={(event) => {
                  event.preventDefault();
                  tabs.openTabMenu(tab.id, event.clientX, event.clientY);
                }}
              >
                <FavIcon
                  image={favicons.image(tab.icon)}
                  tone={favicons.tone(tab.icon)}
                  loading={tab.loading}
                  size={16}
                  lit={tab.id === tabs.shownActiveId()}
                />
                <span class="top-pin-dot" aria-hidden="true"></span>
              </button>
            {/each}
          </div>
          <span class="top-tabs-rule" aria-hidden="true"></span>
        {/if}
        <div class="top-tabs-scroll" data-tabs-drop onwheel={wheelTabs}>
          <TabList
            entries={tree.today}
            section="today"
            label={m.open_tabs()}
            {splitting}
            onSelect={selectTab}
            axis="x"
          />
        </div>
        <button
          type="button"
          class="top-new-tab"
          title={m.new_tab()}
          aria-label={m.new_tab()}
          onclick={openNewTab}
        >
          <Icon icon={Add01Icon} size={16} />
        </button>
        <span class="top-drag-gap" aria-hidden="true"></span>
      </div>
      {#if bookmarksBar}<BookmarksBar />{/if}
    </div>
  {:else}
    <Sidebar
      >{#snippet browserBody(compact, sidebarVisible)}
        {#if compact && (inWork || besideRail)}
          {#if !inWork && !(toolPage && !paneled)}<AddressField {compact} /><StoreInstallRail
            />{/if}
          {#if paneled && IS_WINDOWS}
            {#if browserPage.currentPage() === "settings"}<ModeTabs compact standalone />{/if}
            <div class="rail-search"><SidebarSearch /></div>
          {:else if paneled}<ModeTabs compact standalone />{/if}
        {:else if compact}<AddressField {compact} /><StoreInstallRail />
        {:else}<div class="sidebar-head">
            {#if !incognito && preferences.enabled("work")}<ModeTabs />{/if}
            <span class="sidebar-head-spacer"></span>
            {#if !incognito}<BookmarksMenuButton compact />{/if}
          </div>{/if}
        <!-- One column in both environments: only what it lists changes, and the
           new list settles in where the old one was. -->
        {#key inWork}<div class="sidebar-mode-body" data-arriving={modeSwitched}>
            {#if compact}
              <TabRail
                entries={besideRail && !inWork ? railCurrent : railTabs}
                closable={railClosable}
                onSelect={selectTab}
                switcher={besideRail && !inWork ? openSwitcher : undefined}
                spaces={!inWork}
                roomy={besideRail || inWork}
              />
            {:else}
              <!--
            The switch sits above the address field because it governs the
            whole column, field included; the tray rides the field itself,
            because everything in it acts on the page the field names.
          -->
              <AddressField {compact} {sidebarVisible}>
                {#snippet trailing(page)}
                  <AutofillIndicatorButton />
                  <StarButton />
                  <UtilityTray
                    label={page === null
                      ? m.utilities()
                      : page.warning
                        ? m.site_info_label_status({ status: page.warning })
                        : m.site_info_label()}
                    warning={page?.warning}
                  >
                    {#snippet children(open)}
                      {#snippet siteHead(name: string | null, control?: Snippet)}
                        <SiteHead {page} label={name}>{@render control?.()}</SiteHead>
                      {/snippet}
                      <BlockerShield {open} head={page ? siteHead : undefined} />
                      <ExtensionsSection />
                      <SiteDetails {page} {open} />
                    {/snippet}
                  </UtilityTray>
                {/snippet}
              </AddressField>
              <!-- Work floats its page over the whole window, sidebar included. -->
              {#if !inWork}<SidebarPagePermission />{/if}
              {#if bookmarksBar && !inWork && !incognito}<BookmarksSidebarSection />{/if}

              <HidingBar />
              {#if splitting}<div class="flex shrink-0 items-center gap-1 px-3 pb-1">
                  <p class="flex-1 text-[12px] text-accent" aria-live="polite">
                    {m.choose_split()}
                  </p>
                  <Button variant="ghost" bind:ref={splitCancel} onclick={() => finishSplit()}
                    >{m.action_cancel()}</Button
                  >
                </div>{/if}
              <SidebarBody
                bind:this={sidebarBody}
                pinned={tree.pinned}
                today={tree.today}
                {splitting}
                onSelect={selectTab}
              >
                {#snippet extras()}<PinnedExtensions />{/snippet}
              </SidebarBody>
              <!-- Brief notices and downloads sit at the foot of the column, by the dock. -->
              <SidebarNotice />
              {#if tabs.profile()?.id}<DownloadStatus
                  profile={tabs.profile()!.id}
                  onopen={openDownloads}
                />{/if}
              <UpdateNotice view="cards" />
              <PrivateReturn />
              {@render player(false)}
            {/if}
          </div>{/key}
      {/snippet}{#snippet dock(
        compact,
      )}{#snippet accountFoot()}{#await loadAccountButton() then { default: AccountButton }}<AccountButton
              name={tabs.profile()?.name ?? ""}
            />{/await}{/snippet}{#if compact && incognito}{@render player(true)}<PrivateBar
            compact
          />{:else if compact}{@render player(
            true,
          )}{#if tabs.profile()?.id && !inWork}<DownloadPulse
              profile={tabs.profile()?.id ?? ""}
            />{/if}<PrivateReturn compact /><UpdateNotice view="glyph" onabout={openAbout} /><Dock
            compact
            roomy={besideRail}
            tools={!inWork}
            foot={inWork ? accountFoot : undefined}
          >
            {#snippet sites()}<EssentialsRail
                entries={railEssentials}
                onSelect={selectTab}
              />{/snippet}
          </Dock>{:else if incognito}
          <!-- A private window keeps nothing, so it has no tools or kept sites;
             its foot names the scope and closes it. -->
          <PrivateBar />{:else}<Dock>
            {#snippet above()}
              <div
                class="dock-sites"
                data-essentials-drop
                data-over={tabDrag.overEssentials()}
                hidden={keptAbove.length === 0}
              >
                <TabList
                  entries={keptAbove}
                  section="favorites"
                  variant="essentials"
                  columns={dockColumns}
                  label={m.essentials()}
                  {splitting}
                  onSelect={selectEssential}
                  >{#snippet essentialTile(props)}<EssentialTile {...props} />{/snippet}</TabList
                >
              </div>
            {/snippet}
            {#snippet sites()}
              <div
                class="dock-sites"
                bind:clientWidth={sitesWidth}
                data-essentials-drop
                data-over={tabDrag.overEssentials()}
                data-empty={tree.favorites.length === 0}
              >
                {#if tree.favorites.length === 0}<span class="dock-sites-hint"
                    >{m.essential_drop_hint()}</span
                  >{/if}
                <TabList
                  entries={keptBeside}
                  section="favorites"
                  variant="essentials"
                  label={m.essentials()}
                  {splitting}
                  onSelect={selectEssential}
                  >{#snippet essentialTile(props)}<EssentialTile {...props} />{/snippet}</TabList
                >
              </div>
              {#if tabDrag.moveFailed()}<p class="sidebar-move-error" role="alert">
                  {m.essential_move_failed()}
                </p>{/if}
            {/snippet}
          </Dock>{/if}{/snippet}{#snippet settingsNavigation()}<SettingsNavigation
        />{/snippet}{#snippet toolPanel(kind)}<LazyView
          loader={loadToolSlot}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(View)}<View
              tool={kind}
              profile={tabs.profile()?.id ?? "unbound"}
              onclose={toolHost.close}
            />{/snippet}</LazyView
        >{/snippet}</Sidebar
    >
  {/if}
  {@render stage()}
</div>
{#if splitMaxNotice}
  <div
    class="split-max-toast"
    role="status"
    aria-live="polite"
    use:airspaceCut={{ key: "split-toast", active: splitMaxNotice }}
  >
    Maximum 3 split tabs at a time.
  </div>
{/if}
<BookmarkSavePopover />
<BookmarksMenuPanel />
<AutofillSavePopover />
<AutofillSuggestionDropdown />
{#await loadPrismChrome() then { default: PrismChrome }}<PrismChrome
    onopen={openDownloads}
  />{/await}
{#if tabs.profile()?.id}
  <DownloadIndicator profile={tabs.profile()!.id}>
    {#snippet prompt()}
      {#if tabs.activeTab()?.page_request?.kind === "download"}
        {#await loadDownloadRequestOverlay() then { default: DownloadRequestOverlay }}
          <DownloadRequestOverlay />
        {/await}
      {/if}
    {/snippet}
  </DownloadIndicator>
{/if}
{#if ClearSiteData}<ClearSiteData />{/if}

<style>
  .split-max-toast {
    position: fixed;
    bottom: 24px;
    left: 50%;
    z-index: 60;
    padding: 8px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-capsule);
    background: var(--color-raised, var(--row-active));
    box-shadow: var(--row-rim);
    color: var(--color-text);
    font-size: 12px;
    pointer-events: none;
    transform: translateX(-50%);
    animation: split-toast-in var(--motion-fast) var(--ease-out);
  }

  @keyframes split-toast-in {
    from {
      opacity: 0;
      transform: translate(-50%, 4px);
    }

    to {
      opacity: 1;
      transform: translate(-50%, 0);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .split-max-toast {
      animation: none;
    }
  }

  .stage-column {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  .stage-column > :global(main) {
    flex: 1;
    min-height: 0;
  }

  .stage-column.settings-stage {
    flex-direction: row;
    align-items: stretch;
    gap: 8px;
  }

  .stage-column.settings-stage > :global(main) {
    min-width: 0;
  }

  .settings-rail {
    display: flex;
    flex: 0 0 clamp(176px, 22vw, 232px);
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    padding-block: 8px 4px;
    overflow: hidden;
    border-radius: var(--content-radius);
    background: var(--color-page);
  }

  .rail-search {
    display: flex;
    justify-content: center;
    margin-block: 8px 14px;
  }

  .sidebar-mode-body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .sidebar-mode-body[data-arriving="true"] {
    /* Release the opacity backdrop root after entry so descendant menus can blur. */
    animation: mode-body-in var(--motion-slow) var(--ease-emphasized) backwards;
  }

  @keyframes mode-body-in {
    from {
      opacity: 0;
      translate: 0 6px;
    }
  }

  /* ---- Top tab bar layout (optional; the left sidebar stays the default) ---- */
  .shell[data-layout="top"] {
    flex-direction: column;
    padding: 0;
  }

  .top-chrome {
    display: flex;
    flex: none;
    flex-direction: column;
    height: 78px;
    min-width: 0;
    background: var(--color-chrome);
  }

  .top-chrome.has-bookmarks-bar {
    height: 106px;
  }

  .top-bookmarks {
    display: flex;
    flex: none;
    align-items: center;
  }

  .sidebar-head-spacer {
    flex: 1;
  }

  /* One flex row, never a grid of fixed tracks: a track that may shrink to
     zero while its content may not lets that content paint over the
     address. Here every cluster is sized by what it holds, the address
     takes the slack and gives it back first, and the caption reserve is a
     real item no control can slide under. */
  .top-toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 44px;
    min-width: 0;
    padding-inline: 8px;
  }

  /* Shrinks ahead of the address: a truncated Space name costs less than a
     URL squeezed to its floor. */
  .toolbar-left {
    display: flex;
    flex: 0 4 auto;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  /* Keeps its natural floor (the buttons plus the address minimum): it is
     the left cluster that yields, never this one. */
  .toolbar-main {
    display: flex;
    flex: 1 1 auto;
    align-items: center;
    justify-content: center;
    gap: 4px;
  }

  /* Sized by the row, not by its contents: without containment the field's
     intrinsic width becomes the cluster's floor and the row overflows. */
  .toolbar-center {
    flex: 1 1 220px;

    /* The floor grows with the window, so the Space label and pinned
       extensions give way before the URL is squeezed to a few letters. */
    min-width: clamp(140px, 50vw - 170px, 360px);
    max-width: 640px;
    contain: inline-size;
  }

  .toolbar-center :global(form) {
    width: 100%;
    padding-bottom: 0;
  }

  .toolbar-center :global(.address-field) {
    width: 100%;
    min-width: 0;
  }

  .toolbar-right {
    display: flex;
    flex: 0 1 auto;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
  }

  /* Always there to move the window by, however full either row gets. */
  .top-drag-gap {
    flex: none;
    align-self: stretch;
    width: 24px;
  }

  /* The row's own gaps on either side make up the rest of the width here. */
  .top-toolbar > .top-drag-gap {
    width: 12px;
  }

  .top-account {
    display: contents;
  }

  .top-nav {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
  }

  /* Never narrower than a few letters and the chevron: the label truncates,
     the control stays recognisable and clickable. */
  .top-space {
    display: flex;
    flex: 0 1 auto;
    min-width: 72px;
    max-width: 168px;
  }

  /* The bar is rigid in the sidebar; here it must give way to the toolbar. */
  .top-space :global(.space-bar) {
    flex: 0 1 auto;
    padding: 0;
    min-width: 0;
  }

  /* The tab strip carries this layout's one New Tab button. */
  .top-space :global(.space-end) {
    display: none;
  }

  /* The chip clips its own label as the toolbar tightens, so it can never
     spill onto the mode switch; the switcher panel lives outside the chip. */
  .top-space :global(.space-chip) {
    height: 28px;
    min-width: 0;
    overflow: hidden;
  }

  .top-space :global(.space-name) {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* The switcher hangs from a compact pill, so it cannot inherit the pill's
     width: give it its own readable column, anchored to the pill's start and
     clamped so a long Space name still truncates inside the window. */
  .top-space :global(.space-panel) {
    inset-inline: 0 auto;
    width: max-content;
    min-width: 224px;
    max-width: min(312px, calc(100vw - 120px));
  }

  .top-modes {
    display: flex;
    flex: none;
    align-items: center;
  }

  /* Pinned extensions are the one right-hand item that yields: they clip
     before the address shrinks below its floor or anything overlaps. */
  .top-extensions {
    display: flex;
    flex: 0 1 auto;
    align-items: center;
    min-width: 0;
    overflow: hidden;
  }

  .top-toolbar :global(.pins) {
    opacity: 1;
    transition-duration: 0ms;
    transition-delay: 0ms;
  }

  .caption-reserve {
    flex: none;
    width: 138px;
    height: 32px;
  }

  /* The native minimum in CSS pixels once Windows text scaling is up: 680
     becomes 544 at 125%. The controls that stay still never overlap. */
  @media (width < 620px) {
    .top-modes,
    .top-bookmarks {
      display: none;
    }
  }

  @media (width < 600px) {
    .top-space {
      min-width: 44px;
    }

    .toolbar-center {
      min-width: 112px;
    }
  }

  .top-tabs {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 34px;
    min-width: 0;
    padding-inline: 8px;
    border-top: 0.5px solid var(--color-border);
  }

  .top-pins {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    max-width: 40%;
    overflow-x: auto;
  }

  .top-pin {
    position: relative;
    display: grid;
    flex: none;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-label-secondary);
    cursor: default;
    place-items: center;
  }

  .top-pin:hover {
    background: var(--row-hover);
  }

  .top-pin.active {
    background: var(--row-active);
    box-shadow: var(--row-rim);
  }

  .top-pin:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .top-pin-dot {
    position: absolute;
    bottom: 2px;
    left: 50%;
    width: 3px;
    height: 3px;
    border-radius: 50%;
    background: var(--color-accent);
    opacity: 0;
    translate: -50% 0;
  }

  .top-pin.active .top-pin-dot {
    opacity: 1;
  }

  .top-tabs-rule {
    flex: none;
    width: 1px;
    height: 16px;
    background: var(--color-border-strong);
  }

  .top-tabs-scroll {
    display: flex;
    flex: 1;
    align-items: center;
    min-width: 0;
    overflow: auto hidden;
    scrollbar-width: none;
    mask-image: linear-gradient(
      to right,
      transparent,
      black 10px,
      black calc(100% - 10px),
      transparent
    );
  }

  .top-tabs-scroll :global(.tab-list) {
    min-width: 0;
  }

  .top-tabs :global(.browse-tab) {
    height: 28px;
  }

  .top-new-tab {
    display: grid;
    flex: none;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-label-secondary);
    cursor: default;
    place-items: center;
  }

  .top-new-tab:hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .top-new-tab:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .shell[data-layout="top"] .stage-column {
    padding: 0 8px 8px;
  }

  .shell[data-layout="top"] .stage-column > :global(main) {
    padding-inline-start: 0;
  }

  .shell[data-layout="top"] .stage-column > :global(.internal-stage) {
    padding-inline-start: 0;
  }

  /* Narrow windows tighten the gaps; the Space name then truncates with an
     ellipsis instead of vanishing, and the address gives way first. */
  @media (width <= 900px) {
    .top-toolbar {
      gap: 4px;
      padding-inline: 6px;
    }

    .toolbar-left {
      gap: 3px;
    }
  }
</style>
