<script lang="ts">
  import type { Node } from "@xyflow/svelte";
  import { onDestroy, setContext, tick, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { arrivals, bounds, type Rect, type Viewport } from "$shared/canvas";
  import { CanvasHost, type CanvasCamera, type CanvasKeyboard } from "$shared/canvas/host";
  import { duration, reducedMotion } from "$shared/lib/motion";
  import * as m from "$shared/i18n/messages";
  import type { IconRef } from "$shared/ipc/bindings";
  import { favicons } from "$domain/favicons";
  import type { HomeModel, Place } from "$domain/home";
  import type { SearchMark } from "$domain/desks";
  import type { AgentRequest } from "$domain/desk-agents";
  import { homeTop, type HomeTop, type MadeView } from "../lib/context";
  import type { HomeIntent } from "../lib/intent";
  import { AGENT_SPAN, AXIS, layout, type HomeNode } from "../lib/layout";
  import { deskDays } from "../lib/desk-days";
  import { choose, held } from "../lib/selection";
  import { tipOf } from "../lib/tip";
  import { clearOfTop } from "../lib/view";
  import AddressNode from "./nodes/AddressNode.svelte";
  import ChildNode from "./nodes/ChildNode.svelte";
  import DayMark from "./nodes/DayMark.svelte";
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

  let {
    home,
    agents = [],
    made = null,
    settling = () => false,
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
  }: {
    home: HomeModel;
    /** The requests to the agent on this desk, set among the searches by when they were asked. */
    agents?: readonly AgentRequest[];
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
  const shown = new SvelteSet<string>();
  let root = $state<HTMLDivElement>();
  let laid = $derived(
    layout(deskDays(home, agents), home.today.key, {
      expanded,
      open: opened,
      lead,
      shown,
      marked,
    }),
  );

  // Only what was not on the desk a moment ago arrives; the rest is simply there.
  const arrived = arrivals();
  const flowOf = (node: HomeNode): Node<{ item: HomeNode }> => ({
    id: node.id,
    type: node.kind,
    position: { x: node.box.x, y: node.box.y },
    width: node.box.width,
    height: node.box.height,
    data: { item: node },
    draggable: false,
    selectable: false,
    focusable: false,
    zIndex: node.kind === "lines" ? 0 : 1,
  });
  let nodes = $state.raw<Node[]>([]);
  $effect.pre(() => {
    const next = laid.nodes;
    untrack(() => {
      arrived.see(next);
      nodes = next.map(flowOf);
    });
  });
  let byStop = $derived(new Map(laid.stops.map((stop) => [stop.id, stop])));
  let byNode = $derived(new Map(laid.nodes.map((node) => [node.id, node])));
  // The keyboard starts on the marked or asked section of the search in front.
  let stops = $derived.by(() => {
    const first = laid.first ? byStop.get(laid.first) : undefined;
    return first ? [first, ...laid.stops.filter((stop) => stop !== first)] : laid.stops;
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
  $effect(() => onwork?.(bounds(laid.nodes.map((node) => node.box))));
  onDestroy(() => onwork?.(null));
  // The lines leading to what is selected, back to its request.
  let lit = $derived.by(() => {
    const path: string[] = [];
    for (const id of selected) {
      let at: string | undefined = byStop.get(id)?.node;
      while (at && !path.includes(at)) {
        path.push(at);
        at = laid.parents.get(at);
      }
    }
    return new Set(path);
  });

  const EDGE = 48;
  let width = $state(0);
  let height = $state(0);
  let view = $state({ x: 0, y: 0, zoom: 1 });
  let placed = $state(false);
  let camera: CanvasCamera | undefined;
  /** The person moved the view since the desk last went somewhere by itself. */
  let touched = false;

  /** What is drawn above a box on the desk, lines aside. */
  const aboveOf = (box: Rect) =>
    laid.nodes
      .filter((node) => node.kind !== "lines" && node.box.y + node.box.height <= box.y)
      .map((node) => node.box);
  // Wherever the desk goes by itself, it never leaves a neighbour cut by the
  // window's top edge, whose last line would read as a stray label.
  const clear = (next: Viewport, box: Rect) =>
    clearOfTop(next, box, aboveOf(box), inset.top + EDGE / 4, inset.top);
  const moves = (next: Viewport) =>
    Math.abs(next.x - view.x) >= 1 || Math.abs(next.y - view.y) >= 1 || next.zoom !== view.zoom;
  // A search stands with its request near the middle of the room, since that
  // is where its tree grows from, a little high so the trail under it shows;
  // a tree taller than the room is seen from a little further off, never so
  // far that its words stop reading.
  const FURTHEST = 0.8;
  function frame(box: Rect, fit = false): Viewport {
    const top = inset.top + EDGE / 2;
    const space = height - inset.bottom - EDGE / 2 - top;
    // A wide tree, the agent's, is seen from a little further off so all of it reads across.
    const wide = Math.max(box.width, AGENT_SPAN);
    const across = fit ? Math.max(0.75, (width - EDGE * 2) / wide) : 1;
    const zoom = Math.min(1, across, Math.max(FURTHEST, space / Math.max(1, box.height)));
    const tall = box.height * zoom;
    // With air to spare it stands a little high; without, it is centred in
    // all the room there is, so its foot is cut only when nothing else fits.
    const y =
      tall <= space
        ? top + (space - tall) * 0.4
        : inset.top + (height - inset.top - inset.bottom - tall) / 2;
    const next = { x: EDGE - box.x * zoom, y: y - box.y * zoom, zoom };
    // Tidying what stands above it never costs the search its own foot.
    const cleared = clear(next, box);
    const foot = (box.y + box.height) * zoom + cleared.y;
    return foot <= height - inset.bottom ? cleared : next;
  }
  /** A finished request shows its result first, with as much of the way to it as fits behind. */
  function frameLane(lane: { box: Rect; focus?: Rect }, key: string): Viewport {
    const next = frame(lane.box, key.startsWith("agent:"));
    if (!lane.focus) return next;
    const right = (lane.focus.x + lane.focus.width) * next.zoom + next.x;
    const room = width - EDGE;
    return right > room ? { ...next, x: next.x - (right - room) } : next;
  }
  const inView = (box: Rect) =>
    box.y * view.zoom + view.y >= inset.top &&
    (box.y + box.height) * view.zoom + view.y <= height - inset.bottom &&
    box.x * view.zoom + view.x >= 0 &&
    (box.x + box.width) * view.zoom + view.x <= width;
  let firstHead: Rect | null = null;
  // Where the desk rests: on the search in front, or with its trail under the day's words.
  function atRest(head: Rect | null): Viewport {
    const all = lead || rest === null ? null : bounds(laid.nodes.map((node) => node.box));
    if (all) return { x: Math.max(EDGE, width / 2 - AXIS) - all.x, y: rest! - all.y, zoom: 1 };
    const key = lead ?? Object.keys(laid.lanes)[0];
    const lane = key ? laid.lanes[key] : undefined;
    if (head && lane?.box === head) return frameLane(lane, key!);
    return head ? frame(head) : { x: EDGE, y: inset.top + EDGE, zoom: 1 };
  }
  $effect.pre(() => {
    if (placed || width <= 0) return;
    firstHead = laid.head;
    view = atRest(firstHead);
    placed = true;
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
          touched = false;
          const next = atRest(laid.head);
          if (camera && moves(next)) camera.glide(next, reducedMotion() ? 0 : duration("base"));
        }),
    );
  });

  // What the person is looking at stays where it is when something before it grows.
  let anchor: { lane: string; y: number } | null = null;
  $effect.pre(() => {
    const lanes = laid.lanes;
    untrack(() => {
      if (!placed) return;
      if (anchor) {
        const now = lanes[anchor.lane]?.box.y;
        if (now !== undefined && now !== anchor.y)
          view = { ...view, y: view.y - (now - anchor.y) * view.zoom };
      }
      const middle = (height / 2 - view.y) / view.zoom;
      let best: { lane: string; y: number; off: number } | null = null;
      for (const [lane, { box }] of Object.entries(lanes)) {
        const off =
          middle < box.y
            ? box.y - middle
            : middle > box.y + box.height
              ? middle - box.y - box.height
              : 0;
        if (!best || off < best.off) best = { lane, y: box.y, off };
      }
      anchor = best && { lane: best.lane, y: best.y };
    });
  });

  // The desk follows its lead search as it grows, gently, until the person moves the view.
  $effect(() => {
    const lane = lead ? laid.lanes[lead] : undefined;
    if (!lane || !placed || lane.box === firstHead) return;
    untrack(() => {
      if (touched || !camera) return;
      // The agent's tree is laid so a step never moves what is drawn; the view
      // stays as still, until what grows would leave the room.
      if (lead!.startsWith("agent:") && inView(lane.box)) return;
      const next = frameLane(lane, lead!);
      if (moves(next)) camera.glide(next, reducedMotion() ? 0 : duration("page"));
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
    touched = false;
    if (keyed) camera.focus(lane.first ?? `s:${search}`);
    const next = frameLane(lane, search);
    if (moves(next)) camera.glide(next, reducedMotion() ? 0 : duration("base"));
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
    const action = byStop.get(id)?.activate;
    if (!action) return;
    if (action.kind === "more") flip(expanded, action.key);
    else if (action.kind === "open") openSearch(action.search);
    else if (action.kind === "menu") flip(shown, `${action.search}/${action.row}`);
    else if (action.kind === "menuAll") shown.add(`${action.search}/${action.row}/all`);
    else if (action.kind === "detail")
      selected = selected.length === 1 && selected[0] === action.stop ? [] : [action.stop];
    else intent(action);
  }
  /** Shows what a section holds, or folds it: a menu's from what is held, a page's by reading it. */
  function fold(id: string, want?: boolean) {
    const at = byStop.get(id)?.fold;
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
      const stop = byStop.get(id);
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
  const onScreen = (box: Rect): Rect => ({
    x: box.x * view.zoom + view.x,
    y: box.y * view.zoom + view.y,
    width: box.width * view.zoom,
    height: box.height * view.zoom,
  });
  let detail = $derived.by(() => {
    if (selected.length !== 1) return null;
    const stop = byStop.get(selected[0]!);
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
    const stop = hovered ? byStop.get(hovered) : undefined;
    const node = stop ? byNode.get(stop.node) : undefined;
    const said = stop && node ? tipOf(node, stop.id) : null;
    if (!stop || !said) return null;
    return { tip: said, ...placeBeside(stop.rect, 280) };
  });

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
    arrived: (id) => arrived.motion(id) !== null,
    icon: (ref) => (ref ? icon(ref) : null),
    mark: (place) => mark(place),
    saved: (search) => saved(search),
    get made() {
      return made;
    },
    settling: (request) => settling(request),
  };
  setContext(homeTop, top);
</script>

<div class="home-canvas" bind:this={root} bind:clientWidth={width} bind:clientHeight={height}>
  {#if placed}
    <CanvasHost
      bind:nodes
      edges={[]}
      {nodeTypes}
      bind:viewport={view}
      zoom={{ min: 0.3, max: 1.5 }}
      virtualize
      {keyboard}
      onmovestart={(event) => {
        showTip(null);
        if (event) touched = true;
      }}
      onpaneclick={() => (selected = [])}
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

  /* Selected: a ring of the accent, solid and flush, never a glow. */
  .home-canvas :global(.selected) {
    box-shadow: 0 0 0 2px var(--color-accent);
  }

  .home-canvas :global([data-canvas-stop]:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: 3px;
  }

  /* A node new to the desk rises into its place as it fades in. */
  .home-canvas :global(.arrive) {
    animation: node-in var(--motion-page) var(--ease-emphasized) backwards;
  }

  @keyframes node-in {
    from {
      opacity: 0;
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
