<script lang="ts">
  import { untrack, onMount, setContext, tick } from "svelte";
  import type { CanvasKeyboard } from "$shared/canvas/host";
  import type { CanvasSearchGroup, DeskFlow, DeskWork, Rect, Viewport } from "$shared/canvas";
  import { provideLeadLook } from "$shared/ui/presence/shapes";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import {
    deskObjective,
    WorkEnvironmentContext,
    type DeskComposer,
    type WorkEnvironmentSession,
  } from "$domain/work-environment";
  import { commandId, workSession, type WorkSession } from "$domain/work";
  import { noteSession } from "$domain/notes";
  import * as toolHost from "$session/tools.svelte";
  import { pointerTool, setPointerTool } from "../lib/pointer-tool.svelte";
  import { IS_MAC } from "$shared/platform";
  import { ulidTime } from "../lib/ulid-time";
  import { defaultTitle, firstRunName } from "../lib/work-name";
  import { needWords } from "../lib/run/need";
  import { deskRuns } from "../lib/run/fold";
  import { revealTask } from "$features/tasks";
  import type {
    TabView,
    WorkHumanPageIdV1,
    WorkHumanRegionV1,
    WorkEnvironmentReference,
    WorkFileEvidenceV1,
    WorkExecutionFact,
    WorkRuntimeProjection,
  } from "$shared/ipc/bindings";
  import { commands } from "$shared/ipc/bindings";
  import { ModelsSession } from "$domain/ai";
  import { layout } from "$domain/layout";
  import { workPane, type WorkPaneRect, type WorkPaneTarget } from "$domain/work-pane";
  import { WorkHumanSession, type WorkHumanFailure } from "$domain/work-human";
  import { loadNoteHost } from "$features/notes";
  import Button from "$shared/ui/Button";
  import LazyView from "$shared/ui/LazyView";
  import {
    ComputerTerminal01Icon,
    File01Icon,
    FolderAddIcon,
    GlobalIcon,
    Image01Icon,
    Pdf01Icon,
    PlusSignIcon,
    Cursor01Icon,
    HandGrabIcon,
    Mic01Icon,
    MinusSignIcon,
    AudioWave01Icon,
  } from "../lib/icons";
  import ProviderMark from "$shared/ui/ProviderMark";
  import IconButton from "$shared/ui/IconButton";
  import Island from "./bar/Island.svelte";
  import AgentsPanel from "./bar/AgentsPanel.svelte";
  import VoicePanel from "./bar/VoicePanel.svelte";
  import { addEntries, addKind, type AddKind, type BlockKind } from "./bar/add-kinds";
  import { centreSize, picksSheet } from "./objects/centre";
  import { partAsks } from "./asks/actions";
  import {
    ASK_WORDS,
    asksOf,
    exchangeOf,
    folderChoice,
    openAsks,
    registrableSite,
    siteName,
  } from "./asks/asks";
  import BarTool from "./bar/BarTool.svelte";
  import AttachPanel, { type AttachKind } from "./bar/AttachPanel.svelte";
  import ContextManifest from "./composer/ContextManifest.svelte";
  import OpenTabsChip from "./composer/OpenTabsChip.svelte";
  import { contextSelection, referencesCanvasBlock } from "../lib/context-selection";
  import WorkTabPicker from "./WorkTabPicker.svelte";
  import WorkMediaPicker from "./WorkMediaPicker.svelte";
  import { mediaUrl } from "$domain/resources";
  import { mediaOrigin } from "../lib/media-words";
  import BrowserPane from "./pane/BrowserPane.svelte";
  import { FocusHeader, FocusView, type FocusAction } from "$shared/ui/Focus";
  import { provideSiteMarks } from "$shared/ui/data/Artifact/site-marks";
  import { siteMark } from "./cards/HostGlyph.svelte";
  import { commandRecord } from "../lib/project-environment-stage";
  import {
    elementPictures,
    environmentStages,
    fetchedPictures,
    laneElement,
    measureKey,
    measurer,
    ownPlaces,
    requestTextSize,
  } from "../lib/project-environment-board";
  import type { BoardActions, DraftEdit, SiteContinuationAction } from "../lib/canvas-context";
  import { OwnedObjects, blankObject } from "$domain/resources";
  import { ownedView } from "../lib/board/objects";
  import { ownedObjectSize } from "../lib/card-size";
  import { deskView } from "../lib/project-desk-view";
  import type { DraftView, ObjectActions, ObjectView, OwnedData } from "../lib/board/types";
  import { objectIcon, objectLabel } from "../lib/object-kind";
  import { clipText, defaultSize, validViewport } from "../lib/canvas-model";
  import { homePath } from "../lib/work-files";
  import { youtubeId } from "../lib/link-media";
  import { resultPlan } from "../lib/plan-steps";
  import { stepPlan, WorkTasks, workTasksKey, type StepPlan } from "../lib/work-tasks.svelte";
  import { documentMarkdown, resultKey, WorkNotes } from "../lib/work-notes";
  import { isAgentExecution, isLive } from "../lib/agent-steps";
  import { draftSend } from "../lib/draft-send";
  import {
    environmentAgents,
    environmentBoards,
    environmentItems,
    environmentLinks,
    environmentInputs,
    environmentSources,
    environmentParts,
    environmentPictures,
    environmentView,
    fileEvidence,
    viewPlacements,
  } from "../lib/project-environment";
  import {
    canvasNoteEdit,
    canvasOpenTasks,
    canvasProbe,
    type NoteEdit,
  } from "../lib/canvas-context";
  import {
    environmentRequests,
    requestDress,
    runFolders,
    stageMade,
  } from "../lib/project-environment-thread";
  import { artifactView } from "../lib/project-work";
  import RequestLift from "./lift/RequestLift.svelte";
  import SourcesLift from "./lift/SourcesLift.svelte";
  import { failureLine, humanPage, regionOf, type HumanPage } from "../lib/work-human";
  import { openOver, type PaneRect } from "../lib/pane-geometry";
  import { organizeExecution, pendingOrganize, elementFor } from "../lib/organize";
  import { CanvasPlacing } from "../lib/workspace/placing.svelte";
  import { bounds, dropSpot, FLOW, freeSpot, insertionPoint, toCanvas } from "$shared/canvas";
  import { PictureQueue } from "../lib/workspace/pictures.svelte";
  import { environmentResults, type ResultReference } from "../lib/project-environment-results";
  import type { EvidenceReference } from "$shared/ui/data/Artifact";
  import type { CanvasView, CanvasItem, CanvasPosition } from "../lib/canvas-model";
  import * as m from "$shared/i18n/messages";
  import type { DeskAgentNativeAskV1 } from "$shared/ipc/bindings";
  import {
    sessions,
    type SessionAgent,
    type SessionInstalled,
    type SessionStartAsk,
  } from "$domain/sessions";
  import { desks } from "$domain/desks";
  import { connect, type Point } from "$shared/canvas";
  import { Lines } from "$shared/canvas/line";
  import AgentCard from "./agents/AgentCard.svelte";
  import {
    AGENT_CARD,
    agentCardId,
    agentName,
    agentOfCard,
    agentRound,
    cableLinks,
    landing,
  } from "../lib/desk-agents";
  let {
    session,
    startAgent = false,
    onstarttaken,
    openSession = null,
    onsessiontaken,
    tabs,
    spaceName,
    currentTabId = null,
    aiEnabled = true,
    agentEnabled = true,
    groups = [],
    searchOpen = false,
    keyboard,
    firstSearch = null,
    flow = null,
    fitRequest = 0,
    insetTop = 72,
    onenteragent,
    oncomposer,
    onfocusstop,
    ondeskwork,
    oncanvasready,
    onviewport,
    onwork,
    onread,
    review = null,
    onreviewclose,
    onopen,
    onnewtab,
  }: {
    session: WorkEnvironmentSession;
    startAgent?: boolean | SessionStartAsk;
    onstarttaken?: () => void;
    /** A session whose working view opens over the desk, as a reveal from control asks. */
    openSession?: string | null;
    onsessiontaken?: () => void;
    tabs: readonly TabView[];
    spaceName: string;
    /** The Space's current tab, so the picker reads like its tab strip. */
    currentTabId?: string | null;
    aiEnabled?: boolean;
    agentEnabled?: boolean;
    groups?: readonly CanvasSearchGroup[];
    /** A search is drawn open: the desk lays it clear of the runs, so the runs leave it out. */
    searchOpen?: boolean;
    keyboard?: CanvasKeyboard;
    firstSearch?: string | null;
    /** Which run of the desk stands open and where: only an open agent request is drawn. */
    flow?: DeskFlow | null;
    /** Counted each time the whole desk should be framed. */
    fitRequest?: number;
    insetTop?: number;
    onenteragent?: () => void;
    oncomposer?: (composer: DeskComposer | null) => void;
    onfocusstop?: (focus: (id: string) => void) => void;
    /** Where this desk's agent work stands, so its searches stand clear of it. */
    ondeskwork?: (work: DeskWork | null) => void;
    oncanvasready?: (enter: () => void) => void;
    onviewport?: (view: Viewport, local: boolean) => void;
    onwork?: (rect: Rect | null) => void;
    /** The desk has been read: what is on it, or that nothing is, is now known. */
    onread?: () => void;
    review?: { desk: string; target: DeskAgentNativeAskV1 } | null;
    onreviewclose?: () => void;
    /** Explicit Browse handoff for one Space tab; the pane is the default way to look at a page. */
    onopen?: (id: string) => void;
    onnewtab: () => void;
  } = $props();
  const context = untrack(() => new WorkEnvironmentContext(session.profile));
  const draftSession = untrack(() => workSession(session.profile));
  onMount(() => {
    void context.start();
    return () => context.dispose();
  });
  // The pages the runs on this canvas are holding open for a person.
  const human = untrack(() => new WorkHumanSession(session.profile));
  /** The person's own tables, checklists and calendars on this canvas. */
  const owned = untrack(() => new OwnedObjects(session.profile));
  onMount(() => {
    void owned.start().catch(() => {
      blockSaveFailed = true;
    });
    return () => owned.stop();
  });
  onMount(() => {
    void human.start();
    return () => human.dispose();
  });
  $effect(() => {
    human.update([...context.objectives.keys()]);
  });
  const notesHost = $derived(`environment:${session.space}`);
  const notes = untrack(() => noteSession(session.profile, notesHost));
  onMount(() => {
    void notes?.start();
    return () => notes?.stop();
  });
  let objectiveSession = $state.raw<WorkSession | null>(null);
  let inspected = $state<string | null>(null);
  let lifted = $state.raw<{
    id: string;
    origin: DOMRect | null;
    /** A change the run proposed: the lift opens on the step, not on a card. */
    proposal?: string;
    /** Picks opened side by side as a sheet. */
    compare?: boolean;
  } | null>(null);
  let canvasRef = $state<{
    focusStop: (id: string) => void;
    revealSearch: (id: string) => boolean;
    fit: () => void;
    zoom: (direction: -1 | 0 | 1) => void;
    screenRect: (id: string) => DOMRect | null;
    flowPosition: (clientX: number, clientY: number) => CanvasPosition | null;
    selectionBounds: (only?: readonly string[]) => {
      x: number;
      y: number;
      width: number;
      height: number;
      ids: string[];
    } | null;
    placeArea: (
      area: string,
      rect: { x: number; y: number; width: number; height: number },
    ) => void;
    center: (id: string) => void;
    focusCard: (id: string) => void;
    centreRequest: (id: string) => void;
    settle: (id: string, span?: number, request?: string) => void;
    followAgent: () => boolean;
    bring: (target: string, since?: number) => Promise<boolean>;
    moves: () => number;
  }>();
  let selectedIds = $state.raw<string[]>([]);
  /** Selected objects the person took out of the request; a new selection brings them back. */
  let dropped = $state.raw<{ from: readonly string[]; ids: readonly string[] }>({
    from: [],
    ids: [],
  });
  const contextIds = $derived(
    dropped.from === selectedIds
      ? selectedIds.filter((id) => !dropped.ids.includes(id))
      : selectedIds,
  );
  let canvasSelection = $state.raw<string[]>([]);
  /** The person's consent to list their open tabs, for the next request only. */
  let openTabs = $state(false);
  const contextSel = $derived(
    contextSelection(
      session.snapshot,
      contextIds,
      tabs,
      {
        notes: context.notes,
        objectives: context.objectives,
        media: context.mediaRevisions,
        objects: owned.revisions(),
        urls: context.urlRevisions,
      },
      openTabs,
      referencesCanvasBlock(session.composer),
    ),
  );
  let cardHost = $state<HTMLElement>();
  let cardBounds = $state.raw<DOMRect | null>(null);
  $effect(() => {
    const element = cardHost;
    if (!element) return;
    const measure = () => (cardBounds = element.getBoundingClientRect());
    measure();
    // Size alone misses a move: the column beside the canvas can change width
    // while the canvas keeps its own, and a pane placed on stale bounds lands
    // off the window.
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    window.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  });
  function openLift(id: string) {
    const item = items.find((item) => item.id === id);
    if (!item) return;
    // A desk's notes are written where they stand, never over the desk.
    if (item.type === "note" && session.desk && item.note && !item.unavailable) {
      editingNote = id;
      return;
    }
    // A block opens where it stands; its board makes room.
    if (item.type === "block" || item.type === "object") {
      // A reviewed plan's result keeps its review: it opens in the lift, on its run.
      if (results.references.has(id) && !agentBlock(id)) void openResult(id);
      else if (item.type === "object") lift(id);
      else toggleBlock(id);
      return;
    }
    if (item.type === "head" || item.type === "trail") return;
    if (item.type === "objective" || item.type === "request") {
      lift(id);
      return;
    }
    if (results.references.has(id)) {
      void openResult(id);
      return;
    }
    if (item.type === "page" && item.page) {
      // A page the run is waiting on opens as a takeover, not as a copy in the
      // person's own profile: a sign-in there never reaches the agent.
      if (item.page.human?.phase === "waiting_for_human") openTakeover(id);
      else openPane({ kind: "url", url: item.page.url }, id, item.page.account);
      return;
    }
    const reference = session.snapshot?.elements.find((element) => element.id === id)?.reference;
    if (reference?.kind === "link") {
      if (youtubeId(reference.url)) playHere(id);
      else openPane({ kind: "url", url: reference.url }, id);
      return;
    }
    if (reference?.kind === "browser") {
      if (tabs.some((tab) => tab.id === reference.tab))
        openPane({ kind: "tab", id: reference.tab }, id);
      return;
    }
    lift(id);
  }
  /** A page in a branch: the person's turn opens the run's own view; any other opens as a page. */
  function openBranchPage(page: string) {
    const entry = pageEntries.get(page);
    if (!entry) return;
    if (
      entry.page.human &&
      entry.page.human.phase !== "reading" &&
      entry.page.human.phase !== "released"
    ) {
      openTakeover(page);
      return;
    }
    openPane({ kind: "url", url: entry.page.url }, null, entry.page.account);
  }
  /**
   * The page an ask is about, opened in the centre: a page held for the
   * person opens its takeover; any other opens as itself.
   */
  function openStep(step: string) {
    for (const [id, entry] of pageEntries)
      if (id.endsWith(`:${step}`)) {
        if (
          entry.page.human &&
          entry.page.human.phase !== "reading" &&
          entry.page.human.phase !== "released"
        )
          openTakeover(id);
        else openPane({ kind: "url", url: entry.page.url }, entry.part, entry.page.account);
        return;
      }
  }
  /** A lifted tab card's one action: the tab opens in the pane, over its card. */
  function openLiftedTab() {
    const element = liftedElement;
    const reference = element?.reference;
    lifted = null;
    if (reference?.kind === "browser" && tabs.some((tab) => tab.id === reference.tab))
      openPane({ kind: "tab", id: reference.tab }, element!.id);
  }
  /** A video plays in the pane, opened over its card and at least the pane's minimum. */
  function playHere(id: string) {
    const reference = snapshot?.elements.find((element) => element.id === id)?.reference;
    if (reference?.kind !== "link" && reference?.kind !== "browser") return;
    const card = canvasRef?.screenRect(id);
    if (card && !pane) openOver(card);
    openPane(
      reference.kind === "link"
        ? { kind: "url", url: reference.url }
        : { kind: "tab", id: reference.tab },
      id,
    );
  }
  function lift(id: string) {
    panel = null;
    inspected = null;
    liftRecord = null;
    lifted = { id, origin: canvasRef?.screenRect(id) ?? null };
    if (snapshot?.elements.find((element) => element.id === id)?.reference.kind === "subject")
      void pictureQueue.gallery(id, picturesOf(id));
  }
  // The floating browser pane: Rust owns the native hole, this owns the frame.
  let pane = $state.raw<{
    target: WorkPaneTarget;
    origin: DOMRect | null;
    phase: "opening" | "shown" | "failed";
    restore: HTMLElement | null;
    /** The page was read with the person's session on this host. */
    account?: string;
  } | null>(null);
  let paneRequest: Promise<void> | null = null;
  let paneRect: WorkPaneRect | null = null;
  let paneSent: WorkPaneTarget | null = null;
  let paneDeadline: ReturnType<typeof setTimeout> | undefined;
  let paneSeen = false;
  const paneLayout = $derived(layout.workPane());
  const paneTab = $derived.by(() => {
    const current = pane;
    const id = paneLayout?.tab ?? (current?.target.kind === "tab" ? current.target.id : null);
    return id ? tabs.find((tab) => tab.id === id) : undefined;
  });
  const paneAdded = $derived(
    !!paneTab &&
      !!session.snapshot?.elements.some(
        (element) => element.reference.kind === "browser" && element.reference.tab === paneTab.id,
      ),
  );
  onMount(() => void layout.init());
  $effect(() => {
    const applied = paneLayout;
    const current = pane;
    if (applied) {
      paneSeen = true;
      clearTimeout(paneDeadline);
      if (current && current.phase === "opening") pane = { ...current, phase: "shown" };
      return;
    }
    if (paneSeen && current?.phase === "shown") {
      // Rust cleared the pane (return, tab close, scope change): drop the frame with it.
      paneSeen = false;
      paneSent = null;
      pane = null;
      current.restore?.focus({ preventScroll: true });
    }
  });
  function openPane(target: WorkPaneTarget, originId: string | null, account?: string) {
    if (cardHost) cardBounds = cardHost.getBoundingClientRect();
    panel = null;
    lifted = null;
    endTakeover(true);
    const restore =
      pane?.restore ??
      (document.activeElement instanceof HTMLElement ? document.activeElement : null);
    const origin = originId ? (canvasRef?.screenRect(originId) ?? null) : null;
    const rect = paneRect;
    pane = {
      target,
      origin: pane ? pane.origin : origin,
      phase: "opening",
      restore,
      ...(account ? { account } : {}),
    };
    if (rect && paneLayout) void requestPane(target, rect);
  }
  async function requestPane(target: WorkPaneTarget, rect: WorkPaneRect) {
    if (paneRequest || paneSent === target) return;
    paneSent = target;
    const request = (async () => {
      const okay = await workPane.show(session.snapshot?.id ?? "", target, rect).then(
        (result) =>
          result.outcome === "applied" ||
          result.outcome === "deferred" ||
          result.outcome === "no_op",
        () => false,
      );
      const current = pane;
      if (!current || current.target !== target) return;
      if (!okay) failPane(current);
      else {
        // Admission is not presentation: the layout projection confirms the hole.
        clearTimeout(paneDeadline);
        paneDeadline = setTimeout(() => {
          if (pane?.target === target && pane.phase === "opening") failPane(pane);
        }, 8000);
      }
    })();
    paneRequest = request;
    try {
      await request;
    } finally {
      if (paneRequest === request) paneRequest = null;
    }
  }
  function failPane(current: NonNullable<typeof pane>) {
    pane = { ...current, phase: "failed" };
    setTimeout(() => {
      if (pane?.phase === "failed") closePane();
    }, 1600);
  }
  function paneMeasured(rect: WorkPaneRect) {
    paneRect = rect;
    const current = pane;
    if (!current) return;
    if (current.phase === "opening") void requestPane(current.target, rect);
    else if (paneLayout) workPane.setRect(rect, paneLayout.generation);
  }
  function closePane() {
    const current = pane;
    pane = null;
    paneSeen = false;
    paneSent = null;
    clearTimeout(paneDeadline);
    if (paneLayout) void workPane.hide(paneLayout.generation);
    current?.restore?.focus({ preventScroll: true });
  }
  function openCitation(url: string) {
    openPane({ kind: "url", url }, null);
  }
  /** Sites the person allowed from a part's row: the next run's entry question for each is answered once. */
  const preallowed = new SvelteSet<string>();
  /** A part's need met from its row: a page to sign in on, a site or folder allowed, the part run again. */
  function meetNeed(id: string, how: string) {
    const part = parts.find((item) => item.id === id)?.part;
    const need = part?.need;
    const current = objectiveSession;
    if (!part || !need || !current || current.projection?.work.id !== part.objective) return;
    // After a check nobody solved in time, the next try names the site the person will solve it on.
    const checked =
      need.kind === "check" ||
      need.kind === "sign_in" ||
      (need.kind === "retry" && need.reason === "blocked_by_check" && !!need.target);
    const again = (
      text = checked
        ? m.work_need_again_site_request({ part: part.title, site: need.target })
        : m.work_need_again_request({ part: part.title }),
    ) => {
      // A closed wall requires a fresh execution; steering the blocked one
      // cannot recreate the retained page or grant a retry.
      if (
        activeExecution &&
        (need.kind === "sign_in" || need.kind === "check" || need.kind === "choose_folder")
      )
        void current.enqueue(text);
      else if (activeExecution)
        void current.steer(text).then((taken) => taken || current.enqueue(text));
      else void current.continueWith(text);
    };
    if (how === "again") return again();
    switch (need.kind) {
      case "sign_in":
      case "check": {
        const site = need.address ? registrableSite(host(need.address)) : null;
        const waiting = part.pages?.find(
          (page) =>
            (!site || registrableSite(host(page.url)) === site) &&
            page.human &&
            page.human.phase !== "reading" &&
            page.human.phase !== "released" &&
            page.human.reason === (need.kind === "sign_in" ? "sign_in" : "challenge"),
        );
        if (waiting) openTakeover(waiting.id);
        else again();
        return;
      }
      case "allow_site":
        if (need.address) preallowed.add(registrableSite(new URL(need.address).hostname));
        return again();
      case "choose_folder": {
        const projection = current.projection;
        const waiting = projection?.executions.flatMap((execution) =>
          (execution.steps ?? [])
            .filter(
              (step) =>
                step.status === "running" &&
                step.kind.kind === "ask" &&
                step.kind.purpose === "folder" &&
                !!step.local &&
                !step.local.folder,
            )
            .map((step) => ({ execution: execution.id, step: step.id })),
        )[0];
        void commands
          .workChooseFolder(session.profile, null)
          .then(async (picked) => {
            if (objectiveSession !== current || current.projection?.work.id !== part.objective)
              return;
            if (picked.status !== "ok" || picked.data?.kind === "refused") return;
            const choice =
              picked.status === "ok" && picked.data?.kind === "admitted" ? picked.data.path : null;
            if (waiting) {
              await current.answerStep(waiting.execution, waiting.step, choice ?? ASK_WORDS.notNow);
              return;
            }
            if (!choice || !(await placing.addFolder(choice))) return;
            if (objectiveSession !== current || current.projection?.work.id !== part.objective)
              return;
            current.folders = [...new Set([...current.folders, choice])];
            again();
          })
          .catch(() => undefined);
        return;
      }
      case "allow_folder":
        if (need.address) void placing.addFolder(need.address).then((added) => added && again());
        return;
      case "use_connection":
        return again(m.work_need_use_request({ service: need.target, part: part.title }));
      case "connect":
        void commands.runCommand(`settings.connections.${encodeURIComponent(need.target)}`);
        return;
      case "retry":
        return again();
    }
  }
  /** Folder questions seen open here: once allowed, the folder stands on the canvas. */
  const folderAsks: Record<string, true> = {};
  $effect(() => {
    const execution = objectiveSession?.projection?.executions.at(-1);
    for (const step of execution?.steps ?? []) {
      const kind = step.kind;
      if (kind.kind !== "ask" || kind.purpose !== "folder" || !step.local) continue;
      if (!kind.answer) {
        if (step.status === "running") folderAsks[step.id] = true;
        continue;
      }
      if (!folderAsks[step.id]) continue;
      delete folderAsks[step.id];
      if (step.status !== "succeeded") continue;
      const folder =
        folderChoice(kind.answer) ??
        (kind.answer === kind.options[0] && kind.options[0] !== ASK_WORDS.chooseFolder
          ? step.local.folder
          : null);
      if (!folder) continue;
      const placed = snapshot?.elements.some(
        (element) => element.reference.kind === "folder" && element.reference.path === folder,
      );
      if (!placed) untrack(() => void placing.addFolder(folder));
    }
  });
  $effect(() => {
    const current = objectiveSession;
    const execution = current?.projection?.executions.at(-1);
    if (!current || !execution || !preallowed.size) return;
    for (const ask of openAsks(asksOf(execution))) {
      if (ask.kind !== "entry" || !ask.host) continue;
      const site = registrableSite(ask.host);
      if (!preallowed.has(site)) continue;
      untrack(() => {
        preallowed.delete(site);
        void current.answerStep(execution.id, ask.step, ASK_WORDS.allow);
      });
    }
  });
  // The takeover: Rust presents the agent's own view inside the well this pane
  // reserves. There is no resize command, so a moved well is released and
  // presented again.
  let takeover = $state.raw<{
    work: string;
    card: string;
    page: WorkHumanPageIdV1;
    host: string;
    url: string;
    restore: HTMLElement | null;
  } | null>(null);
  let takeoverError = $state<string | null>(null);
  let takeoverSent: WorkHumanRegionV1 | null = null;
  let takeoverSeen = false;
  let takeoverQueue: Promise<unknown> = Promise.resolve();
  const takeoverPage = $derived.by(() => {
    const current = takeover;
    if (!current) return null;
    const found = (human.pages.get(current.work) ?? []).find(
      (candidate) =>
        candidate.id.attempt === current.page.attempt &&
        candidate.id.step === current.page.step &&
        candidate.id.generation === current.page.generation,
    );
    return found ? humanPage(found) : null;
  });
  const takeoverView = $derived.by(() => {
    const current = takeover;
    const page = takeoverPage;
    const bounds = cardBounds;
    return current && page && bounds ? { current, page, bounds } : null;
  });
  /** One command at a time: a release and its re-presentation never interleave. */
  function applyTakeover(job: () => Promise<WorkHumanFailure | null>, report: boolean) {
    const next = takeoverQueue.then(async () => {
      const failure = await job();
      if (report) takeoverError = failure ? failureLine(failure) : null;
    });
    takeoverQueue = next.catch(() => undefined);
  }
  /** The work a held page belongs to, by its id. */
  function heldWork(state: HumanPage) {
    return [...human.pages].find(([, pages]) =>
      pages.some(
        (candidate) =>
          candidate.id.attempt === state.attempt &&
          candidate.id.step === state.step &&
          candidate.id.generation === state.generation,
      ),
    )?.[0];
  }
  /** A page the run is waiting on keeps waiting a while longer, at the person's word. */
  function extendWait(page: string) {
    const state =
      pageEntries.get(page)?.page.human ??
      items.find((candidate) => candidate.id === page)?.page?.human;
    if (!state || state.phase !== "waiting_for_human" || !state.canExtend) return;
    const work = heldWork(state);
    if (work)
      void human.extend(work, {
        attempt: state.attempt,
        step: state.step,
        generation: state.generation,
      });
  }
  function openTakeover(page: string) {
    const entry = pageEntries.get(page);
    const item = entry ? undefined : items.find((candidate) => candidate.id === page);
    const state = entry?.page.human ?? item?.page?.human;
    // The well stands over the part the page is in.
    const card = entry?.part ?? page;
    const url = entry?.page.url ?? item?.page?.url ?? "";
    if (
      state &&
      takeover?.page.attempt === state.attempt &&
      takeover.page.step === state.step &&
      takeover.page.generation === state.generation
    )
      return;
    if (!state || state.phase !== "waiting_for_human") return;
    const work = heldWork(state);
    if (!work) return;
    panel = null;
    lifted = null;
    inspected = null;
    closePane();
    const restore =
      takeover?.restore ??
      (document.activeElement instanceof HTMLElement ? document.activeElement : null);
    takeoverSeen = false;
    takeoverSent = null;
    takeoverError = null;
    takeover = {
      work,
      card,
      page: { attempt: state.attempt, step: state.step, generation: state.generation },
      host: host(url),
      url,
      restore,
    };
    canvasRef?.center(card);
  }
  function endTakeover(release: boolean) {
    const current = takeover;
    takeover = null;
    takeoverError = null;
    takeoverSeen = false;
    takeoverSent = null;
    if (current && release) applyTakeover(() => human.release(current.work, current.page), false);
    current?.restore?.focus({ preventScroll: true });
  }
  // Once the page is the agent's again the pane has nothing left to hold.
  $effect(() => {
    if (!takeover) return;
    const page = takeoverPage;
    if (page && page.phase !== "reading" && page.phase !== "released") {
      takeoverSeen = true;
      return;
    }
    // A settled phase means the agent already has it; a page that vanished
    // from the projection is unknown, so its view is released to be sure.
    if (page) untrack(() => endTakeover(false));
    else if (takeoverSeen) untrack(() => endTakeover(true));
  });
  function takeoverRegion(box: PaneRect | null) {
    const current = takeover;
    if (!current) return;
    const next = box
      ? regionOf(box, { width: window.innerWidth, height: window.innerHeight })
      : null;
    // A well Rust would refuse says so rather than waiting on a view forever.
    if (box && !next) takeoverError = failureLine("invalid");
    // The page is presented once. Releasing it ends the hand-over, so a well
    // that moves later is left alone: Rust keeps the page fitted to the window.
    if (!next || takeoverSent) return;
    takeoverSent = next;
    applyTakeover(async () => {
      const failure = await human.present(current.work, current.page, next);
      if (failure && takeover === current) takeoverSent = null;
      return failure;
    }, true);
  }
  /** The person hands the page back; the run goes on without their session. */
  function continueTakeover() {
    const current = takeover;
    if (!current) return;
    takeoverSent = null;
    applyTakeover(() => human.continue(current.work, current.page, "anonymous"), true);
  }
  /** A window that goes away hands the page back; the command is already sent. */
  function abandonTakeover() {
    const current = takeover;
    if (current) void human.release(current.work, current.page);
  }
  onMount(() => abandonTakeover);
  function liftSize(item: CanvasItem | undefined) {
    if (!item) return { width: 720, height: 520 };
    if (liftedObject && item.object) return centreSize(liftedObject);
    // A product compare wants every column at once, not a scrollbar.
    if (item.artifact?.content.kind === "matrix")
      return {
        width: Math.min(1180, 320 + item.artifact.content.subjects.length * 200),
        height: 640,
      };
    if (item.artifact?.content.kind === "table" || item.artifact?.content.kind === "comparison")
      return { width: 960, height: 640 };
    switch (item.type) {
      case "note":
        return { width: 760, height: 620 };
      case "tab":
        return { width: 520, height: 260 };
      case "objective":
      case "request":
        return { width: 640, height: 600 };
      case "sources":
      case "part":
        return { width: 560, height: 560 };
      case "subject":
        // The picture and its facts at 640, the sources at 320.
        return { width: 1040, height: 720 };
      default: {
        const base = defaultSize(item);
        return { width: Math.max(720, base.width + 200), height: Math.max(520, base.height + 160) };
      }
    }
  }
  /** The bar's one open panel: a tool's, or the field's own attach. */
  let panel = $state<
    "tabs" | "media" | "attach" | "add" | "add-attach" | "agents" | "voice" | null
  >(null);
  setContext(canvasOpenTasks, () => toolHost.open("tasks"));
  /** The note being written on its card; it settles clear of everything once it closes. */
  let editingNote = $state<string | null>(null);
  setContext(canvasNoteEdit, {
    get editing() {
      return editingNote;
    },
    get profile() {
      return session.profile;
    },
    get host() {
      return `${notesHost}:card`;
    },
    close: () => {
      const closing = editingNote;
      editingNote = null;
      if (closing) settleNote(closing);
    },
  } satisfies NoteEdit);
  let attachKind = $state<AttachKind>("tabs");
  let objectivePending = $state(false);
  let sending = $state(false);
  let dictating = $state(false);
  let voice = $state<{ toggle(): void }>();
  const loadVoice = () => import("./bar/VoiceView.svelte");
  const focusAgent = () => onenteragent?.();
  const inScope = () => !session.desk || session.observing;
  /** The person's models, read while the agent may take a request here. */
  let leadModels = $state.raw<ModelsSession | null>(null);
  $effect(() => {
    if (!aiEnabled || !agentEnabled) return;
    const owner = new ModelsSession(session.profile);
    leadModels = owner;
    void owner.start();
    return () => {
      owner.dispose();
      leadModels = null;
    };
  });
  /** Native said no model can lead a run: the agent takes nothing until one is set up. */
  const modelMissing = $derived(!!leadModels?.models && !leadModels.models.effective.lead);
  const modelNeed = {
    text: m.desk_agent_needs_model(),
    action: m.work_fault_fix_set_up(),
    act: () => void commands.runCommand("settings.ai"),
  };
  const composer: DeskComposer = {
    get text() {
      return session.composer;
    },
    get busy() {
      return busy || sending;
    },
    get disabled() {
      return !snapshot || !aiEnabled || !agentEnabled;
    },
    get placeholder() {
      return composerObjective &&
        objectiveSession?.projection?.work.id === composerObjective &&
        activeExecution
        ? m.work_composer_steer()
        : composerObjective
          ? m.work_composer_continue()
          : m.work_composer_start();
    },
    get continuing() {
      return !!composerObjective;
    },
    get lead() {
      return agentLead;
    },
    get trail() {
      return agentTrail;
    },
    get model() {
      return agentModel;
    },
    get voice() {
      return agentVoice;
    },
    get needs() {
      return modelMissing ? modelNeed : null;
    },
    change: (text) => {
      if (inScope()) session.composer = text;
    },
    submit: send,
    dictate() {
      if (composer.disabled) return;
      if (dictating) voice?.toggle();
      else dictating = true;
    },
  };
  $effect(() => {
    const report = oncomposer;
    report?.(composer);
    return () => report?.(null);
  });
  function placingCentre() {
    const rect = cardHost?.getBoundingClientRect();
    if (!rect) return null;
    const x = rect.left + rect.width / 2;
    const y = rect.top + (rect.height + insetTop - dockHeight) / 2;
    const flow = canvasRef?.flowPosition(x, y);
    if (flow || !session.desk) return flow ?? null;
    const current = snapshot;
    const draft = session.viewDraft;
    const view = draft && draft.id === current?.id ? draft.view : current?.view;
    const viewport = view && validViewport({ x: view.x, y: view.y, zoom: view.zoom_milli / 1000 });
    return toCanvas({ x, y }, { x: rect.left, y: rect.top }, viewport ?? { x: 0, y: 0, zoom: 1 });
  }
  const placing = new CanvasPlacing({
    session: () => session,
    busy: () => busy,
    spot: (at, size, id) => {
      if (!at) return id ? clearSpot(id, size) : addSpot(size);
      // Something new dropped on anything already there slides to the nearest free room.
      const corner = dropSpot({ x: at.x - size.width / 2, y: at.y - size.height / 2, ...size }, [
        ...taken(id, false),
        ...stages.flatMap((stage) => Object.values(stage.lane.rects)),
      ]);
      return corner ? { x: corner.x + size.width / 2, y: corner.y + size.height / 2 } : at;
    },
    at: (x, y) => canvasRef?.flowPosition(x, y) ?? null,
    file: (path) => {
      const draft = session.composer.trimEnd();
      if (draft.split(/\s+/u).includes(path)) return;
      session.composer = draft ? `${draft} ${path}` : path;
    },
  });
  onMount(() => placing.listen());
  function host(url: string): string {
    try {
      return new URL(url).host.replace(/^www\./u, "");
    } catch {
      return "";
    }
  }
  const snapshot = $derived(session.snapshot);
  // The zoom steps stand while the pointer is at the level, and go when it leaves or rests.
  const ZOOM_PAD_IDLE = 2500;
  let zoomPad = $state(false);
  let zoomPadTimer: ReturnType<typeof setTimeout> | undefined;
  function letZoomPadGo(after: number) {
    clearTimeout(zoomPadTimer);
    if (after === 0) zoomPad = false;
    else zoomPadTimer = setTimeout(() => (zoomPad = false), after);
  }
  function holdZoomPad() {
    zoomPad = true;
    letZoomPadGo(ZOOM_PAD_IDLE);
  }
  $effect(() => () => clearTimeout(zoomPadTimer));
  $effect(() => {
    if (snapshot) onread?.();
  });
  provideLeadLook(() => session.snapshot?.id);

  /** The coding agents that live on this desk, each a card where native keeps its place. */
  const placements = $derived(session.desk ? desks.placements(session.desk) : null);
  const deskTiles = $derived(
    session.desk && aiEnabled
      ? sessions.tiles(session.profile, session.desk).filter((tile) => tile.desk === session.desk)
      : [],
  );
  const tileOf = $derived(new Map(deskTiles.map((tile) => [tile.id, tile])));
  const deskLinks = $derived(
    session.desk ? (sessions.source?.links?.(session.profile, session.desk) ?? []) : [],
  );
  /** Where a newcomer stands while native takes the place it was given. */
  const landed = new SvelteMap<string, Point>();
  const agentGroups = $derived<CanvasSearchGroup[]>(
    deskTiles.flatMap((tile) => {
      const at = placements?.position({ session: tile.id }) ?? landed.get(tile.id);
      if (!at) return [];
      const id = agentCardId(tile.id);
      const box = { x: at.x, y: at.y, ...AGENT_CARD };
      return [
        {
          id,
          label: tile.title,
          box,
          head: box,
          stops: [id],
          draggable: !connecting,
          ends: true,
          draw: agentCard,
          place: async (x, y) =>
            !!placements?.place([
              { thing: { session: tile.id }, x: Math.round(x), y: Math.round(y) },
            ]),
          tidy: async () => false,
        },
      ];
    }),
  );
  const deskGroups = $derived([...groups, ...agentGroups]);
  const shownAgents = $derived(
    new Set(agentGroups.flatMap((group) => agentOfCard(group.id) ?? [])),
  );
  const nameOf = (id: string) => {
    const tile = tileOf.get(id);
    return tile ? tile.title || agentName(tile.agent) : "";
  };
  // A newcomer lands in free room in view, once native has said where the others stand.
  $effect(() => {
    const list = deskTiles;
    const model = placements;
    if (!model?.ready || !snapshot) return;
    untrack(() => {
      const fresh = list.filter(
        (tile) => !model.position({ session: tile.id }) && !landed.has(tile.id),
      );
      const near = fresh.length ? (flow ? addSpot(AGENT_CARD) : placingCentre()) : null;
      if (!near) return;
      const room = [...taken(null), ...Object.values(searchRects)];
      const changes = fresh.map((tile) => {
        const spot = landing(near, room);
        landed.set(tile.id, spot);
        room.push({ ...spot, ...AGENT_CARD });
        return { thing: { session: tile.id }, ...spot };
      });
      model.place(changes);
    });
  });
  /** Free room in view for an agent started here; native places the card there or nearest it. */
  function agentSpot() {
    const near = flow ? addSpot(AGENT_CARD) : placingCentre();
    return near ? landing(near, [...taken(null), ...Object.values(searchRects)]) : null;
  }
  // One the person just started here is framed once, as it lands.
  let arriving = $state<string | null>(null);
  $effect(() => {
    const id = arriving;
    const canvas = canvasRef;
    if (!id || !canvas || !agentGroups.some((group) => group.id === agentCardId(id))) return;
    arriving = null;
    untrack(() => canvas.revealSearch(agentCardId(id)));
  });
  /** How long each agent has been at it reads to the minute, and only while one works. */
  let now = $state(Date.now());
  $effect(() => {
    if (!deskTiles.some((tile) => tile.state === "working" || tile.state === "starting")) return;
    now = Date.now();
    const timer = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(timer);
  });
  function openAgent(id: string) {
    if (pane) closePane();
    if (takeover) endTakeover(true);
    lifted = null;
    panel = null;
    connecting = false;
    sessions.source?.seen(id);
    agentSheet = { session: id };
  }
  function spawn(agent: SessionAgent | null, mode: "new" | "continue") {
    if (!sessions.source || !aiEnabled) return;
    panel = null;
    startAsk = agent ? { agent } : {};
    startMode = mode;
    agentSheet = "start";
  }
  /** The coding agents on this computer, read once the desk can start one; the island shows them by their marks. */
  let installed = $state.raw<readonly SessionInstalled[] | null>(null);
  $effect(() => {
    if (installed || !aiEnabled || !session.desk) return;
    const source = sessions.source;
    if (!source?.installed) return;
    let live = true;
    void source.installed(session.profile, session.space).then(
      (list) => {
        if (live) installed = list;
      },
      () => {
        if (live) installed = [];
      },
    );
    return () => {
      live = false;
    };
  });
  /** The coding agents the island offers, each by its own mark, with how to add one that is missing. */
  const CODERS = [
    { agent: "codex", name: "Codex", install: "npm install -g @openai/codex" },
    {
      agent: "claude_code",
      name: "Claude Code",
      install: "npm install -g @anthropic-ai/claude-code",
    },
  ] as const;

  /** Connect: a line drawn from one agent to another hands the first one's work to the second. */
  let connecting = $state(false);
  /** The agent the keyboard picked to draw from, in Connect. */
  let picked = $state<string | null>(null);
  let drawing = $state.raw<{
    from: string;
    start: Point;
    end: Point;
    over: string | null;
  } | null>(null);
  let selectedCable = $state<string | null>(null);
  let linkNote = $state.raw<{ text: string; x: number; y: number } | null>(null);
  let linkNoteTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(linkNoteTimer));
  function toggleConnect(on = !connecting) {
    connecting = on && !!session.desk && !!sessions.source?.link;
    picked = null;
    if (connecting) panel = null;
  }
  const cables = $derived(
    cableLinks(deskLinks, shownAgents, (link) => ({
      link,
      from: nameOf(link.from),
      to: nameOf(link.to),
      selected: selectedCable === link.id,
      onselect: () => (selectedCable = link.id),
      onback: (back) => void setBack(link.id, back),
      onremove: () => void unlink(link.id),
    })),
  );
  /** Why a line could not change, said beside the line itself. */
  function noteLine(id: string, text: string) {
    const box = cardHost
      ?.querySelector(`[data-cable="${CSS.escape(id)}"]`)
      ?.getBoundingClientRect();
    noteAt(
      text,
      (box && local(box.left + box.width / 2, box.top + box.height / 2)) ?? { x: 24, y: 24 },
    );
  }
  function noteAt(text: string, at: Point) {
    linkNote = { text, ...at };
    clearTimeout(linkNoteTimer);
    linkNoteTimer = setTimeout(() => (linkNote = null), 4000);
  }
  async function link(from: string, to: string, at: Point) {
    const desk = session.desk;
    const source = sessions.source;
    if (!desk || !source?.link || from === to) return;
    if (
      deskLinks.some(
        (one) => (one.from === from && one.to === to) || (one.from === to && one.to === from),
      )
    )
      return noteAt(m.desk_link_joined(), at);
    const refused = await source.link(desk, from, to);
    if (refused) noteAt(refused, at);
  }
  async function setBack(id: string, back: boolean) {
    const refused = (await sessions.source?.linkBack?.(id, back)) ?? null;
    if (refused) noteLine(id, refused);
  }
  async function unlink(id: string) {
    if (selectedCable === id) selectedCable = null;
    const refused = (await sessions.source?.unlink?.(id)) ?? null;
    if (refused) noteLine(id, refused);
  }
  /** Off this desk, where native says so; the agent keeps working. */
  async function leaveDesk(id: string) {
    if (await sessions.source?.leave?.(id)) return;
    const box = cardHost
      ?.querySelector(`[data-agent-card="${CSS.escape(id)}"]`)
      ?.getBoundingClientRect();
    noteAt(m.desk_agent_leave_failed(), (box && local(box.left, box.top)) ?? { x: 24, y: 24 });
  }
  /** Where a pointer is, in the desk's own box. */
  function local(x: number, y: number): Point | null {
    const box = cardHost?.getBoundingClientRect();
    return box ? { x: x - box.left, y: y - box.top } : null;
  }
  function cardAt(x: number, y: number) {
    const element = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-agent-card]");
    return element
      ? { id: element.dataset.agentCard ?? "", box: element.getBoundingClientRect() }
      : null;
  }
  function beginConnect(from: string, event: PointerEvent) {
    if (!session.desk || !sessions.source?.link || drawing) return;
    const card = (event.currentTarget as HTMLElement).closest<HTMLElement>("[data-agent-card]");
    const box = card?.getBoundingClientRect();
    const start = box && local(box.right, box.top + box.height / 2);
    const end = local(event.clientX, event.clientY);
    if (!start || !end) return;
    event.preventDefault();
    selectedCable = null;
    drawing = { from, start, end, over: null };
    const life = new AbortController();
    const finish = (land: boolean) => {
      life.abort();
      const line = drawing;
      drawing = null;
      if (land && line?.over) void link(from, line.over, line.end);
    };
    window.addEventListener(
      "pointermove",
      (move) => {
        const target = cardAt(move.clientX, move.clientY);
        const over = target && target.id !== from ? target : null;
        const end = over
          ? local(over.box.left, over.box.top + over.box.height / 2)
          : local(move.clientX, move.clientY);
        if (end && drawing) drawing = { ...drawing, end, over: over?.id ?? null };
      },
      { signal: life.signal },
    );
    window.addEventListener("pointerup", () => finish(true), { signal: life.signal });
    window.addEventListener("pointercancel", () => finish(false), { signal: life.signal });
    window.addEventListener(
      "keydown",
      (key) => {
        if (key.key !== "Escape") return;
        key.preventDefault();
        key.stopPropagation();
        finish(false);
      },
      { signal: life.signal, capture: true },
    );
  }
  function activateAgent(id: string) {
    if (!connecting) return openAgent(id);
    if (!picked || picked === id) {
      picked = picked === id ? null : id;
      return;
    }
    const from = picked;
    picked = null;
    const box = cardHost
      ?.querySelector<HTMLElement>(`[data-agent-card="${CSS.escape(id)}"]`)
      ?.getBoundingClientRect();
    void link(from, id, (box && local(box.left, box.top)) ?? { x: 0, y: 0 });
  }
  /** The desk's keyboard walks its agents too: arrows reach them, Enter opens one. */
  const deskKeyboard = $derived.by((): CanvasKeyboard | undefined => {
    const base = keyboard;
    if (!base && !agentGroups.length) return undefined;
    return {
      label: base?.label ?? m.desk_name(),
      ...(base?.role ? { role: base.role } : {}),
      get inset() {
        return base?.inset ?? { top: insetTop, bottom: dockHeight };
      },
      stops: () => [
        ...(base?.stops() ?? []),
        ...agentGroups.map((group) => ({ id: group.id, rect: group.box })),
      ],
      onkey: (id, direction) => (agentOfCard(id) ? false : (base?.onkey?.(id, direction) ?? false)),
      onmove: (id) => {
        if (!agentOfCard(id)) base?.onmove?.(id);
      },
      onactivate: (id) => {
        const agent = agentOfCard(id);
        if (agent) activateAgent(agent);
        else base?.onactivate?.(id);
      },
      onleave: () => {
        if (connecting) toggleConnect(false);
        else base?.onleave?.();
      },
    };
  });
  function agentKeys(event: KeyboardEvent) {
    if (event.defaultPrevented || agentSheet || lifted || pane || takeover) return;
    const target = event.target instanceof HTMLElement ? event.target : null;
    if (target?.closest(TYPED)) return;
    if (event.key === "Escape" && (selectedCable || connecting)) {
      event.preventDefault();
      if (selectedCable) selectedCable = null;
      else toggleConnect(false);
    } else if ((event.key === "Backspace" || event.key === "Delete") && selectedCable) {
      event.preventDefault();
      void unlink(selectedCable);
    }
  }
  function letGoOfCable(event: PointerEvent) {
    const target = event.target instanceof Element ? event.target : null;
    if (selectedCable && !target?.closest("[data-cable], .cable-label, [role='menu']"))
      selectedCable = null;
  }
  // A resource that is neither a note nor a file is one of the person's objects: read it.
  $effect(() => {
    const current = snapshot;
    if (!current) return;
    const notesHeld = new Set(context.notes.map((note) => note.id));
    void owned.load(
      current.elements.flatMap((element) =>
        (element.reference.kind === "resource" || element.reference.kind === "desk_resource") &&
        !notesHeld.has(element.reference.resource) &&
        !context.media.has(element.reference.resource)
          ? [element.reference.resource]
          : [],
      ),
    );
  });
  const searchItems = $derived<CanvasItem[]>(
    deskGroups.map((search) => ({
      id: search.id,
      title: search.label,
      kind: m.search_web(),
      detail: "",
      status: "",
      size: { width: search.box.width, height: search.box.height },
      search,
    })),
  );
  const projections = $derived.by(() => {
    const live = objectiveSession?.projection;
    return session.desk && live && !context.objectives.has(live.work.id)
      ? new Map([...context.objectives, [live.work.id, live]])
      : context.objectives;
  });
  const baseItems = $derived(
    snapshot
      ? environmentItems(snapshot, tabs, context.notes, projections, context.media, owned)
      : [],
  );
  let planGeometry = $state.raw<CanvasView>({
    positions: {},
    sizes: {},
    viewport: { x: 0, y: 0, zoom: 1 },
  });
  const results = $derived(
    snapshot
      ? environmentResults(snapshot, baseItems, objectiveSession?.projection ?? null)
      : { items: baseItems, references: new Map<string, ResultReference>(), remaining: null },
  );
  /** What the run this canvas is watching is doing right now. */
  const signalOf = (objective: string) =>
    objectiveSession?.selected === objective
      ? objectiveSession.activity.at(-1)?.activity
      : undefined;
  const pictures = $derived(
    snapshot ? environmentPictures(snapshot, context.objectives, context.media) : new Map(),
  );
  /** The pages each work recorded: the live session has the newest frames for
   * the work it is on; every other work keeps the frames the context read. */
  const recordedPages = (objective: string) =>
    objectiveSession?.selected === objective && objectiveSession.pages.length
      ? objectiveSession.pages
      : (context.pages.get(objective) ?? []);
  /** The block opened in place, and every block's height as it measured itself. */
  let openBlock = $state<string | null>(null);
  const measured = new SvelteMap<string, number>();
  const takeMeasure = measurer(measured);
  /** The bar's height, context included, so the canvas fades under all of it. */
  let dockHeight = $state(64);
  /** Blocks the person dragged: only those can leave their board's flow. */
  const moved = new SvelteSet<string>();
  function toggleBlock(id: string) {
    inspected = null;
    openBlock = openBlock === id ? null : id;
  }
  // Escape closes the block that is open, when nothing sits over the canvas.
  $effect(() => {
    if (!openBlock) return;
    const close = (event: KeyboardEvent) => {
      if (
        event.key !== "Escape" ||
        event.defaultPrevented ||
        lifted ||
        pane ||
        takeover ||
        agentSheet
      )
        return;
      openBlock = null;
    };
    window.addEventListener("keydown", close);
    return () => window.removeEventListener("keydown", close);
  });
  const chosen = $derived(
    new Set(
      (snapshot?.decisions ?? []).flatMap((decision) =>
        decision.choice ? [decision.element] : [],
      ),
    ),
  );
  /** Requests the person opened to read whole. */
  const openRequests = new SvelteSet<string>();
  /**
   * The person's own arrangement as it stands now: the unsaved one while a
   * save is pending, so a save that lands late never puts a card back.
   */
  let requestPlacement = $state.raw<{ objective: string; at: Rect }>();
  const ownView = $derived.by(() => {
    if (!snapshot) return undefined;
    const saved =
      session.viewDraft?.id === snapshot.id
        ? { ...snapshot, view: session.viewDraft.view }
        : snapshot;
    const view = environmentView(saved);
    if (!session.desk) return view;
    const at = requestPlacement;
    const element = at && elementFor(saved, { kind: "objective", objective: at.objective });
    return deskView(
      saved,
      view,
      baseItems,
      deskGroups,
      element && at && { id: element.id, at: at.at },
      (id) => measured.get(measureKey(id, 0, false)),
    );
  });
  const searchRects = $derived(
    Object.fromEntries(
      deskGroups.map((group) => [
        group.id,
        { ...group.box, ...(session.desk ? ownView?.positions[group.id] : undefined) },
      ]),
    ),
  );
  /**
   * What of the desk's searches the runs keep clear of. A search drawn open
   * is laid clear of the runs by the desk, so the runs leave it and its spine
   * out; the two never chase each other down the canvas.
   */
  const OWN_SEARCH = "desk-search:e:";
  /** How wide a run's column is counted when a new request looks for room, and the room it keeps. */
  const RUN_COLUMN = 1600;
  const RUN_ROOM = 64;
  const runsAvoid = $derived.by(() => {
    if (!searchOpen) return searchRects;
    const laid = new Set(
      groups.flatMap((group) => (group.id.startsWith(OWN_SEARCH) ? [] : [group.id])),
    );
    return Object.fromEntries(Object.entries(searchRects).filter(([id]) => !laid.has(id)));
  });
  /** What the person placed and the canvas draws, as the runs must leave it: their cards and areas. */
  let ownRectsKey = "";
  let ownRectsLast: Record<string, CanvasPosition & { width: number; height: number }> = {};
  const ownRects = $derived.by(() => {
    const next = ownView
      ? {
          ...Object.fromEntries(
            results.items.flatMap((item) => {
              const at = ownView.positions[item.id];
              if (!at || item.type === "request") return [];
              if (item.type === "objective" && !session.desk) return [];
              return [[item.id, { ...at, ...(ownView.sizes?.[item.id] ?? defaultSize(item)) }]];
            }),
          ),
          ...Object.fromEntries(
            Object.entries(ownView.areas ?? {}).map(([id, rect]) => [`area:${id}`, rect]),
          ),
        }
      : {};
    // A live run re-derives its items many times a second; the runs re-lay only when these move.
    const key = JSON.stringify(next);
    if (key !== ownRectsKey) {
      ownRectsKey = key;
      ownRectsLast = next;
    }
    return ownRectsLast;
  });
  /** Every request of the canvas as a band: its words, its branches, its result. */
  const stages = $derived(
    snapshot
      ? environmentStages(snapshot, projections, {
          around: { ...ownRects, ...runsAvoid },
          ...(session.desk && ownView ? { deskPositions: ownView.positions } : {}),
          recorded: recordedPages,
          pictures: elementPictures(snapshot, context.media),
          fetched: fetchedPictures(snapshot, context.media),
          chosen,
          measured,
          open: openBlock,
          asks: (objective: string) =>
            objectiveSession?.projection?.work.id === objective
              ? partAsks(objectiveSession, { session: human, work: objective }, openStep)
              : [],
          requests: openRequests,
          ...(session.desk && flow ? { flow: { card: flow.agent, at: flow.anchor } } : {}),
          exchange: exchangeOf,
          held: (objective: string) =>
            (human.pages.get(objective) ?? []).some((page) => page.phase === "waiting_for_human"),
        })
      : [],
  );
  /** The desk's agent requests, for their stacks and for which one stands open. */
  const runViews = $derived(
    session.desk && snapshot ? deskRuns(snapshot, projections, recordedPages) : [],
  );
  /** The open agent request as it is drawn: what the camera holds. */
  const openStage = $derived(
    flow?.agent ? stages.find((stage) => stage.card === flow.agent) : undefined,
  );
  /** The runs as last read whole: a projection read late is never a run that started. */
  let readRuns: DeskWork["runs"] | null = null;
  /** The desk's agent work, as the flow of its runs needs it; null until its runs are read. */
  const deskWork = $derived.by((): DeskWork | null => {
    if (!session.desk || !snapshot) return null;
    const unread = snapshot.elements.some(
      ({ reference }) =>
        reference.kind === "objective" &&
        !projections.has(reference.objective) &&
        !context.unavailable.has(reference.objective),
    );
    if (!unread) readRuns = runViews;
    if (!readRuns) return null;
    // Requests are runs, laid by the flow: only the person's own things and the coding agents count.
    const requests = new Set(
      snapshot.elements.flatMap((element) =>
        element.reference.kind === "objective" ? [element.id] : [],
      ),
    );
    const boxes = [
      ...Object.entries(ownRects).flatMap(([id, rect]) => (requests.has(id) ? [] : [rect])),
      ...agentGroups.map((group) => group.box),
    ];
    const box = openStage?.lane.box;
    return {
      boxes,
      runs: readRuns,
      open:
        openStage && box ? { card: openStage.card, width: box.width, height: box.height } : null,
    };
  });
  let deskWorkKey = "";
  $effect(() => {
    const work = deskWork;
    const key = JSON.stringify(work);
    if (key === deskWorkKey) return;
    deskWorkKey = key;
    ondeskwork?.(work);
  });
  $effect(() => () => ondeskwork?.(null));
  const clock = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
  /** When each band's request was asked: its first run carries the time in its id. */
  const askedAt = $derived(
    new Map(
      stages.flatMap((stage) => {
        const first = stage.executions[0];
        const at = first ? ulidTime(first) : null;
        return at ? [[stage.card, clock.format(at)] as const] : [];
      }),
    ),
  );
  /** Where the camera rested last, so the island speaks for the run in view. */
  let camera = $state<CanvasView["viewport"] | undefined>(undefined);
  /** The run that takes most of the view; the island speaks for it unless another is live. */
  const viewedExecution = $derived.by(() => {
    const view = camera;
    const width = cardHost?.clientWidth ?? 0;
    const height = cardHost?.clientHeight ?? 0;
    if (!view || !width || !height) return undefined;
    const seen = {
      x: -view.x / view.zoom,
      y: -view.y / view.zoom,
      width: width / view.zoom,
      height: height / view.zoom,
    };
    let best: { area: number; execution: string } | undefined;
    for (const stage of stages) {
      const box = stage.lane.box;
      const across = Math.min(box.x + box.width, seen.x + seen.width) - Math.max(box.x, seen.x);
      const down = Math.min(box.y + box.height, seen.y + seen.height) - Math.max(box.y, seen.y);
      const execution = stage.executions.at(-1);
      if (across <= 0 || down <= 0 || !execution) continue;
      if (!best || across * down > best.area) best = { area: across * down, execution };
    }
    return best?.execution;
  });
  /** What the runs in view placed: their pictures are admitted first. */
  const nearElements = $derived.by((): ReadonlySet<string> => {
    const view = camera;
    const width = cardHost?.clientWidth ?? 0;
    const height = cardHost?.clientHeight ?? 0;
    if (!view || !width || !height) return new Set();
    const left = -view.x / view.zoom;
    const top = -view.y / view.zoom;
    const right = left + width / view.zoom;
    const bottom = top + height / view.zoom;
    return new Set(
      stages.flatMap((stage) => {
        const box = stage.lane.box;
        const off =
          box.x > right || box.x + box.width < left || box.y > bottom || box.y + box.height < top;
        return off ? [] : stage.objects.map((object) => object.id);
      }),
    );
  });
  /** From a run's result to its right end: what must read whole when the run is shown. */
  const resultSpan = (stage: (typeof stages)[number]) =>
    stage.lane.box.x + stage.lane.box.width - stage.lane.corner.x;
  /** A work opened with no camera of its own opens on its newest run. */
  const home = $derived.by(() => {
    const box = stages.at(-1)?.lane.box ?? groups[0]?.head;
    return box ? { x: box.x, y: box.y, width: box.width } : undefined;
  });
  // A run that ends while the person follows it shows them its result's top if it is out of view.
  let wasLive = new Set<string>();
  let sentFromDesk = $state<string | null>(null);
  let liveDeskRun: string | undefined;
  $effect(() => {
    if (session.desk) {
      const stage = stages.findLast((entry) => entry.objective === objectiveSession?.selected);
      const execution = stage?.executions.at(-1);
      const sent = sentFromDesk;
      const canvas = canvasRef;
      if (!stage || !execution) return;
      if (stage.live) {
        liveDeskRun = execution;
        return;
      }
      if (liveDeskRun !== execution && sent !== stage.objective) return;
      // The organizer can attach the answer after the execution has settled.
      const result =
        stage.reply?.id ?? stage.objects.find((object) => stage.targets[object.id])?.id;
      if (!canvas || !result) return;
      liveDeskRun = undefined;
      if (sent === stage.objective) sentFromDesk = null;
      if (canvas.followAgent()) canvas.settle(result, resultSpan(stage), stage.card);
      return;
    }
    const now = new Set(stages.filter((stage) => stage.live).map((stage) => stage.card));
    untrack(() => {
      for (const card of wasLive) {
        if (now.has(card)) continue;
        const stage = stages.find((entry) => entry.card === card);
        if (stage && canvasRef?.followAgent())
          canvasRef.settle(stage.reply?.id ?? stage.column.head ?? card, resultSpan(stage));
      }
      wasLive = now;
    });
  });
  // A work names itself once its first run ends, unless the person already has; an
  // older unnamed work takes its name as it is opened.
  const named: Record<string, true> = {};
  $effect(() => {
    const current = snapshot;
    const first = stages[0];
    const title = first
      ? firstRunName(context.objectives.get(first.objective), first.request, first.live)
      : "";
    if (!current || !title || !defaultTitle(current.title, m.work_env_default_title())) return;
    if (current.lifecycle !== "active" || named[current.id]) return;
    named[current.id] = true;
    untrack(() => void session.edit({ kind: "rename", title: title.slice(0, 64) }));
  });
  const agents = $derived(
    snapshot
      ? environmentAgents(snapshot, context.objectives, signalOf, stages)
      : { items: [], links: [], positions: {} },
  );
  const parts = $derived(
    environmentParts(
      context.objectives,
      stages,
      recordedPages,
      signalOf,
      (objective) => human.pages.get(objective) ?? [],
    ),
  );
  /** Every page a run shows, by id, with the part it stands in. */
  const pageEntries = $derived(
    new Map(
      parts.flatMap((item) =>
        (item.part?.pages ?? []).map((page) => [page.id, { part: item.id, page }] as const),
      ),
    ),
  );
  const boards = $derived(environmentBoards(stages, blockArtifact));
  /** The page this canvas's run is held on, so the line can point at its card. */
  const agentWaiting = $derived.by(() => {
    const work = objectiveSession?.projection?.work.id;
    const opened = work ? (human.pages.get(work) ?? []) : [];
    if (!opened.length) return null;
    for (const { page } of pageEntries.values()) {
      const state = page.human;
      if (state?.phase !== "waiting_for_human") continue;
      if (
        !opened.some(
          (candidate) =>
            candidate.id.attempt === state.attempt &&
            candidate.id.step === state.step &&
            candidate.id.generation === state.generation,
        )
      )
        continue;
      return {
        card: page.id,
        host: host(page.url),
        reason: state.reason,
        remaining: state.remaining,
        canExtend: state.canExtend,
      };
    }
    return null;
  });
  const requests = $derived(environmentRequests(stages));
  /** The parts of the island's run, by the run's request. */
  const islandParts = $derived.by(() => {
    const latest = objectiveSession?.projection?.executions.at(-1)?.id;
    const stage = latest ? stages.find((entry) => entry.executions.includes(latest)) : undefined;
    return stage ? parts.filter((item) => item.id.startsWith(`part:${stage.card}:`)) : [];
  });
  /** The parts at work now, each saying what it does, for the island's list. */
  const workingParts = $derived(
    islandParts.flatMap((item) =>
      item.part?.state === "running"
        ? [
            {
              id: item.id,
              title: item.part.title,
              now: item.part.now ?? item.part.summary ?? "",
              helper: item.part.helper,
              ...(item.part.host ? { host: item.part.host } : {}),
            },
          ]
        : [],
    ),
  );
  /** Why the island's run ended short, and the one action that helps, from its first part in need. */
  const runEnded = $derived.by(() => {
    const item = islandParts.find((entry) => entry.part?.need && entry.part.state !== "running");
    const need = item?.part?.need;
    if (!item || !need) return null;
    const said = needWords(need, item.part!.title, "island");
    const how = need.kind === "retry" || need.past ? "again" : "meet";
    return { text: said.text, action: said.action, onact: () => meetNeed(item.id, how) };
  });
  const dressOf = $derived(requestDress(stages));
  /** What each run remembered, shown beside its request with Undo. */
  const remembering = $derived(
    new Map(
      stages.flatMap((stage) => {
        const last = stage.executions.at(-1);
        if (!last) return [];
        const run = context.objectives
          .get(stage.objective)
          ?.executions.find((entry) => entry.id === last);
        return [
          [
            stage.card,
            {
              profile: session.profile,
              work: stage.objective,
              execution: last,
              version: run?.steps?.length ?? 0,
            },
          ] as const,
        ];
      }),
    ),
  );
  const claimedFolders = $derived(runFolders(stages));
  /** On a desk only the open request is drawn; every other one stands as its stack. */
  const drawnRequests = $derived(
    session.desk && flow ? new Set(stages.map((stage) => stage.card)) : null,
  );
  const items = $derived([
    ...searchItems,
    ...[
      ...results.items.filter(
        (item) =>
          !(item.type === "folder" && claimedFolders.has(item.id)) &&
          !(item.type === "objective" && drawnRequests && !drawnRequests.has(item.id)),
      ),
      ...requests.items,
    ].map((item) =>
      item.type === "objective" || item.type === "request"
        ? {
            ...item,
            expanded: openRequests.has(item.id),
            ...(askedAt.get(item.id) ? { when: askedAt.get(item.id) } : {}),
            ...(remembering.get(item.id) ? { remember: remembering.get(item.id) } : {}),
            ...dressOf.get(item.id),
          }
        : item,
    ),
    ...boards,
    ...parts,
    ...environmentInputs(stages),
    ...environmentSources(stages),
    ...agents.items,
  ]);
  const links = $derived([
    ...(snapshot ? environmentLinks(snapshot) : []),
    ...requests.links,
    ...cables,
  ]);
  const organizing = new SvelteSet<string>();
  /** A run whose placing was refused, by the revision it was refused at: tried again only after a change. */
  const stalled: Record<string, string> = {};
  // Planned placements render new elements where organize intends them before
  // their saved placement lands, so a canvas checkpoint never persists the
  // fallback grid over them.
  let planned = $state.raw<Record<string, { x: number; y: number; width: number; height: number }>>(
    {},
  );
  const plannedGeometry = $derived.by(() => {
    const positions: Record<string, { x: number; y: number }> = {};
    const sizes: Record<string, { width: number; height: number }> = {};
    if (!snapshot) return { positions, sizes };
    const saved = new Set(snapshot.view.placements.map((place) => place.element));
    for (const element of snapshot.elements) {
      if (saved.has(element.id) || laneElement(snapshot, element)) continue;
      const place = planned[JSON.stringify(element.reference)];
      if (!place) continue;
      positions[element.id] = { x: place.x, y: place.y };
      sizes[element.id] = { width: place.width, height: place.height };
    }
    return { positions, sizes };
  });
  $effect(() => {
    const current = snapshot;
    const objectives = projections;
    if (!current || session.pending || session.loading) return;
    for (const element of current.elements) {
      if (element.reference.kind !== "objective") continue;
      const projection = objectives.get(element.reference.objective);
      if (!projection) continue;
      const execution = pendingOrganize(current, projection);
      if (!execution || organizing.has(execution.id)) continue;
      if (stalled[execution.id] === current.revision) continue;
      organizing.add(execution.id);
      const stage = stages.find((stage) => stage.executions.includes(execution.id));
      const place =
        stage?.place ?? current.view.placements.find((place) => place.element === element.id);
      // What a run places lands on its request's board; the anchor is only a record.
      const anchor = place ? { x: place.x, y: place.y } : { x: 80, y: 120 };
      void untrack(() =>
        organize(projection, execution, anchor)
          .catch(() => false)
          .then((through) => {
            if (through) delete stalled[execution.id];
            else stalled[execution.id] = session.snapshot?.revision ?? current.revision;
          })
          .finally(() => organizing.delete(execution.id)),
      );
    }
  });
  async function organize(
    projection: WorkRuntimeProjection,
    execution: WorkExecutionFact,
    anchor: { x: number; y: number },
  ): Promise<boolean> {
    if (!session.snapshot) return true;
    const plan = organizeExecution(projection, execution, anchor, session.snapshot);
    if (!plan.adds.length) return true;
    if (!(await session.flushView())) return false;
    planned = {
      ...planned,
      ...Object.fromEntries(
        plan.adds.map((add) => [JSON.stringify(add.reference), add.placement] as const),
      ),
    };
    for (const add of plan.adds) {
      if (session.snapshot && elementFor(session.snapshot, add.reference)) continue;
      if (!(await session.edit({ kind: "add", reference: add.reference, area: null })))
        return false;
    }
    const latest = session.snapshot;
    if (!latest) return false;
    for (const relation of plan.relations) {
      const from = elementFor(latest, relation.from);
      const to = elementFor(latest, relation.to);
      if (!from || !to) continue;
      if (
        (latest.relations ?? []).some(
          (existing) =>
            existing.from === from.id && existing.to === to.id && existing.kind === relation.kind,
        )
      )
        continue;
      if (
        !(await session.edit({
          kind: "relate",
          from: from.id,
          to: to.id,
          relation: relation.kind,
        }))
      )
        return false;
    }
    const placed = session.snapshot;
    if (!placed) return false;
    if (session.desk) {
      void pictureQueue.run();
      return true;
    }
    const placements = plan.adds.flatMap((add) => {
      const element = elementFor(placed, add.reference);
      return element
        ? [
            {
              element: element.id,
              x: Math.round(add.placement.x),
              y: Math.round(add.placement.y),
              width: Math.round(add.placement.width),
              height: Math.round(add.placement.height),
            },
          ]
        : [];
    });
    const ids = new Set(placements.map((place) => place.element));
    session.checkpoint({
      ...placed.view,
      placements: [
        ...placed.view.placements.filter((place) => !ids.has(place.element)),
        ...placements,
      ],
    });
    void pictureQueue.run();
    return true;
  }
  const pictureQueue = new PictureQueue({
    session: () => session,
    media: () => context.media,
    objectives: () => context.objectives,
    near: () => nearElements,
  });
  $effect(() => {
    const current = snapshot;
    // A projection update can bring candidates for subjects already placed.
    const runs = [...context.objectives.values()];
    const links = current?.elements.some((element) => element.reference.kind === "link");
    if (!current || (!runs.length && !links) || session.pending || session.loading) return;
    untrack(() => void pictureQueue.run());
  });
  $effect(() => () => pictureQueue.dispose());
  const liftedItem = $derived(items.find((item) => item.id === lifted?.id));
  /** Every result with steps, as tasks would carry them. */
  const stepPlans = $derived(
    new Map(
      items.flatMap((item): [string, StepPlan][] => {
        const view = item.object?.view;
        // A checkable plan or a to-do list on the canvas makes its steps into tasks.
        if (
          view &&
          item.artifact &&
          (view.kind === "plan" ? view.checkable : view.kind === "list" && view.style === "todo")
        ) {
          const objective = stages.find((stage) =>
            stage.objects.some((object) => object.id === item.id),
          )?.objective;
          const steps =
            view.kind === "plan"
              ? view.steps.map((step) => ({
                  text: step.title,
                  ...(step.detail ? { detail: step.detail } : {}),
                }))
              : view.kind === "list"
                ? view.items.map((entry) => ({
                    text: entry.title,
                    ...(entry.detail ? { detail: entry.detail } : {}),
                  }))
                : [];
          return objective && steps.length
            ? [[item.id, stepPlan(item.id, objective, item.artifact, steps)]]
            : [];
        }
        const reference = results.references.get(item.id);
        const steps = item.artifact ? resultPlan(item.artifact.content) : [];
        return reference && item.artifact && steps.length
          ? [[item.id, stepPlan(item.id, reference.objective, item.artifact, steps)]]
          : [];
      }),
    ),
  );
  // Steps read their tasks from Rust's listing, whose scope never changes.
  const workTasks = untrack(() => new WorkTasks(session.profile, () => stepPlans, openTask));
  setContext(workTasksKey, workTasks);
  onMount(() => {
    void workTasks.start();
    return () => workTasks.stop();
  });
  provideSiteMarks(siteMark);
  // The focus view asks for a site's icon as the canvas does: once per origin.
  const probedOrigins: Record<string, true> = {};
  setContext(canvasProbe, (origin: string) => {
    if (probedOrigins[origin]) return;
    probedOrigins[origin] = true;
    void commands.faviconProbe(session.profile, [origin]).catch(() => false);
  });
  /** A step's task opens in the sidebar's Tasks, whatever place the tool shows. */
  function openTask(id: string) {
    panel = null;
    lifted = null;
    revealTask(session.profile, id);
    toolHost.open("tasks");
  }
  const workNotes = new WorkNotes();
  /** A document result written as the person's note, only when they ask. */
  async function saveNote(id: string) {
    const reference = results.references.get(id);
    const view = items.find((item) => item.id === id)?.artifact;
    const markdown = view ? documentMarkdown(view) : null;
    if (!reference || !markdown) return;
    await workNotes.save(resultKey(reference), markdown, notes);
  }
  /** A kept note opens in the sidebar's Notes, beside the canvas. */
  function openNote(id: string) {
    panel = null;
    lifted = null;
    toolHost.open("notes");
    void noteSession(session.profile, "sidebar")?.requestOpen(id);
  }
  /** Save as note until the note exists, then Open note. */
  function noteAction(id: string): FocusAction | undefined {
    const reference = results.references.get(id);
    // A document or an answer: whatever has Markdown to keep.
    const view = items.find((item) => item.id === id)?.artifact;
    if (!reference || !view || !documentMarkdown(view)) return undefined;
    const key = resultKey(reference);
    const note = workNotes.note(key);
    if (note) return { label: m.work_open_note(), onclick: () => openNote(note) };
    const saving = workNotes.saving(key);
    return {
      label: saving ? m.work_saving_note() : m.work_save_note(),
      disabled: saving,
      onclick: () => void saveNote(id),
    };
  }
  /** A subject written up as a note, once; then its note opens. */
  function subjectNote(
    subject: Extract<WorkEnvironmentReference, { kind: "subject" }>,
    markdown: string,
  ): FocusAction {
    const key = `subject:${subject.objective}:${subject.execution}:${subject.artifact}:${subject.index}`;
    const note = workNotes.note(key);
    if (note) return { label: m.work_open_note(), onclick: () => openNote(note) };
    const saving = workNotes.saving(key);
    return {
      label: saving ? m.work_saving_note() : m.work_save_note(),
      disabled: saving,
      onclick: () => void workNotes.save(key, markdown, notes),
    };
  }
  let agentSheet = $state<"start" | { session: string } | null>(null);
  let startAsk = $state.raw<SessionStartAsk>({});
  let startMode = $state<"new" | "continue">("new");
  const loadSessionStart = () => sessions.source!.loadStart();
  const loadSessionContinue = () => sessions.source!.loadContinue();
  /** The other coding agent reviews a session's work, in its folder, joined to it by a line. */
  function startReview(session: string, agent: SessionAgent) {
    if (!aiEnabled || !sessions.source) return;
    startAsk = { agent, review: session };
    startMode = "new";
    lifted = null;
    panel = null;
    agentSheet = "start";
  }
  const loadSessionView = () => sessions.source!.loadView();
  $effect(() => {
    if (!aiEnabled) agentSheet = null;
    else if (startAgent && sessions.source) {
      const asked = startAgent;
      untrack(() => {
        startAsk = typeof asked === "object" ? asked : {};
        startMode = "new";
        if (pane) closePane();
        if (takeover) endTakeover(true);
        lifted = null;
        panel = null;
        agentSheet = "start";
        onstarttaken?.();
      });
    } else if (openSession && sessions.source) {
      const id = openSession;
      untrack(() => {
        if (pane) closePane();
        if (takeover) endTakeover(true);
        lifted = null;
        panel = null;
        agentSheet = { session: id };
        onsessiontaken?.();
      });
    }
  });
  let liftRef = $state<FocusView>();
  /** Ask about this: the composer takes the subject's name, and the lift steps back. */
  function askAbout(name: string) {
    session.composer = m.work_lift_ask_prefix({ name });
    liftRef?.close();
    focusAgent();
  }
  /** The document the agent line's run just wrote, if it wrote one. */
  const lineDocument = $derived.by(() => {
    const projection = objectiveSession?.projection;
    const execution = projection?.executions.at(-1);
    if (!projection || !execution) return null;
    for (const [id, reference] of results.references)
      if (
        reference.objective === projection.work.id &&
        reference.execution === execution.id &&
        items.find((item) => item.id === id)?.artifact?.content.kind === "document"
      )
        return { id, key: resultKey(reference) };
    return null;
  });
  const writeup = $derived(
    lineDocument && !workNotes.note(lineDocument.key) && !workNotes.saving(lineDocument.key)
      ? () => void saveNote(lineDocument.id)
      : undefined,
  );
  /** The lift's one action for a result: Make tasks for a plan, Save as note for a document. */
  function resultAction(id: string): FocusAction | undefined {
    const state = workTasks.state(id);
    // Once the steps are tasks, the result's action is its note, never a spent "made" label.
    if (state === "none" || state === "made") return noteAction(id);
    return {
      label: state === "making" ? m.work_making_tasks() : m.work_make_tasks(),
      title: m.work_make_tasks_hint(),
      disabled: state !== "ready",
      onclick: () => void workTasks.make(id),
    };
  }
  /** A trail's command opened whole, as the run recorded it. */
  let liftRecord = $state<string | null>(null);
  const liftedCommand = $derived(
    liftRecord ? commandRecord(context.objectives, liftRecord) : undefined,
  );
  /** Whether a block came from an agent's run rather than a reviewed plan. */
  function agentBlock(id: string) {
    const reference = results.references.get(id);
    const execution = reference
      ? context.objectives
          .get(reference.objective)
          ?.executions.find((entry) => entry.id === reference.execution)
      : undefined;
    return !!execution && isAgentExecution(execution);
  }
  /** What a block is when it is one published result: its note and its tasks come from it. */
  function blockArtifact(id: string) {
    const reference = snapshot?.elements.find((element) => element.id === id)?.reference;
    if (reference?.kind !== "artifact") return undefined;
    const execution = context.objectives
      .get(reference.objective)
      ?.executions.find((entry) => entry.id === reference.execution);
    const artifact = execution?.artifacts.find((entry) => entry.id === reference.artifact);
    return execution && artifact ? artifactView(artifact, execution) : undefined;
  }
  /** Review choices stay local; edited words belong to the profile's Work session. */
  const drafts = new SvelteMap<string, DraftEdit>();
  const editDraft = (id: string, edit: DraftEdit) => {
    if (edit.body === undefined) {
      drafts.set(id, { ...drafts.get(id), ...edit });
      return;
    }
    const reference = draftArtifact(id);
    if (!reference) return;
    const current = draftSession;
    const projection =
      current.projection?.work.id === reference.objective
        ? current.projection
        : context.objectives.get(reference.objective);
    if (!projection) return;
    const execution = projection.executions.find((entry) => entry.id === reference.execution);
    const data =
      current.artifactDraft(reference.artifact, reference.objective)?.data ??
      execution?.user_artifacts?.find((entry) => entry.artifact === reference.artifact)
        ?.edited_data ??
      execution?.artifacts.find((entry) => entry.id === reference.artifact)?.data;
    if (data?.kind === "draft")
      current.editArtifact(
        reference.execution,
        reference.artifact,
        { ...data, body: edit.body },
        projection,
      );
  };
  /** The draft's artifact and the run that made it, from the element that shows it. */
  function draftArtifact(id: string) {
    const reference = snapshot?.elements.find((element) => element.id === id)?.reference;
    return reference?.kind === "artifact" ? reference : undefined;
  }
  /** What the person made of a draft, with where its send stands read from the run it started. */
  function drafted(id: string): DraftEdit | undefined {
    const edit = drafts.get(id);
    const reference = draftArtifact(id);
    if (!reference) return edit;
    const current = draftSession;
    const projection =
      current?.projection?.work.id === reference.objective
        ? current.projection
        : context.objectives.get(reference.objective);
    if (!projection) return edit;
    const data =
      current.artifactDraft(reference.artifact, reference.objective)?.data ??
      projection.executions
        .find((entry) => entry.id === reference.execution)
        ?.user_artifacts?.find((entry) => entry.artifact === reference.artifact)?.edited_data;
    return {
      ...edit,
      ...(data?.kind === "draft" ? { body: data.body } : {}),
      ...draftSend(projection, reference.artifact),
    };
  }
  /** The words that ask the run to send a draft, so the app's Confirm stands before it goes. */
  function draftRequest(view: DraftView): string {
    const target = view.targetUrl ?? view.to ?? "";
    const review = drafts.get(view.id)?.review ?? view.review ?? "comment";
    const lead =
      view.destination === "github"
        ? review === "approve"
          ? m.work_draft_ask_approve({ target })
          : review === "request_changes"
            ? m.work_draft_ask_changes({ target })
            : m.work_draft_ask_comment({ target })
        : view.destination === "email"
          ? view.subject
            ? m.work_draft_ask_email_subject({ target, subject: view.subject })
            : m.work_draft_ask_email({ target })
          : view.destination === "linkedin" || view.destination === "x"
            ? m.work_draft_ask_post({ target: view.destination === "x" ? "X" : "LinkedIn" })
            : m.work_draft_ask_message({ target });
    return lead;
  }
  /** Send binds a request to the draft object; its words reach the page from the object itself. */
  async function sendDraft(id: string) {
    const view = items.find((item) => item.id === id)?.object?.view;
    const reference = draftArtifact(id);
    const current = objectiveSession;
    const projection = current?.projection;
    if (view?.kind !== "draft" || !reference || !current || !projection) return;
    if (busy || activeExecution || drafted(id)?.send === "sending") return;
    const body = (drafted(id)?.body ?? view.body).trim();
    if (!body) return;
    const original = projection.executions
      .find((entry) => entry.id === reference.execution)
      ?.artifacts.find((entry) => entry.id === reference.artifact);
    if (original?.data.kind !== "draft") return;
    if (current.artifactDraft(reference.artifact) || body !== view.body) {
      current.editArtifact(reference.execution, reference.artifact, { ...original.data, body });
      if (!(await current.saveArtifact(reference.artifact))) return;
    }
    await current.continueWith(draftRequest(view), null, {
      draft: reference.artifact,
    });
  }
  function siteContinuation(id: string): SiteContinuationAction | undefined {
    const current = objectiveSession;
    const projection = current?.projection;
    const execution = projection?.executions.at(-1);
    if (!current || !projection || !execution || activeExecution || !execution.spec.request) return;
    const stage = stages.find(
      (stage) => stage.reply?.id === id && stage.objective === projection.work.id,
    );
    if (!stage?.executions.includes(execution.id)) return;
    const step = execution.steps?.find(
      (step) =>
        step.kind.kind === "read" &&
        step.status === "failed" &&
        step.measurements?.site_session_offer,
    );
    if (step?.kind.kind !== "read") return;
    const outcome = step.measurements?.outcome;
    const reason =
      outcome?.kind === "needs_sign_in" ||
      (outcome?.kind === "read_blocked" && outcome.reason === "login_required")
        ? "sign_in"
        : outcome?.kind === "needs_check" ||
            (outcome?.kind === "read_blocked" && outcome.reason === "challenge")
          ? "challenge"
          : "denied";
    const url = step.kind.url;
    const request = execution.spec.request;
    return {
      site: siteName(host(url)),
      reason,
      useSession: () =>
        current.continueWith(request, null, {
          desk: session.desk,
          signedIn: { kind: "continue_site", execution: execution.id, step: step.id },
        }),
      url,
    };
  }
  const boardActions: BoardActions = {
    siteContinuation,
    send: (id) => void sendDraft(id),
    write: (id, text) => editDraft(id, { body: text }),
    review: (id, review) => editDraft(id, { review }),
    drafted,
    edit(id, change) {
      const resource = items.find((item) => item.id === id)?.owned;
      const current = resource ? owned.get(resource) : undefined;
      if (resource && current) owned.update(resource, change(current.data as OwnedData));
    },
    measure: takeMeasure,
    toggle: toggleBlock,
    ask: (name) => askAbout(name),
    choose(element, choose) {
      void session.edit(
        choose
          ? { kind: "decide", element, choice: m.work_env_chosen() }
          : { kind: "undecide", element },
      );
    },
    evidence(reference) {
      if (reference.file) {
        liftFile = fileEvidence(context.objectives, reference.file.record) ?? null;
        if (liftFile) lifted = { id: "", origin: null };
        return;
      }
      if (reference.url) openCitation(reference.url);
    },
    entity: (element) => lift(element),
    command(record) {
      panel = null;
      liftFile = null;
      liftRecord = record;
      lifted = { id: "", origin: null };
    },
    page: (url) => openCitation(url),
    note: (id) => noteAction(id),
    compare(id) {
      panel = null;
      inspected = null;
      lifted = { id, origin: canvasRef?.screenRect(id) ?? null, compare: true };
    },
  };
  /** What an object opened in the centre asks of the canvas. */
  const centreActions: ObjectActions = {
    send: (id) => void sendDraft(id),
    write: (id, text) => editDraft(id, { body: text }),
    review: (id, review) => editDraft(id, { review }),
    choose: (element, chosen) => boardActions.choose(element, chosen),
    compare: (id) => boardActions.compare?.(id),
    ask: (subject) => askAbout(subject),
    evidence: (reference) => boardActions.evidence(reference),
    link: (url) => openCitation(url),
    check(id, index) {
      const task = workTasks.tasks(id)[index];
      if (task) openTask(task.id);
    },
  };
  /** The object the centre shows: the lifted one, or its picks laid side by side. */
  const liftedObject = $derived.by((): ObjectView | undefined => {
    const view = liftedItem?.object?.view;
    if (!view) return undefined;
    if (view.kind === "draft") {
      const edit = drafted(view.id);
      return edit
        ? {
            ...view,
            ...(edit.body !== undefined ? { body: edit.body } : {}),
            ...(edit.review ? { review: edit.review } : {}),
            ...(edit.send ? { send: edit.send } : {}),
            ...(edit.note ? { note: edit.note } : {}),
          }
        : view;
    }
    return lifted?.compare && view.kind === "picks" ? picksSheet(view) : view;
  });
  const liftedElement = $derived(snapshot?.elements.find((element) => element.id === lifted?.id));
  /** A request opens its run: what it did, its steps, its sources. */
  const liftedStage = $derived(stages.find((stage) => stage.card === lifted?.id));

  /** Every admitted picture of one subject element, in the order it admitted them. */
  function picturesOf(element: string) {
    const current = snapshot;
    if (!current) return [];
    const subject = baseItems.find((item) => item.id === element)?.subject;
    if (subject?.recordMedia) {
      const record = subject.recordMedia;
      return [{ profile: record.profile, digest: record.digest, record, name: subject.name }];
    }
    if (subject?.mediaAttempted) return [];
    const resources = new Map(
      current.elements.flatMap((entry) =>
        entry.reference.kind === "resource" || entry.reference.kind === "desk_resource"
          ? [[entry.id, entry.reference.resource]]
          : [],
      ),
    );
    return (current.relations ?? []).flatMap((relation) => {
      if (relation.kind !== "uses" || relation.from !== element) return [];
      const resource = resources.get(relation.to);
      const asset = resource ? context.media.get(resource) : undefined;
      return asset?.kind === "image"
        ? [{ profile: current.profile, digest: asset.digest, name: asset.name }]
        : [];
    });
  }
  const liftedPictures = $derived(
    liftedElement?.reference.kind === "subject" ? picturesOf(liftedElement.id) : [],
  );
  /** An opened object's line beside its kind: how many sources it rests on, when it changed. */
  function objectMeta(view: ObjectView) {
    const sources = Object.keys(view.sources ?? {}).length;
    return [sources ? m.work_env_sources_count({ count: sources }) : "", view.updated ?? ""]
      .filter(Boolean)
      .join(" · ");
  }
  /** The one meta line of a media lift: where it came from. */
  const mediaMeta = (asset: NonNullable<CanvasItem["media"]>["asset"]) => mediaOrigin(asset.origin);
  const authoritative = $derived(new Set(snapshot?.elements.map((element) => element.id) ?? []));
  let liftSource = $state.raw<EvidenceReference | null>(null);
  const loadResult = () => import("./WorkResultInspector.svelte");
  const loadFile = () => import("./WorkFileInspector.svelte");
  const loadCentre = () => import("./objects/ObjectCentre.svelte");
  const loadModels = () => import("./bar/ModelPicker.svelte");
  const loadSubject = () => import("./WorkSubjectInspector.svelte");
  /** The file a source row opened, shown as the run recorded it. */
  let liftFile = $state.raw<WorkFileEvidenceV1 | null>(null);
  /** One surface: a result opens in the lift, on the run that produced it. */
  async function openResult(id: string, source: EvidenceReference | null = null) {
    const reference = results.references.get(id);
    if (!reference) return;
    const current = workSession(session.profile);
    if (!current) return;
    objectiveSession = current;
    await current.start();
    if (!(await current.open(reference.objective))) return;
    liftSource = source;
    lift(id);
  }
  const savedResultPositions = $derived(
    Object.fromEntries(
      snapshot?.elements.flatMap((element) => {
        if (element.reference.kind !== "artifact") return [];
        const position =
          planGeometry.positions[
            `result:${element.reference.execution}:${element.reference.artifact}`
          ];
        return position ? [[element.id, position]] : [];
      }) ?? [],
    ),
  );
  const savedResultSizes = $derived(
    Object.fromEntries(
      snapshot?.elements.flatMap((element) => {
        if (element.reference.kind !== "artifact") return [];
        const size =
          planGeometry.sizes?.[
            `result:${element.reference.execution}:${element.reference.artifact}`
          ];
        return size ? [[element.id, size]] : [];
      }) ?? [],
    ),
  );
  const canvasView = $derived.by(() => {
    if (!snapshot || !ownView) return undefined;
    const own = ownView;
    const groupPositions = searchRects;
    const placed = {
      ...plannedGeometry.positions,
      ...planGeometry.positions,
      ...savedResultPositions,
      ...own.positions,
    };
    // Something of the person's with no place yet stands in free room in view, clear of the runs.
    const loose = results.items.flatMap((item) =>
      item.type === "objective" || item.type === "request" || placed[item.id] ? [] : [item.id],
    );
    const near = loose.length ? untrack(placingCentre) : null;
    return {
      ...own,
      positions: {
        ...plannedGeometry.positions,
        ...planGeometry.positions,
        ...savedResultPositions,
        ...ownPlaces(
          { ...groupPositions, ...own.positions },
          {
            ...Object.fromEntries(results.items.map((item) => [item.id, defaultSize(item)])),
            ...own.sizes,
            ...groupPositions,
          },
          stages,
          loose,
          near,
        ),
        ...requests.positions,
        ...agents.positions,
      },
      sizes: {
        ...plannedGeometry.sizes,
        ...planGeometry.sizes,
        ...savedResultSizes,
        ...own.sizes,
      },
    };
  });
  const remoteView = $derived.by(() => {
    const remote = session.remoteView;
    if (!snapshot || !remote || remote.view.revision !== snapshot.view.revision) return undefined;
    const view = environmentView(session.desk ? snapshot : { ...snapshot, view: remote.view });
    return {
      sequence: remote.sequence,
      revision: remote.view.revision,
      view: session.desk ? { ...view, positions: {}, sizes: {} } : view,
    };
  });
  async function saveResult(id: string) {
    const reference = results.references.get(id);
    const position = planGeometry.positions[id];
    const size = planGeometry.sizes?.[id];
    if (!reference || !(await session.flushView())) return;
    if (!(await session.edit({ kind: "add", reference, area: null }))) return;
    const current = session.snapshot;
    const element = current?.elements.find(
      (element) =>
        element.reference.kind === "artifact" &&
        element.reference.objective === reference.objective &&
        element.reference.execution === reference.execution &&
        element.reference.artifact === reference.artifact,
    );
    if (current && element && position)
      session.checkpoint({
        ...current.view,
        placements: [
          ...current.view.placements.filter((place) => place.element !== element.id),
          {
            element: element.id,
            x: Math.round(position.x),
            y: Math.round(position.y),
            width: size?.width ?? 480,
            height: size?.height ?? 360,
          },
        ],
      });
  }
  /** Every folder on this canvas is granted to the runs it starts. */
  const grantedFolders = $derived(
    snapshot?.elements.flatMap((element) =>
      element.reference.kind === "folder" ? [element.reference.path] : [],
    ) ?? [],
  );
  $effect(() => {
    const current = objectiveSession;
    const folders = grantedFolders;
    if (current) current.folders = folders;
  });
  // A quiet save of the arrangement is not the person waiting on anything: it never disables a control.
  const busy = $derived(
    (!!session.pending && session.pending.kind !== "checkpoint") ||
      session.loading ||
      objectivePending,
  );
  const attachedTabs = $derived(
    snapshot?.elements.flatMap((element) =>
      element.reference.kind === "browser" ? [element.reference.tab] : [],
    ) ?? [],
  );
  const loadCanvas = () => import("./WorkCanvas.svelte");
  const loadAgentLine = () => import("./AgentLine.svelte");
  const loadReviewAsk = () => import("./asks/RunAsks.svelte");
  const loadTakeover = () => import("./pane/TakeoverPane.svelte");
  $effect(() => {
    const current = snapshot;
    const focused = inspected;
    if (current) untrack(() => context.update(current, focused ?? undefined));
  });
  $effect(() => {
    const urls = (snapshot?.elements ?? []).flatMap((element) => {
      const reference = element.reference;
      if (reference.kind === "link") return [reference.url];
      if (reference.kind !== "browser") return [];
      const tab = tabs.find((tab) => tab.id === reference.tab);
      return tab ? [tab.url ?? ""] : [];
    });
    untrack(() => context.trackUrls(urls));
  });
  $effect(() => {
    const current = session;
    untrack(() => current.snapshot?.id);
    return () => objectiveSession?.stopObserving();
  });
  let releasedSeen = 0;
  $effect(() => {
    const released = session.desk
      ? deskObjective.released(session.profile, session.space, session.desk)
      : 0;
    if (released === releasedSeen) return;
    releasedSeen = released;
    untrack(() => (inspected = null));
  });
  let revealObjective = $state<string | null>(null);
  $effect(() => {
    const target = revealObjective;
    const canvas = canvasRef;
    const card = snapshot?.elements.find(
      (element) => element.reference.kind === "objective" && element.reference.objective === target,
    );
    if (!canvas || !card || !items.some((item) => item.id === card.id)) return;
    revealObjective = null;
    inspected = card.id;
    void canvas.focusCard(card.id);
  });
  $effect(() => {
    const current = snapshot;
    if (!current) return;
    const linked = session.desk
      ? deskObjective.current(session.profile, session.space, session.desk)
      : null;
    if (objectiveSession && !linked) return;
    const target = review?.desk === current.id ? review.target : null;
    const objectives = current.elements.flatMap((element) =>
      element.reference.kind === "objective" ? [element.reference.objective] : [],
    );
    if (!objectives.length) return;
    untrack(() => {
      let resumed;
      try {
        resumed = workSession(session.profile);
      } catch {
        return;
      }
      const wanted =
        linked && objectives.includes(linked.objective)
          ? linked.objective
          : target && objectives.includes(target.work)
            ? target.work
            : objectives.includes(resumed.selected ?? "")
              ? resumed.selected!
              : objectives.at(-1)!;
      objectiveSession = resumed;
      void resumed.start().then(async () => {
        if (sending) return;
        if (!inScope() || !(await resumed.open(wanted)) || !inScope()) return;
        if (linked && wanted === linked.objective) {
          revealObjective = wanted;
          deskObjective.taken(linked);
        }
      });
    });
  });
  const reviewed = $derived(review && session.selected === review.desk ? review.target : null);
  const reviewedStep = $derived.by(() => {
    const projection = objectiveSession?.projection;
    if (
      !reviewed ||
      snapshot?.id !== review?.desk ||
      projection?.work.id !== reviewed.work ||
      projection.interrupted.includes(reviewed.execution)
    )
      return;
    const execution = projection.executions.find((item) => item.id === reviewed.execution);
    if (execution?.status === "running")
      return execution.steps?.find((item) => item.id === reviewed.step);
  });
  const localReview = $derived(
    reviewedStep &&
      ["write_file", "edit_file", "move_file", "delete_file", "run_command"].includes(
        reviewedStep.kind.kind,
      ),
  );
  async function attach(ids: string[]) {
    for (const tab of ids) {
      if (!tabs.some((candidate) => candidate.id === tab)) continue;
      if (!(await session.edit({ kind: "add", reference: { kind: "browser", tab }, area: null })))
        break;
    }
  }
  async function attachResources(ids: string[]) {
    for (const resource of ids) {
      if (
        snapshot?.elements.some(
          (e) => e.reference.kind === "resource" && e.reference.resource === resource,
        )
      )
        continue;
      if (
        !(await session.edit({
          kind: "add",
          reference: { kind: "resource", resource },
          area: null,
        }))
      )
        break;
    }
    panel = null;
  }
  /** A new note joins the canvas and opens over it, ready to write in. */
  async function createNote() {
    const current = notes;
    const environment = session.snapshot?.id;
    if (!current || busy) return;
    await current.start();
    // A note has no file, and so no identity to attach, until it has text.
    await current.create(`# ${m.note_untitled()}\n`);
    const id = current.note?.id;
    if (!id || !(await current.flush()) || environment !== session.snapshot?.id) return;
    const reference = { kind: "resource" as const, resource: id };
    if (!(await placing.place(reference, "note", addSpot(NOTE_SIZE)))) return;
    const element = session.snapshot ? elementFor(session.snapshot, reference) : undefined;
    if (element && session.desk) editingNote = element.id;
    else if (element) lift(element.id);
  }
  const NOTE_SIZE = { width: 360, height: 304 } as const;
  /** A block the person puts down: an empty table, checklist or calendar of their own, ready to fill. */
  async function createBlock(kind: BlockKind) {
    panel = null;
    if (kind === "note") return void createNote();
    if (busy || !session.snapshot) return;
    const environment = session.snapshot.id;
    const { title, data } = blankObject(kind);
    const id = await owned.create(title, data);
    if (!id || environment !== session.snapshot?.id) return;
    const view = ownedView(id, title, data);
    const { width, height } = view ? ownedObjectSize(view) : { width: 400, height: 240 };
    const size = { width, height };
    await placing.place({ kind: "resource", resource: id }, "object", addSpot(size), size);
  }
  /** What stands on the canvas now, one thing left out: the runs and every placed item. */
  function taken(except: string | null, includeLanes = true) {
    const view = canvasView;
    const rects = includeLanes ? stages.map((stage) => stage.lane.box) : [];
    if (!view) return rects;
    for (const item of items) {
      if (item.id === except || item.type === "agent") continue;
      const at = view.positions[item.id];
      if (!at) continue;
      rects.push({ ...at, ...(view.sizes[item.id] ?? defaultSize(item)) });
    }
    return rects;
  }
  /** A drop the canvas put clear of a run says so, briefly. */
  let putClear = $state(false);
  let putClearTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(putClearTimer));
  /**
   * Where something of the person's dropped at `rect` must stand instead:
   * only on or against a run's card is a drop refused, and then it goes to
   * the nearest free spot. Null, and it stays exactly where it was put. A
   * run's own cards are the run's to place.
   */
  function dropPlace(id: string | null, rect: CanvasPosition & { width: number; height: number }) {
    const current = snapshot;
    const element = id ? current?.elements.find((entry) => entry.id === id) : undefined;
    if (!current || (id && (!element || laneElement(current, element)))) return null;
    const spot = dropSpot(rect, [
      ...stages.flatMap((stage) => Object.values(stage.lane.rects)),
      ...Object.values(searchRects),
    ]);
    if (!spot) return null;
    putClear = true;
    clearTimeout(putClearTimer);
    putClearTimer = setTimeout(() => (putClear = false), 4000);
    return spot;
  }
  /** The centre of the nearest free room to the view's middle, or to where a thing already stands. */
  function clearSpot(except: string | null, size: { width: number; height: number }) {
    const view = canvasView;
    const at = except ? view?.positions[except] : null;
    const want = at ? { x: at.x + size.width / 2, y: at.y + size.height / 2 } : placingCentre();
    return want ? freeSpot(want, size, taken(except)) : null;
  }
  /** The open run of the desk as it stands now, else null. */
  function openRect(): Rect | null {
    if (!flow?.open) return null;
    if (openStage) return openStage.lane.box;
    return searchRects[`desk-search:${flow.open}`] ?? null;
  }
  /**
   * The centre of where something the person adds lands: on a desk, under the
   * open run, after what already stands in that row; elsewhere, free room in view.
   */
  function addSpot(size: { width: number; height: number }) {
    if (!session.desk || !flow) return clearSpot(null, size);
    const at = insertionPoint(
      openRect(),
      size,
      [...taken(null), ...Object.values(searchRects)],
      flow.anchor,
    );
    return { x: at.x + size.width / 2, y: at.y + size.height / 2 };
  }
  /** A note put down after writing it lands clear of everything else, near where it was, and stays. */
  function settleNote(id: string) {
    const current = session.snapshot;
    const place = current?.view.placements.find((entry) => entry.element === id);
    const element = current?.elements.find((entry) => entry.id === id);
    if (!current || !place || element?.reference.kind !== "resource") return;
    const item = items.find((entry) => entry.id === id);
    if (item?.type !== "note") return;
    const size = { width: place.width, height: place.height };
    const spot = clearSpot(id, size);
    if (!spot) return;
    const x = Math.round(spot.x - size.width / 2);
    const y = Math.round(spot.y - size.height / 2);
    if (x === place.x && y === place.y) return;
    session.checkpoint({
      ...current.view,
      placements: current.view.placements.map((entry) =>
        entry.element === id ? { ...entry, x, y } : entry,
      ),
    });
  }
  const TYPED = "input, textarea, select, [contenteditable], [role='dialog']";
  let environment = $state<HTMLElement>();
  /**
   * Single keys belong to the desk only once the person last pressed or focused
   * something on it, since the window last had focus. A press or focus anywhere
   * else, such as the field, and the window going inactive take them back, so
   * words meant for the field never fire a tool.
   */
  let keysOwned = false;
  function claimKeys(event: Event) {
    const target = event.target instanceof Element ? event.target : null;
    keysOwned = !!target && !!environment?.contains(target) && !target.closest(TYPED);
  }
  /** The island's keys: V and H pick the pointer, A opens Add, / the ask. Nothing is made by a single key. */
  function toolKeys(event: KeyboardEvent) {
    if (!keysOwned) return;
    if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) return;
    const target = event.target instanceof HTMLElement ? event.target : null;
    if (target?.closest(TYPED) || document.activeElement?.closest(TYPED)) return;
    if (!snapshot || pane || lifted || takeover || agentSheet) return;
    const key = event.key.toLowerCase();
    if (key === "v" || key === "h") setPointerTool(key === "v" ? "select" : "hand");
    else if (key === "a") openPanel("add", true);
    else if (key === "/" && aiEnabled && agentEnabled) focusAgent();
    else return;
    event.preventDefault();
  }

  /** The work this canvas is already talking to, if its request card is here. */
  const runningObjective = $derived(
    !!objectiveSession?.projection &&
      !!snapshot?.elements.some(
        (element) =>
          element.reference.kind === "objective" &&
          element.reference.objective === objectiveSession?.selected,
      ),
  );
  /** The island has folded the finished run's line away; Zephium's face brings it back. */
  let lineResting = $state(false);
  function showAnswer() {
    const stage = stages.findLast((entry) => entry.objective === objectiveSession?.selected);
    if (!stage) return;
    panel = null;
    void canvasRef?.focusCard(
      stage.reply?.id ?? stage.objects.find((object) => stage.targets[object.id])?.id ?? stage.card,
    );
  }
  function objectiveForCard(id: string | null) {
    if (!id) return null;
    const stage = stages.find((stage) => stage.card === id || stage.reply?.id === id);
    const reference = snapshot?.elements.find((element) => element.id === id)?.reference;
    return stage?.objective ?? (reference?.kind === "objective" ? reference.objective : null);
  }
  const composerObjective = $derived(
    session.desk
      ? canvasSelection.length < 2
        ? objectiveForCard(canvasSelection[0] ?? inspected)
        : null
      : runningObjective
        ? (objectiveSession?.selected ?? null)
        : null,
  );
  let blockSaveFailed = $state(false);
  async function send() {
    if (!aiEnabled || !agentEnabled) return m.desk_agent_refused_ai_off();
    if (modelMissing) return null;
    const text = session.composer.trim();
    if (!text || busy || sending || !inScope()) return null;
    if (!snapshot) return m.desk_agent_refused_busy();
    const target = session.objectiveSubmission ? null : composerObjective;
    const near = session.desk ? placingCentre() : null;
    sending = true;
    try {
      blockSaveFailed = !(await owned.flushAll());
      if (blockSaveFailed || !inScope()) return m.desk_agent_refused_busy();
      if (target) {
        const current = workSession(session.profile);
        objectiveSession = current;
        const context = contextSel;
        const submitted = await session.prepareComposer();
        if (!submitted || !inScope() || submitted.text.trim() !== text)
          return m.desk_agent_refused_busy();
        await current.start();
        if (current.projection?.work.id !== target && !(await current.open(target)))
          return m.work_request_failed();
        if (!inScope() || current.projection?.work.id !== target) return m.work_request_failed();
        openTabs = false;
        const accepted = activeExecution
          ? await current.steer(text)
          : await current.continueWith(text, context, { desk: session.desk });
        if (!accepted) return m.work_request_failed();
        if (inScope()) await session.clearComposer(submitted);
        return null;
      }
      return (await createObjective(near)) ? null : m.work_request_failed();
    } finally {
      sending = false;
    }
  }
  /**
   * Where a new request stands on a desk: at the head of the desk's column,
   * under everything already there. The maps fold to their cards as it lands,
   * so it reads from the top, nothing under it.
   */
  function deskRequestSpot(size: { width: number; height: number }) {
    const column = { x: 0, width: RUN_COLUMN };
    const standing = [
      ...stages.map((stage) => stage.lane.box),
      ...Object.values(ownRects),
      ...agentGroups.map((group) => group.box),
      ...Object.entries(searchRects).flatMap(([id, rect]) =>
        id.startsWith(OWN_SEARCH) ? [rect] : [],
      ),
    ].filter((rect) => rect.x < column.x + column.width && rect.x + rect.width > column.x);
    const top = Math.max(0, ...standing.map((rect) => rect.y + rect.height + RUN_ROOM));
    return { x: column.x + size.width / 2, y: Math.ceil(top / 8) * 8 + size.height / 2 };
  }
  async function createObjective(near: CanvasPosition | null): Promise<boolean> {
    if (!session.composer.trim() || objectivePending || busy || !inScope()) return false;
    const current = workSession(session.profile);
    if (!current) return false;
    const composer = session.objectiveSubmission?.composer ?? (await session.prepareComposer());
    if (!composer || !composer.text.trim() || !inScope()) return false;
    const submission = session.objectiveSubmission ?? {
      objective: composer.text.trim(),
      composer,
      command: commandId(),
      attached: false,
      context: contextSel,
    };
    session.objectiveSubmission = submission;
    objectivePending = true;
    objectiveSession = current;
    try {
      await current.start();
      if (!inScope()) return false;
      if (!session.objectiveToAttach) {
        const pending = current.pending;
        const created = pending
          ? pending.kind === "author" &&
            pending.command.intent.kind === "create" &&
            pending.command.command === submission.command &&
            pending.command.intent.objective === submission.objective &&
            (await current.retry())
          : await current.create(submission.objective, submission.command);
        if (!created) {
          if (!current.pending) session.objectiveSubmission = null;
          return false;
        }
        session.objectiveToAttach = current.selected;
      }
      const objectiveId = session.objectiveToAttach;
      if (!objectiveId || !inScope()) return false;
      if (!submission.attached) {
        const attached = session.snapshot?.elements.some(
          (element) =>
            element.reference.kind === "objective" && element.reference.objective === objectiveId,
        );
        if (!attached && near && requestPlacement?.objective !== objectiveId) {
          const size = requestTextSize(submission.objective, false);
          const spot = session.desk
            ? deskRequestSpot(size)
            : freeSpot(near, size, taken(null, false));
          requestPlacement = {
            objective: objectiveId,
            at: { ...size, x: spot.x - size.width / 2, y: spot.y - size.height / 2 },
          };
        }
        // A quiet save of the arrangement may be in flight: it lands first.
        if (!attached && !(await session.flushView())) return false;
        if (
          !attached &&
          !(await session.edit({
            kind: "add",
            reference: { kind: "objective", objective: objectiveId },
            area: null,
          }))
        )
          return false;
        submission.attached = true;
      }
      if (submission.context && !submission.related) {
        const goal = session.snapshot?.elements.find(
          (element) =>
            element.reference.kind === "objective" && element.reference.objective === objectiveId,
        );
        for (const item of submission.context.items) {
          if (!goal || item.element === goal.id) continue;
          const known = (session.snapshot?.relations ?? []).some(
            (relation) => relation.from === goal.id && relation.to === item.element,
          );
          if (known) continue;
          if (
            !(await session.edit({
              kind: "relate",
              from: goal.id,
              to: item.element,
              relation: "uses",
            }))
          )
            return false;
        }
        submission.related = true;
      }
      if (!inScope() || !(await current.open(objectiveId)) || !inScope()) return false;
      const basis = current.projection?.work;
      if (current.selected !== objectiveId || basis?.id !== objectiveId) return false;
      if (session.desk) sentFromDesk = objectiveId;
      const accepted = await current.run(submission.context, { desk: session.desk });
      session.objectiveToAttach = null;
      session.objectiveSubmission = null;
      if (!accepted) {
        if (sentFromDesk === objectiveId) sentFromDesk = null;
        return false;
      }
      openTabs = false;
      if (inScope()) await session.clearComposer(submission.composer);
      return true;
    } finally {
      objectivePending = false;
    }
  }
  function cameraRest(view: Viewport, persist: boolean) {
    camera = view;
    const saved = session.viewDraft?.view ?? snapshot?.view;
    if (!persist || !saved || !inScope() || !validViewport(view)) return;
    session.checkpoint({
      ...saved,
      x: Math.round(view.x),
      y: Math.round(view.y),
      zoom_milli: Math.round(view.zoom * 1000),
    });
    void session.flushView();
  }
  function checkpoint(view: CanvasView, local: boolean) {
    if (!local) camera = view.viewport;
    if (!snapshot || session.loading) return;
    const ids = Object.keys(view.positions).filter(
      (id) => results.references.has(id) && !snapshot.elements.some((element) => element.id === id),
    );
    const positions = Object.fromEntries(
      [
        ...Object.entries(planGeometry.positions),
        ...ids.map((id) => [id, view.positions[id]!] as const),
      ].slice(-128),
    );
    const sizes = Object.fromEntries(
      [
        ...Object.entries(planGeometry.sizes ?? {}),
        ...ids.flatMap((id) => (view.sizes?.[id] ? [[id, view.sizes[id]] as const] : [])),
      ].slice(-128),
    );
    if (
      JSON.stringify(positions) !== JSON.stringify(planGeometry.positions) ||
      JSON.stringify(sizes) !== JSON.stringify(planGeometry.sizes)
    )
      planGeometry = { ...view, positions, sizes };
    const saved = session.viewDraft?.view ?? snapshot.view;
    const next = {
      revision: snapshot.view.revision,
      x: local ? saved.x : Math.round(view.viewport.x),
      y: local ? saved.y : Math.round(view.viewport.y),
      zoom_milli: local ? saved.zoom_milli : Math.round(view.viewport.zoom * 1000),
      areas: snapshot.areas.flatMap((area) => {
        const place = view.areas?.[area.id];
        const previous = snapshot.view.areas?.find((entry) => entry.area === area.id);
        const source = place ?? previous;
        return source
          ? [
              {
                area: area.id,
                x: Math.round(source.x),
                y: Math.round(source.y),
                width: Math.round(source.width),
                height: Math.round(source.height),
              },
            ]
          : [];
      }),
      placements: viewPlacements(snapshot, view, stages, moved, session.desk ? groups : undefined),
    };
    if (
      JSON.stringify({ ...next, revision: "" }) !==
      JSON.stringify({ ...(session.viewDraft?.view ?? snapshot.view), revision: "" })
    )
      session.checkpoint(next);
  }
  const activeExecution = $derived.by(() => {
    const projection = objectiveSession?.projection;
    return !!projection?.executions.some((execution) => isLive(projection, execution));
  });
  // The sidebar marks the project whose run is live; a run keeps its project when the canvas moves on.
  $effect(() => {
    const live = activeExecution;
    const here = runningObjective ? snapshot?.id : undefined;
    untrack(() => {
      if (!live) session.running = null;
      else if (here) session.running = here;
    });
  });

  /** One click makes an Area: around the selection when there is one. */
  const ownedElements = (ids: readonly string[]) =>
    ids.filter((id) => snapshot?.elements.some((element) => element.id === id));
  /** A new area around the person's selected elements; the canvas places it before they move in. */
  async function groupSelection(title: string, ids: readonly string[] = selectedIds) {
    const bounds = canvasRef?.selectionBounds(ownedElements(ids));
    const current = snapshot;
    if (!bounds || !current || !title.trim()) return false;
    if (!(await session.flushView())) return false;
    if (!(await session.edit({ kind: "create_area", title: title.trim() }))) return false;
    const created = session.snapshot?.areas.find(
      (area) => !current.areas.some((known) => known.id === area.id),
    );
    if (!created) return false;
    const { ids: members, ...rect } = bounds;
    canvasRef?.placeArea(created.id, rect);
    for (const id of members)
      if (!(await session.edit({ kind: "assign_area", element: id, area: created.id })))
        return false;
    panel = null;
    return true;
  }
  async function selectionAction(action: "area" | "ask" | "move" | "remove", ids: string[]) {
    const owned = ownedElements(ids);
    if (action === "move") {
      moveSelection(ids);
      return;
    }
    if (action === "ask") {
      focusAgent();
      return;
    }
    if (action === "area") {
      const first = items.find((item) => item.id === owned[0])?.title.trim();
      await groupSelection(first ? clipText(first, 24).trimEnd() : m.work_env_area(), owned);
      return;
    }
    for (const id of owned) {
      if (!(await session.edit({ kind: "remove", element: id }))) return;
      if (inspected === id) inspected = null;
    }
  }
  /** The selection goes to another desk: a search by its moment, a run's every card by its work. */
  function moveSelection(ids: readonly string[]) {
    const from = session.desk;
    if (!from || !snapshot) return;
    const elements = new Set(snapshot.elements.map((element) => element.id));
    const moments = ids.flatMap((id) =>
      id.startsWith("desk-search:") ? [id.slice("desk-search:".length)] : [],
    );
    const moving = ids.flatMap((id) => {
      if (id.startsWith("desk-search:")) return [];
      if (elements.has(id)) return [id];
      const stage = stages.find((entry) => entry.card === id || !!entry.lane.rects[id]);
      return stage ? [stage.element] : [];
    });
    const moves = [
      ...[...new Set(moments)].map((moment) => ({ kind: "moment" as const, moment })),
      ...[...new Set(moving)].map((element) => ({ kind: "element" as const, element })),
    ];
    if (!moves.length) return;
    const rect = canvasRef?.screenRect(ids[0]!);
    const first = moves[0]!;
    const named =
      first.kind === "moment"
        ? groups.find((group) => group.id === `desk-search:${first.moment}`)?.label
        : (stages.find((stage) => stage.element === first.element)?.request ??
          items.find((item) => item.id === first.element)?.title);
    desks.askMove({
      from,
      items: moves,
      label: moves.length === 1 ? (named ?? "") : "",
      at: rect
        ? { x: rect.left + 16, y: rect.top + 16 }
        : { x: innerWidth / 2, y: innerHeight / 2 },
    });
  }
  /** Opens one of the bar's panels; the tab and media tools open the attach panel on their kind. */
  function openPanel(next: typeof panel, open: boolean) {
    if (!open) {
      if (panel === next) panel = null;
      return;
    }
    if (next === "tabs") attachKind = "tabs";
    panel = next;
  }
  /** A row picked from Add: a card goes down at once; a link, an image or a file opens its own panel. */
  function add(id: string) {
    const kind: AddKind | null = addKind(id);
    if (!kind) return;
    if (kind === "link" || kind === "image" || kind === "file") {
      attachKind = kind === "file" ? "document" : kind;
      panel = "add-attach";
      return;
    }
    void createBlock(kind);
  }
  const MOD = IS_MAC ? "⌘" : "Ctrl";
  // Saving is silent; only a write that did not land says so.
  const troubled = $derived(
    !!session.failure ||
      placing.folderRefused ||
      session.delivery === "unknown" ||
      session.delivery === "conflict" ||
      session.delivery === "rejected",
  );
  let fitted = untrack(() => fitRequest);
  $effect(() => {
    const next = fitRequest;
    const canvas = canvasRef;
    if (!canvas || next === fitted) return;
    fitted = next;
    canvas.fit();
  });
  $effect(() => {
    const canvas = canvasRef;
    if (!canvas) return;
    onfocusstop?.(canvas.focusStop);
    oncanvasready?.(() => {
      if (firstSearch) canvas.focusStop(firstSearch);
      else if (items[0]) canvas.focusCard(items[0].id);
    });
  });
  $effect(() => {
    const box = bounds([
      ...Object.values(searchRects),
      ...stages.map((stage) => stage.lane.box),
      ...Object.values(ownRects),
    ]);
    onwork?.(box);
  });
  let searchSelection = $state<string[]>([]);
  async function placeSearch(id: string, position: CanvasPosition) {
    const group = deskGroups.find((entry) => entry.id === id);
    if (!group || !(await session.flushView()) || !inScope()) return;
    await group.place(position.x, position.y);
    if (inScope()) await session.refresh();
  }
  async function tidySearch() {
    if (!(await session.flushView()) || !inScope()) return;
    for (const group of groups) {
      if (searchSelection.includes(group.id)) await group.tidy();
    }
    if (inScope()) await session.refresh();
  }
  // A different project on the canvas starts with nothing lifted or open over it.
  let shownProject: string | undefined;
  $effect(() => {
    const id = snapshot?.id;
    untrack(() => {
      if (shownProject !== undefined && id !== shownProject) {
        inspected = null;
        canvasSelection = [];
        requestPlacement = undefined;
        sentFromDesk = null;
        lifted = null;
        panel = null;
      }
      shownProject = id;
    });
  });
</script>

{#snippet attachPanel(single = false)}<AttachPanel
    bind:kind={attachKind}
    {single}
    {busy}
    folderPending={placing.folderPending}
    onaddlink={(raw: string) =>
      placing.addLink(raw).then((placed) => {
        if (placed) panel = null;
        return placed;
      })}
    onaddfolder={(path: string) =>
      placing.addFolder(path).then((placed) => {
        if (placed) panel = null;
        return placed;
      })}
    onchoosefolder={() =>
      void placing.chooseFolder().then((placed) => {
        if (placed) panel = null;
      })}
    >{#snippet picker()}<WorkTabPicker
        {tabs}
        {openTabs}
        onopentabs={(on: boolean) => (openTabs = on)}
        {spaceName}
        {currentTabId}
        attachedTabIds={attachedTabs}
        pending={objectivePending || session.pending?.kind === "command"}
        onattach={(ids) => void attach(ids)}
        onopen={(id) => openPane({ kind: "tab", id }, null)}
        {onnewtab}
      />{/snippet}{#snippet media(kind: "document" | "image")}<WorkMediaPicker
        profile={session.profile}
        {kind}
        attachedIds={snapshot?.elements.flatMap((element) =>
          element.reference.kind === "resource" ? [element.reference.resource] : [],
        ) ?? []}
        pending={busy}
        onattach={(ids) => void attachResources(ids)}
      />{/snippet}</AttachPanel
  >{/snippet}
{#snippet barTools()}
  {@const hand = pointerTool() === "hand"}
  <BarTool
    icon={hand ? HandGrabIcon : Cursor01Icon}
    label={hand ? m.work_tool_hand() : m.work_tool_select()}
    keys={[hand ? "H" : "V"]}
    onclick={() => {
      panel = null;
      setPointerTool(hand ? "select" : "hand");
    }}
  />
  {#if searchSelection.length}<Button size="compact" onclick={() => void tidySearch()}
      >{m.desk_tool_tidy()}</Button
    >{/if}
  <span class="tool-rule" aria-hidden="true"></span>
  <BarTool
    icon={PlusSignIcon}
    label={m.work_tool_add()}
    keys={["A"]}
    disabled={!snapshot}
    entries={addEntries(busy)}
    menuOpen={panel === "add"}
    onmenuchange={(open) => openPanel("add", open)}
    onselect={add}
    wide
    open={panel === "add-attach"}
    onopenchange={(open) => openPanel("add-attach", open)}
    >{#snippet content()}{@render attachPanel(true)}{/snippet}</BarTool
  >
  {#if aiEnabled && session.desk && sessions.source}<BarTool
      label={m.desk_island_agents()}
      menu
      disabled={!snapshot}
      open={panel === "agents"}
      onopenchange={(open) => openPanel("agents", open)}
      >{#snippet glyph()}<span class="coder-marks" aria-hidden="true"
          ><span class="coder-mark"><ProviderMark provider="open_ai" size={13} /></span><span
            class="coder-mark"><ProviderMark provider="anthropic" size={13} /></span
          ></span
        >{/snippet}{#snippet content()}<AgentsPanel
          coders={CODERS}
          installed={installed ? new Set(installed.map((one) => one.agent)) : null}
          onstart={(agent) => spawn(agent, "new")}
          onattach={installed?.length ? () => spawn(null, "continue") : undefined}
        />{/snippet}</BarTool
    >{/if}
  {#if aiEnabled}<BarTool
      icon={AudioWave01Icon}
      label={m.desk_island_voice()}
      text={m.desk_island_voice()}
      menu
      open={panel === "voice"}
      onopenchange={(open) => openPanel("voice", open)}
      >{#snippet content()}<VoicePanel
          onlearn={() => {
            panel = null;
            void commands.runCommand("settings.cloud");
          }}
        />{/snippet}</BarTool
    >{/if}
  <span class="tool-rule" aria-hidden="true"></span>
  <!-- The level, always; its steps and Fit rise over it while the pointer or the keyboard is there. -->
  <span
    class="zoom-hold"
    role="group"
    aria-label={m.work_canvas_controls()}
    data-open={zoomPad || undefined}
    onpointerenter={holdZoomPad}
    onpointermove={holdZoomPad}
    onpointerleave={() => letZoomPadGo(0)}
  >
    <span class="zoom-slot" data-work-zoom-slot></span>
    <span class="zoom-pad">
      <IconButton
        icon={MinusSignIcon}
        label={m.work_zoom_out()}
        shortcut={`${MOD}−`}
        size={14}
        buttonSize={26}
        onclick={() => canvasRef?.zoom(-1)}
      />
      <IconButton
        icon={PlusSignIcon}
        label={m.work_zoom_in()}
        shortcut={`${MOD}+`}
        size={14}
        buttonSize={26}
        onclick={() => canvasRef?.zoom(1)}
      />
      <Button size="compact" variant="ghost" onclick={() => canvasRef?.fit()}
        >{m.work_fit_short()}</Button
      >
    </span>
  </span>
{/snippet}
{#snippet agentCard(id: string)}
  {@const session = agentOfCard(id)}
  {@const tile = session ? tileOf.get(session) : undefined}
  {#if tile}<AgentCard
      {id}
      {tile}
      {now}
      round={agentRound(tile, deskLinks)}
      {connecting}
      source={drawing?.from === tile.id || picked === tile.id}
      target={drawing?.over === tile.id}
      onopen={() => activateAgent(tile.id)}
      onconnect={(event) => beginConnect(tile.id, event)}
      onjoin={sessions.source?.link
        ? () => {
            toggleConnect(true);
            picked = tile.id;
          }
        : undefined}
      onleave={() => void leaveDesk(tile.id)}
      onreview={(agent) => startReview(tile.id, agent)}
    />{/if}
{/snippet}
{#snippet barAttach()}<BarTool
    icon={PlusSignIcon}
    label={m.work_tool_attach()}
    small
    wide
    disabled={!snapshot}
    open={panel === "attach"}
    onopenchange={(open) => openPanel("attach", open)}
    content={attachPanel}
  />{/snippet}
{#snippet agentLine()}
  <LazyView
    loader={loadAgentLine}
    loadingLabel=""
    failureLabel={m.surface_render_failed()}
    retryLabel={m.surface_retry()}
    >{#snippet children(Line)}
      <Line
        session={objectiveSession!}
        viewed={viewedExecution}
        agents={agents.items}
        working={workingParts}
        ended={runEnded}
        draft={session.composer}
        onreview={(step: string) => {
          panel = null;
          inspected = null;
          liftFile = null;
          lifted = { id: "", origin: null, proposal: step };
        }}
        waiting={agentWaiting}
        problem={workTasks.failed
          ? m.work_tasks_failed()
          : workNotes.failed
            ? m.work_note_failed()
            : null}
        ondismissproblem={() => {
          workTasks.dismiss();
          workNotes.dismiss();
        }}
        {writeup}
        {modelMissing}
        docked
        bind:resting={lineResting}
        onshowanswer={showAnswer}
        onwaitingpage={(card: string) => {
          panel = null;
          canvasRef?.focusCard(pageEntries.get(card)?.part ?? card);
        }}
        onfocusagent={(id) => canvasRef?.center(id)}
        prepareDraft={async () => {
          const submitted = await session.prepareComposer();
          return submitted
            ? { text: submitted.text, clear: () => session.clearComposer(submitted) }
            : null;
        }}
        {human}
        onopenstep={openStep}
      />{/snippet}</LazyView
  >
{/snippet}
{#snippet agentLead()}
  <div class="agent-tools">
    {@render barAttach()}
    {#if contextSel?.items.length}
      <ContextManifest
        profile={session.profile}
        selection={contextSel}
        purpose="agent"
        onremove={(element) =>
          (dropped = {
            from: selectedIds,
            ids: element
              ? [...(dropped.from === selectedIds ? dropped.ids : []), element]
              : selectedIds,
          })}
      />
    {/if}
    {#if openTabs}<OpenTabsChip
        disabled={objectivePending || !!session.objectiveSubmission}
        onremove={() => (openTabs = false)}
      />{/if}
  </div>
{/snippet}
{#snippet agentTrail()}
  <div class="agent-tools">
    {@render agentModel()}
    {@render agentVoice()}
  </div>
{/snippet}
{#snippet agentModel()}
  <div class="agent-tools">
    {#await loadModels() then picker}<picker.default profile={session.profile} />{/await}
  </div>
{/snippet}
{#snippet agentVoice()}
  <div class="agent-tools">
    <BarTool icon={Mic01Icon} label={m.voice_start()} onclick={() => composer.dictate()} />
    {#if dictating}
      {#await loadVoice() then { default: Voice }}<Voice
          bind:this={voice}
          onclose={() => (dictating = false)}
          oncommit={(words) => {
            session.composer = [session.composer.trimEnd(), words].filter(Boolean).join(" ");
            dictating = false;
            focusAgent();
          }}
        />{/await}
    {/if}
  </div>
{/snippet}
<svelte:window
  onbeforeunload={abandonTakeover}
  onkeydown={(event) => {
    agentKeys(event);
    toolKeys(event);
  }}
  onpointerdowncapture={(event) => {
    claimKeys(event);
    letGoOfCable(event);
  }}
  onfocusin={claimKeys}
  onblur={() => (keysOwned = false)}
/>
<div class="environment" bind:this={environment}>
  <div class="canvas-card" bind:this={cardHost}>
    {#if snapshot}{#key snapshot.id}
        <LazyView
          loader={loadCanvas}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(Canvas)}<Canvas
              {items}
              {links}
              areas={snapshot.areas}
              {pictures}
              initialView={canvasView && {
                ...canvasView,
                viewport:
                  session.desk &&
                  !session.viewDraft &&
                  snapshot.view.revision === "1" &&
                  snapshot.view.x === 0 &&
                  snapshot.view.y === 0 &&
                  snapshot.view.zoom_milli === 1000
                    ? undefined
                    : canvasView.viewport,
              }}
              {remoteView}
              viewRevision={snapshot.view.revision}
              onviewport={(view: Viewport, local: boolean) => {
                onviewport?.(view, local);
              }}
              oncamerasettle={session.desk ? cameraRest : undefined}
              {authoritative}
              deskLayout={!!session.desk}
              deskRun={session.desk && flow
                ? {
                    serial: flow.serial,
                    box: openStage?.lane.box ?? null,
                    open: !!flow.open,
                    lead: flow.lead,
                    gap: FLOW.aside,
                  }
                : undefined}
              expose={(api) => (canvasRef = api)}
              board={boardActions}
              work={(objective: string) =>
                objectiveSession?.projection?.work.id === objective
                  ? objectiveSession.projection
                  : context.objectives.get(objective)}
              onmoved={(ids: string[]) => {
                for (const id of ids) moved.add(id);
              }}
              placeDrop={dropPlace}
              onprobe={(origin: string) =>
                void commands.faviconProbe(session.profile, [origin]).catch(() => false)}
              fitBottomInset={dockHeight}
              fitTopInset={insetTop}
              keyboard={deskKeyboard}
              onsearchmove={(id: string, position: CanvasPosition) =>
                void placeSearch(id, position)}
              deskFrame
              {home}
              still={!!lifted || !!pane || !!takeover || !!agentSheet}
              oninspect={(id: string) => (inspected = id)}
              onopen={openLift}
              onopenlink={openCitation}
              onselectionchange={(ids: string[]) => {
                canvasSelection = ids;
                selectedIds = ids.filter((id) => authoritative.has(id));
                searchSelection = ids.filter((id) => groups.some((group) => group.id === id));
                if (!ids.length) inspected = null;
              }}
              onareachange={(id: string, area: string | null) =>
                void session.edit({ kind: "assign_area", element: id, area })}
              onselectionaction={(action: "area" | "ask" | "move" | "remove", ids: string[]) =>
                void selectionAction(action, ids)}
              onareaedit={(
                area: string,
                edit: { kind: "rename"; title: string } | { kind: "remove" },
              ) =>
                void session.edit(
                  edit.kind === "rename"
                    ? { kind: "rename_area", area, title: edit.title }
                    : { kind: "remove_area", area },
                )}
              onevidence={(id: string, source: EvidenceReference) => void openResult(id, source)}
              onaction={(id: string, action?: string) => {
                if (action === "remove") {
                  const element = snapshot?.elements.find((element) => element.id === id);
                  if (element)
                    void session.edit({ kind: "remove", element: element.id }).then((okay) => {
                      if (okay && inspected === id) inspected = null;
                    });
                  return;
                }
                if (action === "choose" || action === "unchoose") {
                  void session.edit(
                    action === "choose"
                      ? { kind: "decide", element: id, choice: m.work_env_chosen() }
                      : { kind: "undecide", element: id },
                  );
                  return;
                }
                if (action?.startsWith("area:")) {
                  void session.edit({
                    kind: "assign_area",
                    element: id,
                    area: action.slice(5) || null,
                  });
                  return;
                }
                if (action === "help") {
                  openTakeover(id);
                  return;
                }
                if (action === "wait" || action?.startsWith("wait:")) {
                  extendWait(action === "wait" ? id : action.slice("wait:".length));
                  return;
                }
                if (action === "move") {
                  moveSelection([id]);
                  return;
                }
                if (action === "expand-request") {
                  if (openRequests.has(id)) openRequests.delete(id);
                  else openRequests.add(id);
                  return;
                }
                if (action?.startsWith("need:")) {
                  meetNeed(id, action.slice("need:".length));
                  return;
                }
                if (action?.startsWith("page:")) {
                  openBranchPage(action.slice("page:".length));
                  return;
                }
                if (action === "play") {
                  playHere(id);
                  return;
                }
                if (action === "ask") {
                  focusAgent();
                  return;
                }
                if (results.references.has(id)) void saveResult(id);
              }}
              onviewchange={checkpoint}
            />{/snippet}</LazyView
        >
      {/key}{:else}<div class="welcome">
        <p>{session.loading ? m.surface_loading() : m.work_env_preparing()}</p>
      </div>{/if}
    {#if drawing}
      <div class="drawing">
        <Lines
          lines={[
            {
              id: "drawing",
              points: connect(drawing.start, drawing.end),
              tone: "live",
              arrow: true,
            },
          ]}
        />
      </div>
    {/if}
    {#if linkNote}<p
        class="link-note"
        role="status"
        style:inset-inline-start={`${linkNote.x}px`}
        style:inset-block-start={`${linkNote.y}px`}
      >
        {linkNote.text}
      </p>{/if}
    {#if connecting}<p
        class="connect-hint"
        role="status"
        style:inset-block-end={`${dockHeight + 12}px`}
      >
        {picked
          ? m.desk_connect_pick({ name: nameOf(picked) })
          : agentGroups.length < 2
            ? m.desk_connect_need_two()
            : m.desk_connect_hint()}
      </p>{/if}
    <div class="canvas-top" style:inset-block-start={`${insetTop}px`}>
      <span class="canvas-top-gap"></span>
      {#if putClear && !troubled}<div class="status" role="status">
          <span>{m.work_env_put_clear()}</span>
        </div>{/if}
      {#if troubled}<div class="status" role="status">
          <span
            >{session.failure
              ? m.work_request_failed()
              : placing.folderRefused
                ? m.work_env_folder_refused()
                : m.work_env_view_unsaved()}</span
          >{#if session.delivery === "unknown"}<Button
              size="compact"
              onclick={() => void session.retry()}>{m.work_reconcile()}</Button
            >{:else if session.delivery === "conflict" && session.viewDraft}<Button
              size="compact"
              onclick={() => void session.discardView()}>{m.work_env_discard_view()}</Button
            >{:else if session.failure}<Button size="compact" onclick={() => void session.refresh()}
              >{m.work_env_reload()}</Button
            >{/if}
        </div>{/if}
    </div>
  </div>
  {#if agentSheet === "start" && startMode === "continue" && sessions.source}
    <LazyView
      loader={loadSessionContinue}
      loadingLabel={m.surface_loading()}
      failureLabel={m.surface_render_failed()}
      retryLabel={m.surface_retry()}
    >
      {#snippet children(Start)}<Start
          profile={session.profile}
          space={session.space}
          area={null}
          agent={startAsk.agent}
          text={startAsk.text}
          review={startAsk.review}
          mode={startMode}
          desk={session.desk}
          spot={agentSpot}
          onclose={() => (agentSheet = null)}
          onstarted={(id, at) => {
            if (at) landed.set(id, at);
            arriving = id;
            agentSheet = { session: id };
          }}
        />{/snippet}
    </LazyView>
  {:else if agentSheet && sessions.source && cardBounds}
    {@const id = agentSheet === "start" ? null : agentSheet.session}
    <FocusView
      bind:this={liftRef}
      bounds={cardBounds}
      behind={cardHost}
      kind="agent-session"
      source={id && shownAgents.has(id) ? agentCardId(id) : null}
      preferred={{ width: cardBounds.width, height: cardBounds.height }}
      size="large"
      hug={false}
      flush
      title={m.agent_working_title()}
      onclose={() => {
        agentSheet = null;
        if (!id) return;
        // Back on the desk, the keys stand on the card the view folded into.
        void tick().then(() =>
          cardHost
            ?.querySelector<HTMLElement>(`[data-canvas-stop="${CSS.escape(agentCardId(id))}"]`)
            ?.focus({ preventScroll: true }),
        );
      }}
    >
      {#if !id}<LazyView
          loader={loadSessionStart}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
        >
          {#snippet children(Start)}<Start
              profile={session.profile}
              space={session.space}
              area={null}
              agent={startAsk.agent}
              text={startAsk.text}
              review={startAsk.review}
              mode="new"
              desk={session.desk}
              spot={agentSpot}
              onclose={() => liftRef?.close()}
              onstarted={(started, at) => {
                if (at) landed.set(started, at);
                arriving = started;
                agentSheet = { session: started };
              }}
            />{/snippet}
        </LazyView>{:else}<LazyView
          loader={loadSessionView}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
        >
          {#snippet children(View)}<View
              profile={session.profile}
              session={id}
              insetTop={0}
              onclose={() => liftRef?.close()}
              onreview={(agent) => startReview(id, agent)}
            />{/snippet}
        </LazyView>{/if}
    </FocusView>
  {:else if reviewed && cardBounds && !pane && !takeover}
    <FocusView
      bounds={cardBounds}
      behind={cardHost}
      kind="review"
      hug={false}
      title={m.work_line_review()}
      onclose={() => onreviewclose?.()}
    >
      {#if reviewedStep && objectiveSession}
        {#if localReview}
          <LazyView
            loader={loadFile}
            loadingLabel={m.surface_loading()}
            failureLabel={m.surface_render_failed()}
            retryLabel={m.surface_retry()}
            >{#snippet children(FileView)}<FileView
                proposal={{
                  session: objectiveSession!,
                  step: reviewed!.step,
                  execution: reviewed!.execution,
                }}
                ondecided={() => onreviewclose?.()}
              />{/snippet}</LazyView
          >
        {:else}
          <LazyView
            loader={loadReviewAsk}
            loadingLabel={m.surface_loading()}
            failureLabel={m.surface_render_failed()}
            retryLabel={m.surface_retry()}
            >{#snippet children(Asks)}<Asks
                session={objectiveSession!}
                {human}
                executionId={reviewed!.execution}
                stepId={reviewed!.step}
                onopenpage={openStep}
              />{/snippet}</LazyView
          >
        {/if}
      {:else}
        <p class="lift-body" role="status">
          {session.loading || objectiveSession?.loading || (!snapshot && !session.failure)
            ? m.surface_loading()
            : m.agent_ask_review_unavailable()}
        </p>
      {/if}
    </FocusView>
  {:else if lifted && cardBounds}
    <FocusView
      bind:this={liftRef}
      origin={lifted.origin}
      source={lifted.id || null}
      bounds={cardBounds}
      behind={cardHost}
      kind={lifted.proposal
        ? "review"
        : liftFile
          ? "file"
          : `work:${liftedObject?.kind ?? liftedItem?.type ?? "item"}`}
      preferred={liftSize(liftedItem)}
      hug={!lifted.proposal && !liftFile && liftedElement?.reference.kind !== "resource"}
      title={lifted.proposal ? m.work_line_review() : (liftedItem?.title ?? "")}
      onclose={() => {
        const closing = lifted?.id;
        lifted = null;
        if (closing) settleNote(closing);
        liftSource = null;
        liftFile = null;
        liftRecord = null;
      }}
    >
      {#if lifted.proposal && objectiveSession}
        <LazyView
          loader={loadFile}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(FileView)}<FileView
              proposal={{ session: objectiveSession!, step: lifted!.proposal! }}
              ondecided={() => (lifted = null)}
            />{/snippet}</LazyView
        >
      {:else if liftFile}
        <LazyView
          loader={loadFile}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(FileView)}<FileView
              file={liftFile!}
              onreveal={(path: string) => placing.reveal(path)}
              onback={() => (liftFile = null)}
            />{/snippet}</LazyView
        >
      {:else if liftedCommand}
        <div class="lift-body">
          <FocusHeader
            kind={m.work_env_command()}
            title={liftedCommand.command.command}
            icon={ComputerTerminal01Icon}
          />
          {#await import("./local/CommandRecord.svelte") then module}
            <module.default record={liftedCommand} />
          {/await}
        </div>
      {:else if liftedItem?.sources || liftedItem?.drawn}
        {@const part = liftedItem.type === "part"}
        <SourcesLift
          kind={part ? m.work_part() : m.work_sources()}
          title={part ? liftedItem.title : undefined}
          rows={liftedItem.sources
            ? liftedItem.sources.map((row) => ({
                key: row.key,
                title: row.title,
                host: row.where,
                url: row.url,
                ...(row.note ? { note: row.note } : {}),
                ...(row.file ? { file: row.file.record } : {}),
              }))
            : (liftedItem.drawn?.rows ?? []).map((row) => ({
                key: row.key,
                title: row.title,
                host: row.host,
                url: row.url,
                ...(row.file ? { file: row.file.record } : {}),
              }))}
          unread={liftedItem.drawn?.unread ?? []}
          onopen={(row) => {
            if (row.file) {
              liftFile = fileEvidence(context.objectives, row.file) ?? null;
              return;
            }
            lifted = null;
            openPane({ kind: "url", url: row.url }, null);
          }}
        >
          {#snippet notes()}{#if liftedItem?.part?.notes?.length}{#await import("./objects/ObjectView.svelte") then module}
                {#each liftedItem.part.notes as note (note.id)}<module.default
                    object={note}
                    centre
                  />{/each}
              {/await}{/if}{/snippet}
        </SourcesLift>
      {:else if liftedElement?.reference.kind === "resource" && liftedItem?.media}
        {@const asset = liftedItem.media.asset}
        {@const image =
          asset.kind === "image" ? mediaUrl(liftedItem.media.profile, asset.digest, 1600) : null}
        <div class="lift-body lift-media">
          <FocusHeader
            kind={liftedItem.kind}
            title={liftedItem.title}
            meta={mediaMeta(asset)}
            icon={asset.kind === "image"
              ? Image01Icon
              : asset.kind === "pdf"
                ? Pdf01Icon
                : File01Icon}
          >
            {#snippet actions()}{#if !image}<Button
                  size="compact"
                  onclick={() => {
                    const id =
                      liftedElement?.reference.kind === "resource"
                        ? liftedElement.reference.resource
                        : null;
                    if (id) void commands.mediaOpen(session.profile, id);
                  }}>{m.work_media_open_file()}</Button
                >{/if}{/snippet}
          </FocusHeader>
          {#if image}<div class="lift-picture"><img src={image} alt={liftedItem.title} /></div>{/if}
        </div>
      {:else if liftedElement?.reference.kind === "resource" || liftedElement?.reference.kind === "desk_resource"}
        <LazyView
          loader={loadNoteHost}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(Host)}<Host
              profile={session.profile}
              host={`${notesHost}:lift`}
              id={liftedElement.reference.resource ?? ""}
            />{/snippet}</LazyView
        >
      {:else if liftedElement?.reference.kind === "folder"}
        {@const folder = liftedElement.reference.path}
        <div class="lift-body lift-plain">
          <FocusHeader
            kind={liftedItem?.kind ?? m.work_env_folder()}
            title={liftedItem?.title ?? ""}
            meta={homePath(folder)}
            icon={FolderAddIcon}
          >
            {#snippet actions()}<Button size="compact" onclick={() => placing.reveal(folder)}
                >{m.work_env_reveal()}</Button
              >{/snippet}
          </FocusHeader>
          <p>{m.work_env_folder_grant_note()}</p>
        </div>
      {:else if liftedElement?.reference.kind === "subject"}
        {@const subject = liftedElement.reference}
        <LazyView
          loader={loadSubject}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(Product)}<Product
              reference={subject}
              objectives={context.objectives}
              pictures={liftedPictures}
              pages={recordedPages(subject.objective)}
              note={(markdown: string) => subjectNote(subject, markdown)}
              onask={askAbout}
              onopen={openCitation}
              onfile={(record: string) =>
                (liftFile = fileEvidence(context.objectives, record) ?? null)}
            />{/snippet}</LazyView
        >
      {:else if liftedStage}
        <RequestLift
          request={liftedStage.request}
          trail={liftedStage.trail}
          runs={context.objectives
            .get(liftedStage.objective)
            ?.executions.filter((run) => liftedStage.executions.includes(run.id)) ?? []}
          made={stageMade(liftedStage)}
          oncommand={(record) => boardActions.command(record)}
          onsource={(row) => {
            if (row.file) {
              liftFile = fileEvidence(context.objectives, row.file.record) ?? null;
              return;
            }
            lifted = null;
            openPane({ kind: "url", url: row.url }, null);
          }}
          onmade={(id) => {
            lifted = null;
            canvasRef?.focusCard(id);
          }}
        />
      {:else if liftedObject && !(liftedItem && results.references.has(liftedItem.id) && !agentBlock(liftedItem.id))}
        {@const named = liftedObject.kind === "reply" ? liftedObject.headline : liftedObject.title}
        <div class="lift-body">
          <FocusHeader
            kind={objectLabel(liftedObject.kind)}
            meta={objectMeta(liftedObject)}
            icon={objectIcon(liftedObject.kind)}
            primary={liftedItem ? resultAction(liftedItem.id) : undefined}
          >
            {#snippet actions()}{#if named}<Button size="compact" onclick={() => askAbout(named)}
                  >{m.work_lift_ask()}</Button
                >{/if}{/snippet}
          </FocusHeader>
          <LazyView
            loader={loadCentre}
            loadingLabel={m.surface_loading()}
            failureLabel={m.surface_render_failed()}
            retryLabel={m.surface_retry()}
            >{#snippet children(Centre)}<Centre
                object={liftedObject!}
                actions={centreActions}
              />{/snippet}</LazyView
          >
        </div>
      {:else if liftedItem?.artifact}
        <div class="lift-result">
          {#if results.references.get(liftedItem.id) && objectiveSession}
            <LazyView
              loader={loadResult}
              loadingLabel={m.surface_loading()}
              failureLabel={m.surface_render_failed()}
              retryLabel={m.surface_retry()}
              >{#snippet children(Result)}<Result
                  session={objectiveSession!}
                  reference={results.references.get(liftedItem!.id)!}
                  source={liftSource}
                  primary={resultAction(liftedItem!.id)}
                  secondary={workTasks.state(liftedItem!.id) === "none"
                    ? undefined
                    : noteAction(liftedItem!.id)}
                  {pictures}
                  onopen={openCitation}
                  onfile={(record: string) =>
                    (liftFile = fileEvidence(context.objectives, record) ?? null)}
                />{/snippet}</LazyView
            >
          {:else}<FocusHeader kind={liftedItem.kind} title={liftedItem.title} />{/if}
        </div>
      {:else if liftedItem}
        <div class="lift-body lift-plain">
          <FocusHeader
            kind={liftedItem.kind}
            title={liftedItem.title}
            meta={[liftedItem.detail, liftedItem.status].filter(Boolean).join(" · ")}
            icon={liftedElement?.reference.kind === "browser" ? GlobalIcon : undefined}
            primary={liftedElement?.reference.kind === "browser"
              ? { label: m.work_env_open_page(), onclick: openLiftedTab }
              : undefined}
          />
        </div>
      {/if}
    </FocusView>
  {/if}
  {#if pane && cardBounds}
    <BrowserPane
      tab={paneTab}
      account={pane.account}
      applied={paneLayout}
      bounds={cardBounds}
      origin={pane.origin}
      phase={pane.phase}
      added={paneAdded}
      onmeasure={paneMeasured}
      onnavigate={(input) => {
        if (paneTab) void commands.tabsNavigate(paneTab.id, input);
      }}
      onback={() => {
        if (paneTab) void commands.tabsBack(paneTab.id);
      }}
      onforward={() => {
        if (paneTab) void commands.tabsForward(paneTab.id);
      }}
      onreload={() => {
        if (paneTab) void commands.tabsReload(paneTab.id);
      }}
      onopenbrowse={() => {
        if (!paneTab) return;
        if (session.desk) void commands.runCommand("work.pane.openInBrowse");
        else onopen?.(paneTab.id);
      }}
      onadd={() => {
        if (paneTab) void attach([paneTab.id]);
      }}
      onclose={closePane}
    />
  {/if}
  {#if takeoverView}
    <LazyView
      loader={loadTakeover}
      loadingLabel={m.surface_loading()}
      failureLabel={m.surface_render_failed()}
      retryLabel={m.surface_retry()}
      >{#snippet children(Takeover)}<Takeover
          host={takeoverView.current.host}
          url={takeoverView.current.url}
          bounds={takeoverView.bounds}
          page={takeoverView.page}
          error={takeoverError}
          onregion={takeoverRegion}
          oncontinue={continueTakeover}
          onclose={() => endTakeover(true)}
        />{/snippet}</LazyView
    >
  {/if}
  <div class="bar-dock" data-desk-foot data-focus-clear bind:clientHeight={dockHeight}>
    {#if blockSaveFailed || owned.failed}<p role="alert">{m.resource_conflict()}</p>{/if}
    {#if session.composerFailure}
      <div role="alert">
        <p>
          {session.composerFailure === "conflict"
            ? m.resource_conflict()
            : m.resource_save_failed()}
        </p>
        {#if session.composerFailure === "conflict"}
          <p>{m.resource_overwrite_explanation()}</p>
          <Button size="compact" onclick={() => void session.resolveComposer("load")}
            >{m.resource_load_saved()}</Button
          >
          <Button size="compact" onclick={() => void session.resolveComposer("replace")}
            >{m.resource_confirm_replace()}</Button
          >
        {:else}
          <Button size="compact" onclick={() => void session.resolveComposer("retry")}
            >{m.surface_retry()}</Button
          >
        {/if}
      </div>
    {/if}
    <Island tools={barTools}>
      {#snippet status()}{#if runningObjective && objectiveSession}{@render agentLine()}{/if}{/snippet}
    </Island>
  </div>
</div>

<style>
  .environment {
    position: relative;
    inline-size: 100%;
    block-size: 100%;
    min-inline-size: 0;
    min-block-size: 0;
    overflow: hidden;
    color: var(--color-text);
    font-size: var(--text-body);
  }

  .canvas-card {
    position: absolute;
    inset: 0;
    isolation: isolate;
  }

  .canvas-top {
    position: absolute;
    inset-block-start: 12px;
    inset-inline: 12px 16px;
    z-index: 5;
    display: flex;
    align-items: center;
    gap: 16px;
    min-inline-size: 0;
    pointer-events: none;
  }

  .canvas-top-gap {
    flex: 1;
  }

  .tool-rule {
    flex: none;
    inline-size: 1px;
    block-size: 18px;
    margin-inline: 4px;
    background: var(--color-border);
  }

  .agent-tools {
    display: flex;
    align-items: center;
    gap: 2px;
  }

  /* Two coding agents' marks, overlapping like a stack of cards: one tool for both. */
  .coder-marks {
    display: flex;
    align-items: center;
  }

  .coder-mark {
    display: grid;
    place-items: center;
    inline-size: 18px;
    block-size: 18px;
    border-radius: var(--radius-capsule);
    background: var(--color-float);
    box-shadow: 0 0 0 1.5px var(--color-float);
    color: var(--color-text);
  }

  .coder-mark + .coder-mark {
    margin-inline-start: -5px;
  }

  /* The level stays in the island; its steps rise over it on hover, never widening it. */
  .zoom-hold {
    position: relative;
    display: flex;
  }

  .zoom-slot {
    display: flex;
  }

  .zoom-pad {
    position: absolute;
    inset-block-end: calc(100% + 12px);
    inset-inline-end: -4px;
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    border-radius: var(--radius-capsule);
    background: var(--color-float);
    box-shadow: var(--shadow-menu);
    opacity: 0;
    pointer-events: none;
    translate: 0 4px;
    transition:
      opacity var(--motion-fast) var(--ease-exit),
      translate var(--motion-fast) var(--ease-exit);
  }

  /* The pointer holds it open until it leaves or rests; the keyboard while it is there. A
     hover the webview misses ending never leaves it standing over the desk. */
  .zoom-hold[data-open] .zoom-pad,
  .zoom-hold:has(:global(:focus-visible)) .zoom-pad {
    opacity: 1;
    pointer-events: auto;
    translate: 0 0;
    transition:
      opacity var(--motion-base) var(--ease-out),
      translate var(--motion-base) var(--ease-out);
  }

  /* The pad's bridge: the pointer crosses the gap to it without it closing. */
  .zoom-pad::after {
    position: absolute;
    inset-inline: 0;
    inset-block-start: 100%;
    block-size: 14px;
    content: "";
  }

  .zoom-pad :global(.ui-button) {
    border-radius: var(--radius-capsule);
  }

  .drawing {
    position: absolute;
    inset: 0;
    z-index: 4;
    pointer-events: none;
  }

  .link-note {
    position: absolute;
    z-index: 6;
    max-inline-size: 260px;
    margin: 0;
    padding: 6px 10px;
    border-radius: var(--radius-control);
    background: var(--home-object);
    box-shadow: var(--shadow-raised);
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
    translate: 12px -50%;
    pointer-events: none;
    animation: note-in var(--motion-base) var(--ease-out) both;
  }

  @keyframes note-in {
    from {
      opacity: 0;
    }
  }

  .connect-hint {
    position: absolute;
    inset-inline-start: 50%;
    z-index: 5;
    max-inline-size: calc(100% - 32px);
    margin: 0;
    padding: 5px 12px;
    border-radius: var(--radius-capsule);
    background: var(--home-object);
    box-shadow: var(--shadow-raised);
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 16px;
    white-space: nowrap;
    translate: -50% 0;
    pointer-events: none;
    animation: note-in var(--motion-base) var(--ease-out) both;
  }

  @media (prefers-reduced-motion: reduce) {
    .zoom-pad {
      translate: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .zoom-pad {
    translate: none;
  }

  .bar-dock {
    position: absolute;
    inset-block-end: 0;
    inset-inline: 0;
    z-index: 30;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding-block-end: 16px;
    pointer-events: none;
  }

  .welcome {
    position: absolute;
    inset: 36% 24px auto;
    pointer-events: none;
    text-align: center;
  }

  .welcome p {
    margin: 0;
    color: var(--color-muted);
  }

  .status {
    display: flex;
    align-items: center;
    gap: 10px;
    min-inline-size: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    pointer-events: auto;
  }

  .lift-body {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-block-size: 0;
  }

  .lift-media {
    block-size: 100%;
  }

  .lift-picture {
    display: grid;
    flex: 1;
    place-items: center;
    min-block-size: 0;
  }

  .lift-picture img {
    max-inline-size: 100%;
    max-block-size: 100%;
    object-fit: contain;
    border-radius: var(--radius-row);
  }

  .lift-plain p {
    margin: 0;
    color: var(--color-muted);
  }

  /* A selected card's toolbar floats over the canvas in its own layer; it steps back with it. */
  /* stylelint-disable-next-line selector-class-pattern */
  :global(html.focus-open .svelte-flow__node-toolbar) {
    visibility: hidden;
  }
</style>
