<script lang="ts">
  import { loadDeskElement } from "$features/objects/desk";
  const previewElement = import.meta.env.DEV ? loadDeskElement : null;
  const loadDeskWorkspace = () => import("./DeskWorkspace.svelte");
  // Dynamic like the panel's own path to Notes, so the feature's entry is
  // never a startup request.
  const loadNotesPage = () => import("$features/notes").then((notes) => notes.loadNotesPage());
  const loadWaitingOnYou = () =>
    import("$features/inbox").then((inbox) => inbox.loadWaitingOnYou());
  const loadAutomationsPage = () =>
    import("$features/automations").then((automations) => automations.loadAutomationsPage());
  const loadAgents = () => import("$features/agents");
  const loadAgentPicker = () => loadAgents().then((agents) => agents.loadAgentPicker());
  import LazyView from "$shared/ui/LazyView";
  import { commands, type OperationDisposition, type TabView } from "$shared/ipc/bindings";
  import { controlTarget } from "$session/control-reveal.svelte";
  import { controlledTabs } from "$domain/control";
  import { settle } from "$domain/operations";
  import RenderBoundary from "$shared/ui/RenderBoundary";
  import { loadClearSiteData, loadSettings } from "$features/settings";
  import { EssentialTile } from "$features/essentials";
  import { AddressField, SiteDetails, SiteHead, findInPage } from "$features/address";
  import { SidebarPagePermission } from "$features/permissions";
  import { Dock, ProfileMenu, ToolStrip } from "$features/dock";
  import { DownloadPulse, DownloadStatus } from "$features/downloads";
  import { loadMediaPlayer } from "$features/media";
  import { mediaPlayer } from "$domain/media-player";
  import { UpdateNotice, loadWhatsNew, updateNotices } from "$features/updates";
  import { loadVoiceIsland } from "$features/voice";
  import { EssentialsRail } from "$features/essentials";
  import { chooseFromButtonMenu, ExtensionsSection, PinnedExtensions } from "$features/extensions";
  import { loadWebExtensionManager, StoreInstallRail } from "$features/webext";
  import { sidebarTree } from "$features/tabs";
  import { SidebarBody } from "$features/tabs";
  import { TabList } from "$features/tabs";
  import { SpaceBar, TabRail } from "$features/tabs";
  import { loadHome, type HomeSearchStage } from "$features/home";
  import type { DeskComposer } from "$domain/work-environment";
  import { loadNavigationError, loadTabCapacityState } from "$features/tabs";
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
  import { loadTasksPage, revealTask } from "$features/tasks";
  import type { SessionAgent, SessionStartAsk } from "$domain/sessions";
  import { followReminders } from "./reminders";
  import { loadFocusCover, loadTimePage } from "$features/time";
  import { focus } from "$domain/time";
  import { loadNewTabSearch } from "$features/search";
  import { loadDesk, loadNewTab, type DeskStage } from "$features/newtab";
  import {
    PrivateBar,
    PrivateReturn,
    SearchRow,
    Sidebar,
    SidebarSearch,
    SidebarNotice,
    UtilityTray,
  } from "$features/sidebar";
  import { IS_WINDOWS } from "$shared/platform";
  import { installChromeMenu } from "$shared/lib/chrome-menu";
  import { tabs } from "$domain/tabs";
  import { desks, deskLabel, deskRefusalText } from "$domain/desks";
  import { DeskToast, loadDesksOverview, loadMovePicker, loadSuggestChip } from "$features/desks";
  import { overviewAsked } from "$session/desks-overview.svelte";
  import { automationWatch } from "$session/automation-watch.svelte";
  import { deskAgents } from "$domain/desk-agents";
  import type { FieldAsk } from "$features/newtab";
  import { isTaskCommand } from "$shared/lib/task-command";
  import { agentsOn, preferences, systemOn } from "$domain/preferences";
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
    const reminders = followReminders(() => tabs.profile()?.id);
    return () => {
      disposed = true;
      stop?.();
      void noteListener.then((stop) => stop());
      void reminders.then((stop) => stop());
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
  // Home heads the column in place of the Browse | Work switch, and the new
  // tab that is the space's Home draws its searches.
  let homeOn = $derived(tabs.homeOn());
  const deskSpace = $derived(
    homeOn && tabs.profile()?.kind !== "incognito" ? tabs.activeSpaceId() : null,
  );
  const deskProfile = $derived(tabs.profile()?.id ?? null);
  $effect(() => controlledTabs.follow(tabs.profile()?.kind === "incognito" ? null : deskProfile));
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
  const deskPreview = $derived(import.meta.env.DEV && (desks.previewing || deskAgents.previewing));
  const activeDesk = $derived(tabs.selectedDeskId() ?? null);
  let previewWords = $state("");
  const previewComposer = $derived.by<DeskComposer | null>(() => {
    const owner = deskPreview ? deskAgents.current : null;
    if (!owner) return null;
    return {
      get text() {
        return previewWords;
      },
      busy: false,
      disabled: false,
      placeholder: m.desk_agent_placeholder(),
      change: (text) => (previewWords = text),
      dictate: () => {},
      async submit() {
        const result = await owner.ask(previewWords.trim());
        if (result.kind === "refused") return owner.refusalText(result.refusal);
        if (result.kind === "failed") return owner.refusalText("ipc");
        if (result.kind === "admitted") previewWords = "";
        return null;
      },
    };
  });
  const sidebarDesk = $derived(deskPreview ? (desks.selected ?? activeDesk) : activeDesk);
  const deskIdentity = $derived(JSON.stringify([deskProfile, tabs.activeSpaceId(), activeDesk]));
  let startOnDesk = $state<string | null>(null);
  let areaOpen = $state(false);
  let startAsk = $state.raw<SessionStartAsk | null>(null);
  /** A session whose working view opens on the desk once it is in front. */
  let sessionOnDesk = $state<{ scope: string; session: string } | null>(null);
  $effect(() => {
    if (startOnDesk !== deskIdentity || !preferences.aiEnabled() || !deskSpace) startOnDesk = null;
    if (sessionOnDesk && (sessionOnDesk.scope !== deskIdentity || !preferences.aiEnabled()))
      sessionOnDesk = null;
  });
  async function returnToBrowser(scope: string) {
    if (browserPage.currentPage() !== null) {
      await browserPage.open(null);
      if (browserPage.navigationFailed()) return false;
    }
    return scope === deskIdentity;
  }
  async function revealTab(id: string | undefined, scope: string) {
    if (!id || !(await returnToBrowser(scope)) || !tabs.tabs().some((tab) => tab.id === id))
      return false;
    if (tabs.activeId() === id) return true;
    const result = await settle(commands.tabsActivate(id));
    return scope === deskIdentity && result.outcome !== "failed" && result.outcome !== "rejected";
  }
  let agentRequest = 0;
  async function startAgentSession(ask: SessionStartAsk | null = null) {
    const request = ++agentRequest;
    startAsk = ask;
    const scope = deskIdentity;
    const opened = await revealTab(tabs.tabs().find((tab) => tab.home)?.id, scope);
    if (scope !== deskIdentity || request !== agentRequest || !preferences.aiEnabled()) return;
    if (opened) startOnDesk = scope;
    else notices.show(m.home_open_failed());
  }
  onMount(() => {
    const reveal = async (event: Event) => {
      const target = controlTarget(
        (event as CustomEvent<unknown>).detail,
        tabs.profile(),
        tabs.activeSpaceId(),
      );
      if (!target) return;
      // What waits on the person heads the Tasks page.
      if (target.kind === "needs") {
        void openSystem("tasks");
        return;
      }
      const scope = deskIdentity;
      if (target.kind === "page") {
        const desk = activeDesk;
        if (!deskSpace || !desk || !(await returnToBrowser(scope))) return;
        const result = await desks.openPage(desk, target.id);
        if (!result.ok && "refusal" in result && scope === deskIdentity)
          notices.show(deskRefusalText[result.refusal]());
        return;
      }
      if (target.kind !== "tab" && !deskSpace) return;
      const id = target.kind === "tab" ? target.id : tabs.tabs().find((tab) => tab.home)?.id;
      if (target.kind === "tab" && !tabs.tabs().some((tab) => tab.id === id)) return;
      const opened = await revealTab(id, scope);
      if (scope !== deskIdentity) return;
      if (!opened) notices.show(m.home_open_failed());
      else if (target.kind === "session" && preferences.aiEnabled())
        sessionOnDesk = { scope, session: target.id };
    };
    window.addEventListener("zephium:control-reveal", reveal);
    return () => window.removeEventListener("zephium:control-reveal", reveal);
  });
  let canvasContent = $state<string | null>(null);
  const workOnDesk = $derived(canvasContent === deskIdentity);
  let composer = $state.raw<{ scope: string; value: DeskComposer } | null>(null);
  const currentComposer = $derived(
    deskPreview ? previewComposer : composer?.scope === deskIdentity ? composer.value : null,
  );
  // The field's Agent mode is our agent; Codex and Claude Code start from the island's Agents.
  let fieldAgent = $state<SessionAgent>("zephium");
  function chooseAgent(agent: SessionAgent) {
    fieldAgent = agent;
    void loadAgents().then(
      (agents) => agents.rememberAgent(agent),
      () => {},
    );
  }
  const fieldComposer = $derived.by((): DeskComposer | null => {
    const base = currentComposer;
    const agent = fieldAgent;
    if (!base || agent === "zephium" || deskPreview) return base;
    return Object.create(base, {
      model: { value: undefined },
      lead: { value: undefined },
      needs: { value: null },
      attach: { value: undefined },
      submit: {
        value: async () => {
          const text = base.text.trim();
          if (!text) return null;
          base.change("");
          await startAgentSession({ agent, text });
          return null;
        },
      },
    }) as DeskComposer;
  });

  $effect(() => {
    void preferences.value("ai.enabled");
    void preferences.value("work.enabled");
    untrack(() => void deskAgents.refresh());
  });
  $effect(() => {
    const scope = deskScope;
    const desk = sidebarDesk;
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
  // Only a page in front has an address row: the desk, Tasks, Automations and the
  // other browser pages draw none, so the left side keeps its shape between them.
  let addressHidden = $derived(deskShown || browserPage.currentPage() !== null);
  let homeSearching = $state(false);
  /** The desk whose searches, and whose own work, have been read: only then may it rest empty. */
  let homeRead = $state<string | null>(null);
  let deskRead = $state<string | null>(null);
  let homeFresh = $state(false);
  let homeRested = $state(0);
  let homeField: { focus: () => void; ask: (text: string) => void } | null = null;
  let homeEnter: (() => void) | null = null;
  let stageColumn = $state<HTMLElement>();
  let desksOverview = $state.raw<DOMRect | null>(null);
  let DesksOverview = $state.raw<Component<{ bounds: DOMRect; onclose: () => void }> | null>(null);
  let MovePicker = $state.raw<Component | null>(null);
  let SuggestChip = $state.raw<Component | null>(null);
  $effect(() => {
    if (homeShown && !incognito && !untrack(() => SuggestChip))
      void loadSuggestChip().then((module) => (SuggestChip = module.default));
  });
  function openDesksOverview() {
    if (!deskSpace || !desks.available || desksOverview || !stageColumn) return;
    const bounds = stageColumn.getBoundingClientRect();
    void loadDesksOverview().then((module) => {
      DesksOverview = module.default;
      desksOverview = bounds;
    });
  }
  let overviewHandled = 0;
  $effect(() => {
    const asked = overviewAsked();
    if (asked === overviewHandled) return;
    overviewHandled = asked;
    untrack(openDesksOverview);
  });
  $effect(() => {
    if (desks.moving && !untrack(() => MovePicker))
      void loadMovePicker().then((module) => (MovePicker = module.default));
  });
  async function selectDesk(command: string) {
    const desk = desks.listed[Number(command.slice("desk.select.".length)) - 1];
    if (!deskSpace || !desk) return;
    const home = tabs.tabs().find((tab) => tab.home)?.id;
    if (desk.front) {
      if (home) selectHome(home);
      return;
    }
    const done = await desks.open(desk.id);
    if (!done.ok && "refusal" in done) notices.show(deskRefusalText[done.refusal]());
  }
  function selectHome(id: string) {
    // The desk asked for over Tasks, Automations or another browser page: that page steps back.
    if (browserPage.currentPage() !== null) void browserPage.close();
    else if (tabs.activeId() === id) {
      homeRested++;
      homeField?.focus();
    }
    tabs.activate(id);
  }
  // F6 takes the keyboard round the window's regions on the desk: the left
  // side, what is on the desk, the field. Only the chrome hears it, so a page
  // keeps the key.
  type Region = { holds: (at: Element) => boolean; enter: () => void };
  function regions(): Region[] {
    const side = document.querySelector<HTMLElement>(".browser-sidebar");
    const canvas = document.querySelector<HTMLElement>(
      "[data-desk] .work-canvas, [data-desk] .home-canvas",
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
    if (canvas && (homeSearching || currentComposer))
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
  // Tasks and Automations open from the left side as pages. Automations rides
  // the Tasks page until native has a page of its own: replace with `browser.automations`.
  let systemView = $state<"tasks" | "automations">("tasks");
  const systemPage = $derived(browserPage.currentPage() === "tasks" ? systemView : null);
  async function openSystem(view: "tasks" | "automations") {
    systemView = view;
    if (browserPage.currentPage() !== "tasks") await browserPage.open("tasks");
  }
  let leftPage: string | null = null;
  $effect(() => {
    const page = browserPage.currentPage();
    untrack(() => {
      if (leftPage === "tasks" && page !== "tasks") systemView = "tasks";
      leftPage = page;
    });
  });
  // Settings stands beside the rail the way a tool panel does.
  let paneled = $derived(browserPage.currentPage() === "settings");
  // A tool in full keeps the same rail beside its page, under the window's
  // own head, as Work does.
  let toolPage = $derived(browserPage.toolPage());
  let besideRail = $derived(paneled || toolPage);
  let incognito = $derived(tabs.profile()?.kind === "incognito");
  const deskKnown = $derived(
    homeRead === deskIdentity &&
      (deskPreview || incognito || !activeDesk || deskRead === deskIdentity),
  );
  // "Watch this" anywhere opens Automations, where the watch is reviewed before it runs.
  $effect(() => {
    if (automationWatch.asked && !incognito) untrack(() => void openSystem("automations"));
  });
  // `task: …` in the field saves a task, as the launcher's Task mode does.
  let fieldTask = $derived.by(() => {
    const profile = deskProfile;
    if (incognito || !profile || !preferences.enabled("tasks")) return undefined;
    return {
      match: isTaskCommand,
      capture: async (text: string) => {
        const { captureTask } = await import("$domain/tasks");
        const outcome = await captureTask(profile, text);
        if (outcome.kind === "applied") return outcome.record.draft.title;
        if (outcome.kind === "created") return outcome.records[0]?.draft.title ?? text;
        return outcome.kind === "settled" ? text : null;
      },
    };
  });
  let agentRefusal = $derived(
    incognito || (deskPreview ? !deskAgents.available : !activeDesk)
      ? m.desk_agent_not_yet()
      : !preferences.aiEnabled()
        ? m.desk_agent_refused_ai_off()
        : null,
  );
  let agentFocus = $state(0);
  let dictation = $state(0);
  let enterAgent: (() => void) | undefined;
  function focusDeskAgent(stage: DeskStage) {
    stage.enterAgent();
    agentFocus++;
  }
  function bringDesk() {
    const home = tabs.tabs().find((tab) => tab.home);
    if (browserPage.currentPage() !== null) void browserPage.open(null);
    if (home && tabs.activeId() !== home.id) tabs.activate(home.id);
  }
  // The first launch of this release says what is new once, over everything.
  const welcome = $derived(!incognito && updateNotices.current().card?.kind === "welcome");
  // The voice island comes up with a press of the voice key, takes it, and
  // goes once the take and its line are done.
  let VoiceIsland = $state<Awaited<ReturnType<typeof loadVoiceIsland>>["default"] | null>(null);
  let voiceUp = $state(false);
  // With AI on, the desk's composer takes the key for the agent; otherwise the
  // island writes into the field like anywhere else.
  const voiceElsewhere = $derived(
    deskShown && preferences.aiEnabled() && !!currentComposer && !currentComposer.disabled,
  );
  $effect(() => {
    const command = ui.uiCommand();
    if (command.id !== "work.dictate" || !command.seq) return;
    untrack(() => {
      if (voiceUp || voiceElsewhere) return;
      void loadVoiceIsland()
        .then((module) => {
          VoiceIsland ??= module.default;
          voiceUp = true;
        })
        .catch(() => {});
    });
  });
  // Onboarding hands over on an empty desk, its field ready to type in.
  let fieldWanted = $state(onboarded());
  function onboarded() {
    try {
      const handed = sessionStorage.getItem("zephium.onboarded") === "1";
      sessionStorage.removeItem("zephium.onboarded");
      return handed;
    } catch {
      return false;
    }
  }
  $effect(() => {
    if (!fieldWanted || !deskShown) return;
    let frame = 0;
    let tries = 0;
    const settle = () => {
      if (homeField) {
        homeField.focus();
        fieldWanted = false;
      } else if (++tries < 60) frame = requestAnimationFrame(settle);
      else fieldWanted = false;
    };
    frame = requestAnimationFrame(settle);
    return () => cancelAnimationFrame(frame);
  });
  function showDesk() {
    fieldWanted = true;
    bringDesk();
  }
  function keepSimple() {
    void preferences.set("ai.enabled", "false");
  }
  $effect(() => {
    const command = ui.uiCommand();
    if (command.id === "work.dictate" && command.seq && untrack(() => voiceElsewhere)) {
      untrack(() => {
        enterAgent?.();
        dictation++;
      });
    }
    if (command.id === "desk.focus-field")
      untrack(() => {
        if (deskShown) homeField?.focus();
      });
  });

  // Kept apps head the column under Search, in even rows: as many to a row as
  // keeps the rows balanced, never narrower than the floor and never fewer
  // than three, so one or two kept apps stay tiles rather than bars.
  const TILE_FLOOR = 44;
  const TILE_GAP = 6;
  let keptWidth = $state(0);
  // Until the grid has been measured, the column's own width stands in for it.
  let keptRoom = $derived(keptWidth || Math.max(0, sidebarWidth()));
  let keptColumns = $derived.by(() => {
    const most = Math.max(1, Math.floor((keptRoom + TILE_GAP) / (TILE_FLOOR + TILE_GAP)));
    const count = Math.max(1, favorites.length);
    const balanced = Math.ceil(count / Math.ceil(count / most));
    return Math.min(most, Math.max(balanced, 3));
  });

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
  // With the system on the left side draws every desk's pages, each under its desk.
  const everyDesk = $derived(systemOn() && homeOn && !incognito);
  // Folded for a tool, the rail keeps only the desk in front and its pages.
  const toolFolded = $derived(
    toolHost.activeTool() !== null && browserPage.currentPage() !== "settings",
  );
  let tree = $derived(
    sidebarTree(tabs.sidebarNodes(), everyDesk ? tabs.tabs() : tabs.listedTabs()),
  );
  const favorites = $derived(tree.favorites);
  const keptShown = $derived(
    favorites.length > 0 || tabDrag.draggedId() !== null || tabDrag.moveFailed(),
  );
  const hiddenActive = $derived.by(() => {
    const active = tabs.activeTab();
    return active && !everyDesk && !tabs.isListed(active) ? active : null;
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
  // The rail keeps the current desk's pages, and the page in front wherever it belongs.
  let railTabs = $derived(
    (everyDesk
      ? tabs.tabs().filter((tab) => tabs.isListed(tab) || tab.id === tabs.activeId())
      : tabs.listedTabs()
    ).filter((tab) => !railEssentials.some((essential) => essential.id === tab.id)),
  );
  let railEssentials = $derived(
    favorites.flatMap((entry) => (entry.kind === "tab" ? [entry.tab] : [])),
  );
  // Beside an open tool the rail keeps every open page, the current desk's first.
  let toolRailTabs = $derived.by(() => {
    if (!everyDesk) return railTabs;
    const desk = tabs.selectedDeskId();
    const open = tabs
      .tabs()
      .filter((tab) => !railEssentials.some((essential) => essential.id === tab.id));
    const mine = open.filter((tab) => tab.home || (desk && tab.desk_id === desk));
    const loose = open.filter((tab) => !tab.home && !tab.desk_id);
    const others = open.filter((tab) => !tab.home && tab.desk_id && tab.desk_id !== desk);
    return [...mine, ...loose, ...others];
  });
  // Beside a page in full the rail keeps only the current tab; the switcher holds the rest.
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

  // The launcher opens over the window with a field of its own: this one steps
  // back until the launcher goes and the window has the keyboard again.
  let launcherOver = $state(false);
  let handledCommand = 0;
  $effect(() => {
    const command = ui.uiCommand();
    if (command.seq === 0 || command.seq === handledCommand) return;
    handledCommand = command.seq;
    untrack(() => {
      if (command.id === "desk.agent.start" && deskSpace && activeDesk && preferences.aiEnabled()) {
        void startAgentSession();
      }
      if (command.id === "desk.switch") openDesksOverview();
      if (command.id === "desk.new") void deskMenu("new", command.seq);
      if (command.id.startsWith("desk.select.")) void selectDesk(command.id);
      if (command.id === "split.choose") chooseSplit();
      if (command.id === "launcher.presented") launcherOver = true;
      if (command.id === "launcher.dismissed") launcherOver = false;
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
    // A first load that failed stands in the pane instead.
    if (failedPane(tab)) return false;
    return browserPage.currentPage() === null && (!tab.loading || newTabLoad === tab.id);
  });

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
  let selecting = 0;
  async function selectTab(id: string) {
    if (splitting) {
      if (id === tabs.activeId()) return;
      tabs.split(id);
      finishSplit();
      return;
    }
    // A page of another desk brings its desk in front first.
    const desk = tabs.tabs().find((tab) => tab.id === id)?.desk_id;
    const request = ++selecting;
    if (desk && desk !== tabs.selectedDeskId()) {
      const opened = await desks.open(desk);
      if (!opened.ok || request !== selecting) return;
    }
    tabs.activate(id);
  }
</script>

<svelte:window
  onkeydowncapture={escapeSplit}
  onkeydown={cycleRegion}
  onfocus={() => (launcherOver = false)}
/>

<!-- The player of a tab playing behind the page in front; its code loads the
     first time there is one. -->
<!-- Under the desk's name, the apps a person keeps: every one, in even rows. -->
{#snippet pageAddress()}<div class="address-slot" hidden={addressHidden} inert={addressHidden}>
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
          failureLabel={m.desk_show_failed()}
          fill
          retryLabel={m.surface_retry()}
        >
          {#snippet children(Workspace)}<Workspace
              {profile}
              {space}
              {desk}
              {search}
              startAgent={deskShown && startOnDesk === scope ? (startAsk ?? true) : false}
              onstarttaken={() => {
                startOnDesk = null;
                startAsk = null;
              }}
              openSession={deskShown && sessionOnDesk?.scope === scope
                ? sessionOnDesk.session
                : null}
              onsessiontaken={() => (sessionOnDesk = null)}
              stage={{
                ...stage,
                onwork(rect) {
                  if (scope !== deskIdentity) return;
                  stage.onwork(rect);
                  canvasContent = rect ? scope : null;
                },
              }}
              oncomposer={(value) => {
                if (scope === deskIdentity) {
                  composer = value ? { scope, value } : null;
                  enterAgent = value ? () => focusDeskAgent(stage) : undefined;
                }
              }}
              onfield={(agent) => {
                if (agent) focusDeskAgent(stage);
                else homeField?.focus();
              }}
              oncanvasready={(enter) => (homeEnter = enter)}
              onread={() => (deskRead = scope)}
            />{/snippet}
        </LazyView>
      {/if}
    {/snippet}
    <LazyView
      loader={loadHome}
      loadingLabel={m.surface_loading()}
      failureLabel={m.desk_show_failed()}
      fill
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
          onsearching={(searching, fresh) => {
            if (scope !== deskIdentity) return;
            homeRead = scope;
            homeSearching = searching;
            homeFresh = fresh;
          }}
          onready={(enter) => (homeEnter = enter)}
          scope={!deskPreview && profile && space ? { profile, space, desk } : undefined}
          integrated={deskPreview || incognito || !activeDesk ? undefined : integrated}
          element={deskPreview ? previewElement : null}
          ontools={deskPreview ? stage.tools : undefined}
        />{/snippet}
    </LazyView>
  {/key}
{/snippet}

<!-- The kept apps at the foot; with none kept, a place to keep one only while a tab is dragged. -->
{#snippet keptApps()}
  <div class="kept-apps" hidden={!keptShown}>
    <div
      class="dock-sites"
      bind:clientWidth={keptWidth}
      data-essentials-drop
      data-over={tabDrag.overEssentials()}
      data-empty={favorites.length === 0}
    >
      {#if favorites.length === 0}<span class="dock-sites-hint">{m.essential_drop_hint()}</span
        >{/if}
      <TabList
        entries={favorites}
        section="favorites"
        variant="essentials"
        columns={keptColumns}
        flow="down"
        label={m.essentials()}
        {splitting}
        onSelect={selectEssential}
        >{#snippet essentialTile(props)}<EssentialTile {...props} />{/snippet}</TabList
      >
    </div>
    {#if tabDrag.moveFailed()}<p class="sidebar-move-error" role="alert">
        {m.essential_move_failed()}
      </p>{/if}
  </div>
{/snippet}

{#snippet agentPicker()}{#if deskProfile && deskSpace}{#await loadAgentPicker() then { default: AgentPicker }}<AgentPicker
        profile={deskProfile}
        space={deskSpace}
        chosen={fieldAgent}
        onchoose={chooseAgent}
      />{/await}{/if}{/snippet}

{#snippet waitingOnYou()}{#if tabs.profile()?.id && !incognito}{@const profile =
      tabs.profile()!.id}{#await loadWaitingOnYou() then { default: WaitingOnYou }}<WaitingOnYou
        {profile}
        onopentask={(task) => revealTask(profile, task)}
      />{/await}{/if}{/snippet}

{#snippet spaceSwitch()}{#if !incognito && tabs.activeSpace()}<SpaceBar
      head
      onOpenChange={(open) => (areaOpen = open)}
    />{/if}{/snippet}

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
  {#if hiddenActive}
    <span
      hidden
      data-zephium-tab-id={hiddenActive.id}
      data-zephium-tab-url={hiddenActive.url ?? ""}
      data-zephium-projection-revision={hiddenActive.projection_revision}
      ><span data-zephium-tab-label>{hiddenActive.title}</span></span
    >
  {/if}
  <Sidebar spaces={spaceSwitch}
    >{#snippet tools()}<ToolStrip system={!incognito} />{/snippet}{#snippet profile()}<ProfileMenu
        prepare={() => void loadSettings().catch(() => {})}
      />{/snippet}{#snippet browserBody(compact)}
      {#if compact && besideRail}
        {#if !(toolPage && !paneled)}<div
            class="address-slot"
            hidden={addressHidden}
            inert={addressHidden}
          >
            <AddressField {compact} /><StoreInstallRail />
          </div>{/if}
        {#if paneled && IS_WINDOWS}<div class="rail-search"><SidebarSearch /></div>{/if}
      {:else if compact}
        <div class="address-slot" hidden={addressHidden} inert={addressHidden}>
          <AddressField {compact} /><StoreInstallRail />
        </div>
      {:else}
        {@render pageAddress()}
        {#if addressHidden}<SearchRow />{/if}
      {/if}
      <div class="sidebar-mode-body">
        {#if compact}
          <TabRail
            entries={besideRail ? railCurrent : toolFolded ? toolRailTabs : railTabs}
            folded={toolFolded && !besideRail}
            closable={railClosable}
            onSelect={selectTab}
            switcher={besideRail ? openSwitcher : undefined}
            roomy={besideRail}
            system={everyDesk && !toolFolded}
            spaces={!toolFolded}
            {deskRequest}
            onDeskClose={closeDeskMenu}
            onDeskSelect={selectHome}
          />
          <!-- A rail has no foot for it, so the line stands over the main view. -->
          <DeskToast floating />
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
            onSelect={selectTab}
            system={everyDesk}
            spaceInHead={!incognito && !!tabs.activeSpace()}
            {areaOpen}
            {deskRequest}
            onDeskClose={closeDeskMenu}
            onDeskSelect={selectHome}
          >
            {#snippet extras()}<PinnedExtensions />{/snippet}
          </SidebarBody>
          <!-- Brief notices and downloads sit at the foot of the column, by the dock. -->
          <DeskToast />
          <SidebarNotice />
          {#if tabs.profile()?.id}<DownloadStatus
              profile={tabs.profile()!.id}
              onopen={() => toolHost.open("downloads")}
            />{/if}
          <UpdateNotice view="cards" />
          <PrivateReturn />
          {@render player(false)}
        {/if}
      </div>
    {/snippet}{#snippet dock(compact)}{#if compact && incognito}{@render player(true)}<PrivateBar
          compact
        />{:else if compact}{@render player(true)}{#if tabs.profile()?.id}<DownloadPulse
            profile={tabs.profile()?.id ?? ""}
          />{/if}<PrivateReturn compact /><UpdateNotice view="glyph" onabout={openAbout} /><Dock
          compact
        >
          {#snippet sites()}<EssentialsRail
              entries={railEssentials}
              onSelect={selectTab}
            />{/snippet}
        </Dock>{:else if incognito}
        <!-- A private window keeps nothing, so it has no kept sites;
             its foot names the scope and closes it. -->
        <PrivateBar />{:else}<Dock>
          {#snippet sites()}{@render keptApps()}{/snippet}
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
  <div class="stage-column" bind:this={stageColumn}>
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
                watchDesk={homeShown ? watchDeskResult : undefined}
                onleave={homeShown ? () => homeEnter?.() : undefined}
                onready={(next) => (homeField = next)}
                desk={ask
                  ? {
                      ask,
                      composer: fieldComposer,
                      picker: incognito || deskPreview || !agentsOn() ? undefined : agentPicker,
                    }
                  : null}
                {agentFocus}
                {dictation}
                task={fieldTask}
                below={homeShown && !incognito ? deskSuggestion : undefined}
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
                  away={launcherOver}
                  canvas={homeCanvas}
                  docked={homeSearching || workOnDesk}
                  known={deskKnown}
                  fresh={homeSearching && homeFresh && !workOnDesk}
                  {incognito}
                  {agentRefusal}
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
                  away={launcherOver}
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
              {:else if systemPage === "automations"}
                <LazyView
                  loader={loadAutomationsPage}
                  loadingLabel={m.surface_loading()}
                  failureLabel={m.surface_render_failed()}
                  retryLabel={m.surface_retry()}
                  >{#snippet children(View)}<View
                      profile={incognito ? null : (tabs.profile()?.id ?? null)}
                      area={tabs.activeSpaceId() ?? null}
                      desks={desks.all.map((one) => ({ id: one.id, label: deskLabel(one) }))}
                      desk={desks.current?.id ?? null}
                      onback={() => void browserPage.close()}
                      onwaiting={() => void openSystem("tasks")}
                    />{/snippet}</LazyView
                >
              {:else if browserPage.currentPage() === "tasks"}
                <LazyView
                  loader={loadTasksPage}
                  loadingLabel={m.surface_loading()}
                  failureLabel={m.surface_render_failed()}
                  retryLabel={m.surface_retry()}
                  >{#snippet children(View)}<View lead={waitingOnYou} />{/snippet}</LazyView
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
{#snippet deskSuggestion()}{#if SuggestChip}<SuggestChip />{/if}{/snippet}
{#if desksOverview && DesksOverview}<DesksOverview
    bounds={desksOverview}
    onclose={() => (desksOverview = null)}
  />{/if}
{#if desks.moving && MovePicker}<MovePicker />{/if}
{#if VoiceIsland && voiceUp}<VoiceIsland
    elsewhere={voiceElsewhere}
    pressed
    column={stageColumn}
    ondone={() => (voiceUp = false)}
  />{/if}
{#if welcome}{#await loadWhatsNew() then { default: WhatsNew }}<WhatsNew
      onshow={showDesk}
      onsimple={keepSimple}
    />{/await}{/if}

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

  .kept-apps {
    flex: none;
    padding-block-end: 10px;
  }

  .kept-apps[hidden] {
    display: none;
  }

  .sidebar-mode-body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }
</style>
