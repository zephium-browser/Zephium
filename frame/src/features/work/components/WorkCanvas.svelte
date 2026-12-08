<script lang="ts" module>
  /** Where the person left each desk in this run: one they come back to opens there again. */
  const left: string[] = [];
  /** The zoom the person had picked on each desk they left, by where they left it. */
  const chosenAt: Record<string, number> = {};
  const leftKey = (view: { x: number; y: number; zoom: number }) =>
    `${Math.round(view.x)},${Math.round(view.y)},${Math.round(view.zoom * 1000)}`;
</script>

<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { CanvasHost, type CanvasCamera, type CanvasKeyboard } from "$shared/canvas/host";
  import { pointerTool as currentTool, setPointerTool } from "../lib/pointer-tool.svelte";
  const pointerTool = $derived(currentTool());
  import { type Edge } from "@xyflow/svelte";
  import { Background, NodeToolbar, Position, SelectionMode } from "@xyflow/svelte";
  import { untrack, setContext, tick } from "svelte";
  import { fade } from "svelte/transition";
  import Icon from "$shared/ui/Icon";
  import { Navigation03Icon } from "../lib/icons";
  import type { OwnedData } from "../lib/board/types";
  import {
    canvasInspection,
    canvasResize,
    canvasAction,
    canvasEvidence,
    canvasFocusResult,
    canvasOpen,
    canvasOpenLink,
    canvasAreas,
    canvasPictures,
    canvasAreaActions,
    canvasArrival,
    canvasProbe,
    canvasBoard,
    canvasWork,
    type BoardActions,
    type DraftReview,
  } from "../lib/canvas-context";
  import CanvasNode from "./CanvasNode.svelte";
  import AreaNode from "./AreaNode.svelte";
  import AgentAnchor from "./AgentAnchor.svelte";
  import WorkEdge from "./WorkEdge.svelte";
  import AgentCable from "./agents/AgentCable.svelte";
  import {
    actualSize,
    arrivals,
    bounds,
    cameraAuthority,
    centreOn,
    fitContent,
    fitZoom,
    frameArrival,
    frameMoment,
    frameRun,
    frameSpan,
    OPENING,
    READ,
    readZoom,
    reveal,
    shows,
    stepZoom,
    toCanvas,
    toScreen,
    type Rect,
    zoomAt,
    zoomGestures,
    zoomKeyDirection,
  } from "$shared/canvas";
  import {
    followMove,
    glideMs,
    settleMove,
    ZoomLevel,
    type CameraMove,
    type CameraView,
  } from "$shared/canvas/capabilities";
  import { keymap } from "$domain/keymap";
  import { uiCommands } from "$domain/ui-commands";
  import { acceleratorFrom } from "$shared/lib/accelerator";
  import { duration, reducedMotion } from "$shared/lib/motion";
  import { IS_MAC } from "$shared/platform";
  import SelectionBar from "./SelectionBar.svelte";
  import {
    alignTo,
    arrange,
    fitArea,
    moveTo,
    selectedPlacements,
    type Alignment,
    type Arrangement,
  } from "../lib/selection";
  import {
    reconcileNodes,
    applyRemoteView,
    absolutePosition,
    containingArea,
    defaultSize,
    isAgentNode,
    isAreaNode,
    isItemNode,
    nodesBounds,
    sanitizeScene,
    validScene,
    validViewport,
    relationLinks,
    restLink,
    type CanvasArea,
    type CanvasItem,
    type CanvasLink,
    type CanvasPosition,
    type CanvasSize,
    type CanvasView,
    type WorkNode,
  } from "../lib/canvas-model";
  import * as m from "$shared/i18n/messages";
  import type { EvidenceReference } from "$shared/ui/data/Artifact";
  import type { WorkRuntimeProjection } from "$shared/ipc/bindings";
  let {
    items,
    links,
    areas = [],
    pictures = new Map(),
    initialView,
    remoteView,
    viewRevision,
    onviewport,
    oncamerasettle,
    onzooming,
    authoritative,
    fitBottomInset = 0,
    keyboard,
    onsearchmove,
    deskFrame = false,
    deskLayout = false,
    deskRun,
    fitTopInset = 0,
    home,
    still = false,
    virtualizeFrom = 24,
    oninspect,
    onopen,
    onopenlink,
    onaction,
    onevidence,
    onviewchange,
    onselectionchange,
    onareachange,
    onselectionaction,
    onareaedit,
    onmoved,
    placeDrop,
    board,
    work,
    onprobe,
    expose,
  }: {
    items: readonly CanvasItem[];
    links: readonly CanvasLink[];
    areas?: readonly CanvasArea[];
    /** The admitted picture of each subject, by merge key. */
    pictures?: ReadonlyMap<string, { profile: string; digest: string }>;
    /** Without a camera, the canvas opens on its home run. */
    initialView?: Omit<CanvasView, "viewport"> & { viewport?: CanvasView["viewport"] };
    remoteView?: { sequence: number; revision: string; view: CanvasView };
    viewRevision?: string;
    onviewport?: (view: CanvasView["viewport"], local: boolean) => void;
    oncamerasettle?: (view: CanvasView["viewport"], persist: boolean) => void;
    onzooming?: (visible: boolean) => void;
    authoritative: ReadonlySet<string>;
    fitBottomInset?: number;
    keyboard?: CanvasKeyboard;
    onsearchmove?: (id: string, position: CanvasPosition) => void;
    deskFrame?: boolean;
    deskLayout?: boolean;
    /**
     * The desk's open run: `box` when its work draws it (an agent request),
     * else the search drawn as the moment. Each new `serial` goes to it.
     */
    deskRun?: { serial: number; box: Rect | null; open: boolean; lead?: number; gap?: number };
    fitTopInset?: number;
    /** The run a canvas with no saved camera opens on: framed to its width, its result whole. */
    home?: { x: number; y: number; width: number };
    /** A lift, the pane or the takeover is open: the camera does not follow the agent. */
    still?: boolean;
    virtualizeFrom?: number;
    oninspect: (id: string) => void;
    onopen?: (id: string) => void;
    /** A prose link inside a result; opens through a native intent. */
    onopenlink?: (href: string) => void;
    onaction?: (id: string, action?: string) => void;
    onevidence?: (id: string, reference: EvidenceReference) => void;
    onviewchange?: (view: CanvasView, local: boolean) => void;
    onselectionchange?: (ids: string[]) => void;
    onareachange?: (id: string, area: string | null) => void;
    /** A selection bar action on the selected cards. */
    onselectionaction?: (action: "area" | "ask" | "move" | "remove", ids: string[]) => void;
    onareaedit?: (
      area: string,
      edit: { kind: "rename"; title: string } | { kind: "remove" },
    ) => void;
    /** The person dragged these cards to where they stand now. */
    onmoved?: (ids: string[]) => void;
    /**
     * Where a card the person dropped must stand instead, as its top-left, when
     * it landed somewhere it cannot stay; null, and it stays exactly where it was put.
     */
    placeDrop?: (id: string, rect: CanvasPosition & CanvasSize) => CanvasPosition | null;
    /** What a board's blocks ask of the canvas's owner. */
    board?: BoardActions;
    /** The runs behind the canvas, by objective, for a helper's own view of its part. */
    work?: (objective: string) => WorkRuntimeProjection | undefined;
    /** Asks native for the icon of an origin no tab has shown. */
    onprobe?: (origin: string) => void;
    expose?: (api: CanvasApi) => void;
  } = $props();
  setContext(canvasWork, (objective: string) => work?.(objective));
  setContext(canvasBoard, {
    measure: (id: string, width: number, open: boolean, height: number) =>
      board?.measure(id, width, open, height),
    toggle: (id: string) => board?.toggle(id),
    ask: (name: string) => board?.ask(name),
    choose: (element: string, chosen: boolean) => board?.choose(element, chosen),
    evidence: (reference: EvidenceReference) => board?.evidence(reference),
    entity: (element: string) => board?.entity(element),
    command: (record: string) => board?.command(record),
    page: (url: string) => board?.page(url),
    note: (id: string) => board?.note(id),
    compare: (id: string) => board?.compare?.(id),
    send: (id: string) => board?.send?.(id),
    siteContinuation: (id: string) => board?.siteContinuation?.(id),
    write: (id: string, markdown: string) => board?.write?.(id, markdown),
    drafted: (id: string) => board?.drafted?.(id),
    review: (id: string, review: DraftReview) => board?.review?.(id, review),
    edit: (id: string, change: (data: OwnedData) => OwnedData) => board?.edit?.(id, change),
  } satisfies BoardActions);
  /** Each origin is asked for once per canvas. */
  const probed: Record<string, true> = {};
  setContext(canvasProbe, (origin: string) => {
    if (probed[origin]) return;
    probed[origin] = true;
    onprobe?.(origin);
  });
  setContext(canvasEvidence, {
    get open() {
      return onevidence;
    },
  });
  setContext(canvasAction, (id: string, action?: string) => onaction?.(id, action));
  setContext(canvasOpenLink, (href: string) => onopenlink?.(href));
  setContext(canvasInspection, (id: string) => oninspect(id));
  setContext(canvasOpen, (id: string) => onopen?.(id));
  setContext(canvasAreas, {
    get list() {
      return areas;
    },
  });
  setContext(canvasPictures, {
    get map() {
      return pictures;
    },
  });
  let resizing = $state(false);
  setContext(canvasResize, (active: boolean) => {
    resizing = active;
    if (active) {
      authority.hold("resize");
      tookCamera();
    } else authority.release("resize");
  });
  let nodes = $state.raw<WorkNode[]>([]);
  let canvasWidth = $state(0);
  let canvasHeight = $state(0);
  let host = $state<HTMLDivElement>();
  const nodeFor = (id: string) => nodes.find((node) => node.id === id);
  const searchStops = $derived(
    new Map(
      nodes.flatMap((node) => {
        if (!isItemNode(node) || !node.data.search) return [];
        const at = absolutePosition(node, nodes);
        const { box, stops } = node.data.search;
        const offset = { x: at.x - box.x, y: at.y - box.y };
        return stops.map((id) => [id, offset] as const);
      }),
    ),
  );
  const canvasKeyboard = $derived(
    deskLayout && keyboard
      ? {
          ...keyboard,
          stops: () =>
            keyboard?.stops().map((stop) => {
              const offset = searchStops.get(stop.id);
              return offset
                ? {
                    ...stop,
                    rect: { ...stop.rect, x: stop.rect.x + offset.x, y: stop.rect.y + offset.y },
                  }
                : stop;
            }) ?? [],
        }
      : keyboard,
  );
  function center(id: string) {
    const node = nodeFor(id);
    if (!node) return;
    tookCamera();
    viewport = centreOn(
      { ...absolutePosition(node, nodes), width: node.width ?? 480, height: node.height ?? 360 },
      { width: canvasWidth, height: canvasHeight, top: fitTopInset, bottom: fitBottomInset },
      authority.chosen ?? 1,
    );
    publishView();
  }
  /** A map just asked for, framed again once its rows are born unless the person moves first. */
  let arriving = $state<string | null>(null);
  const deskRoom = () => ({
    width: canvasWidth,
    height: canvasHeight,
    top: fitTopInset,
    bottom: fitBottomInset,
  });
  /** Where a map is seen from as it arrives: its root at the start, its trunk across the middle. */
  function mapView(node: WorkNode) {
    if (!isItemNode(node) || !node.data.search) return null;
    const { box, head, map } = node.data.search;
    const at = absolutePosition(node, nodes);
    const drawn = map?.content ?? box;
    return frameArrival(
      {
        x: at.x + drawn.x - box.x,
        y: at.y + drawn.y - box.y,
        width: drawn.width,
        height: drawn.height,
      },
      { x: at.x + head.x - box.x, y: at.y + head.y - box.y + head.height / 2 },
      deskRoom(),
    );
  }
  /** The moment in front and its card on the spine, as drawn; null on a desk with no moment open. */
  function momentBoxes() {
    let moment: Rect | null = null;
    let card: Rect | null = null;
    for (const node of nodes) {
      if (!isItemNode(node) || node.hidden || !node.data.search?.focus) continue;
      const { box, map, focus } = node.data.search;
      const at = absolutePosition(node, nodes);
      const drawn = map?.content ?? box;
      const placed = {
        x: at.x + drawn.x - box.x,
        y: at.y + drawn.y - box.y,
        width: drawn.width,
        height: drawn.height,
      };
      if (focus === "card") card = placed;
      else moment = moment ? bounds([moment, placed]) : placed;
    }
    return moment ? { moment, card } : null;
  }
  /** The open run of a desk that has a flow, as it is drawn now. */
  function currentRun(): Rect | null {
    return deskRun ? (deskRun.box ?? momentBoxes()?.moment ?? null) : null;
  }
  /** The open run read from its start under the field, at the person's zoom or as near 100% as reads. */
  function runView(): CameraView | null {
    const run = currentRun();
    if (!run || !canvasWidth || !canvasHeight) return null;
    const room = deskRoom();
    return frameRun(run, room, readZoom(run, room, authority.chosen), deskRun?.lead, deskRun?.gap);
  }
  /** Where the desk rests: the moment in front centred, its card on the spine above it. */
  function momentView() {
    if (deskRun) return runView();
    const held = deskLayout ? momentBoxes() : null;
    return held && canvasWidth && canvasHeight
      ? frameMoment(held.moment, held.card, deskRoom())
      : null;
  }
  const inMoment = (node: WorkNode) => isItemNode(node) && node.data.search?.focus === "moment";
  /**
   * The moment's view for a search of it, when that view shows the search
   * whole: a thread grown past the room frames from its start, and a
   * follow-up at its end would arrive out of sight.
   */
  function arrivalMoment(node: WorkNode) {
    const moment = inMoment(node) ? momentView() : null;
    if (!moment || !isItemNode(node) || !node.data.search) return moment;
    const { box, map } = node.data.search;
    const at = absolutePosition(node, nodes);
    const drawn = map?.content ?? box;
    const left = (at.x + drawn.x - box.x) * moment.zoom + moment.x;
    const top = (at.y + drawn.y - box.y) * moment.zoom + moment.y;
    const shows =
      left >= 0 &&
      top >= fitTopInset &&
      left + drawn.width * moment.zoom <= canvasWidth &&
      top + drawn.height * moment.zoom <= canvasHeight - fitBottomInset;
    return shows ? moment : null;
  }
  function frameMap(node: WorkNode, ms: number) {
    const moment = arrivalMoment(node);
    const view = moment ?? mapView(node);
    if (!view) return;
    glide({ view, ms: reducedMotion() ? 0 : ms }, moment ? undefined : trunkOf(node, view));
  }
  /** Where a map's root meets its trunk, on screen, as `view` shows it. */
  function trunkOf(node: WorkNode, view: CameraView) {
    if (!isItemNode(node) || !node.data.search) return undefined;
    const { box, head } = node.data.search;
    const at = absolutePosition(node, nodes);
    return {
      x: (at.x + head.x - box.x) * view.zoom + view.x,
      y: (at.y + head.y - box.y + head.height / 2) * view.zoom + view.y,
    };
  }
  /** The room a node takes on the canvas; a map by all it draws. */
  function nodeBox(node: WorkNode): Rect {
    const at = absolutePosition(node, nodes);
    const search = isItemNode(node) ? node.data.search : undefined;
    if (search) {
      const drawn = search.map?.content ?? search.box;
      return {
        x: at.x + drawn.x - search.box.x,
        y: at.y + drawn.y - search.box.y,
        width: drawn.width,
        height: drawn.height,
      };
    }
    const width = node.width ?? node.measured?.width ?? 280;
    const height = node.height ?? node.measured?.height ?? 160;
    return { ...at, width, height };
  }
  /** What is drawn on the canvas, each thing by the room it takes. */
  function contentBoxes() {
    return nodes.flatMap((node) => (isItemNode(node) && !node.hidden ? [nodeBox(node)] : []));
  }
  /**
   * Where a desk opens: all it holds when that still reads, else the map
   * open on it, else its newest run; never where the last fit left it.
   */
  function openingView() {
    const moment = momentView();
    if (moment) return moment;
    const all = bounds(contentBoxes());
    if (!all || !canvasWidth || !canvasHeight) return null;
    const room = deskRoom();
    if (fitZoom(all, room) >= OPENING.least) return fitContent(all, room, OPENING.least);
    const maps = nodes.filter((node) => isItemNode(node) && node.data.search?.map);
    const map = maps.length === 1 ? mapView(maps[0]!) : null;
    if (map) return map;
    return home ? framing(home) : fitContent(all, room, OPENING.least);
  }
  $effect(() => {
    const id = arriving;
    const node = id ? nodes.find((one) => one.id === id) : undefined;
    const born = node && isItemNode(node) ? node.data.search?.map?.born : undefined;
    if (!node || !born) return;
    untrack(() => {
      arriving = null;
      if (!authority.local && !moving && !still) frameMap(node, duration("base"));
    });
  });
  /** A search asked for before the canvas could go to it: gone to once it can. */
  let pendingReveal = $state<string | null>(null);
  function revealSearch(id: string) {
    if (authority.local) return true;
    const node = nodeFor(id);
    if (!node || !isItemNode(node) || !node.data.search || !canvasWidth || !camera) {
      pendingReveal = id;
      return true;
    }
    pendingReveal = null;
    const { box, head, map } = node.data.search;
    const at = absolutePosition(node, nodes);
    const room = cameraRoom();
    following = false;
    homed = false;
    if (map) {
      frameMap(node, duration("page"));
      arriving = map.born ? null : id;
      return true;
    }
    // A chip asked open draws as its map a moment later; it is framed then.
    arriving = id;
    const moment = arrivalMoment(node);
    if (moment) {
      glide({ view: moment, ms: glideMs(reducedMotion(), duration("page")) });
      return true;
    }
    glide({
      view: centreOn(
        { ...head, x: at.x + head.x - box.x, y: at.y + head.y - box.y },
        { ...room, height: canvasHeight, bottom: fitBottomInset },
        cameraView().zoom,
      ),
      ms: glideMs(reducedMotion(), duration("page")),
    });
    return true;
  }
  // Saved blocks can finish loading and move a run while Fit is in flight.
  // Track the whole desk's bounds until this Fit settles or the person moves.
  let deskFit = $state.raw<{ target?: CameraView }>();
  $effect(() => {
    const fit = deskFit;
    if (!fit || !cameraReady || !canvasWidth || !canvasHeight) return;
    const all = bounds(contentBoxes());
    if (!all) return;
    const view = fitContent(all, deskRoom(), zoomRange.min);
    if (view.x === fit.target?.x && view.y === fit.target.y && view.zoom === fit.target.zoom)
      return;
    fit.target = view;
    untrack(() => steer(view, reducedMotion() ? 0 : duration("slow")));
  });
  /** Fit frames the selection, else everything. */
  function frameFit(): true {
    took++;
    authority.take(viewRevision);
    onzooming?.(true);
    following = true;
    homed = false;
    arriving = null;
    pendingReveal = null;
    // Fit takes in the selection, else the one open map, else everything, between the field and the island.
    const chosen = selectionBounds();
    const open = nodes.filter((node) => isItemNode(node) && node.data.search?.map);
    const map = !chosen && open.length === 1 ? open[0]! : null;
    deskFit = deskLayout && !chosen && !map ? {} : undefined;
    if (deskFit) return true;
    const all = chosen ?? (map ? null : bounds(contentBoxes()));
    const view = all ? fitContent(all, deskRoom(), zoomRange.min) : map && mapFit(map);
    if (view) steer(view, reducedMotion() ? 0 : duration("slow"));
    return true;
  }
  /** A map seen as it arrives when all it draws stands in the room that way; else all of it fitted. */
  function mapFit(node: WorkNode) {
    const view = mapView(node);
    const box = nodeBox(node);
    return view && !reveal(box, view, deskRoom(), 0)
      ? view
      : fitContent(box, deskRoom(), zoomRange.min);
  }
  setContext(canvasFocusResult, center);
  const HOME_SETTLE = 1500;
  /**
   * The view that holds a span of the canvas across its width: at 100% when
   * it fits, down to 50%; wider still, its right end stays in view, so a
   * run's result is never cut.
   */
  const framing = (rect: { x: number; y: number; width: number }) =>
    frameSpan(rect, { width: canvasWidth, top: fitTopInset });
  /**
   * A run that ends while the person follows it: the result's top comes into
   * view if it is not, with one pan at the zoom they have. Never a re-fit.
   */
  function settle(id: string, span?: number, request?: string, tries = 30) {
    if (authority.disposed || !following || still || authority.local) return;
    const node = nodeFor(id);
    // The answer lands a frame or two after its run ends: wait for it rather than for nothing.
    if (!node && tries > 0) {
      requestAnimationFrame(() => settle(id, span, request, tries - 1));
      return;
    }
    if (!node || !camera) return;
    homed = false;
    // A run that answered before its request was centred is centred with its answer instead.
    const uncentred = centring > 0;
    centring = 0;
    settled++;
    const pair = request && nodesBounds([request, id], nodes, 0);
    if (pair && canvasWidth && canvasHeight) {
      const room = {
        width: canvasWidth,
        height: canvasHeight,
        top: fitTopInset,
        bottom: fitBottomInset,
      };
      const inset = 24;
      const view = cameraView();
      // The answer is read at the zoom the person reads at: the camera pans to it, never away.
      const next = uncentred ? centreOn(pair, room, view.zoom) : reveal(pair, view, room, inset);
      if (next)
        glide(
          { view: next, ms: glideMs(reducedMotion(), duration("page")) },
          { x: pair.x * next.zoom + next.x, y: pair.y * next.zoom + next.y },
        );
      return;
    }
    const position = absolutePosition(node, nodes);
    const move = settleMove({
      view: cameraView(),
      room: cameraRoom(),
      result: {
        left: position.x,
        top: position.y,
        right: position.x + (span ?? node.width ?? 480),
        bottom: position.y + (node.height ?? node.measured?.height ?? 320),
      },
      following,
      reduced: reducedMotion(),
      base: duration("page"),
    });
    if (move) glide(move);
  }
  const restoredViewport = untrack(() => validViewport(initialView?.viewport));
  const zoomRange = { min: 0.2, max: 2 };
  let viewport = $state.raw(restoredViewport ?? { x: 0, y: 0, zoom: 1 });
  /**
   * A canvas with no saved camera stands on its home run, and keeps standing
   * there as the run's objects measure themselves, until the person moves. A
   * desk opens on its moment in front, unless the person left it elsewhere in this run.
   */
  let homed =
    !restoredViewport || (untrack(() => deskLayout) && !left.includes(leftKey(restoredViewport)));
  const authority = cameraAuthority(
    untrack(() => viewRevision),
    () => {
      deskFit = undefined;
      onzooming?.(false);
      if (oncamerasettle) oncamerasettle(viewport, true);
      else publishView();
    },
    zoomRange,
  );
  if (restoredViewport && !homed) {
    const zoom = chosenAt[leftKey(restoredViewport)];
    if (zoom !== undefined) authority.choose(zoom);
  }
  $effect(() => {
    untrack(() => {
      if (restoredViewport) oncamerasettle?.(restoredViewport, false);
    });
    return () => {
      authority.destroy();
      if (!deskLayout || homed) return;
      const key = leftKey(viewport);
      left.push(key);
      if (authority.chosen !== null) chosenAt[key] = authority.chosen;
      if (left.length > 64) delete chosenAt[left.shift()!];
    };
  });
  function reportCamera() {
    if (authority.local) authority.moved();
    onviewport?.(viewport, authority.local);
  }
  $effect.pre(() => {
    void viewport;
    untrack(reportCamera);
  });
  $effect(() => {
    const target = home;
    if (!homed || !canvasWidth) return;
    if (deskLayout) {
      if (!canvasHeight) return;
      if (deskRun?.open) {
        untrack(() => {
          homed = false;
          framed = { serial: runSerial, took, jump: true };
        });
        return;
      }
      void nodes;
      // A desk opens on its moment in front, held there while it measures itself.
      const moment = untrack(momentView);
      if (moment) {
        const at = untrack(() => viewport);
        if (at.x !== moment.x || at.y !== moment.y || at.zoom !== moment.zoom) {
          viewport = moment;
          // Where the desk stands is where what it adds lands; it is not saved.
          untrack(() => oncamerasettle?.(moment, false));
        }
        return;
      }
      if (restoredViewport) return;
      const opening = untrack(openingView);
      if (opening) {
        homed = false;
        viewport = opening;
      }
      return;
    }
    if (target) untrack(() => (viewport = framing(target)));
  });
  $effect(() => {
    const id = pendingReveal;
    if (!id || !cameraReady || !canvasWidth || !nodes.some((node) => node.id === id)) return;
    untrack(() => revealSearch(id));
  });
  // Homing lasts while the opened run measures itself, never through a run that goes on growing.
  $effect(() => {
    if (!homed || !canvasWidth) return;
    const settle = setTimeout(() => (homed = false), HOME_SETTLE);
    return () => clearTimeout(settle);
  });
  /**
   * The open run a new serial went to: the camera holds it, read from its
   * start under the field, while it grows, by pans at the zoom it was framed
   * at, until the person moves. Never a zoom of its own.
   */
  type Hold = { serial: number; took: number; zoom?: number; jump?: boolean };
  let framed = $state.raw<Hold | null>(null);
  let runSerial = untrack(() => deskRun?.serial ?? 0);
  $effect(() => {
    const serial = deskRun?.serial ?? 0;
    if (!deskRun || serial === runSerial || !cameraReady) return;
    runSerial = serial;
    untrack(() => {
      homed = false;
      following = true;
      arriving = null;
      pendingReveal = null;
      framed = { serial, took };
    });
  });
  $effect(() => {
    const hold = framed;
    if (!hold || !deskRun) return;
    void nodes;
    void deskRun.box;
    void canvasWidth;
    void canvasHeight;
    untrack(() => holdRun(hold));
  });
  function holdRun(hold: Hold) {
    if (took !== hold.took || still) return void (framed = null);
    if (authority.local || moving) return;
    const run = currentRun();
    if (!run || !canvasWidth || !canvasHeight) return;
    const room = deskRoom();
    const placed = hold.zoom !== undefined;
    const zoom = hold.zoom ?? readZoom(run, room, authority.chosen);
    hold.zoom = zoom;
    const target = frameRun(run, room, zoom, deskRun?.lead, deskRun?.gap);
    const view = cameraView();
    let x = target.x;
    if (placed && Math.abs(view.zoom - zoom) < 1e-4) {
      // Growing, the run keeps its start where it stood, moving left only to bring its end in,
      // never past where it is read from, and never so far that its stacks are cut at the edge.
      const start = run.x * zoom + view.x;
      const end = (run.x + run.width) * zoom + view.x;
      const least = run.x * zoom + target.x;
      const over = end - (room.width - READ.air);
      const kept = start - Math.max(0, Math.min(over, start - least));
      const reach = (deskRun?.lead ?? 0) * zoom;
      const whole = !reach || kept - reach >= 0 || kept - (deskRun?.gap ?? 0) * zoom <= 0;
      if (start >= least - 1 && start <= room.width / 2 && whole) x = view.x - (start - kept);
    }
    if (Math.abs(x - view.x) < 1 && Math.abs(target.y - view.y) < 1 && view.zoom === zoom) return;
    const ms =
      reducedMotion() || (hold.jump && !placed) ? 0 : placed ? duration("base") : duration("page");
    if (!camera || ms === 0) {
      viewport = { x, y: target.y, zoom };
      return;
    }
    aim = { x, y: target.y, zoom };
    camera.glide(aim, ms);
  }
  /** Back to the open run when it is out of view: the one pill the desk keeps. */
  const runAway = $derived.by(() => {
    if (!deskRun || !canvasWidth || !canvasHeight) return false;
    void nodes;
    const run = currentRun();
    return !!run && !shows(run, viewport, deskRoom());
  });
  function backToNow() {
    framed = { serial: runSerial, took };
  }
  // One bad card never hides the canvas: the scene is repaired, then guarded.
  const scene = $derived(sanitizeScene(items, links));
  let valid = $derived(validScene(scene.items, scene.links));
  const nodeTypes = { work: CanvasNode, area: AreaNode, agent: AgentAnchor };
  const edgeTypes = { work: WorkEdge, cable: AgentCable };
  let selection: string[] = [];
  let selectedIds = $state.raw<ReadonlySet<string>>(new Set());
  let hovered = $state<string | null>(null);
  /** Cards whose ties show: the selection and the card under the pointer. */
  const focused = $derived<ReadonlySet<string>>(
    hovered ? new Set([...selectedIds, hovered]) : selectedIds,
  );
  /** What arrived when: only what a live run adds after the canvas opened moves in. */
  const arrival = arrivals();
  setContext(canvasArrival, (id: string) => arrival.motion(id));
  const byId = $derived(new Map(scene.items.map((item) => [item.id, item])));
  const lit = $derived(relationLinks(scene.links, byId, focused));
  const title = (id: string) => byId.get(id)?.title ?? "";

  let edges = $derived.by<Edge[]>(() => {
    if (!valid) return [];
    arrival.see(scene.items);
    return scene.links.flatMap((link): Edge[] => {
      if (link.cable)
        return [
          {
            id: link.id,
            source: link.source,
            target: link.target,
            type: "cable",
            data: { cable: link.cable },
            deletable: false,
            selectable: false,
            focusable: false,
            class: "work-edge kind-cable",
            ariaLabel: m.desk_link_label({ from: link.cable.from, to: link.cable.to }),
          },
        ];
      if (link.hover && !focused.has(link.source) && !focused.has(link.target)) return [];
      const rest = restLink(link);
      if (!rest && !lit.has(link.id)) return [];
      return [
        {
          id: link.id,
          source: link.source,
          target: link.target,
          type: "work",
          data: {
            ...(link.route ? { route: link.route } : {}),
            tone:
              link.kind === "thread"
                ? "thread"
                : link.kind === "flow"
                  ? "flow"
                  : rest
                    ? "rest"
                    : "relation",
            ...(link.live ? { live: true } : {}),
          },
          deletable: false,
          selectable: false,
          focusable: false,
          class: `work-edge kind-${link.kind}`,
          ariaLabel:
            link.kind === "dependency" || rest
              ? m.work_env_dependency_label({
                  source: title(link.source),
                  target: title(link.target),
                })
              : link.label
                ? `${title(link.source)} ${link.label} ${title(link.target)}`
                : m.work_env_reference_label({
                    source: title(link.source),
                    target: title(link.target),
                  }),
        },
      ];
    });
  });
  /** The positions the last reconcile was given: a card follows only a place that moved. */
  let lastPositions: Readonly<Record<string, CanvasPosition>> = {};
  let lastSizes: Readonly<Record<string, CanvasSize>> = {};
  /** An agent whose run ended rests where it finished, then fades. */
  let resting: WorkNode[] = [];
  const REST_MS = 1200;
  function rest(previous: readonly WorkNode[], next: WorkNode[]): WorkNode[] {
    const ids = new Set(next.map((node) => node.id));
    resting = resting.filter((node) => !ids.has(node.id));
    for (const node of previous) {
      if (!isAgentNode(node) || ids.has(node.id) || resting.some((r) => r.id === node.id)) continue;
      const still = {
        ...node,
        data: { ...node.data, agent: { ...node.data.agent!, caption: undefined } },
        class: "resting",
      };
      resting.push(still);
      setTimeout(() => {
        resting = resting.map((r) => (r.id === node.id ? { ...r, class: "resting leaving" } : r));
        nodes = nodes.map((candidate) =>
          candidate.id === node.id ? { ...candidate, class: "resting leaving" } : candidate,
        );
        setTimeout(() => {
          resting = resting.filter((r) => r.id !== node.id);
          nodes = nodes.filter((candidate) => candidate.id !== node.id);
        }, duration("slow"));
      }, REST_MS);
    }
    if (!resting.length) return next;
    const kept = [...next, ...resting.filter((r) => !ids.has(r.id))];
    return kept.length === previous.length && kept.every((node, index) => node === previous[index])
      ? (previous as WorkNode[])
      : kept;
  }
  /** Cards the canvas moved itself glide there, then lose the class that let them. */
  const GLIDE = "settling";
  let glideTimer: ReturnType<typeof setTimeout> | undefined;
  const classes = (node: WorkNode) =>
    typeof node.class === "string" ? node.class.split(" ").filter(Boolean) : [];
  function glideCards(previous: readonly WorkNode[], next: WorkNode[]): WorkNode[] {
    const before = new Map(previous.map((node) => [node.id, node]));
    let moved = false;
    const glided = next.map((node) => {
      const was = before.get(node.id);
      if (
        !was ||
        !isItemNode(node) ||
        node.dragging ||
        classes(node).includes(GLIDE) ||
        (was.position.x === node.position.x && was.position.y === node.position.y)
      )
        return node;
      moved = true;
      return { ...node, class: [...classes(node), GLIDE].join(" ") };
    });
    if (!moved) return next;
    clearTimeout(glideTimer);
    glideTimer = setTimeout(
      () => {
        nodes = nodes.map((node) => {
          const names = classes(node);
          if (!names.includes(GLIDE)) return node;
          const kept = names.filter((name) => name !== GLIDE);
          return { ...node, class: kept.length ? kept.join(" ") : undefined };
        });
      },
      duration("slow") + 40,
    );
    return glided;
  }
  $effect(() => () => clearTimeout(glideTimer));
  $effect(() => {
    const next = scene.items;
    const grouping = areas;
    const ready = valid;
    const placed = initialView?.positions ?? {};
    const sizes = initialView?.sizes ?? {};
    nodes = untrack(() => {
      if (!ready) return [];
      arrival.see(next);
      const reconciled = reconcileNodes(
        nodes,
        next,
        placed,
        sizes,
        grouping,
        { ...initialView?.areas, ...pendingAreas },
        lastPositions,
        deskLayout ? lastSizes : undefined,
      );
      lastPositions = placed;
      lastSizes = sizes;
      return rest(nodes, glideCards(nodes, reconciled));
    });
  });
  let publishedPositions = "";
  const positionKey = (list: WorkNode[]) =>
    JSON.stringify(
      list
        .filter((node) => isItemNode(node) || isAreaNode(node))
        .map((node) => [
          node.id,
          node.parentId ?? "",
          node.position.x,
          node.position.y,
          node.width,
          node.height,
        ]),
    );
  let appliedRemote = 0;
  let deferredRemote: CanvasView | null = null;
  function applyRemote(view: CanvasView) {
    const next = applyRemoteView(nodes, view, authoritative);
    if (next !== nodes) {
      publishedPositions = positionKey(next);
      nodes = next;
    }
  }
  $effect(() => {
    const remote = remoteView;
    if (!remote || remote.sequence <= appliedRemote) return;
    appliedRemote = remote.sequence;
    untrack(() => {
      // A desk's camera is the person's: what native saved never moves it.
      const restored = validViewport(remote.view.viewport);
      if (authority.admit(remote.revision) && restored && !deskLayout) {
        homed = false;
        arriving = null;
        pendingReveal = null;
        if (aim) camera?.glide(restored, 0);
        aim = undefined;
        if (
          Math.round(viewport.x) !== restored.x ||
          Math.round(viewport.y) !== restored.y ||
          Math.round(viewport.zoom * 1000) !== Math.round(restored.zoom * 1000)
        )
          viewport = restored;
        oncamerasettle?.(viewport, false);
      }
      if (resizing || nodes.some((node) => node.dragging)) deferredRemote = remote.view;
      else {
        deferredRemote = null;
        applyRemote(remote.view);
      }
    });
  });
  $effect(() => {
    if (!nodes.length || resizing || nodes.some((node) => node.dragging)) return;
    if (deferredRemote) {
      const view = deferredRemote;
      deferredRemote = null;
      untrack(() => applyRemote(view));
      return;
    }
    const key = positionKey(nodes);
    if (key !== publishedPositions) {
      publishedPositions = key;
      untrack(publishView);
    }
  });
  function publishView() {
    if (resizing) return;
    const elements = nodes.filter(isItemNode);
    const areaNodes = nodes.filter(isAreaNode);
    onviewchange?.(
      {
        positions: Object.fromEntries(
          elements.map((node) => [node.id, absolutePosition(node, nodes)]),
        ),
        viewport: { ...viewport },
        sizes: Object.fromEntries(
          elements.map((node) => [
            node.id,
            { width: Math.round(node.width ?? 280), height: Math.round(node.height ?? 160) },
          ]),
        ),
        areas: Object.fromEntries(
          areaNodes.map((node) => [
            node.id.slice("area:".length),
            {
              x: Math.round(node.position.x),
              y: Math.round(node.position.y),
              width: Math.round(node.width ?? 640),
              height: Math.round(node.height ?? 420),
            },
          ]),
        ),
      },
      authority.local,
    );
  }
  type CanvasApi = {
    screenRect: (id: string) => DOMRect | null;
    flowPosition: (clientX: number, clientY: number) => CanvasPosition | null;
    selectionBounds: (
      only?: readonly string[],
    ) => (CanvasPosition & CanvasSize & { ids: string[] }) | null;
    placeArea: (area: string, rect: CanvasPosition & CanvasSize) => void;
    center: (id: string) => void;
    focusCard: (id: string) => void;
    /** A request just sent, centred as one the canvas saw arrive would be. */
    centreRequest: (id: string) => void;
    settle: (id: string, span?: number) => void;
    focusStop: (id: string) => void;
    revealSearch: (id: string) => boolean;
    fit: () => void;
    /** A step out (-1) or in (1), or 0 for actual size, as the zoom keys do. */
    zoom: (direction: -1 | 0 | 1) => void;
    followAgent: () => boolean;
    resumeFollow: () => void;
    /**
     * Brings a node (once placed and measured) or a canvas rect into view by one least pan
     * at the person's zoom, between the canvas's top and bottom insets, after any move under
     * way settles. Refused, resolving false, once the person takes the camera after `since`.
     */
    bring: (target: string | Rect, since?: number) => Promise<boolean>;
    /** How often the person has taken the camera: a `since` for a later `bring`. */
    moves: () => number;
  };
  function selectionBounds(only?: readonly string[]) {
    const ids = (only ?? selection).filter((id) =>
      nodes.some((node) => node.id === id && isItemNode(node)),
    );
    const bounds = nodesBounds(ids, nodes);
    return bounds ? { ...bounds, ids } : null;
  }
  function screenRect(id: string): DOMRect | null {
    const node = nodeFor(id);
    const origin = host?.getBoundingClientRect();
    if (!node || !origin) return null;
    const z = viewport.zoom;
    const at = toScreen(absolutePosition(node, nodes), { x: origin.left, y: origin.top }, viewport);
    return new DOMRect(at.x, at.y, (node.width ?? 280) * z, (node.height ?? 160) * z);
  }
  /**
   * Puts the keyboard on a card, centring it only when it is not already in
   * view where the camera is headed; a Fit in flight is left to settle.
   */
  async function focusCard(id: string) {
    const node = nodeFor(id);
    const box = node && {
      ...absolutePosition(node, nodes),
      width: node.width ?? 480,
      height: node.height ?? 360,
    };
    if (!box || reveal(box, cameraView(), deskRoom())) center(id);
    await tick();
    host
      ?.querySelector<HTMLElement>(`.svelte-flow__node[data-id="${CSS.escape(id)}"]`)
      ?.focus({ preventScroll: true });
  }
  const BRING_WAIT_MS = 2000;
  function bring(target: string | Rect, since = took): Promise<boolean> {
    const until = performance.now() + BRING_WAIT_MS;
    return new Promise((done) => {
      const attempt = () => {
        if (authority.disposed || took !== since) return done(false);
        const node = typeof target === "string" ? nodeFor(target) : undefined;
        const placed =
          typeof target !== "string" ||
          (node && !node.hidden && (node.width ?? node.measured?.width));
        if (!placed || !camera || !canvasWidth || !canvasHeight || authority.local || moving) {
          if (performance.now() < until) requestAnimationFrame(attempt);
          else done(false);
          return;
        }
        const next = reveal(node ? nodeBox(node) : (target as Rect), cameraView(), deskRoom());
        if (next) glide({ view: next, ms: glideMs(reducedMotion(), duration("page")) });
        done(true);
      };
      attempt();
    });
  }
  /** Where a client point lands on the canvas, so a drop keeps its place. */
  function flowPosition(clientX: number, clientY: number): CanvasPosition | null {
    const origin = host?.getBoundingClientRect();
    if (!origin) return null;
    return toCanvas({ x: clientX, y: clientY }, { x: origin.left, y: origin.top }, viewport);
  }
  $effect(() => {
    expose?.({
      screenRect,
      flowPosition,
      selectionBounds,
      placeArea,
      center,
      focusCard: (id: string) => void focusCard(id),
      centreRequest: (id: string) => {
        following = true;
        centring++;
        const since = settled;
        requestAnimationFrame(() => centreRequest(id, since));
      },
      settle,
      focusStop: (id: string) => camera?.focus(id),
      revealSearch,
      fit: () => void frameFit(),
      zoom: zoomBy,
      followAgent: () => following,
      resumeFollow,
      bring,
      moves: () => took,
    });
  });

  // Camera follow. While a run is live and the mark walks out of sight, the
  // view pans (never zooms) just far enough to bring it back. A manual pan,
  // zoom or drag ends it: it resumes on a new request, from the Follow pill
  // or the fit control, never on its own.
  /** The orb and the widest caption it usually carries. */
  const MARK_REACH = { width: 220, height: 24 };
  let camera: CanvasCamera | undefined;
  let cameraReady = $state(false);
  let following = $state(true);
  let moving = false;
  /** Where the camera is bound while a glide runs, so a second move starts from it, not from mid-flight. */
  let aim: CameraView | undefined;
  const cameraView = () => aim ?? viewport;
  const cameraRoom = () => ({
    width: canvasWidth,
    top: fitTopInset,
    bottom: canvasHeight - fitBottomInset,
  });
  /**
   * The only way the canvas moves the camera by itself: one eased glide, which
   * replaces any still running, at the zoom the person picked once they have
   * one. `anchor` is the point of the wanted view that must stay put; the
   * middle of the room unless the move says otherwise.
   */
  function glide(move: CameraMove, anchor?: { x: number; y: number }) {
    if (!camera) return;
    const view = authority.keep(
      move.view,
      anchor ?? {
        x: canvasWidth / 2,
        y: (fitTopInset + canvasHeight - fitBottomInset) / 2,
      },
    );
    aim = view;
    camera.glide(view, move.ms);
  }
  /** The person's own move of the camera: its zoom becomes theirs. */
  function steer(view: CameraView, ms: number) {
    if (!camera) return;
    authority.choose(view.zoom);
    aim = view;
    camera.glide(view, ms);
  }
  let fitted = false;
  let requestsSeen = false;
  let stands: Record<string, string> = {};
  const requests: Record<string, true> = {};
  function resumeFollow() {
    following = true;
    const marks = nodes.filter(isAgentNode).filter((node) => !node.class);
    if (marks.length) followMarks(marks.map((node) => node.position));
  }
  /**
   * A request just sent stands in the middle of what can be seen: between
   * the island and the composer, at the zoom the person reads at.
   */
  let centring = 0;
  let settled = 0;
  function centreRequest(id: string, since: number, tries = 12) {
    if (settled !== since) return;
    if (authority.disposed || !following || still || moving || authority.local) return;
    const node = nodeFor(id);
    if (!node || !camera || !canvasWidth || !(node.width ?? node.measured?.width)) {
      // A just-sent card is placed and measured a few frames after it exists.
      if (tries > 0) requestAnimationFrame(() => centreRequest(id, since, tries - 1));
      return;
    }
    homed = false;
    centring = 0;
    const zoom = cameraView().zoom;
    const position = absolutePosition(node, nodes);
    const width = (node.width ?? node.measured?.width ?? 320) * zoom;
    const height = (node.height ?? node.measured?.height ?? 80) * zoom;
    const top = fitTopInset;
    const bottom = canvasHeight - fitBottomInset;
    glide({
      view: {
        x: (canvasWidth - width) / 2 - position.x * zoom,
        y: top + (bottom - top - height) / 2 - position.y * zoom,
        zoom,
      },
      ms: glideMs(reducedMotion(), duration("page")),
    });
  }
  /** Brings the mark that moved into view, by the shortest pan, when it has left it. */
  function followMarks(positions: readonly CanvasPosition[], lead?: CanvasPosition) {
    const at = lead ?? positions.at(-1);
    if (!at || !camera || authority.local) return;
    const move = followMove({
      view: cameraView(),
      room: cameraRoom(),
      newest: {
        left: at.x,
        top: at.y,
        right: at.x + MARK_REACH.width,
        bottom: at.y + MARK_REACH.height,
      },
      following,
      reduced: reducedMotion(),
      base: duration("page"),
    });
    if (move) glide(move);
  }
  const live = $derived(nodes.some((node) => isAgentNode(node) && !node.class));
  $effect(() => {
    const agents = nodes.filter(isAgentNode).filter((node) => !node.class);
    const cards = scene.items.flatMap((item) =>
      item.type === "request" || item.type === "objective" ? [item.id] : [],
    );
    const paused = still;
    untrack(() => {
      // A new lane's request card, or the end of a run, resumes following.
      // Cards present when the canvas first looks (or arriving together, as a
      // work loads) are not new; one card appearing on its own was just sent,
      // including the first request of an empty work.
      const fresh = cards.filter((id) => !requests[id]);
      for (const id of fresh) requests[id] = true;
      const sent = requestsSeen && fresh.length === 1 ? fresh[0] : undefined;
      requestsSeen = true;
      if (sent && !deskRun && !authority.local && !moving && !paused) {
        following = true;
        centring++;
        const since = settled;
        requestAnimationFrame(() => centreRequest(sent, since));
      }
      // A run's end keeps whether the person was following: its result is
      // handed to them only then, and a new request resumes it anyway.
      if (!agents.length && Object.keys(stands).length) stands = {};
      let moved: CanvasPosition | undefined;
      for (const node of agents) {
        const position = node.position;
        const key = `${position.x},${position.y}`;
        if (stands[node.id] !== key) moved = position;
        stands[node.id] = key;
      }
      if (moved && fitted && following && !paused)
        followMarks(
          agents.map((node) => node.position),
          moved,
        );
    });
  });
  let lastClick = { id: "", at: 0 };
  // Selection, marquee, arrange and areas.
  const pendingAreas: Record<string, CanvasPosition & CanvasSize> = {};
  /** Where a new area stands: kept until its node exists, or moved in place once it does. */
  function placeArea(area: string, rect: CanvasPosition & CanvasSize) {
    const id = `area:${area}`;
    if (!nodes.some((node) => node.id === id)) {
      pendingAreas[area] = rect;
      return;
    }
    nodes = nodes.map((node) =>
      node.id === id
        ? { ...node, position: { x: rect.x, y: rect.y }, width: rect.width, height: rect.height }
        : node,
    );
  }
  let marquee = $state(false);
  let engaged = false;
  const selectedItems = $derived(
    nodes.flatMap((node) => (node.selected && isItemNode(node) ? [node.id] : [])),
  );
  const dragging = $derived(nodes.some((node) => node.dragging));
  function place(next: WorkNode[]) {
    if (next === nodes) return;
    nodes = next;
    publishedPositions = positionKey(next);
    publishView();
  }
  /**
   * A dropped card stays where it was put. One that landed where it cannot
   * stay glides to the nearest spot it can, and the owner says why.
   */
  function settleDrop(ids: readonly string[]) {
    if (!placeDrop) return;
    const spots: Record<string, CanvasPosition> = {};
    for (const id of ids) {
      const node = nodes.find((candidate) => candidate.id === id);
      if (!node || !isItemNode(node)) continue;
      const at = absolutePosition(node, nodes);
      const spot = placeDrop(id, {
        ...at,
        width: node.width ?? defaultSize(node.data).width,
        height: node.height ?? defaultSize(node.data).height,
      });
      if (spot && (spot.x !== at.x || spot.y !== at.y)) spots[id] = spot;
    }
    if (!Object.keys(spots).length) return;
    nodes = glideCards(
      nodes,
      nodes.map((node) => {
        const spot = spots[node.id];
        if (!spot) return node;
        const parent = node.parentId
          ? nodes.find((candidate) => candidate.id === node.parentId)
          : undefined;
        const position = parent
          ? { x: spot.x - parent.position.x, y: spot.y - parent.position.y }
          : spot;
        return { ...node, dragging: false, position };
      }),
    );
  }
  const arrangeSelection = (how: Arrangement) =>
    place(moveTo(nodes, arrange(selectedPlacements(selectedItems, nodes), how)));
  const alignSelection = (how: Alignment) =>
    place(moveTo(nodes, alignTo(selectedPlacements(selectedItems, nodes), how)));
  function clearSelection() {
    if (!nodes.some((node) => node.selected)) return false;
    nodes = nodes.map((node) => (node.selected ? { ...node, selected: false } : node));
    return true;
  }
  setContext(canvasAreaActions, {
    fit: (id: string) => place(fitArea(nodes, id)),
    rename: (id: string, title: string) =>
      onareaedit?.(id.slice("area:".length), { kind: "rename", title }),
    remove: (id: string) => onareaedit?.(id.slice("area:".length), { kind: "remove" }),
  });
  // Zoom: Ctrl (⌘ on macOS) with the wheel or a pinch at the pointer, the zoom keys at the middle.
  /** How often the person has taken the camera. */
  let took = 0;
  /** The person took the camera: nothing the canvas was doing by itself goes on. */
  function tookCamera() {
    took++;
    deskFit = undefined;
    authority.take(viewRevision);
    onzooming?.(false);
    if (aim) camera?.glide(viewport, 0);
    pendingReveal = null;
    following = false;
    homed = false;
    aim = undefined;
    arriving = null;
  }
  $effect(() => {
    const element = host;
    if (!element) return;
    const pinch = () => {
      authority.hold("pinch");
      tookCamera();
    };
    const end = () => authority.release("pinch");
    element.addEventListener("gesturestart", pinch);
    element.addEventListener("gestureend", end);
    const stop = zoomGestures(element, {
      view: () => viewport,
      range: zoomRange,
      meta: IS_MAC,
      started: tookCamera,
      apply(next) {
        if (!Number.isFinite(next.x) || !Number.isFinite(next.y)) return;
        viewport = next;
        authority.choose(next.zoom);
        authority.moved();
        onzooming?.(true);
      },
    });
    return () => {
      stop();
      element.removeEventListener("gesturestart", pinch);
      element.removeEventListener("gestureend", end);
    };
  });
  const FIT_COMMAND = "desk.fit";
  let handledCommand = untrack(() => uiCommands.uiCommand().seq);
  $effect(() => {
    const command = uiCommands.uiCommand();
    if (command.seq === handledCommand) return;
    handledCommand = command.seq;
    if (command.id !== FIT_COMMAND || !deskLayout || !host?.isConnected) return;
    if (!(host.checkVisibility?.() ?? true)) return;
    untrack(frameFit);
  });
  function zoomKeys(event: KeyboardEvent) {
    if (event.defaultPrevented || isComposing(event) || !host?.isConnected) return;
    if (!(host.checkVisibility?.() ?? true)) return;
    if (!(event.metaKey || event.ctrlKey)) {
      if (
        deskLayout &&
        event.key === "1" &&
        !event.altKey &&
        (host.contains(document.activeElement) ||
          (engaged && document.activeElement === document.body)) &&
        !(
          event.target instanceof Element &&
          event.target.closest("input, textarea, select, [contenteditable]")
        )
      ) {
        tookCamera();
        onzooming?.(true);
      }
      return;
    }
    const active = document.activeElement;
    if (active instanceof Element && !host.contains(active) && active.closest('[role="dialog"]'))
      return;
    if (!canvasWidth) return;
    const pressed = acceleratorFrom(event, IS_MAC);
    const command = pressed === null ? null : keymap.commandFor(event, IS_MAC, pressed);
    if (deskLayout && command === FIT_COMMAND) {
      event.preventDefault();
      frameFit();
      return;
    }
    const direction = zoomKeyDirection(event, command, IS_MAC);
    if (direction === null) return;
    event.preventDefault();
    zoomBy(direction);
  }

  function zoomBy(direction: -1 | 0 | 1) {
    if (!canvasWidth) return;
    const from = cameraView();
    const middle = { x: canvasWidth / 2, y: (fitTopInset + canvasHeight - fitBottomInset) / 2 };
    const next =
      direction === 0 && deskLayout
        ? actualSize(from, deskRoom(), contentBoxes())
        : zoomAt(
            from,
            direction === 0 ? 1 : stepZoom(from.zoom, direction, zoomRange),
            middle,
            zoomRange,
          );
    tookCamera();
    onzooming?.(true);
    if (next === from) return;
    steer(next, reducedMotion() ? 0 : duration("fast"));
  }

  /** V and H pick the tool, Escape clears the selection, while the canvas holds the keyboard. */
  function canvasKeys(event: KeyboardEvent) {
    if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) return;
    const active = document.activeElement;
    const inside = !!active && !!host?.contains(active);
    if (!inside && !(engaged && (!active || active === document.body))) return;
    const target = event.target instanceof HTMLElement ? event.target : null;
    if (target?.closest("input, textarea, select, [contenteditable]")) return;
    const key = event.key.toLowerCase();
    if (key === "v" || key === "h") {
      setPointerTool(key === "v" ? "select" : "hand");
      event.preventDefault();
    } else if (event.key === "Escape" && clearSelection()) event.preventDefault();
  }
</script>

<svelte:window
  onpointerdowncapture={(event) => (engaged = !!host?.contains(event.target as Node))}
  onblur={() => {
    moving = false;
    authority.blur();
  }}
  onkeydowncapture={zoomKeys}
  onkeydown={canvasKeys}
/>

<div
  class="work-canvas"
  class:multi={selectedItems.length > 1}
  bind:this={host}
  aria-label={m.work_canvas_label()}
>
  {#if valid}
    <CanvasHost
      bind:nodes
      {edges}
      {nodeTypes}
      {edgeTypes}
      keyboard={canvasKeyboard}
      bind:viewport
      bind:width={canvasWidth}
      bind:height={canvasHeight}
      zoom={zoomRange}
      fitView={!deskLayout && scene.items.length > 0 && !restoredViewport && !home}
      fitViewOptions={{ padding: 0.2, duration: 0 }}
      panOnDrag={pointerTool === "hand"}
      edgeDescription={m.work_env_edge_readonly()}
      virtualize={!deskLayout && scene.items.length >= virtualizeFrom}
      capabilities={{
        drag: {
          threshold: 3,
          autoPan: true,
          onstart: () => {
            authority.hold("drag");
            tookCamera();
          },
          onstop: ({ targetNode, nodes: carried }) => {
            authority.release("drag");
            const work = [];
            for (const node of carried) {
              if (isItemNode(node) && node.data.search)
                onsearchmove?.(node.id, absolutePosition(node, nodes));
              else work.push(node.id);
            }
            onmoved?.(work);
            settleDrop(work);
            if (!targetNode || !isItemNode(targetNode as WorkNode)) return;
            const node = nodes.find((candidate) => candidate.id === targetNode.id);
            if (!node || !isItemNode(node) || node.data.search || !authoritative.has(node.id))
              return;
            const area = containingArea(node, nodes);
            const current = node.parentId ? node.parentId.slice("area:".length) : null;
            if (area !== current) onareachange?.(node.id, area);
          },
        },
        select: {
          multiKey: [IS_MAC ? "Meta" : "Control", "Shift"],
          elevate: true,
          onchange: ({ nodes: selected }) => {
            selection = selected.map((node) => node.id);
            selectedIds = new Set(selection);
            onselectionchange?.(selection);
          },
        },
        marquee: {
          active: pointerTool === "select",
          key: "Shift",
          mode: SelectionMode.Partial,
          onstart: () => {
            marquee = true;
            authority.hold("marquee");
            tookCamera();
          },
          onend: () => {
            marquee = false;
            authority.release("marquee");
            // A marquee that caught cards leaves the areas it touched alone.
            if (selectedItems.length && nodes.some((node) => node.selected && isAreaNode(node)))
              nodes = nodes.map((node) =>
                node.selected && isAreaNode(node) ? { ...node, selected: false } : node,
              );
          },
        },
      }}
      onnodeclick={({ node, event }) => {
        if (
          event.target instanceof Element &&
          event.target.closest(".artifact-body, button, a, input, textarea, select, summary")
        )
          return;
        const now = performance.now();
        if (lastClick.id === node.id && now - lastClick.at < 320) {
          lastClick = { id: "", at: 0 };
          // An input that stands for something on the canvas opens that thing.
          const input = isItemNode(node as WorkNode) ? (node.data as CanvasItem).input : undefined;
          onopen?.(input?.element ?? node.id);
          return;
        }
        lastClick = { id: node.id, at: now };
        oninspect(node.id);
      }}
      onnodepointerenter={({ node }) => {
        if (isItemNode(node as WorkNode)) hovered = node.id;
      }}
      onnodepointerleave={({ node }) => {
        if (hovered === node.id) hovered = null;
      }}
      onpaneclick={() => {
        lastClick = { id: "", at: 0 };
        onselectionchange?.([]);
      }}
      onmoveend={(event) => {
        if (authority.disposed || (event && !(event instanceof Event))) return;
        if (event && moving) {
          moving = false;
          authority.release("pan");
        }
        aim = undefined;
        if (!authority.local) {
          if (oncamerasettle) oncamerasettle(viewport, true);
          else publishView();
        }
      }}
      oninit={() => requestAnimationFrame(() => requestAnimationFrame(() => (fitted = true)))}
      onmovestart={(event) => {
        if (!(event instanceof Event)) return;
        authority.hold("pan");
        moving = true;
        tookCamera();
      }}
      oncamera={(ready) => {
        camera = ready;
        cameraReady = true;
      }}
    >
      {#if !deskFrame}<Background patternColor="var(--work-canvas-dot)" gap={20} size={1.5} />{/if}
      <ZoomLevel
        label={m.work_canvas_controls()}
        fitLabel={m.work_fit()}
        level={deskLayout ? { label: m.work_zoom_reset(), onclick: () => zoomBy(0) } : undefined}
        dock="[data-work-zoom-slot]"
        bottomInset={fitBottomInset}
        frame={frameFit}
      />
      <NodeToolbar
        nodeId={selectedItems}
        isVisible={selectedItems.length > 1 && !dragging && !marquee}
        position={Position.Top}
        offset={14}
      >
        <SelectionBar
          count={selectedItems.length}
          owned={selectedItems.filter((id) => authoritative.has(id)).length}
          onarrange={arrangeSelection}
          onalign={alignSelection}
          onarea={() => onselectionaction?.("area", selectedItems)}
          onask={() => onselectionaction?.("ask", selectedItems)}
          onmove={deskLayout ? () => onselectionaction?.("move", selectedItems) : undefined}
          onremove={() => onselectionaction?.("remove", selectedItems)}
        />
      </NodeToolbar>
    </CanvasHost>
    {#if runAway && !still}<button
        type="button"
        class="follow"
        style:inset-block-end={`${fitBottomInset + 14}px`}
        transition:fade={{ duration: duration("fast") }}
        onclick={backToNow}><Icon icon={Navigation03Icon} size={13} />{m.desk_back_to_now()}</button
      >{:else if live && !following && !still && !deskRun}<button
        type="button"
        class="follow"
        style:inset-block-end={`${fitBottomInset + 14}px`}
        transition:fade={{ duration: duration("fast") }}
        onclick={resumeFollow}><Icon icon={Navigation03Icon} size={13} />{m.work_follow()}</button
      >{/if}
  {:else}<div class="canvas-empty" role="status">
      {valid ? m.work_canvas_empty() : m.work_canvas_unavailable()}
    </div>{/if}
</div>

<style>
  .work-canvas {
    position: relative;
    width: 100%;
    height: 100%;
    min-height: 240px;

    --work-canvas-dot: color-mix(in srgb, var(--color-text) 16%, transparent);

    /* Every card on the desk: one solid rung above the ground, one radius, one soft shadow. */
    --radius-card: var(--radius-control);
    --desk-card: var(--home-object);
    --desk-card-lift: var(--shadow-home-object);
    --desk-card-shadow: 0 0 0 1px var(--color-border), var(--shadow-home-object);
    --shadow-raised: var(--desk-card-shadow);
  }

  /* stylelint-disable-next-line selector-class-pattern */
  .work-canvas :global(.svelte-flow__node) {
    transition: none;
  }

  /* A board's block glides where its board makes room; a dragged one follows the pointer. */
  /* stylelint-disable-next-line selector-class-pattern */
  .work-canvas :global(.svelte-flow__node.board-block:not(.dragging)) {
    transition: transform var(--motion-slow) var(--ease-emphasized);
  }

  /* A card the canvas moved itself (a drop put clear, a run making room) glides there. */
  /* stylelint-disable-next-line selector-class-pattern */
  .work-canvas :global(.svelte-flow__node.settling:not(.dragging)) {
    transition: transform var(--motion-slow) var(--ease-emphasized);
  }

  /* A part's windows fan out over what follows its row. */
  /* stylelint-disable-next-line selector-class-pattern */
  .work-canvas :global(.svelte-flow__node:has(.fans:hover)) {
    z-index: 1000 !important;
  }

  /* The agent's anchor never takes the pointer. */
  /* stylelint-disable-next-line selector-class-pattern */
  .work-canvas :global(.svelte-flow__node-agent) {
    pointer-events: none;
    transition: opacity var(--motion-slow) var(--ease-exit);
  }

  /* stylelint-disable-next-line selector-class-pattern */
  .work-canvas :global(.svelte-flow__node-agent.leaving) {
    opacity: 0;
  }

  /* Several cards selected: one bar for all of them, not a toolbar and handles each. */
  /* stylelint-disable-next-line selector-class-pattern */
  .work-canvas.multi :global(.svelte-flow__node-toolbar:not(:has(.selection-bar))),
  .work-canvas.multi :global(.work-resize-handle) {
    display: none;
  }

  /* An area is taken by its title; its body lets the pane pan or draw a marquee. */
  /* stylelint-disable-next-line selector-class-pattern */
  .work-canvas :global(.svelte-flow__node-area) {
    pointer-events: none;
  }

  /* stylelint-disable selector-class-pattern */
  .work-canvas :global(.svelte-flow__node-area .area-title),
  .work-canvas :global(.svelte-flow__node-area .work-resize-handle) {
    pointer-events: auto;
  }
  /* stylelint-enable selector-class-pattern */

  /* A part's row is taken by its name, its windows and its work; the rest of its box lets the pane pan. */
  /* stylelint-disable-next-line selector-class-pattern */
  .work-canvas :global(.svelte-flow__node:has(.part[data-part])) {
    pointer-events: none;
  }

  /* A set of cards is taken by its cards and title; the gaps between them let the pane pan. */
  /* stylelint-disable selector-class-pattern */
  .work-canvas :global(.svelte-flow__node:has(.object.picks)) {
    pointer-events: none;
  }

  .work-canvas :global(.svelte-flow__node:has(.object.picks) .work-resize-handle) {
    pointer-events: auto;
  }
  /* stylelint-enable selector-class-pattern */

  /* While the person looks elsewhere during a run: one quiet way back to the work. */
  .follow {
    position: absolute;
    inset-inline-start: 50%;
    z-index: 4;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    block-size: 28px;
    padding: 0 12px 0 10px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-float);
    box-shadow: var(--shadow-popover);
    color: var(--color-label-secondary);
    font: inherit;
    font-size: var(--text-label);
    font-weight: 550;
    translate: -50% 0;
    cursor: default;
    transition: color var(--motion-fast) var(--ease-out);
  }

  .follow:hover {
    color: var(--color-text);
  }

  .follow:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .canvas-empty {
    height: 100%;
    display: grid;
    place-items: center;
    padding: 24px;
    color: var(--color-muted);
  }
</style>
