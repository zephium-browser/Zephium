<script lang="ts">
  import { tick, untrack, onMount, setContext } from "svelte";
  import type { CanvasKeyboard } from "$shared/canvas/host";
  import type { CanvasSearchGroup, Rect, Viewport } from "$shared/canvas";
  import { provideLeadLook } from "$shared/ui/presence/shapes";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import {
    deskObjective,
    WorkEnvironmentContext,
    type DeskComposer,
    type WorkEnvironmentSession,
  } from "$domain/work-environment";
  import { commandId, workSession, type WorkSession } from "$domain/work";
  import { taskSession } from "$domain/resources";
  import { noteSession } from "$domain/notes";
  import * as toolHost from "$session/tools.svelte";
  import { desks } from "$domain/desks";
  import { watchStill } from "$shared/lib/still";
  import { stage as deskStage } from "$domain/work-environment";
  import { controlReveal } from "$session/control-reveal.svelte";
  import { deskTasks, type DeskTask } from "$domain/desk-tasks";
  import { sessions, type SessionAgent, type SessionStartProps } from "$domain/sessions";
  import { registerCloseTask } from "$shared/lib/close";
  import { duration, easing, reducedMotion } from "$shared/lib/motion";
  import { trunkPath } from "$shared/canvas";
  import { stageSnapshot, taskLanes, placeStage } from "../lib/workspace/stage";
  import Capsule, { type BlockKind } from "./stage/Capsule.svelte";
  import TaskHead from "./stage/TaskHead.svelte";
  import LaneChip from "./stage/LaneChip.svelte";
  import SessionTile from "./session/SessionTile.svelte";
  import { ulidTime } from "../lib/ulid-time";
  import { defaultTitle, firstRunName } from "../lib/work-name";
  import { needWords } from "../lib/run/need";
  import { editTool, toolSession } from "$session/tool-drafts.svelte";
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
  } from "../lib/icons";
  import { centreSize, picksSheet } from "./objects/centre";
  import { partAsks } from "./asks/actions";
  import {
    ASK_WORDS,
    asksOf,
    exchangeOf,
    folderChoice,
    openAsks,
    registrableSite,
  } from "./asks/asks";
  import NotePanel from "./bar/NotePanel.svelte";
  import AttachPanel, { type AttachKind } from "./bar/AttachPanel.svelte";
  import ContextManifest from "./composer/ContextManifest.svelte";
  import OpenTabsChip from "./composer/OpenTabsChip.svelte";
  import { contextSelection, referencesCanvasBlock } from "../lib/context-selection";
  import WorkTabPicker from "./WorkTabPicker.svelte";
  import WorkMediaPicker from "./WorkMediaPicker.svelte";
  import { mediaSize, mediaUrl, pageFrameUrl } from "$domain/resources";
  import BrowserPane from "./pane/BrowserPane.svelte";
  import Lift from "./Lift.svelte";
  import LiftHeader from "./LiftHeader.svelte";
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
  import type { BoardActions, DraftEdit } from "../lib/canvas-context";
  import { OwnedObjects, blankObject, emptyObject } from "$domain/resources";
  import { ownedView } from "../lib/board/objects";
  import { ownedObjectSize } from "../lib/card-size";
  import { deskView, searchGroupId } from "../lib/project-desk-view";
  import type { DraftView, ObjectActions, ObjectView, OwnedData } from "../lib/board/types";
  import { objectIcon, objectLabel } from "../lib/object-kind";
  import { clipText, defaultSize, validViewport } from "../lib/canvas-model";
  import { homePath } from "../lib/work-files";
  import { youtubeId } from "../lib/link-media";
  import { resultPlan } from "../lib/plan-steps";
  import { stepPlan, WorkTasks, workTasksKey, type StepPlan } from "../lib/work-tasks";
  import { documentMarkdown, resultKey, WorkNotes } from "../lib/work-notes";
  import type { LiftAction } from "./LiftHeader.svelte";
  import { isAgentExecution, isLive, endingNote, endingFault } from "../lib/agent-steps";
  import { draftSend } from "../lib/draft-send";
  import {
    environmentAgents,
    environmentBoards,
    environmentItems,
    environmentInputs,
    environmentSources,
    environmentParts,
    environmentPictures,
    environmentView,
    fileEvidence,
    viewPlacements,
  } from "../lib/project-environment";
  import { canvasOpenTasks, canvasProbe } from "../lib/canvas-context";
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
  import { bounds, dropSpot, freeSpot, toCanvas } from "$shared/canvas";
  import { PictureQueue } from "../lib/workspace/pictures.svelte";
  import { environmentResults, type ResultReference } from "../lib/project-environment-results";
  import type { EvidenceReference } from "$shared/ui/data/Artifact";
  import type { CanvasView, CanvasItem, CanvasPosition } from "../lib/canvas-model";
  import * as m from "$shared/i18n/messages";
  import type { DeskAgentNativeAskV1 } from "$shared/ipc/bindings";
  let {
    session,
    tabs,
    spaceName,
    currentTabId = null,
    aiEnabled = true,
    agentEnabled = true,
    groups: allGroups = [],
    homeModel,
    onfield,
    onfold,
    keyboard,
    firstSearch = null,
    revealSearch = null,
    insetTop = 72,
    onenteragent,
    oncomposer,
    onfocusstop,
    oncanvasready,
    onviewport,
    onwork,
    review = null,
    onreviewclose,
    onopen,
    onnewtab,
  }: {
    session: WorkEnvironmentSession;
    tabs: readonly TabView[];
    spaceName: string;
    /** The Space's current tab, so the picker reads like its tab strip. */
    currentTabId?: string | null;
    aiEnabled?: boolean;
    agentEnabled?: boolean;
    onfield?: () => void;
    onfold?: (area: string, headRect: DOMRect) => void;
    homeModel?: import("$domain/home").HomeModel;
    groups?: readonly CanvasSearchGroup[];
    keyboard?: CanvasKeyboard;
    firstSearch?: string | null;
    revealSearch?: { search: string; serial: number; fresh?: boolean } | null;
    insetTop?: number;
    onenteragent?: () => void;
    oncomposer?: (composer: DeskComposer | null) => void;
    onfocusstop?: (focus: (id: string) => void) => void;
    oncanvasready?: (enter: (() => void) | null) => void;
    onviewport?: (view: Viewport) => void;
    onwork?: (rect: Rect | null) => void;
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
  // Steps read their tasks from a session of their own, whose scope never changes.
  const stepTaskSession = untrack(() => taskSession(session.profile, `work:${session.space}`));
  onMount(() => {
    let live = true;
    void stepTaskSession.start().then(async () => {
      // A lane's tasks may sit past the first page; a few pages cover a working list.
      while (live && stepTaskSession.next && stepTaskSession.items.length < 500)
        await stepTaskSession.reload(true);
    });
    return () => {
      live = false;
      stepTaskSession.stop();
    };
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
    returnFocus: () => void;
    revealSearch: (id: string) => boolean;
    screenRect: (id: string) => DOMRect | null;
    flowPosition: (clientX: number, clientY: number) => CanvasPosition | null;
    selectionBounds: (only?: readonly string[]) => {
      x: number;
      y: number;
      width: number;
      height: number;
      ids: string[];
    } | null;
    resetZoom: () => void;
    center: (id: string) => void;
    focusCard: (id: string) => void;
    settle: (id: string, span?: number, request?: string) => void;
    followAgent: () => boolean;
  }>();
  const hidden = new SvelteSet<string>();
  let folding = $state<string | null>(null);
  let foldAnimation: Animation | null = null;
  const focus = $derived(folding ? { kind: "task" as const, area: folding } : deskStage.focus);
  const area = $derived(focus?.kind === "task" ? focus.area : null);
  const snapshot = $derived(session.snapshot && stageSnapshot(session.snapshot, focus, hidden));
  let selectedIds = $state.raw<string[]>([]);
  /** The person's consent to list their open tabs, for the next request only. */
  let openTabs = $state(false);
  const contextSel = $derived(
    contextSelection(
      snapshot,
      selectedIds,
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
    if (id.startsWith("session:")) {
      sessions.source?.seen(id.slice(8));
      lift(id);
      return;
    }
    if (id.startsWith("chip:")) {
      opened.add(id.slice(5));
      return;
    }
    if (id === "task-head") {
      cardHost
        ?.querySelector<HTMLElement>("[data-task-head] .title")
        ?.dispatchEvent(new MouseEvent("dblclick"));
      return;
    }

    const item = items.find((item) => item.id === id);
    if (!item) return;
    const referencePage = snapshot?.elements.find((e) => e.id === id)?.reference;
    if (referencePage?.kind === "desk_page") {
      void write(async () => (await desks.openPage(session.snapshot!.id, referencePage.page)).ok);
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
    addOpen = false;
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
    addOpen = false;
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
    addOpen = false;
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

  let addOpen = $state(false);
  setContext(canvasOpenTasks, () => toolHost.open("tasks"));
  let attachKind = $state<AttachKind>("tabs");
  let objectivePending = $state(false);
  let sending = $state(false);
  let dictating = $state(false);
  let voice = $state<{ toggle(): void }>();
  const loadVoice = () => import("./bar/VoiceView.svelte");
  const focusAgent = () => onenteragent?.();
  const inScope = () => !session.desk || session.observing;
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
      return composerObjective
        ? m.desk_ask_more()
        : task
          ? m.desk_ask_in({ title: clipText(task.title, 32) })
          : m.desk_ask_new();
    },
    get continuing() {
      return !!composerObjective;
    },
    get chips() {
      return contextSel?.items.length || openTabs ? composerChips : undefined;
    },
    get attach() {
      return composerAttach;
    },
    get model() {
      return composerModel;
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
    if (area && !canvasRef) return { x: 280, y: 160 };
    const viewport = view && validViewport({ x: view.x, y: view.y, zoom: view.zoom_milli / 1000 });
    return toCanvas({ x, y }, { x: rect.left, y: rect.top }, viewport ?? { x: 0, y: 0, zoom: 1 });
  }
  const placing = new CanvasPlacing({
    session: () => session,
    busy: () => busy,
    area: () => ensureArea(),
    currentArea: () => (deskStage.focus?.kind === "task" ? deskStage.focus.area : null),
    spot: (at, size, id) => {
      if (!at) return clearSpot(id, size);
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
  const task = $derived.by((): DeskTask | null => {
    if (!area) return null;
    const row = deskTasks.rows.find((row) => row.area === area);
    if (row) return row;
    const record = session.snapshot?.areas.find((record) => record.id === area);
    return record
      ? {
          area,
          task: null,
          title: record.title,
          state: "todo",
          finished: false,
          due: null,
          agents: [],
          line: null,
          ask: null,
          picture: null,
          activity: 0,
          completedAt: null,
        }
      : null;
  });
  const groupIds = $derived(
    new Set(
      snapshot?.elements.flatMap((e) =>
        e.reference.kind === "search" ? [searchGroupId(e.reference.search)] : [],
      ) ?? [],
    ),
  );
  const groups = $derived(
    allGroups.filter(
      (g) =>
        groupIds.has(g.id) || (focus?.kind === "search" && g.id === searchGroupId(focus.element)),
    ),
  );
  const deskTiles = $derived(
    session.snapshot ? sessions.tiles(session.profile, session.snapshot.id) : [],
  );
  const tiles = $derived(area ? deskTiles.filter((tile) => tile.area === area) : []);
  const cameras = new SvelteMap<string, Viewport>();
  const opened = new SvelteSet<string>();
  let highlighted = $state<string | null>(null);
  let startSheet = $state.raw<Pick<SessionStartProps, "agent" | "mode" | "area"> | null>(null);
  const loadSessionStart = () => sessions.source!.loadStart();
  const loadSessionView = () => sessions.source!.loadView();
  let pendingSession = $state<string | null>(null);
  $effect(() => {
    if (!pendingSession || !session.snapshot) return;
    const tile = deskTiles.find((t) => t.id === pendingSession);
    if (!tile) return;
    if (area !== tile.area) {
      untrack(() => deskStage.focusTask(tile.area));
    } else {
      const id = "session-request:" + tile.id;
      if (laneById.get(id)?.folded) untrack(() => opened.add(id));
    }
  });
  async function openStartedSession(id: string) {
    const task = area;
    await tick();
    if (pendingSession !== id.slice(8) || area !== task) return;
    pendingSession = null;
    openLift(id);
  }
  let opening: Promise<string | null> | undefined;
  async function newTask(title: string, editTitle = false) {
    const created = await deskTasks.create({ title: clipText(title, 120), select: false });
    if (!created || !inScope()) {
      if (inScope())
        failed(
          () => newTask(title, editTitle).then(Boolean),
          (session.snapshot?.areas.length ?? 0) >= 64,
        );
      return null;
    }
    deskStage.focusTask(created.area, editTitle);
    return created.area;
  }
  async function ensureArea(title: string = m.desk_task_untitled()) {
    if (deskStage.focus?.kind === "task") return deskStage.focus.area;
    opening ??= newTask(title).finally(() => (opening = undefined));
    return opening;
  }
  onMount(() => deskStage.onagentstart(startAgent));

  function startAgent(agent: SessionAgent | "choose" | null) {
    addOpen = false;
    if (agent === "zephium") {
      focusAgent();
      return;
    }
    if (!sessions.source) {
      void write(async () => (await commands.runCommand("settings.ai")).accepted);
      return;
    }
    lifted = null;
    startSheet = {
      area,
      ...(agent && agent !== "choose" ? { agent } : {}),
      mode: agent ? "new" : "continue",
    };
  }
  $effect(() => {
    const r = controlReveal.session();
    if (
      r &&
      r.profile === session.profile &&
      r.space === session.space &&
      tiles.some((t) => t.id === r.session && t.area === r.area)
    ) {
      untrack(() => {
        lift("session:" + r.session);
        controlReveal.set(null);
      });
    }
  });
  const liftedTile = $derived(tiles.find((tile) => "session:" + tile.id === lifted?.id));
  onMount(() =>
    deskStage.onfold((old) => {
      if (
        document.activeElement instanceof HTMLElement &&
        cardHost?.contains(document.activeElement) &&
        !document.activeElement.closest("dialog[open]")
      )
        document.activeElement.blur();
      const shown = cardHost?.querySelector<HTMLElement>("[data-task-head]")?.dataset.taskHead;
      const canvas = cardHost?.querySelector<HTMLElement>(".work-canvas");
      const rect = shown === old ? canvasRef?.screenRect("task-head") : null;
      if (rect) onfold?.(old, rect);
      if (camera && shown === old) cameras.set(old, { ...camera });
      foldAnimation?.cancel();
      folding = null;
      if (shown === old && canvas && !reducedMotion()) {
        folding = old;
        const move = canvas.animate(
          [
            { opacity: 1, transform: "scale(1)" },
            { opacity: 0, transform: "scale(.98)" },
          ],
          { duration: duration("base"), easing: easing("exit"), fill: "forwards" },
        );
        foldAnimation = move;
        void move.finished
          .catch(() => {})
          .finally(() => {
            if (foldAnimation !== move) return;
            folding = null;
            foldAnimation = null;
          });
      }
      void cleanFold(old);
      closePane();
      endTakeover(true);
      lifted = null;
      canvasRef = undefined;
      inspected = null;
      selectedIds = [];
      openBlock = null;
    }),
  );
  $effect(() => {
    if (area) deskTasks.seen(area);
  });

  provideLeadLook(() => session.snapshot?.id);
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
    groups.map((search) => ({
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
  const baseItems = $derived.by(() => {
    if (!snapshot) return [];
    const full = session.snapshot!;
    const pictures = elementPictures(full, context.media);
    let base = environmentItems(
      snapshot,
      tabs,
      context.notes,
      projections,
      context.media,
      owned,
    ).map((item) => (pictures.has(item.id) ? { ...item, image: pictures.get(item.id) } : item));
    const entries = homeModel
      ? [homeModel.today, ...homeModel.earlier].flatMap((day) => day.entries)
      : [];
    const pages = new SvelteMap<
      string,
      Pick<import("$domain/home").Opened, "title" | "host" | "picture" | "icon">
    >();
    for (const entry of entries) {
      if (entry.kind === "address") {
        if (entry.page) pages.set(entry.page, entry);
      } else for (const page of entry.pages) pages.set(page.id, page);
    }
    const tabPictures = new SvelteMap<string, string>();
    for (const entry of entries) {
      for (const page of entry.kind === "address" ? [entry] : entry.pages)
        if (page.tab && page.picture && !tabPictures.has(page.tab))
          tabPictures.set(page.tab, page.picture);
    }
    const frames = new SvelteMap<string, string>();
    for (const element of snapshot.elements) {
      if (element.reference.kind !== "objective") continue;
      for (const page of recordedPages(element.reference.objective)) {
        const url = page.frame && pageFrameUrl(page.attempt, page.step, page.frame.generation);
        if (url) frames.set(page.url, url);
      }
    }
    const elements = new Map(snapshot.elements.map((e) => [e.id, e.reference]));
    base = base.map((item) => {
      const ref = elements.get(item.id);
      if (ref?.kind !== "link" && ref?.kind !== "browser") return item;
      const url = ref.kind === "link" ? ref.url : tabs.find((tab) => tab.id === ref.tab)?.url;
      if (!url) return item;
      const frame = (ref.kind === "browser" && tabPictures.get(ref.tab)) || frames.get(url);
      if (!frame) return item;
      return { ...item, page: { url, host: host(url), frame, live: false } };
    });
    for (const element of snapshot.elements) {
      if (element.reference.kind !== "desk_page") continue;
      const page = pages.get(element.reference.page);
      base.push({
        id: element.id,
        title: page?.title || page?.host || m.work_env_open_page(),
        type: "page",
        kind: m.work_env_open_page(),
        detail: page?.host ?? "",
        status: "",
        unavailable: !page,
        icon: page?.icon,
        preview: page?.picture,
        image: pictures.get(element.id),
      });
    }
    return base;
  });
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
      if (event.key !== "Escape" || event.defaultPrevented || lifted || pane || takeover) return;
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
        ? stageSnapshot({ ...session.snapshot!, view: session.viewDraft.view }, focus, hidden)
        : snapshot;
    const view = environmentView(saved);
    if (!session.desk) return view;
    const at = requestPlacement;
    const element = at && elementFor(saved, { kind: "objective", objective: at.objective });
    return deskView(
      saved,
      view,
      baseItems,
      groups,
      element && at && { id: element.id, at: at.at },
      (id) => measured.get(measureKey(id, 0, false)),
      stageObstacles,
    );
  });
  const searchRects = $derived(
    Object.fromEntries(
      groups.map((group) => [
        group.id,
        { ...group.box, ...(session.desk ? ownView?.positions[group.id] : undefined) },
      ]),
    ),
  );
  /** Every request of the canvas as a band: its words, its branches, its result. */
  const rawStages = $derived(
    snapshot
      ? environmentStages(snapshot, projections, {
          around: {},
          deskPositions: {},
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
          exchange: exchangeOf,
          held: (objective: string) =>
            (human.pages.get(objective) ?? []).some((page) => page.phase === "waiting_for_human"),
        })
      : [],
  );
  const lanes = $derived(taskLanes(rawStages, tiles, groups, projections, opened));
  const stageSessions = $derived(
    area
      ? lanes.flatMap((lane) =>
          lane.content.kind === "session" ? ["session:" + lane.content.tile.id] : [],
        )
      : undefined,
  );
  const startedSession = $derived(
    pendingSession && stageSessions?.includes("session:" + pendingSession)
      ? "session:" + pendingSession
      : undefined,
  );
  const stages = $derived(
    lanes.flatMap((lane) =>
      lane.content.kind === "run" && !lane.folded ? [placeStage(lane.content.run, lane.top)] : [],
    ),
  );
  const laneById = $derived(new Map(lanes.map((lane) => [lane.id, lane])));
  const sessionPositions = new SvelteMap<string, { top: number; at: CanvasPosition }>();
  $effect(() => {
    const current = deskTiles;
    untrack(() => {
      if (!sessionPositions.size) return;
      const ids = new Set(current.map((tile) => tile.id));
      for (const id of sessionPositions.keys()) if (!ids.has(id)) sessionPositions.delete(id);
    });
  });
  function placeSession(id: string, at: CanvasPosition) {
    const session = id.slice(8);
    const lane = laneById.get("session-request:" + session);
    if (lane) sessionPositions.set(session, { top: lane.top, at });
  }
  const points = $derived(lanes.map((lane) => ({ x: 48, y: lane.top + 12 })));
  const trunk = $derived(trunkPath({ x: 12, y: 64 }, points, 12));
  const synthetic = $derived.by(() => {
    const items: CanvasItem[] = [],
      positions: Record<string, CanvasPosition> = {};
    function add(
      id: string,
      title: string,
      x: number,
      y: number,
      width: number,
      height: number,
      face = stageFace,
    ) {
      items.push({
        id,
        title,
        type: "request",
        detail: "",
        kind: "",
        status: "",
        size: { width, height },
        face,
        fixed: true,
      });
      positions[id] = { x, y };
    }
    if (task) add("task-head", task.title, 0, 0, 560, 80);
    for (const lane of lanes) {
      if (!area) continue;
      if (lane.folded) add("chip:" + lane.id, lane.text, 48, lane.top, 560, 40);
      else {
        const content = lane.content;
        if (content.kind === "session") {
          add(lane.id, lane.text, 48, lane.top, 320, 80);
          const id = "session:" + content.tile.id;
          const placed = sessionPositions.get(content.tile.id);
          const at = placed?.top === lane.top ? placed.at : { x: 464, y: lane.top };
          add(id, content.tile.title, at.x, at.y, 336, 216);
        }
        if (content.kind === "search")
          positions[lane.id] = {
            x: 48 + content.group.box.x - content.group.head.x,
            y: lane.top + content.group.box.y - content.group.head.y,
          };
        if (lane.foldable) add("fold:" + lane.id, m.desk_fold(), 376, lane.top + 22, 64, 24);
        if (content.kind === "run") {
          if (lane.failed) {
            const placed = stages.find((run) => run.card === lane.id)!;
            add(
              "failure:" + lane.id,
              m.desk_run_failed(),
              placed.lane.corner.x,
              placed.lane.corner.y,
              320,
              120,
            );
          }
        }
      }
    }
    if (noteDraft && noteDraft.area === area)
      add("draft-note", m.work_block_note(), noteDraft.at.x, noteDraft.at.y, 360, 240);
    return { items, positions };
  });
  const stageObstacles = $derived(
    synthetic.items.map((item) => ({ ...synthetic.positions[item.id]!, ...defaultSize(item) })),
  );
  const stagePOI = $derived.by(() => {
    const askingTile = tiles.find((tile) => tile.ask);
    const liveTile = tiles.find((tile) => tile.state === "working" || tile.state === "starting");
    const ask =
      parts.find((part) => part.part?.ask || part.part?.state === "waiting")?.id ??
      (askingTile && "session:" + askingTile.id);
    const live =
      parts.find((part) => part.part?.state === "running")?.id ??
      (liveTile && "session:" + liveTile.id);
    const newestResult = lanes.findLast(
      (l) =>
        !l.folded &&
        (l.content.kind === "run"
          ? !!l.content.run.column.head || l.failed
          : l.content.kind === "session"
            ? ["done", "failed"].includes(l.content.tile.state)
            : l.settled),
    );
    let result: string | undefined;
    if (newestResult) {
      const content = newestResult.content;
      result =
        content.kind === "session"
          ? "session:" + content.tile.id
          : content.kind === "search"
            ? newestResult.id
            : newestResult.failed
              ? "failure:" + newestResult.id
              : content.run.column.head;
    }
    const id = ask ?? live ?? result ?? lanes.at(-1)?.id;
    const at = id && canvasView?.positions[id],
      item = id && items.find((i) => i.id === id);
    const head = area ? { x: 0, y: 0, width: 560, height: 80 } : null;
    const point =
      !area && groups[0]
        ? {
            ...groups[0].head,
            x:
              (canvasView?.positions[groups[0].id]?.x ?? groups[0].box.x) +
              groups[0].head.x -
              groups[0].box.x,
            y:
              (canvasView?.positions[groups[0].id]?.y ?? groups[0].box.y) +
              groups[0].head.y -
              groups[0].box.y,
          }
        : at && item
          ? { ...at, ...defaultSize(item) }
          : head;
    return point ? { point, head } : undefined;
  });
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
    if (session.desk) return;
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
  const boards = $derived(
    environmentBoards(
      stages.filter((run) => !laneById.get(run.card)?.failed),
      blockArtifact,
    ),
  );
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
  const related = $derived(
    new Map(
      rawStages.map((run) => [
        run.card,
        snapshot?.relations
          .filter((r) => r.kind === "uses" && r.from === run.element)
          .map((r) => r.to) ?? [],
      ]),
    ),
  );
  const items = $derived([
    ...synthetic.items,
    ...searchItems.filter((i) => !area || !laneById.get(i.id)?.folded),
    ...[
      ...results.items.filter(
        (item) =>
          !laneById.get(item.id)?.folded &&
          !(item.type === "folder" && claimedFolders.has(item.id)),
      ),
      ...requests.items,
    ].map((item) =>
      item.type === "objective" || item.type === "request"
        ? {
            ...item,
            beneath: requestExtras,
            fixed: true,
            expanded: openRequests.has(item.id),
            ...(askedAt.get(item.id) ? { when: askedAt.get(item.id) } : {}),
            ...(remembering.get(item.id) ? { remember: remembering.get(item.id) } : {}),
            ...dressOf.get(item.id),
          }
        : highlighted && related.get(highlighted)?.includes(item.id)
          ? { ...item, highlighted: true }
          : item,
    ),
    ...boards,
    ...parts,
    ...environmentInputs(stages),
    ...environmentSources(stages),
    ...agents.items,
  ]);
  const links = $derived(requests.links.filter((link) => link.kind === "flow"));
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
      if (
        !(await session.edit({
          kind: "add",
          reference: add.reference,
          area:
            session.snapshot?.elements.find(
              (e) =>
                e.reference.kind === "objective" && e.reference.objective === projection.work.id,
            )?.area ?? null,
        }))
      )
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
    snapshot: () => snapshot,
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
  const workTasks = untrack(
    () => new WorkTasks(session.profile, stepTaskSession, () => stepPlans, openTask),
  );
  setContext(workTasksKey, workTasks);
  // The lift asks for a site's icon as the canvas does: once per origin.
  const probedOrigins: Record<string, true> = {};
  setContext(canvasProbe, (origin: string) => {
    if (probedOrigins[origin]) return;
    probedOrigins[origin] = true;
    void commands.faviconProbe(session.profile, [origin]).catch(() => false);
  });
  /** A step's task opens in the sidebar's Tasks, listed whatever its day. */
  function openTask(id: string) {
    addOpen = false;
    lifted = null;
    editTool(toolSession(session.profile, "tasks"), { filter: "all" });
    const tasks = taskSession(session.profile, "sidebar");
    tasks.selectedId = id;
    toolHost.open("tasks");
    void tasks.load(id);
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
    addOpen = false;
    lifted = null;
    toolHost.open("notes");
    void noteSession(session.profile, "sidebar")?.requestOpen(id);
  }
  /** Save as note until the note exists, then Open note. */
  function noteAction(id: string): LiftAction | undefined {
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
  ): LiftAction {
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
  let liftRef = $state<Lift>();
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
  function resultAction(id: string): LiftAction | undefined {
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
  const boardActions: BoardActions = {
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
      addOpen = false;
      liftFile = null;
      liftRecord = record;
      lifted = { id: "", origin: null };
    },
    page: (url) => openCitation(url),
    note: (id) => noteAction(id),
    compare(id) {
      addOpen = false;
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
  /** The one meta line of a media lift: what it is, how large, where it came from. */
  function mediaMeta(asset: NonNullable<CanvasItem["media"]>["asset"]) {
    const origin = asset.origin.kind === "fetched" ? host(asset.origin.url) : "";
    return [asset.mime, mediaSize(asset.bytes), origin].filter(Boolean).join(" · ");
  }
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
          stageObstacles,
        ),
        ...requests.positions,
        ...agents.positions,
        ...synthetic.positions,
      },
      sizes: {
        ...plannedGeometry.sizes,
        ...planGeometry.sizes,
        ...savedResultSizes,
        ...own.sizes,
      },
    };
  });
  async function saveResult(id: string) {
    const reference = results.references.get(id);
    const position = planGeometry.positions[id];
    const size = planGeometry.sizes?.[id];
    if (!reference || !(await session.flushView())) return;
    if (!(await session.edit({ kind: "add", reference, area }))) return;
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
    const current = session.snapshot;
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

    const target = review?.desk === current.id ? review.target : null;
    const objectives = current.elements.flatMap((element) =>
      element.reference.kind === "objective" ? [element.reference.objective] : [],
    );
    if (!objectives.length) return;
    let live = true;
    untrack(() => {
      if (!linked && objectives.includes(objectiveSession?.selected ?? "")) return;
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
        if (!live || sending || !inScope()) return;
        if (resumed.projection?.work.id !== wanted && !(await resumed.open(wanted))) return;
        if (!live || !inScope()) return;
        if (linked && wanted === linked.objective) {
          revealObjective = wanted;
          deskObjective.taken(linked);
        }
      });
    });
    return () => {
      live = false;
    };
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
    const confirmed = ids.filter((id) => tabs.some((tab) => tab.id === id));
    if (!confirmed.length) return false;
    const area = await ensureArea();
    if (!area) return false;
    return write(async () => {
      for (const tab of confirmed)
        if (!(await placing.place({ kind: "browser", tab }, "tab", null, undefined, area)))
          return false;
      addOpen = false;
      return true;
    });
  }
  async function attachResources(ids: string[]) {
    if (!ids.length) return false;
    const area = await ensureArea();
    if (!area) return false;
    return write(async () => {
      for (const resource of ids)
        if (!(await placing.place({ kind: "resource", resource }, "media", null, undefined, area)))
          return false;
      addOpen = false;
      return true;
    });
  }
  const NOTE_SIZE = { width: 360, height: 240 };
  let noteDraft = $state.raw<{ area: string; at: CanvasPosition } | null>(null);
  let noteText = $state("");
  let savingNote: Promise<boolean> | null = null;
  let draftResource: string | null = null;
  async function createNote() {
    const area = await ensureArea();
    if (!area) return;
    if (noteDraft && !(await finishNote())) return;
    const centre = clearSpot(null, NOTE_SIZE) ?? { x: 240, y: 200 };
    draftResource = null;
    noteText = "";
    noteDraft = { area, at: { x: centre.x - 180, y: centre.y - 120 } };
    focusArrival("draft-note", "textarea");
  }
  function finishNote(): Promise<boolean> {
    if (savingNote) return savingNote;
    const draft = noteDraft;
    if (!draft) return Promise.resolve(true);
    savingNote = write(async () => {
      const editor = notes;
      if (!noteText.trim()) {
        await fadeBlock("draft-note");
        noteDraft = null;
        return true;
      }
      if (!editor) return false;
      if (!draftResource && noteText.trim()) {
        if (!(await editor.create(noteText)) || !(await editor.flush())) return false;
        draftResource = editor.note?.id ?? null;
      }
      if (
        draftResource &&
        !(await placing.place(
          { kind: "resource", resource: draftResource },
          "note",
          { x: draft.at.x + 180, y: draft.at.y + 120 },
          NOTE_SIZE,
          draft.area,
        ))
      )
        return false;
      noteDraft = null;
      return true;
    }).finally(() => (savingNote = null));
    return savingNote;
  }
  const fresh = new SvelteMap<string, { resource: string; area: string }>();
  let focusObserver: MutationObserver | undefined;
  function focusArrival(id: string, selector: string) {
    focusObserver?.disconnect();
    const root = cardHost;
    if (!root) return;
    const focus = () => {
      const field = root.querySelector<HTMLElement>(`[data-id="${CSS.escape(id)}"] ${selector}`);
      if (!field) return;
      const surface = field.closest<HTMLElement>(".node-root") ?? field;
      surface.animate(
        [{ opacity: 0, ...(reducedMotion() ? {} : { transform: "scale(.96)" }) }, { opacity: 1 }],
        { duration: duration(reducedMotion() ? "fast" : "base"), easing: easing("emphasized") },
      );
      focusObserver?.disconnect();
      field.focus({ preventScroll: true });
    };
    focusObserver = new MutationObserver(focus);
    focusObserver.observe(root, { childList: true, subtree: true });
    void tick().then(() => {
      canvasRef?.center(id);
      focus();
    });
  }
  async function createBlock(kind: BlockKind) {
    if (kind === "note") return createNote();
    const area = await ensureArea();
    if (!area || busy) return;
    const { title, data } = blankObject(kind);
    const resource = await owned.create(title, data);
    if (!resource) {
      failed(() => createBlock(kind).then(() => true));
      return;
    }
    const view = ownedView(resource, title, data);
    const size = view ? ownedObjectSize(view) : { width: 400, height: 240 };
    const ref = { kind: "resource" as const, resource };
    async function placeBlock() {
      if (!(await placing.place(ref, "object", clearSpot(null, size), size, area!))) return false;
      const element = session.snapshot && elementFor(session.snapshot, ref);
      if (!element) return false;
      fresh.set(element.id, { resource: resource!, area: area! });
      if (deskStage.focus?.kind !== "task" || deskStage.focus.area !== area)
        return cleanEmpty(element.id);
      focusArrival(
        element.id,
        kind === "calendar" ? ".today" : kind === "table" ? "input.cell" : "input",
      );
      return true;
    }
    await write(placeBlock);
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
    const spot = dropSpot(rect, taken(id, false));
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
  function paste(event: ClipboardEvent) {
    if (
      event.defaultPrevented ||
      lifted ||
      pane ||
      startSheet ||
      addOpen ||
      !inScope() ||
      (event.target instanceof Element &&
        event.target.closest("input,textarea,select,[contenteditable],[role=dialog]"))
    )
      return;
    const url = event.clipboardData?.getData("text/plain")?.trim();
    if (!url || url.length > 8192 || !/^https?:\/\/[^\s]+$/iu.test(url)) return;
    event.preventDefault();
    void write(() => placing.addLink(url));
  }
  function fieldKey(event: KeyboardEvent) {
    if (
      event.key !== "/" ||
      event.defaultPrevented ||
      event.metaKey ||
      event.ctrlKey ||
      event.altKey ||
      lifted ||
      startSheet ||
      pane ||
      takeover ||
      addOpen
    )
      return;
    if (
      event.target instanceof Element &&
      event.target.closest("input,textarea,select,[contenteditable],[role=dialog]")
    )
      return;
    event.preventDefault();
    (onfield ?? focusAgent)();
  }
  /** One of the person's own notes, placed on the canvas as it is. */
  async function placeNote(id: string) {
    const reference = { kind: "resource" as const, resource: id };
    const area = await ensureArea();
    if (
      area &&
      (await write(() =>
        placing.place(reference, "note", clearSpot(null, NOTE_SIZE), NOTE_SIZE, area),
      ))
    )
      addOpen = false;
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

  function showAnswer() {
    const stage = stages.findLast((entry) => entry.objective === objectiveSession?.selected);
    if (!stage) return;
    addOpen = false;
    void canvasRef?.focusCard(
      stage.reply?.id ?? stage.objects.find((object) => stage.targets[object.id])?.id ?? stage.card,
    );
  }
  const composerObjective = $derived(
    stages.findLast((run) => run.live)?.objective ??
      (!session.desk && runningObjective ? objectiveSession?.selected : null),
  );
  let blockSaveFailed = $state(false);
  async function send() {
    if (!aiEnabled || !agentEnabled) return m.desk_agent_refused_ai_off();
    const text = session.composer.trim();
    if (!text || busy || sending || !inScope()) return null;
    if (!snapshot) return m.desk_agent_refused_busy();
    const requestedFocus = deskStage.focus;
    const target = session.objectiveSubmission ? null : composerObjective;
    const near = session.desk ? placingCentre() : null;
    sending = true;
    try {
      blockSaveFailed = !(await owned.flushAll());
      if (blockSaveFailed || !inScope() || requestedFocus !== deskStage.focus)
        return m.desk_agent_refused_busy();
      const selectedContext = contextSel;
      if (target) {
        const current = workSession(session.profile);
        objectiveSession = current;
        const context = selectedContext;
        const submitted = await session.prepareComposer();
        if (!submitted || !inScope() || submitted.text.trim() !== text)
          return m.desk_agent_refused_busy();
        await current.start();
        if (current.projection?.work.id !== target && !(await current.open(target)))
          return m.work_request_failed();
        if (
          !inScope() ||
          requestedFocus !== deskStage.focus ||
          current.projection?.work.id !== target
        )
          return m.work_request_failed();
        openTabs = false;
        const accepted = activeExecution
          ? await current.steer(text)
          : await current.continueWith(text, context, { desk: session.desk });
        if (!accepted) return m.work_request_failed();
        if (inScope()) await session.clearComposer(submitted);
        return null;
      }
      const area = await ensureArea(text);
      if (!area) return m.desk_save_failed();
      return (await createObjective(near, area, selectedContext)) ? null : m.work_request_failed();
    } finally {
      sending = false;
    }
  }
  async function createObjective(
    near: CanvasPosition | null,
    area: string,
    selectedContext: typeof contextSel,
  ): Promise<boolean> {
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
      context: selectedContext,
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
          const spot = freeSpot(near, size, taken(null, false));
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
            area,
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
      current.folders =
        session.snapshot?.elements.flatMap((e) =>
          e.area === area && e.reference.kind === "folder" ? [e.reference.path] : [],
        ) ?? [];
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
  function checkpoint(view: CanvasView) {
    camera = view.viewport ?? camera;
    onviewport?.(view.viewport);
    if (!snapshot || session.loading || folding) return;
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
    const previous = session.viewDraft?.view ?? session.snapshot!.view;
    const placements = viewPlacements(snapshot, view, stages, moved, groups).filter((place) => {
      const element = snapshot.elements.find((e) => e.id === place.element);
      return (
        element &&
        !["objective", "search"].includes(element.reference.kind) &&
        !!view.positions[element.id]
      );
    });
    const changed = new Set(placements.map((p) => p.element));
    const next = {
      ...previous,
      x: Math.round(view.viewport.x),
      y: Math.round(view.viewport.y),
      zoom_milli: Math.round(view.viewport.zoom * 1000),
      placements: [...previous.placements.filter((p) => !changed.has(p.element)), ...placements],
    };
    if (JSON.stringify({ ...next, revision: "" }) !== JSON.stringify({ ...previous, revision: "" }))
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

  async function selectionAction(action: "task" | "ask" | "remove", ids: string[]) {
    const members = ids.flatMap((id) => {
      const element = snapshot?.elements.find(
        (e) =>
          e.id === id ||
          (e.reference.kind === "search" && searchGroupId(e.reference.search) === id),
      );
      return element ? [element.id] : [];
    });
    if (action === "ask") {
      focusAgent();
      return;
    }
    if (!members.length) return;
    if (action === "remove") {
      await removeItems(members);
      return;
    }
    const created = await deskTasks.create({
      title: clipText(items.find((i) => i.id === ids[0])?.title || m.desk_task_untitled(), 80),
      select: false,
    });
    if (!created) {
      failed(() => selectionAction(action, ids).then(() => true));
      return;
    }
    async function assign() {
      for (const element of members)
        if (!(await session.edit({ kind: "assign_area", element, area: created!.area })))
          return false;
      deskStage.focusTask(created!.area);
      return true;
    }
    await write(assign);
  }
  // Saving is silent; only a write that did not land says so.
  const troubled = $derived(
    !!session.failure ||
      placing.folderRefused ||
      session.delivery === "unknown" ||
      session.delivery === "conflict" ||
      session.delivery === "rejected",
  );
  let revealed = 0;
  $effect(() => {
    const next = revealSearch;
    const canvas = canvasRef;
    if (
      !next ||
      !canvas ||
      next.serial === revealed ||
      !groups.some((group) => group.id === searchGroupId(next.search))
    )
      return;
    if (canvas.revealSearch(searchGroupId(next.search))) revealed = next.serial;
  });
  $effect(() => {
    const canvas = canvasRef;
    if (!canvas) return;
    onfocusstop?.(canvas.focusStop);
    const report = oncanvasready;
    report?.(() => {
      if (canvasRef !== canvas) return;
      if (task) canvas.focusStop("task-head");
      else if (firstSearch) canvas.focusStop(firstSearch);
      else if (items[0]) canvas.focusCard(items[0].id);
    });
    return () => report?.(null);
  });
  $effect(() => {
    const box = bounds(taken(null));
    onwork?.(box);
  });
  async function placeSearch(id: string, position: CanvasPosition) {
    if (area) return;
    const group = groups.find((g) => g.id === id);
    if (group)
      await write(
        async () => (await session.flushView()) && (await group.place(position.x, position.y)),
      );
  }
  // A different project on the canvas starts with nothing lifted or open over it.
  let revealSerial = -1;
  $effect(() => {
    const next = revealSearch;
    const current = session.snapshot;
    if (!next || !current || next.serial === revealSerial) return;
    const element = current.elements.find(
      (e) => e.reference.kind === "search" && e.reference.search === next.search,
    );
    revealSerial = next.serial;
    const dest = untrack(() => area);
    if (!element) {
      if (next.fresh)
        void write(async () => {
          if (
            !(await session.edit({
              kind: "add",
              reference: { kind: "search", search: next.search },
              area: dest,
            }))
          )
            return false;
          if (!dest && !deskStage.focus) deskStage.focusSearch(next.search);
          return true;
        });
      else deskStage.focusSearch(next.search);
      return;
    }
    if (next.fresh && dest && !element.area)
      void write(() => session.edit({ kind: "assign_area", element: element.id, area: dest }));
    else if (element.area) deskStage.focusTask(element.area);
    else deskStage.focusSearch(element.id);
  });
  let shownProject: string | undefined;
  $effect(() => {
    const id = snapshot?.id;
    untrack(() => {
      if (shownProject !== undefined && id !== shownProject) {
        inspected = null;
        requestPlacement = undefined;
        sentFromDesk = null;
        lifted = null;
        addOpen = false;
      }
      shownProject = id;
    });
  });
  let notice = $state.raw<{ text: string; label: string; action: () => void } | null>(null);
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  function failed(retry: () => Promise<boolean>, full = false) {
    clearTimeout(noticeTimer);
    notice = {
      text: full ? m.desk_full() : m.desk_save_failed(),
      label: m.surface_retry(),
      action: () => void write(retry),
    };
    noticeTimer = setTimeout(() => (notice = null), 6000);
  }
  async function write(operation: () => Promise<boolean>) {
    const previous = notice;
    try {
      if (await operation()) {
        if (notice === previous && notice?.label === m.surface_retry()) notice = null;
        return true;
      }
    } catch {
      /* Native refusal and transport loss have the same recovery. */
    }
    failed(operation);
    return false;
  }
  $effect(() => {
    if (troubled || blockSaveFailed || owned.failed)
      untrack(() =>
        failed(async () => {
          if (session.delivery === "unknown") return session.retry();
          blockSaveFailed = !(await owned.flushAll());
          return (await session.refresh()) && !blockSaveFailed && !owned.failed;
        }),
      );
  });
  let pendingRemoval: { ids: string[]; name: string } | null = null;
  let removalTimer: ReturnType<typeof setTimeout> | undefined;
  let committing: Promise<boolean> | null = null;
  async function commitRemoval() {
    if (committing) return committing;
    const pending = pendingRemoval;
    if (!pending) return true;
    clearTimeout(removalTimer);
    pendingRemoval = null;
    notice = null;
    committing = (async () => {
      for (const [index, id] of pending.ids.entries()) {
        if (
          session.snapshot?.elements.some((e) => e.id === id) &&
          !(await session.edit({ kind: "remove", element: id }))
        ) {
          for (const left of pending.ids.slice(index)) hidden.delete(left);
          failed(() => removeNow(pending.ids.slice(index)));
          return false;
        }
        hidden.delete(id);
      }
      return true;
    })();
    try {
      return await committing;
    } finally {
      committing = null;
    }
  }
  async function removeNow(ids: string[]) {
    for (const element of ids)
      if (
        session.snapshot?.elements.some((e) => e.id === element) &&
        !(await session.edit({ kind: "remove", element }))
      )
        return false;
    return true;
  }
  let removalQueue = Promise.resolve();
  function removeItems(ids: string[]) {
    removalQueue = removalQueue.then(() => offerRemoval(ids));
    return removalQueue;
  }
  async function offerRemoval(ids: string[]) {
    if (!(await commitRemoval())) return;
    const name = items.find((i) => i.id === ids[0])?.kind ?? m.desk_add_blocks();
    pendingRemoval = { ids, name };
    for (const id of ids) hidden.add(id);
    clearTimeout(noticeTimer);
    notice = {
      text: m.desk_removed({ name }),
      label: m.desk_undo(),
      action: () => {
        clearTimeout(removalTimer);
        pendingRemoval = null;
        for (const id of ids) hidden.delete(id);
        notice = null;
      },
    };
    removalTimer = setTimeout(() => void commitRemoval(), 6000);
  }
  const cleaning = new SvelteMap<string, Promise<boolean>>();
  function cleanEmpty(id: string) {
    const pending = cleaning.get(id);
    if (pending) return pending;
    const next = discardEmpty(id).finally(() => cleaning.delete(id));
    cleaning.set(id, next);
    return next;
  }
  async function fadeBlock(id: string) {
    const node =
      cardHost?.querySelector<HTMLElement>(
        `[data-id="${CSS.escape(id)}"] > :first-child:not(.svelte-flow__handle)`,
      ) ?? cardHost?.querySelector<HTMLElement>(`[data-id="${CSS.escape(id)}"] .node-root`);
    if (!node) return;
    const animation = node.animate(
      [{ opacity: 1 }, { opacity: 0, ...(reducedMotion() ? {} : { transform: "scale(.98)" }) }],
      { duration: duration("fast"), easing: easing("exit") },
    );
    await animation.finished.catch(() => {});
  }
  async function discardEmpty(id: string) {
    const entry = fresh.get(id);
    if (!entry) return true;
    const record = owned.get(entry.resource);
    if (!record || !emptyObject(record.data)) {
      fresh.delete(id);
      return true;
    }
    await fadeBlock(id);
    await owned.flush(entry.resource);
    if (owned.failed) {
      fresh.set(id, entry);
      failed(() => cleanEmpty(id));
      return false;
    }
    const latest = owned.get(entry.resource);
    if (!latest || !emptyObject(latest.data)) {
      fresh.delete(id);
      return true;
    }
    const element = session.snapshot?.elements.find((e) => e.id === id);
    if (element && !(await session.edit({ kind: "remove", element: id }))) {
      fresh.set(id, entry);
      failed(() => cleanEmpty(id));
      return false;
    }
    fresh.delete(id);
    const command = {
      version: 1,
      request_id: crypto.randomUUID(),
      intent: { kind: "trash" as const, id: latest.id, expected_revision: latest.revision },
    };
    return write(async () => {
      const reply = await commands.resourceCall(session.profile, { kind: "mutate", command });
      if (
        reply.profile !== session.profile ||
        reply.response.kind !== "applied" ||
        reply.response.request_id !== command.request_id
      )
        return false;
      await commands.resourceCall(session.profile, {
        kind: "acknowledge",
        request_id: command.request_id,
      });
      return true;
    });
  }
  function leaveBlock(e: FocusEvent) {
    const node = e.target instanceof Element && e.target.closest<HTMLElement>("[data-id]");
    const id = node && node.dataset.id;
    if (
      !id ||
      !fresh.has(id) ||
      (e.relatedTarget instanceof Node && node.contains(e.relatedTarget))
    )
      return;
    queueMicrotask(() => {
      if (!node.contains(document.activeElement)) void cleanEmpty(id);
    });
  }
  async function cleanFold(old: string) {
    const draft = noteDraft;
    if (draft?.area === old && !(await finishNote())) return;
    for (const [id, entry] of fresh) if (entry.area === old && !(await cleanEmpty(id))) return;
    const full = session.snapshot;
    if (
      full?.areas.find((a) => a.id === old)?.title === m.desk_task_untitled() &&
      !full.elements.some((e) => e.area === old) &&
      !sessions.tiles(session.profile, full.id).some((t) => t.area === old)
    )
      await write(() => deskTasks.remove(old));
  }
  onMount(() => {
    const close = registerCloseTask(async () => {
      await removalQueue;
      return (await finishNote()) && (await commitRemoval());
    });
    return () => {
      close();
      foldAnimation?.cancel();
      focusObserver?.disconnect();
      clearTimeout(noticeTimer);
      clearTimeout(removalTimer);
      void commitRemoval();
    };
  });
  function pauseOffscreen(line: SVGPathElement) {
    const stop = watchStill(line, (still) => {
      line.style.animationPlayState = still ? "paused" : "running";
    });
    return { destroy: stop };
  }
  function stageEnter(el: HTMLElement) {
    void tick().then(() => enterHead(el));
  }
  function enterHead(el: HTMLElement) {
    if (!el.isConnected) return;
    if (!task || reducedMotion()) return;
    const selector =
      '[data-task-row="' +
      CSS.escape(task.area) +
      '"],[data-task-card="' +
      CSS.escape(task.area) +
      '"]';
    const row = document.activeElement?.closest(selector) ?? document.querySelector(selector);
    const from = row?.getBoundingClientRect(),
      to = el.getBoundingClientRect();
    if (!from || !to.width || !from.width) return;
    el.animate(
      [
        {
          transformOrigin: "top left",
          transform: `translate(${from.x - to.x}px,${from.y - to.y}px) scale(${from.width / to.width},${from.height / to.height})`,
          opacity: 0.4,
        },
        { transformOrigin: "top left", transform: "none", opacity: 1 },
      ],
      { duration: duration("slow"), easing: easing("emphasized") },
    );
  }
  async function retryLane(run: (typeof stages)[number]) {
    const scope = workSession(session.profile);
    await scope.start();
    if (!(await scope.open(run.objective)) || !inScope()) return false;
    return scope.continueWith(run.request, undefined, { desk: session.desk });
  }
</script>

{#snippet requestExtras(id: string)}
  {#if related.get(id)?.length}<button
      class="uses nodrag"
      onpointerenter={() => (highlighted = id)}
      onpointerleave={() => (highlighted = null)}
      onfocus={() => (highlighted = id)}
      onblur={() => (highlighted = null)}>{m.desk_uses({ count: related.get(id)!.length })}</button
    >{/if}
  {#if objectiveSession && stages.findLast((run) => run.objective === objectiveSession?.selected)?.card === id && activeExecution}<div
      class="inline-line nodrag nopan"
    >
      {@render agentLine()}
    </div>{/if}
{/snippet}
{#snippet stageFace(id: string)}
  {#if id === "task-head" && task}<div use:stageEnter>
      <TaskHead
        {task}
        empty={!snapshot?.elements.length && !tiles.length && !noteDraft}
        ondue={openTask}
        onwrite={(op) => void write(op)}
        onreturnfocus={() => canvasRef?.returnFocus()}
      />
    </div>
    {#if points.length}<svg class="trunk" aria-hidden="true"
        ><path d={trunk} />{#each lanes.filter((l) => l.live) as lane (lane.id)}<svg
            x={12}
            y={lane.top + 10}
            width={30}
            height={4}><path use:pauseOffscreen class="live-branch" d="M -12,2 h54" /></svg
          >{/each}</svg
      >{/if}
  {:else if id === "draft-note"}<textarea
      class="draft-note nodrag nopan"
      aria-label={m.work_block_note()}
      bind:value={noteText}
      onblur={() => void finishNote()}></textarea>
  {:else if id.startsWith("chip:")}{@const lane = laneById.get(id.slice(5))}{#if lane}<LaneChip
        {id}
        text={lane.text}
        at={lane.at}
        agent={lane.content.kind === "session"
          ? lane.content.tile.agent
          : lane.content.kind === "run"
            ? "zephium"
            : null}
        summary={lane.content.kind === "search"
          ? m.work_part_results({ count: lane.content.group.results ?? 0 })
          : lane.content.kind === "run"
            ? (stageMade(lane.content.run)[0]?.title ?? "")
            : (lane.content.tile.tail.at(-1)?.text ?? "")}
        expand={() => opened.add(lane.id)}
      />{/if}
  {:else if id.startsWith("fold:")}<button
      class="fold nodrag"
      onclick={() => opened.delete(id.slice(5))}>{m.desk_fold()}</button
    >
  {:else if id.startsWith("failure:")}{@const lane = laneById.get(
      id.slice(8),
    )}{#if lane?.content.kind === "run"}{@const run = lane.content.run}{@const last = projections
        .get(run.objective)
        ?.executions.find((e) => e.id === run.executions.at(-1))}
      <section class="failure">
        <strong>{m.desk_run_failed()}</strong>{#if last}<p>
            {clipText(
              endingNote(last) ??
                endingFault(last)?.replaceAll("_", " ") ??
                m.work_request_failed(),
              60,
            )}
          </p>{/if}<Button size="compact" onclick={() => void write(() => retryLane(run))}
          >{m.surface_retry()}</Button
        ><Button size="compact" onclick={() => lift(run.card)}>{m.work_board_details()}</Button>
      </section>{/if}
  {:else if id.startsWith("session:")}{@const tile = tiles.find(
      (t) => "session:" + t.id === id,
    )}{#if tile}<div data-card-id={id}>
        <SessionTile {tile} onopen={() => lift(id)} onfailure={failed} />
      </div>{/if}
  {:else}{@const lane = laneById.get(id)}{#if lane?.content.kind === "session"}<div
        class="session-request"
        data-canvas-stop={id}
        tabindex="-1"
      >
        {lane.text}
      </div>
      <svg class="trunk" aria-hidden="true"><path d="M 326,12 H 410" /></svg>{/if}{/if}
{/snippet}

{#snippet attachPanel(
  close = () => {
    addOpen = false;
  },
)}<AttachPanel
    bind:kind={attachKind}
    {busy}
    folderPending={placing.folderPending}
    onaddlink={(raw: string) =>
      placing.addLink(raw).then((placed) => {
        if (placed) close();
        return placed;
      })}
    onaddfolder={(path: string) =>
      placing.addFolder(path).then((placed) => {
        if (placed) close();
        return placed;
      })}
    onchoosefolder={() =>
      void placing.chooseFolder().then((placed) => {
        if (placed) close();
      })}
    >{#snippet picker()}<WorkTabPicker
        {tabs}
        {openTabs}
        onopentabs={(on: boolean) => (openTabs = on)}
        {spaceName}
        {currentTabId}
        attachedTabIds={attachedTabs}
        pending={objectivePending || session.pending?.kind === "command"}
        onattach={(ids) => void attach(ids).then((placed) => placed && close())}
        onopen={(id) => openPane({ kind: "tab", id }, null)}
        {onnewtab}
      />{/snippet}{#snippet media(kind: "document" | "image")}<WorkMediaPicker
        profile={session.profile}
        {kind}
        attachedIds={snapshot?.elements.flatMap((element) =>
          element.reference.kind === "resource" ? [element.reference.resource] : [],
        ) ?? []}
        pending={busy}
        onattach={(ids) => void attachResources(ids).then((placed) => placed && close())}
      />{/snippet}</AttachPanel
  >{/snippet}
{#snippet notesList(back: () => void)}{#if notes}<NotePanel
      {notes}
      placed={snapshot?.elements.flatMap((element) =>
        element.reference.kind === "resource" ? [element.reference.resource] : [],
      ) ?? []}
      {busy}
      oncreate={() => {
        addOpen = false;
        void createNote();
      }}
      onpick={(id) => void placeNote(id)}
      onback={back}
    />{/if}{/snippet}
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
          addOpen = false;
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
        onshowanswer={showAnswer}
        onwaitingpage={(card: string) => {
          addOpen = false;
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
{#snippet composerAttach(close: () => void)}{@render attachPanel(close)}{/snippet}
{#snippet composerChips()}
  <div class="agent-tools">
    {#if contextSel?.items.length}
      <ContextManifest
        profile={session.profile}
        selection={contextSel}
        purpose="agent"
        opens="down"
      />
    {/if}
    {#if openTabs}<OpenTabsChip
        disabled={objectivePending || !!session.objectiveSubmission}
        onremove={() => (openTabs = false)}
      />{/if}
  </div>
{/snippet}
{#snippet composerModel()}
  <div class="agent-tools">
    {#await loadModels() then picker}<picker.default profile={session.profile} />{/await}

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
<svelte:window onpaste={paste} onbeforeunload={abandonTakeover} onkeydown={fieldKey} />
<div class="environment" onfocusout={leaveBlock}>
  <div class="canvas-card" bind:this={cardHost} inert={!!folding}>
    {#if snapshot && focus}{#key area ?? (focus.kind === "search" ? focus.element : snapshot.id)}
        <LazyView
          loader={loadCanvas}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(Canvas)}<Canvas
              {items}
              {links}
              {pictures}
              initialView={canvasView && {
                ...canvasView,
                viewport: area ? cameras.get(area) : undefined,
              }}
              poi={stagePOI}
              onToday={() => deskStage.showToday()}
              {authoritative}
              deskLayout={!!session.desk}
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
              fitBottomInset={72}
              fitTopInset={insetTop}
              {keyboard}
              onsearchmove={(id: string, position: CanvasPosition) =>
                void placeSearch(id, position)}
              deskFrame
              still={!!lifted || !!pane || !!takeover}
              {stageSessions}
              {startedSession}
              sessionBlocked={!!startSheet || !!folding}
              onsessionplace={placeSession}
              onsessionready={(id) => void openStartedSession(id)}
              oninspect={(id: string) => (inspected = id)}
              onopen={openLift}
              onopenlink={openCitation}
              onselectionchange={(ids: string[]) => {
                selectedIds = ids.filter((id) => authoritative.has(id));

                if (!ids.length) inspected = null;
              }}
              onselectionaction={(action, ids) => void selectionAction(action, ids)}
              onevidence={(id: string, source: EvidenceReference) => void openResult(id, source)}
              onaction={(id: string, action?: string) => {
                if (action === "remove") {
                  void removeItems([id]);
                  return;
                }
                if (action === "choose" || action === "unchoose") {
                  void write(() =>
                    session.edit(
                      action === "choose"
                        ? { kind: "decide", element: id, choice: m.work_env_chosen() }
                        : { kind: "undecide", element: id },
                    ),
                  );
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
      {/key}{/if}
    {#if putClear}<div class="toast" role="status">{m.work_env_put_clear()}</div>{/if}
  </div>
  {#if reviewed && cardBounds && !pane && !takeover}
    <Lift
      origin={null}
      source={null}
      bounds={cardBounds}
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
    </Lift>
  {:else if startSheet && sessions.source}
    {#key startSheet}
      <LazyView
        loader={loadSessionStart}
        loadingLabel={m.surface_loading()}
        failureLabel={m.surface_render_failed()}
        retryLabel={m.surface_retry()}
        >{#snippet children(Start)}<Start
            profile={session.profile}
            space={session.space}
            {...startSheet!}
            onclose={() => (startSheet = null)}
            onstarted={(id) => {
              startSheet = null;
              pendingSession = id;
            }}
          />{/snippet}</LazyView
      >
    {/key}
  {:else if liftedTile && lifted && sessions.source && cardBounds}
    <Lift
      bind:this={liftRef}
      origin={lifted.origin}
      source={lifted.id}
      bounds={cardBounds}
      preferred={{ width: 1040, height: cardBounds.height - insetTop - 24 }}
      hug={false}
      flush
      title={liftedTile.title}
      onclose={() => (lifted = null)}
    >
      <LazyView
        loader={loadSessionView}
        loadingLabel={m.surface_loading()}
        failureLabel={m.surface_render_failed()}
        retryLabel={m.surface_retry()}
        >{#snippet children(View)}<View
            profile={session.profile}
            session={liftedTile!.id}
            taskTitle={session.snapshot?.areas.find(({ id }) => id === liftedTile!.area)?.title}
            insetTop={0}
            onclose={() => liftRef?.close()}
          />{/snippet}</LazyView
      >
    </Lift>
  {:else if lifted && cardBounds}
    <Lift
      bind:this={liftRef}
      origin={lifted.origin}
      source={lifted.id || null}
      bounds={cardBounds}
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
          <LiftHeader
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
          <LiftHeader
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
          </LiftHeader>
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
          <LiftHeader
            kind={liftedItem?.kind ?? m.work_env_folder()}
            title={liftedItem?.title ?? ""}
            meta={homePath(folder)}
            icon={FolderAddIcon}
          >
            {#snippet actions()}<Button size="compact" onclick={() => placing.reveal(folder)}
                >{m.work_env_reveal()}</Button
              >{/snippet}
          </LiftHeader>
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
          <LiftHeader
            kind={objectLabel(liftedObject.kind)}
            meta={objectMeta(liftedObject)}
            icon={objectIcon(liftedObject.kind)}
            primary={liftedItem ? resultAction(liftedItem.id) : undefined}
          >
            {#snippet actions()}{#if named}<Button size="compact" onclick={() => askAbout(named)}
                  >{m.work_lift_ask()}</Button
                >{/if}{/snippet}
          </LiftHeader>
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
          {:else}<LiftHeader kind={liftedItem.kind} title={liftedItem.title} />{/if}
        </div>
      {:else if liftedItem}
        <div class="lift-body lift-plain">
          <LiftHeader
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
    </Lift>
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
  <div class="bar-dock" bind:clientHeight={dockHeight}>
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
    {#if notice}<div role="status" class="toast">
        {notice.text}<button onclick={notice.action}>{notice.label}</button>
      </div>{/if}
    <Capsule
      today={!focus}
      zoom={camera?.zoom ?? 1}
      {busy}
      bind:open={addOpen}
      onzoom={() => canvasRef?.resetZoom()}
      onnew={() => void newTask(m.desk_task_untitled(), true)}
      onblock={(kind) => void createBlock(kind)}
      onagent={startAgent}
      onkind={(kind) => (attachKind = kind)}
      attach={attachPanel}
      notes={notesList}
    />
  </div>
</div>

<style>
  .trunk {
    position: absolute;
    inset: 0;
    width: 1px;
    height: 1px;
    overflow: visible;
    pointer-events: none;
    fill: none;
    stroke: var(--color-line);
    stroke-width: 1.25;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .live-branch {
    stroke: var(--color-line-live);
    stroke-dasharray: 4 8;
    animation: flow var(--motion-slow) linear infinite;
  }

  @media (prefers-reduced-motion: reduce) {
    .live-branch {
      animation: none;
    }
  }

  @keyframes flow {
    to {
      transform: translateX(12px);
    }
  }

  .session-request,
  .draft-note,
  .failure {
    box-sizing: border-box;
    width: 100%;
    padding: 12px;
    border: 0;
    border-radius: var(--radius-card);
    background: var(--color-card);
    box-shadow: var(--shadow-card);
    color: var(--color-text);
    overflow-wrap: anywhere;
  }

  .session-request {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .draft-note {
    height: 100%;
    resize: none;
    font: inherit;
  }

  .failure strong {
    font-size: var(--text-card-title);
    font-weight: 650;
  }

  .failure p {
    color: var(--color-muted);
  }

  .fold,
  .uses,
  .toast button {
    border: 0;
    border-radius: var(--radius-row);
    color: var(--color-muted);
    background: var(--color-tile);
    font: inherit;
    font-size: var(--text-caption);
  }

  .inline-line {
    width: 320px;
  }

  .toast {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    background: var(--color-float);
    color: var(--color-text);
    border-radius: var(--radius-control);
    box-shadow: var(--shadow-float);
  }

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

  .agent-tools {
    display: flex;
    align-items: center;
    gap: 2px;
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
</style>
