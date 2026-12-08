<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type { CanvasKeyboard } from "$shared/canvas/host";
  import {
    FlowStarts,
    FLOW,
    foldedOrder,
    openRun,
    type CanvasSearchGroup,
    type DeskFlow,
    type DeskWork,
    type FlowRun,
  } from "$shared/canvas";
  import type { ThreadView } from "$domain/home";
  import { desks, deskThingKey } from "$domain/desks";
  import { favicons } from "$domain/favicons";
  import { uiCommands } from "$domain/ui-commands";
  import * as m from "$shared/i18n/messages";
  import type { HomeSearchStage } from "../lib/search-stage";
  import type { HomeTop } from "../lib/context";
  import { choose } from "../lib/selection";
  import type { HomeNode } from "../lib/layout";
  import { AGENT_RUN, spine } from "../lib/spine";
  import LazyView from "$shared/ui/LazyView";
  const loadGroup = () => import("./HomeSearchGroup.svelte");
  const DESK_COMMANDS = new Set(["desk.previousMoment", "desk.nextMoment", "desk.overview"]);
  const startOf = (key: string, minutes: number) => {
    const [year, month, date] = key.split("-").map(Number);
    return new Date(year!, month! - 1, date!, 0, minutes).getTime();
  };

  let {
    stage,
    children,
    onfield,
    focus,
    top,
    bottom,
    work = null,
  }: {
    stage: HomeSearchStage;
    children: Snippet<
      [readonly CanvasSearchGroup[], CanvasKeyboard, string | null, boolean, DeskFlow]
    >;
    onfield: () => void;
    focus: (id: string) => void;
    top: number;
    bottom: number;
    /** The desk's agent work: its requests, the open one's room, and the person's things. */
    work?: DeskWork | null;
  } = $props();
  /*
   * The desk's runs: its searches and its agent requests, in the order they
   * were started. One is open: the newest started, or the one the person (or
   * native, showing a search) opened since; every other one is a stack.
   */
  const agentThreads = $derived(
    new Map(
      (work?.runs ?? []).map((run): [string, ThreadView] => {
        const key = `${AGENT_RUN}${run.card}`;
        return [
          key,
          {
            id: key,
            title: run.request,
            created: run.at,
            updated: run.at,
            moments: [
              {
                id: run.element,
                thread: key,
                kind: "agent",
                query: run.request,
                engine: null,
                at: run.at,
                from: null,
                state: run.live ? "reading" : "settled",
                finding: run.headline,
                pages: [],
                results: run.picture,
                hits: [],
                contacted: 0,
              },
            ],
          },
        ];
      }),
    ),
  );
  const drawnEntries = $derived(
    new Map(
      [stage.home.today, ...stage.home.earlier].flatMap((day) =>
        day.entries.map((entry) => [entry.id, startOf(day.key, entry.at)] as const),
      ),
    ),
  );
  const runs = $derived<FlowRun[]>([
    ...stage.threads.flatMap((thread) =>
      thread.moments.flatMap((moment) =>
        drawnEntries.has(moment.id) ? [{ key: moment.id, at: moment.at }] : [],
      ),
    ),
    ...(work?.runs ?? []).map((run) => ({ key: `${AGENT_RUN}${run.card}`, at: run.at })),
  ]);
  /** Typed addresses stand in the column by when they were opened; they never open there. */
  const addresses = $derived<FlowRun[]>(
    [stage.home.today, ...stage.home.earlier].flatMap((day) =>
      day.entries.flatMap((entry) =>
        entry.kind === "address" ? [{ key: entry.id, at: startOf(day.key, entry.at) }] : [],
      ),
    ),
  );
  /** The run that started last, or that the person or native opened since. */
  let picked = $state<string | null>(null);
  /** Counted each time a run starts or is opened: the camera goes to the open run. */
  let serial = $state(0);
  const starts = new FlowStarts();
  // Agent work reads in after the searches: nothing counts as started until both are in.
  $effect.pre(() => {
    const list = runs;
    if (!work) return;
    untrack(() => {
      const started = starts.started(list);
      if (started === null) return;
      // What started is open, whatever time its id carries.
      picked = started;
      serial++;
    });
  });
  let shownSerial = untrack(() => stage.centre?.serial ?? null);
  $effect.pre(() => {
    const centre = stage.centre;
    if (!centre || centre.serial === shownSerial) return;
    shownSerial = centre.serial;
    untrack(() => {
      picked = centre.search;
      serial++;
    });
  });
  function openRunByHand(key: string) {
    if (stage.overview) stage.onoverview(false);
    picked = key;
    serial++;
  }
  const kept = $derived(openRun(runs, picked));
  const open = $derived(stage.overview ? null : kept);
  const folded = $derived(foldedOrder([...runs, ...addresses], open));
  // Only the open run's map is held whole; every other folds to its light form.
  $effect(() => {
    const host = stage.map;
    const keep = open;
    const maps = stage.home.today.entries
      .concat(stage.home.earlier.flatMap((day) => day.entries))
      .flatMap((entry) => (entry.kind === "map" ? [entry.id] : []));
    if (!host) return;
    untrack(() => {
      for (const id of maps) {
        if (id === keep) host.unfold(id);
        else if (!host.folded.has(id)) host.fold(id);
      }
    });
  });
  const expanded = new SvelteSet<string>();
  const shown = new SvelteSet<string>();
  /** Moments the person moved by hand while the desk is open: only these leave their place. */
  const moved = new SvelteSet<string>();
  let selected = $state<string[]>([]);
  const agentSize = $derived(
    work?.open && open === `${AGENT_RUN}${work.open.card}`
      ? { width: work.open.width, height: work.open.height }
      : null,
  );
  const laid = $derived(
    spine([stage.home.today, ...stage.home.earlier], {
      expanded,
      shown,
      open: stage.open ?? [],
      lead: stage.lead ?? null,
      marked: stage.marked ?? null,
      ...(stage.map ? { map: stage.map } : {}),
      threads: stage.threads,
      run: open,
      folded,
      overview: stage.overview,
      current: kept,
      agents: agentThreads,
      agentSize,
      placement: (thing) => stage.placements?.position(thing),
      pinned: (thing) =>
        moved.has(deskThingKey(thing)) ? stage.placements?.position(thing) : undefined,
      ...(work?.boxes.length ? { around: work.boxes } : {}),
    }),
  );
  /** Which run stands open and where, for the agents' work and the camera. */
  const flow = $derived<DeskFlow>({
    open,
    agent: open?.startsWith(AGENT_RUN) ? open.slice(AGENT_RUN.length) : null,
    anchor: laid.anchor,
    lead: !stage.overview && folded.length ? FLOW.stack.width + FLOW.aside : 0,
    serial,
    overview: stage.overview,
  });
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
      case "run":
        openRunByHand(action.run);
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
        ...(key === open ? { focus: "moment" as const } : {}),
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
  const order = $derived(runs.toSorted((a, b) => a.at - b.at).map((run) => run.key));
  const groupLabel = (search: string) => {
    const entry = entries.get(search);
    return entry && entry.kind !== "address" ? entry.text : null;
  };
  /** ⌘[ and ⌘]: the run started before or after the open one opens instead. */
  function step(by: -1 | 1) {
    const at = open ? order.indexOf(open) : order.length;
    const next = order[at < 0 ? order.length - 1 : at + by];
    if (next) openRunByHand(next);
  }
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
      else step(command.id === "desk.previousMoment" ? -1 : 1);
    });
  });
  let host = $state<HTMLElement>();
</script>

{#snippet group(id: string)}
  {@const lane = byId.get(id)}
  {#if lane}
    <!-- The open search moves whole to another desk from its menu, like its stack. -->
    <div
      class="run-menu"
      role="presentation"
      oncontextmenu={(event) => {
        const search = lane.thing?.search;
        const from = desks.current?.id;
        if (!search || !from || event.defaultPrevented) return;
        event.preventDefault();
        desks.askMove({
          from,
          items: [{ kind: "moment", moment: search }],
          label: groupLabel(search) ?? "",
          at: { x: event.clientX, y: event.clientY },
        });
      }}
    >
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
    </div>
  {/if}
{/snippet}

{@render children(groups, keyboard, laid.first, !!open, flow)}
<div class="desk-host" bind:this={host}></div>

<style>
  .run-menu {
    display: contents;
  }

  .desk-host {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }
</style>
