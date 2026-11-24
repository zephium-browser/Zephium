<script lang="ts">
  const loadWorkWorkspace = () => import("./WorkWorkspace.svelte");
  const loadDeskMade = () => import("./DeskMade.svelte");
  import { loadDeskElement } from "$features/objects/desk";
  // Loaded on the first visit to Work, the only place it shows.
  let accountButton: ReturnType<typeof importAccountButton> | null = null;
  function importAccountButton() {
    return import("$features/account").then((account) => account.loadAccountButton());
  }
  const loadAccountButton = () => (accountButton ??= importAccountButton());
  // Dynamic like the panel's own path to Notes, so the feature's entry is
  // never a startup request.
  const loadNotesPage = () => import("$features/notes").then((notes) => notes.loadNotesPage());
  import LazyView from "$shared/ui/LazyView";
  import {
    commands,
    type DeskAgentNativeAskV1,
    type OperationDisposition,
    type TabView,
  } from "$shared/ipc/bindings";
  import { newTabBackground, newTabImage } from "$session/newtab-background.svelte";
  import SkyLight from "./SkyLight.svelte";
  import RenderBoundary from "$shared/ui/RenderBoundary";
  import { loadClearSiteData, loadSettings } from "$features/settings";
  import { EssentialTile } from "$features/essentials";
  import { AddressField, SiteDetails, SiteHead, findInPage } from "$features/address";
  import { SidebarPagePermission } from "$features/permissions";
  import { Dock } from "$features/dock";
  import { DownloadPulse, DownloadStatus } from "$features/downloads";
  import { loadMediaPlayer } from "$features/media";
  import { mediaPlayer } from "$domain/media-player";
  import { UpdateNotice } from "$features/updates";
  import { EssentialsRail } from "$features/essentials";
  import { chooseFromButtonMenu, ExtensionsSection, PinnedExtensions } from "$features/extensions";
  import { loadWebExtensionManager, StoreInstallRail } from "$features/webext";
  import { sidebarTree } from "$features/tabs";
  import { SidebarBody } from "$features/tabs";
  import { TabList } from "$features/tabs";
  import { TabRail, HomeEntry } from "$features/tabs";
  import { loadHome } from "$features/home";
  import { loadNavigationError, loadTabCapacityState } from "$features/tabs";
  import { selectionGlide } from "$features/tabs";
  import * as tabDrag from "$session/tab-drag.svelte";
  import { requestTab } from "$session/work-tab.svelte";
  import { expanded as sidebarWidth, expandBriefly, isHidden } from "$session/sidebar-mode.svelte";
  import { uiCommands as ui } from "$domain/ui-commands";
  import { untrack, type Component, type Snippet } from "svelte";
  import { clearRequest } from "$domain/site-data";
  import { BlockerShield, HidingBar, hideElements, toggleSiteProtection } from "$features/blocker";

  import { onDestroy, onMount, tick } from "svelte";
  import Button from "$shared/ui/Button";
  import { events } from "$shared/ipc/native-events";
  import { handleNativeSection } from "$features/settings";
  import * as m from "$shared/i18n/messages";
  import { surface as browserPage } from "$domain/surface";
  import { loadToolSlot } from "$features/tools";
  import * as toolHost from "$session/tools.svelte";
  import * as notices from "$session/notice.svelte";
  import { SettingsNavigation } from "$features/settings";
  import { loadLibraryPage } from "$features/library";
  import { loadHistoryPage } from "$features/history";
  import { loadSourcePage } from "$features/source";
  import { bookmarkReveal } from "$features/bookmarks";
  import { loadTasksPage } from "$features/tasks";
  import { loadFocusCover, loadTimePage } from "$features/time";
  import { focus } from "$domain/time";
  import { loadNewTabSearch } from "$features/search";
  import { loadDesk, loadNewTab, type DeskStage } from "$features/newtab";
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
  import { tabs } from "$domain/tabs";
  import { desks } from "$domain/desks";
  import { deskAgents } from "$domain/desk-agents";
  import type { FieldAsk } from "$features/newtab";
  import type { HomeField } from "$domain/home";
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
  function openSearchSettings() {
    handleNativeSection("settings.section.search");
    void browserPage.open("settings");
  }
  function openAbout() {
    handleNativeSection("settings.section.about");
    void browserPage.open("settings");
  }
  // The sidebar's own menu stands where the engine would offer Reload.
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
      event.isComposing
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
  // Home heads the column in place of the Browse | Work switch, and the new
  // tab that is the space's Home draws its searches.
  let homeOn = $derived(tabs.homeOn());
  const deskSpace = $derived(
    homeOn && tabs.profile()?.kind !== "incognito" ? tabs.activeSpaceId() : null,
  );
  const deskProfile = $derived(tabs.profile()?.id ?? null);
  const deskScope = $derived(
    deskSpace && deskProfile ? JSON.stringify([deskProfile, deskSpace]) : null,
  );
  $effect(() => {
    const scope = deskScope;
    const space = deskSpace;
    untrack(() => {
      desks.follow(scope, space);
      closeDeskMenu();
    });
  });
  const activeDesk = $derived.by(() => {
    const selected = tabs.selectedDeskId();
    return selected === undefined ? desks.selected : selected;
  });
  let deskReview = $state.raw<{ scope: string; desk: string; target: DeskAgentNativeAskV1 } | null>(
    null,
  );
  let reviewScope = $derived(deskReview?.scope === deskScope ? deskReview : null);
  const canReview = $derived(!!deskScope && preferences.commandOffered("browser.work"));
  async function reviewOnWork(target: DeskAgentNativeAskV1) {
    const scope = deskScope;
    const space = deskSpace;
    const profile = deskProfile;
    const desk = activeDesk;
    if (!canReview || !scope || !space || !profile || !desk) return false;
    try {
      const { environmentSession } = await import("$domain/work-environment");
      if (scope !== deskScope || desk !== activeDesk || !canReview) return false;
      const work = environmentSession(profile, space);
      if (!work) return false;
      deskReview = { scope, desk, target };
      work.show(desk);
      await browserPage.open("work");
      if (browserPage.navigationFailed()) {
        deskReview = null;
        return false;
      }
      return true;
    } catch {
      deskReview = null;
      return false;
    }
  }

  $effect(() => {
    void preferences.value("ai.enabled");
    void preferences.value("work.enabled");
    untrack(() => void deskAgents.refresh());
  });
  $effect(() => {
    const scope = deskScope;
    const desk = activeDesk;
    untrack(() => deskAgents.follow(scope, desk));
  });
  onMount(() => {
    void deskAgents.startNative();
    const refreshAgent = () => void deskAgents.refresh();
    window.addEventListener("focus", refreshAgent);
    const models = events.workModelsChanged.listen(refreshAgent);
    const stop = events.homeChanged.listen(({ payload }) => {
      if (payload.profile === deskProfile && payload.space === deskSpace && desks.available) {
        desks.refreshPlacements(deskScope);
        void desks.refresh();
      }
    });
    return () => {
      window.removeEventListener("focus", refreshAgent);
      for (const listener of [stop, models])
        void listener.then(
          (unlisten) => unlisten(),
          () => {},
        );
      void deskAgents.stopNative();
      desks.follow(null);
      deskAgents.follow(null, null);
      closeDeskMenu();
    };
  });

  let deskRequest = $state<{ serial: number; create?: () => boolean } | null>(null);
  let deskMenuSerial = 0;
  let releaseDeskColumn: (() => void) | undefined;
  function closeDeskMenu(opened = false) {
    deskRequest = null;
    releaseDeskColumn?.();
    releaseDeskColumn = undefined;
    if (opened && browserPage.currentPage() !== null) void browserPage.open(null);
  }

  async function deskMenu(kind: "show" | "new", serial: number) {
    const scope = deskScope;
    if (!scope || !desks.available) return;
    deskMenuSerial = serial;
    if (browserPage.currentPage() === "settings") await browserPage.open(null);
    if (scope !== deskScope || serial !== deskMenuSerial) return;
    if (isHidden()) releaseDeskColumn ??= expandBriefly();
    let claimed = false;
    deskRequest = {
      serial,
      create:
        kind === "new"
          ? () => {
              if (claimed || scope !== deskScope || deskRequest?.serial !== serial) return false;
              claimed = true;
              return true;
            }
          : undefined,
    };
  }
  function watchDeskResult() {
    const current = desks.watch();
    return (disposition: OperationDisposition | null) =>
      current() && desks.observe(disposition) !== null;
  }
  let homeShown = $derived(homeOn && !!tabs.activeTab()?.home);
  // The desk is in front: no page, so nothing in the column acts on one.
  let deskShown = $derived(homeShown && browserPage.currentPage() === null);
  let homeSearching = $state(false);
  let homeFresh = $state(false);
  let homeRested = $state(0);
  let homeHeld = $state<HomeField | null>(null);
  let homeField: { focus: () => void; ask: (text: string) => void } | null = null;
  let homeEnter: (() => void) | null = null;
  function selectHome(id: string) {
    if (inWork) void browserPage.open(null);
    // Asked for while it is in front, the desk goes back to how it rests.
    else if (tabs.activeId() === id) homeRested++;
    tabs.activate(id);
  }
  // F6 takes the keyboard round the window's regions on the desk: the left
  // side, what is on the desk, the field. Only the chrome hears it, so a page
  // keeps the key.
  type Region = { holds: (at: Element) => boolean; enter: () => void };
  function regions(): Region[] {
    const side = document.querySelector<HTMLElement>(".browser-sidebar");
    const canvas = document.querySelector<HTMLElement>("[data-desk] .home-canvas");
    const plate = document.querySelector<HTMLElement>("[data-desk] .field");
    const list: Region[] = [];
    if (side)
      list.push({
        holds: (at) => side.contains(at),
        enter: () =>
          side
            .querySelector<HTMLElement>('[aria-current="page"], button:not(:disabled), input')
            ?.focus(),
      });
    if (canvas && homeSearching)
      list.push({ holds: (at) => canvas.contains(at), enter: () => homeEnter?.() });
    if (plate) list.push({ holds: (at) => plate.contains(at), enter: () => homeField?.focus() });
    return list;
  }
  function cycleRegion(event: KeyboardEvent) {
    if (event.key !== "F6" || event.defaultPrevented || !deskShown) return;
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    const list = regions();
    if (list.length === 0) return;
    event.preventDefault();
    const active = document.activeElement;
    const at = active ? list.findIndex((region) => region.holds(active)) : -1;
    const step = event.shiftKey ? -1 : 1;
    const next = at === -1 ? (step > 0 ? 0 : list.length - 1) : at + step;
    list[(next + list.length) % list.length]!.enter();
  }
  // Settings stands beside the rail the way a tool panel does.
  let paneled = $derived(
    toolHost.activeTool() !== null || browserPage.currentPage() === "settings",
  );
  // A tool in full keeps the same rail beside its page, under the window's
  // own head, as Work does.
  let toolPage = $derived(browserPage.toolPage());
  let besideRail = $derived(paneled || toolPage);
  let incognito = $derived(tabs.profile()?.kind === "incognito");
  // The agent is offered only where it can take a request: never private, never with AI off.
  let agentRefusal = $derived(deskAgents.available ? null : m.desk_agent_not_yet());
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
    const next = tabs.activeId();
    const space = tabs.activeSpaceId();
    untrack(() => {
      if (next === shownActive) return;
      const origin = selectionGlide.capture(shownActive);
      glideFrom = space === shownSpace ? origin : null;
    });
  });
  $effect(() => {
    const next = tabs.activeId();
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
  let tree = $derived(sidebarTree(tabs.sidebarNodes(), tabs.listedTabs()));
  const favorites = $derived(tree.favorites);
  const keptBeside = $derived(favorites.slice(0, beside));
  const keptAbove = $derived(favorites.slice(beside));
  const hiddenActive = $derived.by(() => {
    const active = tabs.activeTab();
    return active && !tabs.isListed(active) ? active : null;
  });
  const capacityTab = $derived.by(() => {
    const active = tabs.activeTab();
    const availability = active?.availability?.state;
    return active &&
      tabs.isListed(active) &&
      (availability === "waiting_for_capacity" || availability === "blocked_by_capacity")
      ? active
      : null;
  });
  // The rail shows one flat list. Folders and split grouping are shapes that
  // need labels, so they stay in the expanded body.
  let railTabs = $derived(
    tabs.listedTabs().filter((tab) => !railEssentials.some((essential) => essential.id === tab.id)),
  );
  let railEssentials = $derived(
    favorites.flatMap((entry) => (entry.kind === "tab" ? [entry.tab] : [])),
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
  $effect(() => {
    if (clearRequest.pending() && !untrack(() => ClearSiteData))
      void loadClearSiteData().then((module) => (ClearSiteData = module.default));
  });

  let handledCommand = 0;
  $effect(() => {
    const command = ui.uiCommand();
    if (command.seq === 0 || command.seq === handledCommand) return;
    handledCommand = command.seq;
    untrack(() => {
      if (command.id === "desk.switch" || command.id === "desk.new")
        void deskMenu(command.id === "desk.new" ? "new" : "show", command.seq);
      if (command.id === "split.choose") chooseSplit();
      if (command.id === "url.focus" && deskShown) homeField?.focus();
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
  let skyShown = $derived(newTabShown && newTabBackground() === "sky");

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
</script>

<svelte:window onkeydowncapture={escapeSplit} onkeydown={cycleRegion} />

<!-- The player of a tab playing behind the page in front; its code loads the
     first time there is one. -->
<!-- Under the desk's name, the apps a person keeps: every one, in even rows. -->
{#snippet pageAddress()}<div class="address-slot" hidden={deskShown} inert={deskShown}>
    <AddressField compact={false}>
      {#snippet trailing(page)}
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
{/snippet}

{#snippet homeCanvas(stage: DeskStage)}<LazyView
    loader={loadHome}
    loadingLabel={m.surface_loading()}
    failureLabel={m.surface_render_failed()}
    retryLabel={m.surface_retry()}
    >{#snippet children(Home)}<Home
        top={stage.top}
        foot={stage.foot}
        onviewport={stage.onviewport}
        onwork={stage.onwork}
        kept={!incognito}
        onfield={() => homeField?.focus()}
        onask={(text) => homeField?.ask(text)}
        rest={stage.rest}
        rested={homeRested}
        onsearching={(searching, fresh) => {
          homeSearching = searching;
          homeFresh = fresh;
        }}
        onheld={(held) => (homeHeld = held)}
        onready={(enter) => (homeEnter = enter)}
        made={loadDeskMade}
        element={loadDeskElement}
        ontools={stage.tools}
        onsettings={() => void browserPage.open("settings")}
        onreview={canReview ? reviewOnWork : undefined}
      />{/snippet}</LazyView
  >{/snippet}

{#snippet player(
  compact: boolean,
)}{#if mediaPlayer.view()}{#await loadMediaPlayer() then { default: MediaPlayer }}<MediaPlayer
        {compact}
      />{/await}{/if}{/snippet}

<!-- The chrome view starts at the window's corner in every shape and draws
     the gutter itself, which stays a place to drag the window by. -->
<div
  class="shell flex h-screen w-screen p-2"
  data-tauri-drag-region
  class:pb-0={inWork}
  data-caption={IS_WINDOWS || undefined}
  data-zephium-active-tab={tabs.activeId() ?? ""}
  data-zephium-surface={browserPage.currentPage() ?? "browse"}
  data-private={incognito || undefined}
>
  {#if hiddenActive}
    <span
      hidden
      data-zephium-tab-id={hiddenActive.id}
      data-zephium-tab-url={hiddenActive.url ?? ""}
      data-zephium-projection-revision={hiddenActive.projection_revision}
      ><span data-zephium-tab-label>{hiddenActive.title}</span></span
    >
  {/if}
  {#if !newTabImage()}<SkyLight shown={skyShown} />{/if}
  <Sidebar
    >{#snippet browserBody(compact)}
      {#if compact && (inWork || besideRail)}
        {#if !inWork && !(toolPage && !paneled)}<div
            class="address-slot"
            hidden={deskShown}
            inert={deskShown}
          >
            <AddressField {compact} /><StoreInstallRail />
          </div>{/if}
        {#if paneled && IS_WINDOWS}
          {#if browserPage.currentPage() === "settings" && !homeOn}<ModeTabs
              compact
              standalone
            />{/if}
          <div class="rail-search"><SidebarSearch /></div>
        {:else if paneled && !homeOn}<ModeTabs compact standalone />{/if}
      {:else if compact}<div class="address-slot" hidden={deskShown} inert={deskShown}>
          <AddressField {compact} /><StoreInstallRail />
        </div>
      {:else if homeOn}{@render pageAddress()}
      {:else if !incognito && preferences.enabled("work")}<div class="sidebar-head">
          <ModeTabs />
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
              {deskRequest}
              onDeskClose={closeDeskMenu}
              onDeskSelect={selectHome}
            />
          {:else}
            <!--
            The switch sits above the address field because it governs the
            whole column, field included; the tray rides the field itself,
            because everything in it acts on the page the field names.
          -->
            {#if !homeOn}{@render pageAddress()}{/if}
            <!-- Work floats its page over the whole window, sidebar included. -->
            {#if !inWork}<SidebarPagePermission />{/if}

            <HidingBar />
            {#if splitting}<div class="flex shrink-0 items-center gap-1 px-3 pb-1">
                <p class="flex-1 text-[12px] text-accent" aria-live="polite">{m.choose_split()}</p>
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
              {#snippet head()}{#if homeOn}<div class="sidebar-head desk-head">
                    <HomeEntry
                      onSelect={selectHome}
                      request={deskRequest}
                      onclose={closeDeskMenu}
                    />
                  </div>{/if}{/snippet}
            </SidebarBody>
            <!-- Brief notices and downloads sit at the foot of the column, by the dock. -->
            <SidebarNotice />
            {#if tabs.profile()?.id}<DownloadStatus
                profile={tabs.profile()!.id}
                onopen={() => toolHost.open("downloads")}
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
        />{:else if compact}{@render player(true)}{#if tabs.profile()?.id && !inWork}<DownloadPulse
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
  <div class="stage-column">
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
    {:else if capacityTab && browserPage.currentPage() === null}
      <main class="internal-stage">
        <LazyView
          loader={loadTabCapacityState}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(View)}<View tab={capacityTab} />{/snippet}</LazyView
        >
      </main>
    {:else if tabs.activeTab() && failedPane(tabs.activeTab()!) && browserPage.currentPage() === null}
      {@const failedTab = tabs.activeTab()}
      {@const failure = failedTab?.failure}
      <!-- A page that could not be shown: the pane says why instead of staying blank. -->
      <main class="min-w-0 flex-1 ps-2">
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
      {#snippet field(ask?: FieldAsk)}{#key tabs.activeId()}<LazyView
            loader={loadNewTabSearch}
            loadingLabel={m.surface_loading()}
            failureLabel={m.surface_render_failed()}
            retryLabel={m.surface_retry()}
            >{#snippet children(Search)}<Search
                tabId={tabs.activeId()}
                {loadMenu}
                onsettings={openSearchSettings}
                home={homeShown ? () => homeHeld : undefined}
                watchDesk={homeShown ? watchDeskResult : undefined}
                onleave={homeShown ? () => homeEnter?.() : undefined}
                onready={(next) => (homeField = next)}
                agent={ask?.agent && deskAgents.available && deskAgents.current
                  ? { agents: deskAgents.current, back: ask.back }
                  : null}
              />{/snippet}</LazyView
          >{/key}{/snippet}
      <main class="min-w-0 flex-1 ps-2" data-zephium-new-tab data-desk={homeShown || undefined}>
        <!-- New Tab paints its own ground, so its dock can open onto the frame. -->
        <div class="content-pane h-full w-full overflow-hidden" data-ground="own">
          {#if homeShown}<LazyView
              loader={loadDesk}
              loadingLabel={m.surface_loading()}
              failureLabel={m.surface_render_failed()}
              retryLabel={m.surface_retry()}
              >{#snippet children(Desk)}<Desk
                  search={field}
                  canvas={homeCanvas}
                  docked={homeSearching}
                  fresh={homeSearching && homeFresh}
                  {incognito}
                  {agentRefusal}
                  ontasks={() => void browserPage.open("tasks")}
                  ontime={() => void browserPage.open("time")}
                />{/snippet}</LazyView
            >{:else}<LazyView
              loader={loadNewTab}
              loadingLabel={m.surface_loading()}
              failureLabel={m.surface_render_failed()}
              retryLabel={m.surface_retry()}
              >{#snippet children(NewTab)}<NewTab
                  ontasks={() => void browserPage.open("tasks")}
                  ontime={() => void browserPage.open("time")}
                  search={field}
                />{/snippet}</LazyView
            >{/if}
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
                    >{#snippet children(View)}<View
                        review={reviewScope}
                        onreviewclose={() => (deskReview = null)}
                      />{/snippet}</LazyView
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
</div>
{#if ClearSiteData}<ClearSiteData />{/if}

<style>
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

  /* The desk reaches the window's foot. */
  main[data-desk] {
    margin-block-end: -8px;
  }

  /* The address stays mounted behind the desk, where native still reads it. */
  .address-slot {
    display: contents;
  }

  .address-slot[hidden] {
    display: none;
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
</style>
