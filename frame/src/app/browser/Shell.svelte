<script lang="ts">
  const loadDeskWorkspace = () => import("./DeskWorkspace.svelte");
  // Dynamic like the panel's own path to Notes, so the feature's entry is
  // never a startup request.
  const loadNotesPage = () => import("$features/notes").then((notes) => notes.loadNotesPage());
  import { controlReveal } from "$session/control-reveal.svelte";
  import type { ControlNeedsSession } from "$domain/control";
  const loadControlNeeds = () =>
    import("$features/control").then(({ ControlNeeds: component }) => ({ default: component }));
  import LazyView from "$shared/ui/LazyView";
  import { commands, type OperationDisposition, type TabView } from "$shared/ipc/bindings";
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
  import { deskIntro, loadDeskIntro, UpdateNotice } from "$features/updates";
  import { EssentialsRail } from "$features/essentials";
  import { chooseFromButtonMenu, ExtensionsSection, PinnedExtensions } from "$features/extensions";
  import { loadWebExtensionManager, StoreInstallRail } from "$features/webext";
  import { sidebarTree } from "$features/tabs";
  import { SidebarBody } from "$features/tabs";
  import { TabList } from "$features/tabs";
  import { TabRail, SpaceChip, loadTaskList } from "$features/tabs";
  import { loadHome, type HomeSearchStage } from "$features/home";
  import type { DeskComposer, StageFocus } from "$domain/work-environment";
  import type { DeskTask } from "$domain/desk-tasks";
  import { askKey, calendarDay } from "$session/desk-chrome";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import { duration, easing, reducedMotion } from "$shared/lib/motion";
  import type { DeskScope } from "./desk-chrome-actions";
  const loadDeskFold = () => import("./DeskFold.svelte");
  import { loadWakeCover, loadNavigationError, loadTabCapacityState } from "$features/tabs";
  import { selectionGlide } from "$features/tabs";
  import * as tabDrag from "$session/tab-drag.svelte";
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
  import {
    loadDesk,
    loadNewTab,
    loadToday,
    loadNeedsYouNotice,
    type DeskStage,
    type TodaySearch,
  } from "$features/newtab";
  import {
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
  let homeOn = $derived(tabs.homeOn());
  let controlNeeds = $state.raw<ControlNeedsSession | null>(null);
  $effect(() => {
    const profile = tabs.profile();
    if (!profile || profile.kind === "incognito") {
      controlNeeds = null;
      return;
    }
    let active = true;
    let session: ControlNeedsSession | undefined;
    controlNeeds = null;
    void import("$domain/control").then(({ ControlNeedsSession }) => {
      if (!active) return;
      session = new ControlNeedsSession(profile.id);
      controlNeeds = session;
      void session.start();
    });
    return () => {
      active = false;
      session?.dispose();
    };
  });
  const deskProfile = $derived(tabs.profile()?.id ?? null);
  const deskSpace = $derived(
    homeOn && tabs.profile()?.kind !== "incognito" ? tabs.activeSpaceId() : null,
  );
  const activeDesk = $derived(tabs.selectedDeskId() ?? null);
  const deskScope = $derived(
    deskProfile && deskSpace ? JSON.stringify([deskProfile, deskSpace]) : null,
  );
  const scope = $derived<DeskScope | null>(
    deskProfile && deskSpace && activeDesk
      ? { profile: deskProfile, space: deskSpace, desk: activeDesk }
      : null,
  );
  $effect(() => {
    const reveal = controlReveal.session();
    if (reveal && (reveal.profile !== deskProfile || reveal.space !== tabs.activeSpaceId())) {
      controlReveal.set(null);
    }
  });
  const deskIdentity = $derived(JSON.stringify([deskProfile, tabs.activeSpaceId(), activeDesk]));
  const loadDeskDomain = () =>
    Promise.all([
      import("$domain/desk-tasks"),
      import("$domain/work-environment"),
      import("$domain/home"),
    ]);
  let deskDomain = $state.raw<Awaited<ReturnType<typeof loadDeskDomain>> | null>(null);
  $effect(() => {
    const current = scope;
    if (!current) return;
    let live = true;
    let stop: (() => void) | undefined;
    void loadDeskDomain().then(
      ([tasks, environment, home]) => {
        if (!live) return;
        tasks.deskTasks.follow(current);
        deskDomain = [tasks, environment, home];
        stop = () => tasks.deskTasks.stop();
      },
      () => showFailure(m.surface_render_failed(), null),
    );
    return () => {
      live = false;
      stop?.();
      deskDomain = null;
    };
  });

  const tasks = $derived(deskDomain?.[0].deskTasks);
  const stageStore = $derived(deskDomain?.[1].stage);
  const environment = $derived(
    scope && deskDomain?.[1].environmentSession(scope.profile, scope.space, scope.desk),
  );
  const EMPTY_TASKS: readonly DeskTask[] = [];
  const rows = $derived(tasks?.rows ?? EMPTY_TASKS);
  const stageFocus = $derived<StageFocus>(stageStore?.focus ?? null);
  const taskArea = $derived(stageFocus?.kind === "task" ? stageFocus.area : null);
  const snapshot = $derived(environment?.snapshot ?? null);
  let incognito = $derived(tabs.profile()?.kind === "incognito");
  const showingToday = $derived(stageFocus === null && !incognito);
  let homeShown = $derived(homeOn && !!tabs.activeTab()?.home);
  let deskShown = $derived(homeShown && browserPage.currentPage() === null);
  const introPlain = $derived(preferences.value("home.mode") === "classic");
  const showDeskIntro = $derived(deskShown && showingToday && !introPlain && deskIntro.active());
  const introNotice = $derived(
    incognito
      ? "none"
      : showDeskIntro
        ? "showing"
        : deskIntro.due() && (!deskShown || introPlain)
          ? "card"
          : "none",
  );
  let afterTaken = false;
  $effect(() => {
    if (afterTaken || !deskShown || !showingToday || !stageStore || !scope) return;
    afterTaken = true;
    const owner = deskIdentity;
    const stage = stageStore;
    void Promise.resolve()
      .then(() => commands.onboardingAfterTake())
      .then((after) => {
        if (
          after?.kind === "start_agent" &&
          owner === deskIdentity &&
          deskShown &&
          showingToday &&
          preferences.aiEnabled()
        )
          stage.requestAgentStart(after.agent);
      })
      .catch(() => {});
  });
  let now = $state(new Date());
  const visited = new SvelteMap<string, number>();
  const currentDay = $derived(calendarDay(now));
  const homeModel = $derived.by(() => {
    const home = deskDomain?.[2].home;
    return scope && home?.matches(scope.profile, scope.space, scope.desk) ? home.model() : null;
  });
  let composer = $state.raw<{ scope: string; value: DeskComposer } | null>(null);
  const currentComposer = $derived(composer?.scope === deskIdentity ? composer.value : null);

  $effect(() => {
    const value = deskScope;
    const space = deskSpace;
    untrack(() => desks.follow(value, space));
  });
  $effect(() => {
    void preferences.value("ai.enabled");
    void preferences.value("work.enabled");
    untrack(() => void deskAgents.refresh());
  });
  $effect(() => {
    const value = deskScope;
    const desk = activeDesk;
    untrack(() => deskAgents.follow(value, desk));
  });
  onMount(() => {
    void deskAgents.startNative();
    const refreshAgent = () => void deskAgents.refresh();
    const refreshDate = () => {
      if (document.visibilityState !== "hidden") now = new Date();
    };
    window.addEventListener("focus", refreshAgent);
    window.addEventListener("focus", refreshDate);
    document.addEventListener("visibilitychange", refreshDate);
    const models = events.workModelsChanged.listen(refreshAgent);
    const stop = events.homeChanged.listen(({ payload }) => {
      if (payload.profile === deskProfile && payload.space === deskSpace && desks.available) {
        desks.refreshPlacements(deskScope);
        void desks.refresh();
      }
    });
    const stopDrop = tabDrag.onTaskDrop((tab, area) => void dropTabOnTask(tab, area));
    return () => {
      stopDrop();
      window.removeEventListener("focus", refreshAgent);
      window.removeEventListener("focus", refreshDate);
      document.removeEventListener("visibilitychange", refreshDate);
      for (const listener of [stop, models])
        void listener.then(
          (unlisten) => unlisten(),
          () => {},
        );
      void deskAgents.stopNative();
      desks.follow(null);
      deskAgents.follow(null, null);
    };
  });

  let failure = $state.raw<{ text: string; retry: (() => void) | null } | null>(null);
  function showFailure(text: string, retry: (() => void) | null) {
    failure = { text, retry };
  }
  $effect(() => {
    const item = failure;
    if (!item) return;
    const timer = setTimeout(() => {
      if (failure === item) failure = null;
    }, 6000);
    return () => clearTimeout(timer);
  });
  $effect(() => {
    void deskIdentity;
    untrack(() => (failure = null));
  });
  async function write(operation: () => Promise<boolean>, message = m.desk_save_failed()) {
    const owner = scope;
    if (!owner) return false;
    let saved: boolean;
    try {
      saved = await operation();
    } catch {
      saved = false;
    }
    if (scope !== owner) return false;
    if (!saved) {
      showFailure(message, () => void write(operation, message));
    } else if (failure?.text === message) failure = null;
    return saved;
  }

  let creating = false;
  async function newTask() {
    const owner = tasks;
    if (!owner || creating) return;
    if ((snapshot?.areas.length ?? 0) >= 64) {
      showFailure(m.desk_full(), null);
      return;
    }
    const origin = scope;
    creating = true;
    try {
      await write(async () => {
        if (!origin || scope !== origin) return false;
        const created = await owner.create({ title: m.desk_task_untitled(), select: false });
        if (created && scope === origin) openTask(created.area, undefined, true);
        return !!created;
      });
    } finally {
      creating = false;
    }
  }

  const onStage = $derived(deskShown ? taskArea : null);
  const dismissed = new SvelteSet<string>();
  const answered = new SvelteSet<string>();
  const answering = new SvelteSet<string>();
  $effect(() => {
    void deskIdentity;
    untrack(() => {
      dismissed.clear();
      answered.clear();
      answering.clear();
    });
  });
  $effect(() => {
    const keys = new Set(rows.filter((row) => row.state === "needs_you").map(askKey));
    for (const set of [dismissed, answered])
      for (const key of untrack(() => [...set])) if (!keys.has(key)) set.delete(key);
  });
  const waiting = $derived(
    rows.filter(
      (row) => row.state === "needs_you" && row.area !== onStage && !answered.has(askKey(row)),
    ),
  );
  const notice = $derived(waiting.find((row) => !dismissed.has(askKey(row))) ?? null);
  const unanswered = (row: DeskTask) => !answering.has(askKey(row)) && !answered.has(askKey(row));

  async function answer(task: DeskTask, option: string | null) {
    const ask = task.ask;
    const owner = scope;
    const key = askKey(task);
    const current = () =>
      scope === owner &&
      rows.some(
        (row) => row.area === task.area && row.state === "needs_you" && askKey(row) === key,
      );
    if (!ask || !owner || !current() || !unanswered(task)) return;
    answering.add(key);
    try {
      const { answerTaskAsk } = await import("./desk-chrome-actions");
      if (await answerTaskAsk(owner, ask, option, current)) {
        if (current()) answered.add(key);
      } else if (current()) showFailure(m.desk_save_failed(), () => void answer(task, option));
    } catch {
      if (current()) showFailure(m.desk_save_failed(), () => void answer(task, option));
    } finally {
      if (scope === owner) answering.delete(key);
    }
  }

  function taskRow(area: string) {
    const row = document.querySelector<HTMLElement>(
      `.browser-sidebar .tab-scroller [data-task-row="${CSS.escape(area)}"]`,
    );
    const scroller = row?.closest(".tab-scroller")?.getBoundingClientRect();
    const rect = row?.getBoundingClientRect();
    return row &&
      rect &&
      scroller &&
      rect.top >= scroller.top &&
      rect.bottom <= scroller.bottom &&
      !isHidden() &&
      !row.closest("[hidden], [inert]")
      ? row
      : null;
  }

  let plate: Animation | undefined;
  function pulse(row: HTMLElement | null) {
    const highlight = row?.querySelector(".task-plate");
    if (!highlight) return;
    plate?.cancel();
    const still = reducedMotion();
    plate = highlight.animate(
      still ? [{ opacity: 1 }, { opacity: 1 }] : [{ opacity: 1 }, { opacity: 0 }],
      { duration: still ? 600 : 400, easing: easing("out") },
    );
  }
  let folding = $state.raw<{
    task: DeskTask;
    from: DOMRect;
    to: DOMRect;
    fallback: boolean;
  } | null>(null);
  function fold(area: string, from: DOMRect) {
    const task = rows.find((row) => row.area === area);
    if (
      !task ||
      !Number.isFinite(from.left + from.top + from.width + from.height) ||
      from.width <= 0 ||
      from.height <= 0
    )
      return;
    const row = taskRow(area);
    if (reducedMotion()) return pulse(row);
    const fallback = !isHidden() && document.querySelector("[data-today-row]");
    const to =
      row?.getBoundingClientRect() ??
      (fallback ? fallback.getBoundingClientRect() : new DOMRect(0, 120, 280, 40));
    folding = { task, from, to, fallback: !row };
  }
  function folded(origin: NonNullable<typeof folding>) {
    if (folding !== origin) return;
    folding = null;
    pulse(taskRow(origin.task.area));
  }
  $effect(() => {
    void deskIdentity;
    return () => {
      folding = null;
      plate?.cancel();
    };
  });

  const pendingDrops = new SvelteSet<string>();
  async function dropTabOnTask(tab: string, area: string) {
    const owner = scope;
    if (!owner) return;
    const key = JSON.stringify([owner, tab, area]);
    const current = () =>
      scope === owner && tabDrag.keepable(tab) && rows.some((row) => row.area === area);
    if (!current() || pendingDrops.has(key)) return;
    pendingDrops.add(key);
    try {
      const { placeBrowserTab } = await import("./desk-chrome-actions");
      const place = placeBrowserTab(owner, area, tab, current);
      const save = async () => {
        const saved = await place();
        if (saved && current()) pulse(taskRow(area));
        return saved;
      };
      await write(save);
    } catch {
      if (current()) showFailure(m.desk_save_failed(), () => void dropTabOnTask(tab, area));
    } finally {
      pendingDrops.delete(key);
    }
  }
  function watchDeskResult() {
    deskIntro.fieldSubmitted();
    const current = desks.watch();
    return (disposition: OperationDisposition | null) =>
      current() && desks.observe(disposition) !== null;
  }
  let homeRested = $state(0);
  let homeHeld = $state<HomeField | null>(null);
  function introHome(): HomeField | null {
    const target = homeHeld;
    if (!target) return null;
    return {
      suggest: target.suggest,
      run(suggestion) {
        deskIntro.fieldSubmitted();
        target.run(suggestion);
      },
    };
  }
  const introComposer = $derived.by((): DeskComposer | null => {
    const target = currentComposer;
    if (!target) return null;
    return {
      get text() {
        return target.text;
      },
      get busy() {
        return target.busy;
      },
      get disabled() {
        return target.disabled;
      },
      get placeholder() {
        return target.placeholder;
      },
      get continuing() {
        return target.continuing;
      },
      get attach() {
        return target.attach;
      },
      get chips() {
        return target.chips;
      },
      get model() {
        return target.model;
      },
      change: target.change,
      dictate: target.dictate,
      submit() {
        deskIntro.fieldSubmitted();
        return target.submit();
      },
    };
  });
  let homeField: { focus: () => void; ask: (text: string) => void } | null = null;
  let homeEnter: { scope: string; enter: () => void } | null = null;

  function setDeskEntry(scope: string, enter: (() => void) | null) {
    if (enter && scope === deskIdentity) homeEnter = { scope, enter };
    else if (!enter && homeEnter?.scope === scope) homeEnter = null;
  }
  function enterDesk() {
    if (!showingToday) {
      if (homeEnter?.scope === deskIdentity) homeEnter.enter();
      return;
    }
    const first = document.querySelector<HTMLElement>("[data-desk] [data-today-stop]");
    (first ?? document.querySelector<HTMLElement>("[data-desk] .today"))?.focus();
  }

  function showToday() {
    entering = null;
    bringDesk();
    stageStore?.showToday();
    homeRested++;
  }

  onMount(() => {
    function reveal(event: Event) {
      const r = (event as CustomEvent).detail;
      if (!r || incognito || r.profile !== deskProfile || r.space !== tabs.activeSpaceId()) return;
      if (r.session === "needs") {
        controlReveal.set(null);
        showToday();
      } else if (typeof r.area === "string" && typeof r.session === "string") {
        controlReveal.set(r);
        openTask(r.area);
      }
    }
    function replayIntro() {
      if (incognito || introPlain) return;
      deskIntro.replay();
      showToday();
    }
    window.addEventListener("zephium:control-reveal", reveal);
    window.addEventListener("zephium:desk-intro-replay", replayIntro);
    return () => {
      window.removeEventListener("zephium:control-reveal", reveal);
      window.removeEventListener("zephium:desk-intro-replay", replayIntro);
    };
  });
  let entering: { area: string; rect: DOMRect } | null = null;
  let flight: Animation | undefined;
  function openTask(area: string, rect?: DOMRect, editTitle = false) {
    visited.set(deskIdentity, currentDay);
    entering = rect && area !== taskArea && !reducedMotion() ? { area, rect } : null;
    bringDesk();
    stageStore?.focusTask(area, editTitle);
  }

  $effect(() => {
    if (deskShown) untrack(() => (now = new Date()));
  });
  $effect(() => {
    if (!deskShown || !stageStore || !snapshot) return;
    const key = deskIdentity;
    const day = currentDay;
    if (visited.get(key) !== day) {
      visited.set(key, day);
      untrack(() => stageStore?.showToday());
    }
  });
  $effect(() => {
    if (deskShown && taskArea && tasks) untrack(() => tasks?.seen(taskArea!));
  });
  $effect(() => {
    const area = taskArea;
    if (!deskShown || !area) return;
    const origin = entering;
    if (!origin || origin.area !== area) return;
    entering = null;
    const root = document.querySelector("[data-desk]");
    if (!root) return;
    function animate() {
      const head = root?.querySelector<HTMLElement>("[data-task-head], .task-head");
      if (!head) return false;
      const box = head.getBoundingClientRect();
      if (!box.width || !box.height || head.closest("[inert]")) return false;
      const from = origin!.rect;
      const scale = head.offsetWidth > 0 ? box.width / head.offsetWidth : 1;
      flight?.cancel();
      flight = head.animate(
        [
          {
            transformOrigin: "top left",
            transform: `translate(${(from.left - box.left) / scale}px, ${(from.top - box.top) / scale}px) scale(${from.width / box.width}, ${from.height / box.height})`,
          },
          { transformOrigin: "top left", transform: "none" },
        ],
        { duration: duration("slow"), easing: easing("emphasized") },
      );
      return true;
    }
    if (animate()) return () => flight?.cancel();
    const observer = new MutationObserver(() => {
      if (animate()) observer.disconnect();
    });
    observer.observe(root, { childList: true, subtree: true });
    const expiry = setTimeout(() => observer.disconnect(), 2 * duration("slow"));
    return () => {
      clearTimeout(expiry);
      observer.disconnect();
      flight?.cancel();
    };
  });
  function openSearch(entry: TodaySearch) {
    entering = null;
    visited.set(deskIdentity, currentDay);
    stageStore?.focusSearch(entry.id);
  }
  let spacePanelOpen = $state(false);

  // F6 takes the keyboard round the window's regions on the desk: the left
  // side, what is on the desk, the field. Only the chrome hears it, so a page
  // keeps the key.
  type Region = { holds: (at: Element) => boolean; enter: () => void };
  function regions(): Region[] {
    const side = document.querySelector<HTMLElement>(".browser-sidebar");
    const canvas = document.querySelector<HTMLElement>(
      "[data-desk] [data-today-overview], [data-desk] :is(.work-canvas, .home-canvas):not([inert])",
    );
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
    if (plate) list.push({ holds: (at) => plate.contains(at), enter: () => homeField?.focus() });
    if (canvas) list.push({ holds: (at) => canvas.contains(at), enter: enterDesk });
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
  let agentRefusal = $derived(incognito || !activeDesk ? m.desk_agent_not_yet() : null);
  let agentFocus = $state(0);
  let dictation = $state(0);
  function focusDeskAgent(stage: DeskStage) {
    stage.enterAgent();
    agentFocus++;
  }
  function bringDesk() {
    const home = tabs.tabs().find((tab) => tab.home);
    if (browserPage.currentPage() !== null) void browserPage.open(null);
    if (home && tabs.activeId() !== home.id) tabs.activate(home.id);
    else if (!home && !incognito) tabs.open();
  }
  $effect(() => {
    const command = ui.uiCommand();
    if (
      command.id === "work.dictate" &&
      command.seq &&
      untrack(() => deskShown && !!currentComposer && !currentComposer.disabled)
    ) {
      untrack(() => {
        homeField?.focus();
        dictation++;
      });
    }
    if (command.id === "desk.focus-field")
      untrack(() => {
        if (deskShown) homeField?.focus();
      });
  });

  // Kept sites fill the row beside the tool shelf first; the rest stack in
  // rows of even columns above it. The floor is the narrowest a tile may get
  // before a row gives one up; the lead is the shelf, its rule and their gaps
  // (--dock-tile, --dock-shelf-gap), which the row beside it does not have.
  const TILE_FLOOR = 48;
  const TILE_GAP = 6;
  const SHELF_LEAD = 65;
  const SPACE_CHIP = 42;
  let sitesWidth = $state(0);
  // Until the row has been measured, the column's own width stands in for
  // it, so the first frame is already split the way the measured one will be.
  let tree = $derived(sidebarTree(tabs.sidebarNodes(), tabs.listedTabs()));
  const compactSpace = $derived(
    tree.favorites.length > 0 &&
      tree.favorites.length * (TILE_FLOOR + TILE_GAP) + 220 > sidebarWidth(),
  );
  let besideRoom = $derived(sitesWidth || Math.max(0, sidebarWidth() - SHELF_LEAD - SPACE_CHIP));
  let beside = $derived(Math.max(1, Math.floor((besideRoom + TILE_GAP) / (TILE_FLOOR + TILE_GAP))));
  let dockColumns = $derived(
    Math.max(1, Math.floor((sidebarWidth() - 16 + TILE_GAP) / (TILE_FLOOR + TILE_GAP))),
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
  const favorites = $derived(tree.favorites);
  const keptBeside = $derived(favorites.slice(0, beside));
  const keptAbove = $derived(favorites.slice(beside));
  const listedHome = $derived(
    tree.today.find((entry) => entry.kind === "tab" && entry.tab.home && tabs.isListed(entry.tab)),
  );
  const hiddenActive = $derived.by(() => {
    const active = tabs.activeTab();
    return active && !tabs.isListed(active) ? active : null;
  });
  const unavailableTab = $derived.by(() => {
    const active = tabs.activeTab();
    const availability = active?.availability?.state;
    return active &&
      (availability === "restoring" ||
        (tabs.isListed(active) &&
          (availability === "waiting_for_capacity" || availability === "blocked_by_capacity")))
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
      if (command.id === "desk.switch" && scope) showToday();
      if (command.id === "desk.new" && scope) void newTask();
      if (command.id === "desk.agent.start" && scope && preferences.aiEnabled()) {
        bringDesk();
        stageStore?.requestAgentStart();
      }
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
    tabs.activate(id);
  }
  function chromeKeys(event: KeyboardEvent) {
    cycleRegion(event);
    if (
      !deskShown ||
      event.defaultPrevented ||
      event.key !== "/" ||
      event.isComposing ||
      event.altKey ||
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      (event.target instanceof Element &&
        event.target.closest(
          "input, textarea, select, [contenteditable], [role='dialog'], [role='menu']",
        ))
    )
      return;
    event.preventDefault();
    homeField?.focus();
  }
</script>

<svelte:window onkeydowncapture={escapeSplit} onkeydown={chromeKeys} />
{#if folding}{#key folding}{@const origin = folding}
    {#await loadDeskFold().catch(() => folded(origin)) then module}
      {#if module}<module.default {...origin} onfinish={() => folded(origin)} />{/if}
    {/await}
  {/key}{/if}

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

{#snippet homeCanvas(stage: DeskStage)}
  {#key deskIdentity}
    {@const scope = deskIdentity}
    {@const profile = deskProfile}
    {@const space = tabs.activeSpaceId()}
    {@const desk = activeDesk}
    {#snippet integrated(search: HomeSearchStage)}
      {#if profile && space && desk}
        <LazyView
          loader={loadDeskWorkspace}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
        >
          {#snippet children(Workspace)}<Workspace
              {profile}
              {space}
              {desk}
              {search}
              stage={{
                get top() {
                  return stage.top;
                },
                get foot() {
                  return stage.foot;
                },
                get rest() {
                  return stage.rest;
                },
                enterAgent: stage.enterAgent,
                onwork: (rect) => {
                  if (scope === deskIdentity) stage.onwork(rect);
                },
                onviewport: (view) => {
                  if (scope === deskIdentity) stage.onviewport(view);
                },
              }}
              onfold={(area, rect) => {
                if (scope === deskIdentity) fold(area, rect);
              }}
              oncomposer={(value) => {
                if (scope === deskIdentity) {
                  composer = value ? { scope, value } : null;
                }
              }}
              onfield={(agent) => {
                if (agent) focusDeskAgent(stage);
                else homeField?.focus();
              }}
              oncanvasready={(enter) => setDeskEntry(scope, enter)}
            />{/snippet}
        </LazyView>
      {/if}
    {/snippet}
    <LazyView
      loader={loadHome}
      loadingLabel={m.surface_loading()}
      failureLabel={m.surface_render_failed()}
      retryLabel={m.surface_retry()}
    >
      {#snippet children(Home)}<Home
          top={stage.top}
          foot={stage.foot}
          onviewport={stage.onviewport}
          onwork={stage.onwork}
          kept={!incognito}
          onfield={() => homeField?.focus()}
          onask={(text) => homeField?.ask(text)}
          rest={stage.rest}
          rested={homeRested}
          onheld={(held) => {
            if (scope === deskIdentity) homeHeld = held;
          }}
          onready={incognito || !desk ? (enter) => setDeskEntry(scope, enter) : undefined}
          scope={profile && space ? { profile, space, desk } : undefined}
          integrated={incognito || !activeDesk ? undefined : integrated}
        />{/snippet}
    </LazyView>
  {/key}
{/snippet}

{#snippet saveToast(sidebar: boolean)}
  {#if failure}
    {@const item = failure}
    <div class="desk-toast" class:sidebar-toast={sidebar} role="status">
      <span>{item.text}</span>
      {#if item.retry}<button type="button" onclick={item.retry}>{m.surface_retry()}</button>{/if}
    </div>
  {/if}
{/snippet}

{#snippet tabPresentation(tab: TabView)}
  <span
    hidden
    data-zephium-tab-id={tab.id}
    data-zephium-tab-url={tab.url ?? ""}
    data-zephium-projection-revision={tab.projection_revision}
    ><span data-zephium-tab-label>{tab.title}</span></span
  >
{/snippet}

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
  data-caption={IS_WINDOWS || undefined}
  data-zephium-active-tab={tabs.activeId() ?? ""}
  data-zephium-surface={browserPage.currentPage() ?? "browse"}
  data-private={incognito || undefined}
>
  {#if hiddenActive}{@render tabPresentation(hiddenActive)}{/if}
  {#if !newTabImage()}<SkyLight shown={skyShown} />{/if}
  <Sidebar
    >{#snippet browserBody(compact)}
      {#if compact && besideRail}
        {#if !(toolPage && !paneled)}<div class="address-slot" hidden={deskShown} inert={deskShown}>
            <AddressField {compact} /><StoreInstallRail />
          </div>{/if}
        {#if paneled && IS_WINDOWS}<div class="rail-search"><SidebarSearch /></div>{/if}
      {:else if compact}
        <div class="address-slot" hidden={deskShown} inert={deskShown}>
          <AddressField {compact} /><StoreInstallRail />
        </div>
      {:else}
        {@render pageAddress()}
      {/if}
      <div class="sidebar-mode-body">
        {#if compact}
          <TabRail
            entries={besideRail ? railCurrent : railTabs}
            closable={railClosable}
            onSelect={selectTab}
            switcher={besideRail ? openSwitcher : undefined}
            roomy={besideRail}
            spaces={false}
            ontoday={homeOn && !incognito ? showToday : undefined}
            today={deskShown && showingToday}
          />
        {:else}
          <!--
            The switch sits above the address field because it governs the
            whole column, field included; the tray rides the field itself,
            because everything in it acts on the page the field names.
          -->
          <!-- Work floats its page over the whole window, sidebar included. -->
          <SidebarPagePermission />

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
            {spacePanelOpen}
            onSelect={selectTab}
          >
            {#snippet extras()}<PinnedExtensions />{/snippet}
            {#snippet head()}
              {#if homeOn && listedHome?.kind === "tab"}{@render tabPresentation(
                  listedHome.tab,
                )}{/if}
              {#if homeOn && !incognito}
                <div class="today-slot">
                  <button
                    type="button"
                    class="today-row"
                    data-today-row
                    aria-current={deskShown && showingToday ? "page" : undefined}
                    onclick={showToday}
                  >
                    <span class="date-tile" aria-hidden="true">{now.getDate()}</span>
                    <span>{m.desk_today()}</span>
                    {#if (tasks?.needsYou ?? 0) + (controlNeeds?.count ?? 0) > 0}<span
                        class="needs-count"
                        title={m.desk_state_needs()}
                        >{(tasks?.needsYou ?? 0) + (controlNeeds?.count ?? 0)}</span
                      >{/if}
                  </button>
                </div>
                {#if scope && tasks}
                  {#key deskIdentity}
                    <LazyView
                      loader={loadTaskList}
                      loadingLabel={m.surface_loading()}
                      failureLabel={m.surface_render_failed()}
                      retryLabel={m.surface_retry()}
                    >
                      {#snippet children(TaskList)}<TaskList
                          {rows}
                          {now}
                          current={onStage}
                          onopen={openTask}
                          onnew={() => void newTask()}
                          onrename={(area, title) => void write(() => tasks!.rename(area, title))}
                          oncomplete={(area, done) => void write(() => tasks!.complete(area, done))}
                          onwaiting={(area, pending) =>
                            void write(() => tasks!.waiting(area, pending))}
                          onremove={(area) => void write(() => tasks!.remove(area))}
                        />{/snippet}
                    </LazyView>
                  {/key}
                {/if}
              {/if}
            {/snippet}
          </SidebarBody>
          <!-- Brief notices and downloads sit at the foot of the column, by the dock. -->
          <SidebarNotice />
          {#if controlNeeds?.count}
            <LazyView
              loader={loadControlNeeds}
              loadingLabel={m.surface_loading()}
              failureLabel={m.surface_render_failed()}
              retryLabel={m.surface_retry()}
            >
              {#snippet children(View)}{#if controlNeeds}<View
                    session={controlNeeds}
                  />{/if}{/snippet}
            </LazyView>
          {/if}
          {#if !deskShown}{@render saveToast(true)}{/if}
          {#if notice}
            <LazyView
              loader={loadNeedsYouNotice}
              loadingLabel={m.surface_loading()}
              failureLabel={m.surface_render_failed()}
              retryLabel={m.surface_retry()}
            >
              {#snippet children(Notice)}
                {#if notice}{@const task = notice}<Notice
                    {task}
                    more={Math.max(0, waiting.length - 1)}
                    pending={!unanswered(task)}
                    onanswer={(row, choice) => void answer(row, choice)}
                    onopen={openTask}
                    ontoday={showToday}
                    ondismiss={() => {
                      for (const candidate of waiting) dismissed.add(askKey(candidate));
                    }}
                  />{/if}
              {/snippet}
            </LazyView>
          {/if}
          {#if tabs.profile()?.id}<DownloadStatus
              profile={tabs.profile()!.id}
              onopen={() => toolHost.open("downloads")}
            />{/if}
          <UpdateNotice view="cards" intro={introNotice} {introPlain} />
          <PrivateReturn />
          {@render player(false)}
        {/if}
      </div>
    {/snippet}{#snippet dock(compact)}{#if compact && incognito}{@render player(true)}<PrivateBar
          compact
        />{:else if compact}{@render player(true)}{#if tabs.profile()?.id}<DownloadPulse
            profile={tabs.profile()?.id ?? ""}
          />{/if}<PrivateReturn compact /><UpdateNotice
          view="glyph"
          onabout={openAbout}
          intro={introNotice}
          {introPlain}
        /><Dock
          compact
          roomy={besideRail}
          showSites={railEssentials.length > 0 || !!tabDrag.draggedId()}
        >
          {#snippet beside()}{#if tabs.activeSpace()}<SpaceChip compact glyphOnly />{/if}{/snippet}
          {#snippet sites()}<EssentialsRail
              entries={railEssentials}
              onSelect={selectTab}
            />{/snippet}
        </Dock>{:else if incognito}
        <!-- A private window keeps nothing, so it has no tools or kept sites;
             its foot names the scope and closes it. -->
        <PrivateBar />{:else}<Dock showSites={favorites.length > 0 || !!tabDrag.draggedId()}>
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
            {#if tabDrag.moveFailed()}<p class="sidebar-move-error" role="alert">
                {m.essential_move_failed()}
              </p>{/if}
          {/snippet}
          {#snippet sites()}
            <div
              class="dock-sites"
              bind:clientWidth={sitesWidth}
              data-essentials-drop
              data-over={tabDrag.overEssentials()}
              data-empty={tree.favorites.length === 0}
            >
              {#if tree.favorites.length === 0 && tabDrag.draggedId()}<span class="dock-sites-hint"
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
          {/snippet}
          {#snippet beside()}
            {#if tabs.activeSpace()}<SpaceChip
                glyphOnly={compactSpace}
                onOpenChange={(open) => (spacePanelOpen = open)}
              />{/if}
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
    {:else if unavailableTab && browserPage.currentPage() === null}
      <main class="internal-stage">
        <LazyView
          loader={unavailableTab.availability?.state === "restoring"
            ? loadWakeCover
            : loadTabCapacityState}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(View)}<View tab={unavailableTab} />{/snippet}</LazyView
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
      {#snippet field(
        ask?: FieldAsk,
      )}{#key homeShown ? JSON.stringify( [tabs.activeId(), deskIdentity] ) : tabs.activeId()}<LazyView
            loader={loadNewTabSearch}
            loadingLabel={m.surface_loading()}
            failureLabel={m.surface_render_failed()}
            retryLabel={m.surface_retry()}
            >{#snippet children(Search)}<Search
                tabId={tabs.activeId()}
                {loadMenu}
                onsettings={openSearchSettings}
                home={homeShown ? introHome : undefined}
                watchDesk={homeShown ? watchDeskResult : undefined}
                onleave={homeShown ? enterDesk : undefined}
                onready={(next) => (homeField = next)}
                desk={ask ? { ask, composer: introComposer } : null}
                {agentFocus}
                {dictation}
              />{/snippet}</LazyView
          >{/key}{/snippet}
      <main class="min-w-0 flex-1 ps-2" data-zephium-new-tab data-desk={homeShown || undefined}>
        <!-- New Tab paints its own ground, so its dock can open onto the frame. -->
        <div class="content-pane relative h-full w-full overflow-hidden" data-ground="own">
          {#if homeShown}<LazyView
              loader={loadDesk}
              loadingLabel={m.surface_loading()}
              failureLabel={m.surface_render_failed()}
              retryLabel={m.surface_retry()}
              >{#snippet children(Desk)}<Desk
                  search={field}
                  canvas={homeCanvas}
                  {showingToday}
                  {agentRefusal}
                  >{#snippet today(top, onfield)}
                    {#if showDeskIntro}
                      <LazyView
                        loader={loadDeskIntro}
                        loadingLabel={m.surface_loading()}
                        failureLabel={m.surface_render_failed()}
                        retryLabel={m.surface_retry()}
                      >
                        {#snippet children(Intro)}<Intro {top} />{/snippet}
                      </LazyView>
                    {:else}
                      {#key deskIdentity}<LazyView
                          loader={loadToday}
                          loadingLabel={m.surface_loading()}
                          failureLabel={m.surface_render_failed()}
                          retryLabel={m.surface_retry()}
                        >
                          {#snippet children(Today)}<Today
                              {rows}
                              home={homeModel}
                              {snapshot}
                              {now}
                              profile={scope?.profile ?? null}
                              {top}
                              {onfield}
                              onopen={openTask}
                              onsearch={openSearch}
                              onputaway={() =>
                                void write(() => tasks?.putAwayDone() ?? Promise.resolve(false))}
                              onanswer={(row, choice) => void answer(row, choice)}
                              {unanswered}
                            />{/snippet}
                        </LazyView>{/key}
                    {/if}
                  {/snippet}
                </Desk>{/snippet}</LazyView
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
          {#if homeShown}{@render saveToast(false)}{/if}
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
                  >{#snippet children(View)}<View
                      loadControl={() =>
                        import("$features/control").then(({ ControlSettingsPage }) => ({
                          default: ControlSettingsPage,
                        }))}
                    />{/snippet}</LazyView
                >
              {:else if browserPage.currentPage() === "extensions"}
                <LazyView
                  loader={loadWebExtensionManager}
                  loadingLabel={m.surface_loading()}
                  failureLabel={m.surface_render_failed()}
                  retryLabel={m.surface_retry()}
                  >{#snippet children(View)}<View />{/snippet}</LazyView
                >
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
  .today-slot {
    padding-inline: var(--sidebar-inset);
  }

  .today-row {
    display: flex;
    align-items: center;
    gap: 8px;
    inline-size: 100%;
    block-size: var(--row-sidebar);
    padding-inline: 8px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-text);
    font-size: var(--text-body);
  }

  .today-row:hover {
    background: var(--row-hover);
  }

  .today-row[aria-current] {
    background: var(--row-active);
    font-weight: 600;
  }

  .today-row:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .date-tile {
    display: grid;
    place-items: center;
    inline-size: 16px;
    block-size: 16px;
    border: 1px solid var(--color-border);
    border-radius: 4px;
    font-size: 10px;
    font-weight: 650;
    line-height: 14px;
  }

  .needs-count {
    margin-inline-start: auto;
    padding-inline: 6px;
    border-radius: var(--radius-capsule);
    background: var(--color-state-needs-soft);
    color: var(--color-state-needs);
    font-size: var(--text-caption);
    font-weight: 650;
    line-height: 18px;
  }

  .desk-toast {
    position: absolute;
    z-index: 4;
    inset-block-end: 72px;
    inset-inline: 16px;
    display: flex;
    align-items: center;
    gap: 8px;
    inline-size: fit-content;
    max-inline-size: calc(100% - 32px);
    margin-inline: auto;
    padding: 8px 12px;
    border-radius: var(--radius-card);
    background: var(--color-float);
    box-shadow: var(--shadow-float);
    color: var(--color-text);
    font-size: var(--text-label);
  }

  .sidebar-toast {
    position: static;
    box-shadow: none;
  }

  .desk-toast button {
    padding: 4px 8px;
    border: 0;
    border-radius: var(--radius-control);
    background: var(--row-active);
    color: var(--color-text);
  }

  .desk-toast button:focus-visible {
    outline: 2px solid var(--color-ring);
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
</style>
