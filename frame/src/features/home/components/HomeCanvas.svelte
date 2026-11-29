<script lang="ts">
  import { onDestroy, onMount, setContext, tick, untrack } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import {
    arrivals,
    bounds,
    freeSpot,
    overlaps,
    type Point,
    type Rect,
    type Viewport,
  } from "$shared/canvas";
  import { CanvasHost, type CanvasCamera, type CanvasKeyboard } from "$shared/canvas/host";
  import { duration, easing, reducedMotion } from "$shared/lib/motion";
  import * as m from "$shared/i18n/messages";
  import type { IconRef } from "$shared/ipc/bindings";
  import { favicons } from "$domain/favicons";
  import type { HomeModel, Place } from "$domain/home";
  import {
    DESK_COORDINATE_LIMIT,
    type DeskMove,
    type DeskPlacements,
    type SearchMark,
  } from "$domain/desks";
  import type { AgentRequest } from "$domain/desk-agents";
  import { homeTop, type ElementSources, type HomeTop, type MadeView } from "../lib/context";
  import type { HomeIntent } from "../lib/intent";
  import { AXIS, agentFit, flowRoot, layout, moved, type Laid, type LaidLane } from "../lib/layout";
  import { canvasGeometry } from "../lib/canvas-geometry";
  import { homeDesk } from "../lib/editing.svelte";
  import { freeze, owners, reconcile, type DeskNode } from "../lib/flow";
  import { deskGesture } from "../lib/gesture";
  import { deskDays } from "../lib/desk-days";
  import { choose, held } from "../lib/selection";
  import { tipOf } from "../lib/tip";
  import { ACROSS, DESK_MIN_ZOOM, EDGE, frameRestoredCards, keepInView, settle } from "../lib/view";
  import AddressNode from "./nodes/AddressNode.svelte";
  import ChildNode from "./nodes/ChildNode.svelte";
  import DayMark from "./nodes/DayMark.svelte";
  import ElementNode from "./nodes/ElementNode.svelte";
  import FoldedNode from "./nodes/FoldedNode.svelte";
  import Lines from "./nodes/Lines.svelte";
  import MoreNode from "./nodes/MoreNode.svelte";
  import PageNode from "./nodes/PageNode.svelte";
  import PendingNode from "./nodes/PendingNode.svelte";
  import RequestNode from "./nodes/RequestNode.svelte";
  import ResultNode from "./nodes/ResultNode.svelte";
  import ResultsNode from "./nodes/ResultsNode.svelte";
  import SectionNode from "./nodes/SectionNode.svelte";
  import SiteNode from "./nodes/SiteNode.svelte";
  import AgentLazy from "./nodes/AgentLazy.svelte";
  import HoverCard from "./HoverCard.svelte";
  import MapLazy from "./map/MapLazy.svelte";
  import type { MapHost } from "../lib/map/host.svelte";

  let {
    home,
    agents = [],
    made = null,
    settling = () => false,
    reviewAsk = false,
    open: opened = [],
    lead = null,
    centre = null,
    marked = null,
    onopen,
    onintent,
    mark = () => null,
    saved = () => null,
    icon = (ref) => favicons.image(ref),
    onselect,
    onviewport,
    onwork,
    inset = { top: 0, bottom: 0 },
    rest = null,
    rested = 0,
    onready,
    placements = null,
    elements = null,
    map = null,
  }: {
    home: HomeModel;
    placements?: DeskPlacements | null;
    /** Where what the person put on the desk is read from; absent, only its heads stand. */
    elements?: ElementSources | null;
    /** Holds what the map searches drawn here show: their card, look and fold. */
    map?: MapHost | null;
    /** The requests to the agent on this desk, set among the searches by when they were asked. */
    agents?: readonly AgentRequest[];
    reviewAsk?: boolean;
    /** Draws what the agent made, by what owns its kinds. */
    made?: MadeView | null;
    /** A stop or an answer was sent for this request and is not settled yet. */
    settling?: (request: string) => boolean;
    /** Earlier searches drawn as trees; today's always are. */
    open?: readonly string[];
    /** The search the keyboard and the first view go to. */
    lead?: string | null;
    /** A search to go to, counted so the same one can be asked for again. */
    centre?: { search: string; serial: number } | null;
    /** The row a page was opened from, marked on return. */
    marked?: { search: string; entry: string } | null;
    /** The person opened a search drawn as a line. */
    onopen?: (search: string) => void;
    onintent: (intent: HomeIntent) => void;
    mark?: (place: Place) => ImageData | null;
    /** A search drawn but not yet saved, or saved and no longer readable. */
    saved?: (search: string) => SearchMark | null;
    /** The pixels of an icon native holds. */
    icon?: (ref: IconRef) => ImageData | null;
    /** What is selected on the desk, by stop, as it changes. */
    onselect?: (selected: readonly string[]) => void;
    /** Where the desk is seen from, as it pans and zooms: screen = canvas × zoom + (x, y). Read only. */
    onviewport?: (view: Readonly<Viewport>) => void;
    /** Where everything laid on the desk stands, in canvas units, as it changes; null once it is gone. */
    onwork?: (work: Readonly<Rect> | null) => void;
    /** How much of the canvas's top and foot the window around it covers. */
    inset?: { top: number; bottom: number };
    /** Where the trail starts while nothing is open, under the day's words. */
    rest?: number | null;
    /** Counted each time the desk is asked to stand as it rests. */
    rested?: number;
    /** The way in from the field: the keyboard goes to the search in front. */
    onready?: (enter: () => void) => void;
  } = $props();

  const nodeTypes = {
    request: RequestNode,
    results: ResultsNode,
    site: SiteNode,
    section: SectionNode,
    child: ChildNode,
    result: ResultNode,
    page: PageNode,
    more: MoreNode,
    pending: PendingNode,
    address: AddressNode,
    folded: FoldedNode,
    day: DayMark,
    lines: Lines,
    element: ElementNode,
    map: MapLazy,
    chip: MapLazy,
    // The agent's nodes are fetched only once a request to it is drawn.
    agent: AgentLazy,
    part: AgentLazy,
    visit: AgentLazy,
    reply: AgentLazy,
    made: AgentLazy,
    ask: AgentLazy,
    way: AgentLazy,
    agentFolded: AgentLazy,
  };
  const loadDetail = () => import("./DetailCard.svelte");

  const expanded = new SvelteSet<string>();
  // How tall each thing put on the desk drew itself, so the desk makes room for all of it.
  const heights = new SvelteMap<string, number>();
  function measure(element: string, height: number) {
    if (height > 0 && Math.abs((heights.get(element) ?? 0) - height) >= 1)
      heights.set(element, Math.round(height));
  }
  $effect(() => {
    const here = new Set((placements?.things ?? []).map((one) => one.element));
    untrack(() => {
      for (const key of [...heights.keys()]) if (!here.has(key)) heights.delete(key);
    });
  });
  const shown = new SvelteSet<string>();
  let root = $state<HTMLDivElement>();
  let width = $state(0);
  let height = $state(0);
  let beside = $derived(agentFit((width - EDGE * 2) / ACROSS));
  let proposed = $derived(
    layout(deskDays(home, agents), home.today.key, {
      expanded,
      open: opened,
      lead,
      shown,
      marked,
      beside,
      reviewAsk,
      placement: (thing) => placements?.position(thing),
      elements: placements?.things ?? [],
      drawnHeight: (element) => heights.get(element),
      ...(map ? { map: { birth: map.birth, expanded: map.expanded } } : {}),
    }),
  );
  const geometry = canvasGeometry((kind) =>
    console.error("Desk canvas rejected invalid geometry", kind),
  );
  let laid = $state.raw<Laid>({
    nodes: [],
    stops: [],
    first: null,
    lanes: {},
    parents: new Map(),
    height: 0,
  });

  // Only what was not on the desk a moment ago arrives; the rest is simply there.
  const arrived = arrivals();
  let nodes = $state.raw<DeskNode[]>([]);
  let picked = $state.raw<readonly string[]>([]);
  let marquee = $state.raw<Rect | null>(null);
  let dragging = $state.raw<ReadonlyMap<string, Point>>(new Map());
  const stationary = { x: 0, y: 0 };
  let moving: { changes: DeskMove[]; limits: Rect; writer: DeskPlacements } | null = null;
  let placementChanged = false;
  let lastAnimation: Animation[] = [];
  const unbounded: [[number, number], [number, number]] = [
    [-Infinity, -Infinity],
    [Infinity, Infinity],
  ];

  function renderLayout(next: Laid) {
    const valid = geometry.layout(next, laid);
    if (valid !== next) return;
    const accepted = dragging.size ? freeze(next, laid, dragging) : next;
    const before = laid;
    const lanes = Object.entries(accepted.lanes);
    placementChanged = lanes.some(([id, lane]) => {
      const old = before.lanes[id]?.placement;
      return old?.x !== lane.placement?.x || old?.y !== lane.placement?.y;
    });
    const tidying = lanes.some(
      ([id, lane]) =>
        before.lanes[id]?.placement &&
        lane.thing &&
        !lane.placement &&
        placements?.tidying(lane.thing),
    );
    laid = accepted;
    const drawn = new Set(lanes.flatMap(([, lane]) => flowRoot(lane) ?? []));
    picked = held(picked, drawn);
    nodes = reconcile(accepted, nodes, dragging, picked);
    arrived.see(nodes);
    if (tidying && !reducedMotion()) animateTidy(before, accepted);
  }

  function animateTidy(before: Laid, after: Laid) {
    const boxes = new Map(before.nodes.map(({ id, box }) => [id, box]));
    void tick().then(() => {
      if (dragging.size || laid !== after || reducedMotion()) return;
      const elements = root?.querySelectorAll<HTMLElement>(".svelte-flow__node[data-id]");
      if (!elements) return;
      const projected = new Map(nodes.map((node) => [node.id, node.data.item.id]));
      const next = new Map(after.nodes.map(({ id, box }) => [id, box]));
      for (const element of elements) {
        const id = projected.get(element.dataset.id ?? "");
        const a = id && boxes.get(id);
        const b = id && next.get(id);
        if (!a || !b || (a.x === b.x && a.y === b.y)) continue;
        const motion = element.animate(
          [{ translate: `${a.x - b.x}px ${a.y - b.y}px` }, { translate: "0px 0px" }],
          { duration: duration("base"), easing: easing("smooth") },
        );
        lastAnimation.push(motion);
        motion.onfinish = () => (lastAnimation = lastAnimation.filter((one) => one !== motion));
      }
    });
  }

  $effect.pre(() => {
    const next = proposed;
    untrack(() => renderLayout(next));
  });
  let laneOf = $derived(owners(laid.lanes));
  let heads = $derived(
    new Map(
      Object.values(laid.lanes).flatMap((lane) => {
        const id = flowRoot(lane);
        return id && lane.thing && lane.root
          ? [[id, { lane, thing: lane.thing, root: lane.root }] as const]
          : [];
      }),
    ),
  );
  let originalStops = $derived(new Map(laid.stops.map((stop) => [stop.id, stop])));
  let byNode = $derived(new Map(laid.nodes.map((node) => [node.id, node])));
  function offsetOf(node: string) {
    const lane = laneOf.get(node);
    const id = lane && flowRoot(lane);
    return (id && dragging.get(id)) || stationary;
  }
  function stopAt(id: string) {
    const stop = originalStops.get(id);
    return stop && { ...stop, rect: moved(stop.rect, offsetOf(stop.node)) };
  }
  // The keyboard starts on the marked or asked section of the search in front.
  let stops = $derived.by(() => {
    const ordered = dragging.size
      ? laid.stops.map((stop) => ({ ...stop, rect: moved(stop.rect, offsetOf(stop.node)) }))
      : laid.stops;
    const first = ordered.find((stop) => stop.id === laid.first);
    return first ? [first, ...ordered.filter((stop) => stop !== first)] : ordered;
  });

  let selected = $state.raw<readonly string[]>([]);
  $effect.pre(() => {
    const drawn = new Set(laid.stops.map((stop) => stop.id));
    untrack(() => {
      const kept = held(selected, drawn);
      if (kept.length !== selected.length) selected = kept;
    });
  });
  $effect(() => onselect?.(selected));
  $effect(() => onviewport?.({ x: view.x, y: view.y, zoom: view.zoom }));
  $effect(() => onwork?.(bounds(laid.nodes.map((node) => moved(node.box, offsetOf(node.id))))));
  onDestroy(() => onwork?.(null));
  // The lines leading to what is selected, back to its request.
  let lit = $derived.by(() => {
    const path: string[] = [];
    for (const id of selected) {
      let at: string | undefined = originalStops.get(id)?.node;
      while (at && !path.includes(at)) {
        path.push(at);
        at = laid.parents.get(at);
      }
    }
    return new Set(path);
  });

  let view = $state.raw<Viewport>({ x: 0, y: 0, zoom: 1 });
  function applyView(next: Viewport) {
    const accepted = geometry.viewport(next, view);
    if (accepted !== next) aim = null;
    view = accepted;
  }
  let placed = $state(false);
  let camera: CanvasCamera | undefined;
  /** The person moved the view since the desk last went somewhere by itself. */
  let touched = false;
  /** Where the desk is going by itself, until it is there or the person moves it. */
  let aim: Viewport | null = null;

  /** What is drawn above a box on the desk, lines aside. */
  const aboveOf = (box: Rect) =>
    laid.nodes
      .filter((node) => node.kind !== "lines" && node.box.y + node.box.height <= box.y)
      .map((node) => node.box);
  const room = () => ({ width, height, top: inset.top, bottom: inset.bottom });
  const settleOn = (lane: LaidLane) => settle(room(), lane, aboveOf(lane.reach));
  const near = (a: Viewport, b: Viewport) =>
    Math.abs(a.x - b.x) < 1 && Math.abs(a.y - b.y) < 1 && a.zoom === b.zoom;
  function glide(wanted: Viewport, ms: number) {
    const previous = aim ?? view;
    const next = geometry.viewport(wanted, previous);
    if (!camera || near(next, previous)) return;
    aim = next;
    camera.glide(next, reducedMotion() ? 0 : ms);
  }
  // Where the desk rests: on the search in front, or with its trail under the day's words.
  function atRest(): Viewport {
    const all = lead || rest === null ? null : bounds(laid.nodes.map((node) => node.box));
    if (all) return { x: Math.max(EDGE, width / 2 - AXIS) - all.x, y: rest! - all.y, zoom: 1 };
    const key = lead ?? Object.keys(laid.lanes)[0];
    const lane = key ? laid.lanes[key] : undefined;
    return lane ? settleOn(lane) : { x: EDGE, y: inset.top + EDGE, zoom: 1 };
  }

  // A request coming to the front is settled on once, however the view was
  // left. While it is still arriving it is settled on again as it grows,
  // unless the person moves the view; after that nothing moves by itself.
  const ARRIVING_MS = 1500;
  let settledOn: string | null = null;
  let since = 0;
  let sawCards = false;
  let framingCards = false;
  const settled = (key: string | null) => {
    settledOn = key;
    since = performance.now();
    touched = false;
    framingCards = false;
  };
  $effect.pre(() => {
    if (width <= 0 || height <= 0) return;
    const cards = sawCards ? [] : laid.nodes.filter((node) => node.kind === "element");
    if (placed && !cards.length) return;
    untrack(() => {
      const initial = !placed;
      if (initial) {
        applyView(atRest());
        settled(lead);
      }
      const first = cards[0];
      if (first) {
        sawCards = true;
        if (!touched && !elements?.fresh) {
          const cardBounds = bounds(cards.map((node) => node.box));
          if (cardBounds) {
            const front = lead ? laid.lanes[lead]?.head : undefined;
            const next = frameRestoredCards(view, cardBounds, first.box, room(), front);
            if (!initial && camera) glide(next, 0);
            else applyView(next);
            framingCards = true;
          }
        }
      }
      placed = true;
    });
  });
  let rests: number | null = null;
  $effect(() => {
    const now = rested;
    const again = rests !== null && now !== rests && placed;
    rests = now;
    if (!again) return;
    untrack(
      () =>
        void tick().then(() => {
          settled(lead);
          glide(atRest(), duration("base"));
        }),
    );
  });

  // What the person is looking at stays where it is when something before it
  // grows: the request in front while any of it is in sight, else the lane
  // nearest the middle, held by where it starts, which nothing in it moves.
  let anchor: { lane: string; top: number } | null = null;
  const inSight = (box: Rect) =>
    box.y * view.zoom + view.y < height - inset.bottom &&
    (box.y + box.height) * view.zoom + view.y > inset.top &&
    box.x * view.zoom + view.x < width &&
    (box.x + box.width) * view.zoom + view.x > 0;
  $effect.pre(() => {
    const lanes = laid.lanes;
    untrack(() => {
      if (!placed) return;
      if (framingCards) {
        anchor = null;
        placementChanged = false;
        return;
      }
      if (anchor && !dragging.size && !placementChanged) {
        const now = lanes[anchor.lane]?.top;
        if (now !== undefined && now !== anchor.top) {
          applyView({ ...view, y: view.y - (now - anchor.top) * view.zoom });
          aim = null;
        }
      }
      placementChanged = false;
      const front = lead ? lanes[lead] : undefined;
      if (lead && front && inSight(front.box)) {
        anchor = { lane: lead, top: front.top };
        return;
      }
      const middle = (height / 2 - view.y) / view.zoom;
      let best: { lane: string; top: number; off: number } | null = null;
      for (const [lane, { box, top }] of Object.entries(lanes)) {
        const off =
          middle < box.y
            ? box.y - middle
            : middle > box.y + box.height
              ? middle - box.y - box.height
              : 0;
        if (!best || off < best.off) best = { lane, top, off };
      }
      anchor = best && { lane: best.lane, top: best.top };
    });
  });

  $effect(() => {
    const key = lead;
    const lane = key ? laid.lanes[key] : undefined;
    if (!lane || !placed) return;
    untrack(() => {
      if (dragging.size || lane.placement) return;
      if (key !== settledOn) settled(key);
      else if (framingCards || touched || performance.now() - since > ARRIVING_MS) return;
      glide(settleOn(lane), duration("page"));
    });
  });

  // As the window changes size the request in front stays settled, or, once
  // the person has moved the view, keeps its head in sight.
  let sized = "";
  $effect(() => {
    const now = room();
    const size = `${now.width}x${now.height}/${now.top}/${now.bottom}`;
    if (!placed || size === sized) return;
    const first = sized === "";
    sized = size;
    if (first) return;
    untrack(() => {
      const lane = lead ? laid.lanes[lead] : undefined;
      if (!lane || now.width <= 0 || dragging.size || lane.placement || framingCards) return;
      const next = touched ? keepInView(view, lane.head, now) : settleOn(lane);
      if (!near(next, view)) {
        aim = null;
        applyView(next);
      }
    });
  });

  // The way in is handed over once the camera can move and the first nodes are drawn to land on.
  let drawn = false;
  let handed = false;
  function handOver() {
    if (handed || !camera) return;
    handed = true;
    onready?.(async () => {
      let reached = false;
      const reach = () => (reached = true);
      const host = root;
      host?.addEventListener("focusin", reach);
      try {
        for (let tries = 0; tries < 30 && !reached; tries++) {
          const to = laid.first ?? stops[0]?.id;
          if (!to) return;
          camera?.focus(to);
          await new Promise((done) => requestAnimationFrame(done));
        }
      } finally {
        host?.removeEventListener("focusin", reach);
      }
    });
  }

  async function go(search: string, keyed: boolean) {
    await tick();
    const lane = laid.lanes[search];
    if (!lane || !camera) return;
    if (dragging.size) return;
    settled(search);
    if (keyed) camera.focus(lane.first ?? `s:${search}`);
    glide(settleOn(lane), duration("base"));
  }
  function openSearch(search: string) {
    if (opened.includes(search)) return;
    const keyed = !!root?.contains(document.activeElement);
    onopen?.(search);
    if (search.startsWith("agent:")) {
      void go(search, keyed);
      return;
    }
    void go(search, false).then(() => {
      if (keyed) camera?.focus(`s:${search}`);
    });
  }
  // Native showed a search: the desk goes to it, on its marked section when there is one.
  let centred = 0;
  $effect(() => {
    const wanted = centre;
    if (!wanted || wanted.serial <= centred || !placed) return;
    centred = wanted.serial;
    untrack(() => void go(wanted.search, !!root?.contains(document.activeElement)));
  });

  const intent = (next: HomeIntent) => onintent(next);
  const flip = (set: SvelteSet<string>, key: string) => {
    if (!set.delete(key)) set.add(key);
  };
  function activate(id: string) {
    const action = originalStops.get(id)?.activate;
    if (!action) return;
    if (action.kind === "more") flip(expanded, action.key);
    else if (action.kind === "open") openSearch(action.search);
    else if (action.kind === "menu") flip(shown, `${action.search}/${action.row}`);
    else if (action.kind === "menuAll") shown.add(`${action.search}/${action.row}/all`);
    else if (action.kind === "detail")
      selected = selected.length === 1 && selected[0] === action.stop ? [] : [action.stop];
    else if (action.kind === "edit") enterElement(action.element);
    else intent(action);
  }
  /** The keyboard goes into a thing on the desk: the first place it can be written in. */
  function enterElement(element: string) {
    const body = root?.querySelector(`[data-element="${CSS.escape(element)}"] .body`);
    body
      ?.querySelector<HTMLElement>("textarea, input, [role='button'][tabindex='0'], button")
      ?.focus();
  }
  /** Shows what a section holds, or folds it: a menu's from what is held, a page's by reading it. */
  function fold(id: string, want?: boolean) {
    const at = originalStops.get(id)?.fold;
    if (!at || at.open === want) return false;
    if (at.menu) flip(shown, `${at.search}/${at.row}`);
    else intent({ kind: at.open ? "fold" : "inside", search: at.search, row: at.row });
    return true;
  }

  const keyboard: CanvasKeyboard = {
    stops: () => stops,
    label: m.desk_name(),
    role: m.home_canvas_role(),
    get inset() {
      return inset;
    },
    onkey(id, direction) {
      const stop = originalStops.get(id);
      if (!stop) return false;
      if (direction === "right" && stop.fold && !stop.fold.open) return fold(id, true);
      if (direction === "left" && stop.fold?.open) return fold(id, false);
      const to = stop.moves[direction];
      if (!to) return false;
      camera?.focus(to);
      return true;
    },
    onmove: (id) => showTip(id, true),
    onactivate: activate,
    onleave: () => {
      if (selected.length) selected = [];
      else intent({ kind: "field" });
    },
  };

  // What a node is shows soon after the pointer rests on it, and at once while one is already showing.
  const REST_MS = 140;
  const WARM_MS = 600;
  let hovered = $state<string | null>(null);
  let resting: ReturnType<typeof setTimeout> | undefined;
  let lastShown = 0;
  function showTip(id: string | null, now = false) {
    clearTimeout(resting);
    if (!id) {
      if (hovered) lastShown = performance.now();
      hovered = null;
      return;
    }
    if (now || hovered || performance.now() - lastShown < WARM_MS) hovered = id;
    else resting = setTimeout(() => (hovered = id), REST_MS);
  }
  onDestroy(() => clearTimeout(resting));
  const placeBeside = (rect: Rect, wide: number) => {
    const left = rect.x * view.zoom + view.x;
    const right = left + rect.width * view.zoom + 12;
    return {
      x: right + wide < width ? right : Math.max(8, left - wide - 12),
      y: Math.max(8, rect.y * view.zoom + view.y),
    };
  };
  // One selected part of the agent's work shows what it holds beside it, leaving
  // the node, the cable it hangs from and what hangs from it in sight.
  const onScreen = (box: Rect): Rect => {
    const offset = detail ? offsetOf(detail.node.id) : stationary;
    return {
      x: (box.x + offset.x) * view.zoom + view.x,
      y: (box.y + offset.y) * view.zoom + view.y,
      width: box.width * view.zoom,
      height: box.height * view.zoom,
    };
  };
  let detail = $derived.by(() => {
    if (selected.length !== 1) return null;
    const stop = originalStops.get(selected[0]!);
    const node = stop ? byNode.get(stop.node) : undefined;
    const held =
      node?.kind === "agent" ||
      node?.kind === "part" ||
      (node?.kind === "reply" && node.request.reply);
    if (!stop || !node || !held) return null;
    return {
      node,
      stop: stop.id,
      room: {
        x: 8,
        y: inset.top + 8,
        width: width - 16,
        height: height - inset.top - inset.bottom - 16,
      },
    };
  });
  let tip = $derived.by(() => {
    if (hovered && hovered === detail?.stop) return null;
    const stop = hovered ? stopAt(hovered) : undefined;
    const node = stop ? byNode.get(stop.node) : undefined;
    const said = stop && node ? tipOf(node, stop.id) : null;
    if (!stop || !said) return null;
    return { tip: said, ...placeBeside(stop.rect, 280) };
  });

  function selectThings(ids: readonly string[]) {
    picked = ids;
    nodes = reconcile(laid, nodes, dragging, picked);
  }

  function stopFollowing() {
    settledOn = lead;
    touched = true;
    framingCards = false;
    anchor = null;
    if (aim) camera?.glide(view, 0);
    aim = null;
  }

  function startDrag(id: string) {
    if (!placements) return false;
    const ids = homeDesk.mode === "select" && picked.includes(id) ? picked : [id];
    const changes = ids.flatMap((key) => {
      const head = heads.get(key);
      const box = head && byNode.get(head.root)?.box;
      return box ? [{ thing: head.thing, x: box.x, y: box.y }] : [];
    });
    const limits = bounds(changes.map(({ x, y }) => ({ x, y, width: 0, height: 0 })));
    if (!limits) return false;
    moving = { changes, limits, writer: placements };
    for (const motion of lastAnimation) motion.cancel();
    lastAnimation = [];
    dragging = new Map(ids.map((key) => [key, stationary]));
    stopFollowing();
    showTip(null);
    return true;
  }

  function moveDrag(delta: Point) {
    if (!moving) return;
    const { x, y, width, height } = moving.limits;
    const clamp = (value: number, min: number, max: number) =>
      Math.max(-DESK_COORDINATE_LIMIT - min, Math.min(DESK_COORDINATE_LIMIT - max, value));
    const offset = { x: clamp(delta.x, x, x + width), y: clamp(delta.y, y, y + height) };
    const previous = dragging;
    const old = previous.values().next().value;
    if (old && old.x === offset.x && old.y === offset.y) return;
    dragging = new Map([...previous.keys()].map((id) => [id, offset]));
    nodes = nodes.map((node) => {
      const at = previous.get(node.id);
      return at
        ? { ...node, position: moved(node.position, { x: offset.x - at.x, y: offset.y - at.y }) }
        : node;
    });
  }

  function finishDrag(drop: boolean) {
    const offset = dragging.values().next().value ?? stationary;
    const drag = moving;
    moving = null;
    dragging = new Map();
    stopFollowing();
    if (
      drop &&
      drag &&
      drag.writer === placements &&
      (Math.round(offset.x) || Math.round(offset.y))
    )
      drag.writer.place(drag.changes.map((change) => moved(change, offset)));
    renderLayout(proposed);
  }

  function tidy(who: "all" | "selection") {
    const things = [...heads].flatMap(([id, { thing, lane }]) =>
      lane.placement && (who === "all" || picked.includes(id)) ? [thing] : [],
    );
    if (!things.length || dragging.size) return;
    stopFollowing();
    placements?.tidy(things);
  }

  const SPOT_GAP = 40;
  const SPOT_EDGE = 24;
  // The desk's tools stand over the foot of the view.
  const SPOT_FOOT = 72;
  /** The top left of free room of a size in what is seen; where none is, the nearest, brought into view. */
  function spot(size: { width: number; height: number }) {
    if (width <= 0 || height <= 0) return null;
    const middle = {
      x: (width / 2 - view.x) / view.zoom,
      y: ((inset.top + height - inset.bottom) / 2 - view.y) / view.zoom,
    };
    const seen = {
      left: (SPOT_EDGE - view.x) / view.zoom,
      right: (width - SPOT_EDGE - view.x) / view.zoom,
      top: (inset.top + SPOT_EDGE - view.y) / view.zoom,
      bottom: (height - inset.bottom - SPOT_FOOT - view.y) / view.zoom,
    };
    const far = 1e6;
    const walls = [
      { x: seen.left - far - SPOT_GAP, y: -far, width: far, height: 2 * far },
      { x: seen.right + SPOT_GAP, y: -far, width: far, height: 2 * far },
      { x: -far, y: seen.top - far - SPOT_GAP, width: 2 * far, height: far },
      { x: -far, y: seen.bottom + SPOT_GAP, width: 2 * far, height: far },
    ];
    const taken = Object.values(laid.lanes).map((lane) => lane.box);
    const inside = freeSpot(middle, size, [...taken, ...walls], SPOT_GAP);
    const fits =
      inside.x - size.width / 2 >= seen.left - 8 &&
      inside.x + size.width / 2 <= seen.right + 8 &&
      inside.y - size.height / 2 >= seen.top - 8 &&
      inside.y + size.height / 2 <= seen.bottom + 8;
    const at = fits ? inside : freeSpot(middle, size, taken, SPOT_GAP);
    const box = { x: at.x - size.width / 2, y: at.y - size.height / 2, ...size };
    if (!fits) {
      touched = true;
      glide(
        keepInView(view, box, { ...room(), bottom: inset.bottom + SPOT_FOOT }),
        duration("base"),
      );
    }
    return { x: Math.round(box.x), y: Math.round(box.y) };
  }

  onMount(() => homeDesk.attach({ tidy, clear: () => selectThings([]), spot }));
  $effect(() => {
    const chosen = picked.flatMap((id) => heads.get(id)?.thing ?? []);
    const placedAny = [...heads.values()].some(({ lane }) => !!lane.placement);
    untrack(() => {
      homeDesk.chosen = chosen;
      homeDesk.placed = placedAny;
    });
  });
  $effect(() => {
    if (!root) return;
    return deskGesture(root, {
      enabled: () => !!placements,
      selecting: () => homeDesk.mode === "select",
      view: () => view,
      pan(x, y) {
        const next = { ...view, x: view.x + x, y: view.y + y };
        applyView(next);
        camera?.glide(next, 0);
      },
      start: startDrag,
      move: moveDrag,
      finish: finishDrag,
      marquee: (box) => (marquee = box),
      pick: (box) =>
        selectThings(
          [...heads].flatMap(([id, { root }]) => {
            const head = byNode.get(root);
            return head && overlaps(head.box, box) ? [id] : [];
          }),
        ),
      click(id, add) {
        selectThings(
          !add ? [id] : picked.includes(id) ? picked.filter((one) => one !== id) : [...picked, id],
        );
      },
    });
  });

  const ZOOM = { min: DESK_MIN_ZOOM, max: 1.5 };
  // Zooming waits for its first use, so the desk's first paint does not carry it.
  $effect(() => {
    const element = root;
    if (!element) return;
    let stop: (() => void) | undefined;
    let gone = false;
    void import("../lib/desk-zoom").then(({ deskZoom }) => {
      if (gone) return;
      stop = deskZoom(element, {
        view: () => view,
        aim: () => aim,
        range: ZOOM,
        room,
        started: () => {
          stopFollowing();
          showTip(null);
        },
        apply(next) {
          applyView(next);
          camera?.glide(next, 0);
        },
        glide: (next) => glide(next, duration("fast")),
      });
    });
    return () => {
      gone = true;
      stop?.();
    };
  });

  const NUDGE = 24;
  const LARGE_NUDGE = 96;
  const arrows: Record<string, Point> = {
    ArrowLeft: { x: -1, y: 0 },
    ArrowRight: { x: 1, y: 0 },
    ArrowUp: { x: 0, y: -1 },
    ArrowDown: { x: 0, y: 1 },
  };
  function editKeys(event: KeyboardEvent) {
    const target = event.target;
    if (!(target instanceof HTMLElement) || !placements || event.defaultPrevented) return;
    if (target !== document.body && !root?.contains(target)) return;
    if (target.closest("input, textarea, select, [contenteditable]")) return;
    if (event.key === "Escape" && picked.length) {
      event.preventDefault();
      event.stopPropagation();
      selectThings([]);
      return;
    }
    const arrow = arrows[event.key];
    if (!arrow || !event.altKey || event.ctrlKey || event.metaKey || dragging.size) return;
    const wrapper = target.closest<HTMLElement>(".desk-head");
    const head = heads.get(wrapper?.dataset.id ?? "");
    const stop = originalStops.get(target.dataset.canvasStop ?? "");
    const node = head && byNode.get(head.root);
    if (!head || !node || stop?.node !== head.root) return;
    event.preventDefault();
    stopFollowing();
    const step = event.shiftKey ? LARGE_NUDGE : NUDGE;
    const { x, y } = placements.position(head.thing) ?? node.box;
    placements.place([{ thing: head.thing, x: x + arrow.x * step, y: y + arrow.y * step }]);
  }

  const top: HomeTop = {
    intent,
    activate,
    fold: (id) => void fold(id),
    select(id, add) {
      selected = choose(selected, id, add);
    },
    selected: (id) => selected.includes(id),
    hover: (id) => showTip(id),
    lit: (node) => lit.has(node),
    arrived: (id) => {
      const lane = laneOf.get(id) ?? heads.get(id)?.lane;
      return !lane?.placement && arrived.motion(id) !== null;
    },
    icon: (ref) => (ref ? icon(ref) : null),
    mark: (place) => mark(place),
    saved: (search) => saved(search),
    get made() {
      return made;
    },
    settling: (request) => settling(request),
    get elements() {
      return elements;
    },
    measure,
    get map() {
      return map;
    },
  };
  setContext(homeTop, top);
  $effect(() => {
    const host = map;
    if (!host) return;
    host.focusWith((id) => camera?.focus(id));
    return () => host.focusWith(null);
  });
</script>

<svelte:window onkeydowncapture={editKeys} />

<div
  class="home-canvas"
  class:moving={dragging.size > 0}
  class:editable={!!placements}
  bind:this={root}
  bind:clientWidth={width}
  bind:clientHeight={height}
>
  {#if placed}
    <CanvasHost
      bind:nodes
      edges={[]}
      {nodeTypes}
      bind:viewport={() => view, applyView}
      zoom={ZOOM}
      virtualize
      nodeExtent={unbounded}
      zIndexMode="manual"
      panOnDrag={!placements || homeDesk.mode === "move"}
      {keyboard}
      onmovestart={(event) => {
        showTip(null);
        if (!event) return;
        touched = true;
        framingCards = false;
        aim = null;
      }}
      onpaneclick={() => {
        selected = [];
        if (homeDesk.mode === "select" && picked.length) selectThings([]);
      }}
      oncamera={(ready) => {
        camera = ready;
        if (drawn) handOver();
      }}
      oninit={() => {
        drawn = true;
        if (camera) handOver();
      }}
    />
  {/if}
  {#if marquee}
    <div
      class="marquee"
      aria-hidden="true"
      style:left={`${marquee.x}px`}
      style:top={`${marquee.y}px`}
      style:inline-size={`${marquee.width}px`}
      style:block-size={`${marquee.height}px`}
    ></div>
  {/if}
  {#if detail}{#await loadDetail() then { default: DetailCard }}<DetailCard
        node={detail.node}
        nodes={byNode}
        parents={laid.parents}
        room={detail.room}
        {onScreen}
      />{/await}{/if}
  {#if tip}<HoverCard tip={tip.tip} x={tip.x} y={tip.y} />{/if}
</div>

<style>
  .home-canvas {
    position: relative;
    inline-size: 100%;
    block-size: 100%;
  }

  .home-canvas.editable :global(.desk-head [data-canvas-stop]) {
    cursor: grab;
  }

  .home-canvas.moving :global(.desk-head [data-canvas-stop]) {
    cursor: grabbing;
  }

  /* Chosen: the thing and all that grew from it stand on a layer of the desk tinted a step
     towards the ink, with no edge of its own. */
  .home-canvas :global(.desk-picked::before) {
    position: absolute;
    z-index: -1;
    inset-block-start: var(--plate-y);
    inset-inline-start: var(--plate-x);
    inline-size: var(--plate-w);
    block-size: var(--plate-h);
    border-radius: var(--radius-panel);
    background: var(--desk-chosen);
    content: "";
    pointer-events: none;
  }

  .marquee {
    position: absolute;
    z-index: 3;
    border-radius: var(--radius-inset);
    background: var(--desk-chosen);
    pointer-events: none;
  }

  /* Selected: a ring of the accent, solid and flush, never a glow. */
  .home-canvas :global(.selected) {
    box-shadow: 0 0 0 2px var(--color-accent);
  }

  .home-canvas :global([data-canvas-stop]:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: 3px;
  }

  /* A node stays legible even if its entrance animation has not advanced. */
  .home-canvas :global(.arrive) {
    animation: node-in var(--motion-page) var(--ease-emphasized) backwards;
  }

  @keyframes node-in {
    from {
      translate: 0 8px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .home-canvas :global(.arrive) {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .home-canvas :global(.arrive) {
    animation: none;
  }
</style>
