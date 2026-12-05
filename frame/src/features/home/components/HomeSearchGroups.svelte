<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type { CanvasKeyboard } from "$shared/canvas/host";
  import { type CanvasSearchGroup, type DeskWork, type Viewport } from "$shared/canvas";
  import { deskThingKey } from "$domain/desks";
  import { favicons } from "$domain/favicons";
  import { uiCommands } from "$domain/ui-commands";
  import * as m from "$shared/i18n/messages";
  import type { HomeSearchStage } from "../lib/search-stage";
  import type { HomeTop } from "../lib/context";
  import { choose } from "../lib/selection";
  import type { HomeNode } from "../lib/layout";
  import { spine, trailStop } from "../lib/spine";
  import LazyView from "$shared/ui/LazyView";
  import EdgePills from "./EdgePills.svelte";
  const loadGroup = () => import("./HomeSearchGroup.svelte");
  const DESK_COMMANDS = new Set(["desk.previousMoment", "desk.nextMoment", "desk.overview"]);
  const MINUTE = 60_000;

  let {
    stage,
    children,
    onfield,
    focus,
    top,
    bottom,
    camera = null,
    moving = false,
    extra = [],
    work = null,
    deskCamera = null,
  }: {
    stage: HomeSearchStage;
    children: Snippet<[readonly CanvasSearchGroup[], CanvasKeyboard, string | null, boolean]>;
    onfield: () => void;
    focus: (id: string) => void;
    top: number;
    bottom: number;
    /** Where the canvas the groups are drawn on is seen from, once it has settled. */
    camera?: Viewport | null;
    /** The person is moving the camera: `camera` is where it last rested. */
    moving?: boolean;
    /** What else stands on the desk beside its moments, counted at its edges too. */
    extra?: readonly CanvasSearchGroup[];
    /** The desk's camera: keeps a search just gone to in view while it settles. */
    deskCamera?: {
      bring: (target: { search: string }, since?: number) => Promise<boolean>;
      moves: () => number;
    } | null;
    /** The desk's agent work: where it stands, how many requests it has, when the newest was asked. */
    work?: DeskWork | null;
  } = $props();
  /**
   * Whichever was asked last, a search or an agent, is the work in front:
   * after an agent request every map folds to its card, and a search drawn
   * open stands clear below the agents' work. Seen happening, the order is
   * exact; on opening it is read from the times, a search winning a tie.
   */
  let latest = $state<"search" | "agent" | null>(null);
  let centred = untrack(() => stage.centre?.serial ?? null);
  $effect.pre(() => {
    const serial = stage.centre?.serial ?? null;
    if (serial !== null && serial !== centred) latest = "search";
    centred = serial;
  });
  let requests = untrack(() => work?.requests ?? null);
  $effect.pre(() => {
    const count = work?.requests ?? null;
    if (count === null) return;
    if (requests !== null && count > requests) latest = "agent";
    requests = count;
  });
  const searchedAt = $derived(
    Math.max(-Infinity, ...stage.threads.map((thread) => thread.updated)),
  );
  const agentInFront = $derived(
    !stage.overview &&
      (latest ? latest === "agent" : work?.at != null && work.at >= searchedAt + MINUTE),
  );
  const expanded = new SvelteSet<string>();
  const shown = new SvelteSet<string>();
  /** Moments the person moved by hand while the desk is open: only these leave their place. */
  const moved = new SvelteSet<string>();
  let selected = $state<string[]>([]);
  const laid = $derived(
    spine([stage.home.today, ...stage.home.earlier], {
      expanded,
      shown,
      open: stage.open ?? [],
      lead: stage.lead ?? null,
      marked: stage.marked ?? null,
      ...(stage.map ? { map: stage.map } : {}),
      threads: stage.threads,
      current: stage.current,
      overview: stage.overview,
      placement: (thing) => stage.placements?.position(thing),
      pinned: (thing) =>
        moved.has(deskThingKey(thing)) ? stage.placements?.position(thing) : undefined,
      folded: (search) => !(stage.map?.isOpen(search) ?? true),
      settled: agentInFront,
      ...(work?.boxes.length ? { around: work.boxes } : {}),
    }),
  );
  const nodes = $derived(new Map(laid.nodes.map((node) => [node.id, node])));
  const stops = $derived(new Map(laid.stops.map((stop) => [stop.id, stop])));
  // What a map draws, in canvas space: the view frames this rather than the room it keeps.
  const contentOf = (entry: string) => {
    const node = nodes.get(`m:${entry}`);
    if (node?.kind !== "map") return undefined;
    const { content } = node.laid;
    return { ...content, x: node.box.x + content.x, y: node.box.y + content.y };
  };
  const idFor = (entry: string) => `desk-search:${entry}`;
  const byId = $derived(
    new Map(Object.entries(laid.lanes).map(([entry, lane]) => [idFor(entry), lane])),
  );
  const settled = (head: HomeNode | "" | undefined) =>
    !head || head.kind === "trail" || head.kind === "address";
  const flip = (set: SvelteSet<string>, key: string) => {
    if (!set.delete(key)) set.add(key);
  };

  function fold(id: string, want?: boolean) {
    const at = stops.get(id)?.fold;
    if (!at || at.open === want) return false;
    if (at.menu) flip(shown, `${at.search}/${at.row}`);
    else stage.onintent({ kind: at.open ? "fold" : "inside", search: at.search, row: at.row });
    return true;
  }
  function activate(id: string) {
    const action = stops.get(id)?.activate;
    if (!action) return;
    switch (action.kind) {
      case "more":
        flip(expanded, action.key);
        break;
      case "open":
        stage.onopen?.(action.search);
        break;
      case "menu":
        flip(shown, `${action.search}/${action.row}`);
        break;
      case "menuAll":
        shown.add(`${action.search}/${action.row}/all`);
        break;
      case "edit":
        break;
      default:
        stage.onintent(action);
    }
  }
  const keyboard: CanvasKeyboard = {
    label: m.desk_name(),
    role: m.home_canvas_role(),
    stops: () => laid.stops,
    get inset() {
      return { top, bottom };
    },
    onkey(id, direction) {
      const stop = stops.get(id);
      if (!stop) return false;
      if (direction === "right" && stop.fold && !stop.fold.open) return fold(id, true);
      if (direction === "left" && stop.fold?.open) return fold(id, false);
      const next = stop.moves[direction];
      if (!next) return false;
      focus(next);
      return true;
    },
    onactivate: activate,
    onleave: () => onfield(),
  };
  const context: HomeTop = {
    intent: (intent) => stage.onintent(intent),
    activate,
    fold: (id) => void fold(id),
    select: (id, add) => (selected = choose(selected, id, add)),
    selected: (id) => selected.includes(id),
    hover: () => {},
    lit: (id) => selected.includes(id),
    arrived: () => false,
    icon: (ref) => favicons.image(ref),
    mark: (place) => stage.mark?.(place) ?? null,
    saved: (search) => stage.saved?.(search) ?? null,
    elements: null,
    measure: () => {},
    get map() {
      return stage.map;
    },
    ledger: (moment) => stage.ledger(moment),
    get well() {
      return stage.well ?? null;
    },
  };
  $effect(() => {
    const host = stage.map;
    if (!host) return;
    host.focusWith(focus);
    return () => host.focusWith(null);
  });
  const entries = $derived(
    new Map(
      [stage.home.today, ...stage.home.earlier].flatMap((day) =>
        day.entries.map((entry) => [entry.id, entry] as const),
      ),
    ),
  );
  // The thread drawn open and its card: the overview marks the card alone.
  const open = $derived(
    stage.overview || agentInFront
      ? null
      : (stage.threads.find((thread) => thread.id === stage.current) ?? stage.threads.at(-1)),
  );
  const moments = $derived(new Set(open?.moments.map((moment) => moment.id) ?? []));
  const card = $derived(open ? trailStop(open.id) : null);
  const groups = $derived(
    Object.entries(laid.lanes).map(([key, lane]): CanvasSearchGroup => {
      const head = lane.root ? nodes.get(lane.root) : nodes.get(lane.nodes.at(-1) ?? "");
      const entry = entries.get(key);
      const { thing, box } = lane;
      const drawn = new Set(lane.nodes);
      const placement = stage.placements;
      return {
        id: idFor(key),
        label:
          head?.kind === "trail"
            ? head.thread.title
            : !entry
              ? ""
              : entry.kind === "address"
                ? entry.title || entry.host
                : entry.text,
        box,
        head: lane.head,
        ...(moments.has(key)
          ? { focus: "moment" as const }
          : key === card
            ? { focus: "card" as const }
            : {}),
        ...(entry?.kind === "map" && head?.kind === "map"
          ? { map: { born: entry.state !== "reading", content: contentOf(entry.id) } }
          : {}),
        stops: laid.stops.filter((stop) => drawn.has(stop.node)).map((stop) => stop.id),
        draw: group,
        draggable: !!(placement && thing && head) && !settled(head),
        place: async (x, y) => {
          if (!placement || !thing || !head) return false;
          moved.add(deskThingKey(thing));
          return placement.place([{ thing, x: x + head.box.x - box.x, y: y + head.box.y - box.y }]);
        },
        tidy: async () => {
          if (!placement || !thing) return false;
          const applied = await placement.tidy([thing]);
          if (applied) moved.delete(deskThingKey(thing));
          return applied;
        },
      };
    }),
  );
  /**
   * The search just gone to and where it was drawn: its lane can still move as
   * its thread and map arrive, and the camera brings it back each time until it
   * rests a moment, unless the person has moved the camera since.
   */
  let arriving: { search: string; since: number; drawn: string; until: number } | null = null;
  const ARRIVING_MS = 1600;
  const drawnKey = (search: string) => {
    const group = groups.find((one) => one.id === idFor(search));
    const box = group ? (group.map?.content ?? group.box) : null;
    return box ? `${box.x} ${box.y} ${box.width} ${box.height}` : "";
  };
  let arrivedSerial = untrack(() => stage.centre?.serial ?? null);
  $effect.pre(() => {
    const centre = stage.centre;
    if (!centre || centre.serial === arrivedSerial) return;
    arrivedSerial = centre.serial;
    untrack(() => {
      arriving = deskCamera
        ? {
            search: centre.search,
            since: deskCamera.moves(),
            drawn: drawnKey(centre.search),
            until: performance.now() + ARRIVING_MS,
          }
        : null;
    });
  });
  $effect(() => {
    void groups;
    untrack(() => {
      const held = arriving;
      if (!held || !deskCamera) return;
      if (performance.now() > held.until) {
        arriving = null;
        return;
      }
      const drawn = drawnKey(held.search);
      if (!drawn || drawn === held.drawn) return;
      // First drawn now: the canvas frames it as it lands.
      const landed = !held.drawn;
      held.drawn = drawn;
      held.until = performance.now() + ARRIVING_MS;
      if (landed) return;
      void deskCamera.bring({ search: held.search }, held.since).then((moved) => {
        if (!moved && arriving === held) arriving = null;
      });
    });
  });
  const order = $derived(
    stage.threads.flatMap((thread) => thread.moments.map((moment) => moment.id)),
  );
  // Native sends these only for the desk: ⌘[ and ⌘] go back and forward on a page.
  let handled = untrack(() => uiCommands.uiCommand().seq);
  $effect(() => {
    const command = uiCommands.uiCommand();
    if (command.seq === handled) return;
    handled = command.seq;
    if (!DESK_COMMANDS.has(command.id) || !order.length) return;
    if (!host?.isConnected || !(host.checkVisibility?.() ?? true)) return;
    // A menu choice is the person's word, the field's focus at rest included;
    // only an editor writing rich text keeps its own brackets.
    if (document.activeElement?.closest('[contenteditable]:not([contenteditable="false"])')) return;
    untrack(() => {
      if (command.id === "desk.overview") stage.onoverview(!stage.overview);
      else stage.onstep(command.id === "desk.previousMoment" ? -1 : 1);
    });
  });
  let host = $state<HTMLElement>();
</script>

{#snippet group(id: string)}
  {@const lane = byId.get(id)}
  {#if lane}
    <LazyView
      loader={loadGroup}
      loadingLabel=""
      failureLabel={m.surface_render_failed()}
      retryLabel={m.surface_retry()}
    >
      {#snippet children(Group)}<Group
          nodes={lane.nodes.flatMap((key) => nodes.get(key) ?? [])}
          box={lane.box}
          head={lane.root}
          top={context}
        />{/snippet}
    </LazyView>
  {/if}
{/snippet}

{@render children(groups, keyboard, laid.first, !!open)}
<div class="edges" bind:this={host}>
  <EdgePills
    groups={extra.length ? [...groups, ...extra] : groups}
    avoid={work?.boxes}
    {camera}
    {moving}
    {top}
    {bottom}
    onreveal={(group) => {
      const stop = [...groups, ...extra].find((one) => one.id === group)?.stops[0];
      if (stop) focus(stop);
    }}
  />
</div>

<style>
  .edges {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }
</style>
