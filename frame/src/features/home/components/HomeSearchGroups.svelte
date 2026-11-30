<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import type { CanvasKeyboard } from "$shared/canvas/host";
  import { type CanvasSearchGroup, type Viewport } from "$shared/canvas";
  import { deskThingKey, type DeskPlacement } from "$domain/desks";
  import { favicons } from "$domain/favicons";
  import * as m from "$shared/i18n/messages";
  import type { HomeSearchStage } from "../lib/search-stage";
  import type { HomeTop } from "../lib/context";
  import { choose } from "../lib/selection";
  import { layout, type HomeNode } from "../lib/layout";
  import LazyView from "$shared/ui/LazyView";
  const loadGroup = () => import("./HomeSearchGroup.svelte");

  let {
    stage,
    children,
    onfield,
    focus,
    top,
    bottom,
    camera = null,
  }: {
    stage: HomeSearchStage;
    children: Snippet<[readonly CanvasSearchGroup[], CanvasKeyboard, string | null]>;
    onfield: () => void;
    focus: (id: string) => void;
    top: number;
    bottom: number;
    /** Where the canvas the groups are drawn on is seen from, once it has settled. */
    camera?: Viewport | null;
  } = $props();
  const expanded = new SvelteSet<string>();
  const shown = new SvelteSet<string>();
  const anchors = new SvelteMap<string, DeskPlacement>();
  const tidying = new SvelteSet<string>();
  let selected = $state<string[]>([]);
  let innerHeight = $state(0);
  const laid = $derived(
    layout([stage.home.today, ...stage.home.earlier], stage.home.today.key, {
      expanded,
      shown,
      open: stage.open ?? [],
      lead: stage.lead ?? null,
      marked: stage.marked ?? null,
      ...(stage.map ? { map: stage.map } : {}),
      ...(innerHeight > 0 && camera
        ? { stackFoot: (innerHeight - bottom - camera.y) / camera.zoom }
        : {}),
      placement: (thing) => {
        const key = deskThingKey(thing);
        if (tidying.has(key)) return undefined;
        return stage.placements?.position(thing) ?? anchors.get(key);
      },
    }),
  );
  // A new search re-flows the desk newest first: it stands in front and every
  // older map folds into the column under it.
  let newestSeen: string | null | undefined;
  $effect.pre(() => {
    const newest = stage.home.today.entries.find((entry) => entry.kind !== "address")?.id ?? null;
    untrack(() => {
      if (newestSeen !== undefined && newest !== null && newest !== newestSeen) anchors.clear();
      newestSeen = newest;
    });
  });
  const nodes = $derived(new Map(laid.nodes.map((node) => [node.id, node])));
  $effect(() => {
    const current = laid;
    const known = nodes;
    untrack(() => {
      const retained = new SvelteSet<string>();
      for (const { thing, root } of Object.values(current.lanes)) {
        const head = root ? known.get(root) : undefined;
        // A folded search stands in the column with the others, never where it once stood open.
        if (!thing || !head || head.kind === "chip" || head.kind === "folded") continue;
        const key = deskThingKey(thing);
        retained.add(key);
        if (!anchors.has(key) && !tidying.has(key) && !stage.placements?.position(thing))
          anchors.set(key, { x: head.box.x, y: head.box.y });
      }
      for (const key of anchors.keys()) if (!retained.has(key)) anchors.delete(key);
    });
  });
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
  const folded = (head: HomeNode | "" | undefined) => !!head && head.kind === "chip";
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
  };
  $effect(() => {
    const host = stage.map;
    if (!host) return;
    host.focusWith(focus);
    return () => host.focusWith(null);
  });
  const groups = $derived.by(() =>
    [stage.home.today, ...stage.home.earlier].flatMap((day) =>
      day.entries.flatMap((entry): CanvasSearchGroup[] => {
        const lane = laid.lanes[entry.id];
        if (!lane) return [];
        const head = lane.root && nodes.get(lane.root);
        const { thing, box } = lane;
        const drawn = new Set(lane.nodes);
        const placement = stage.placements;
        return [
          {
            id: idFor(entry.id),
            label: entry.kind === "address" ? entry.title || entry.host : entry.text,
            box,
            head: lane.head,
            ...(entry.kind === "map" && (stage.open ?? []).includes(entry.id)
              ? { map: { born: entry.state !== "reading", content: contentOf(entry.id) } }
              : {}),
            stops: laid.stops.filter((stop) => drawn.has(stop.node)).map((stop) => stop.id),
            draw: group,
            draggable: !!(placement && thing && head) && !folded(head),
            place: async (x, y) =>
              placement && thing && head
                ? placement.place([{ thing, x: x + head.box.x - box.x, y: y + head.box.y - box.y }])
                : false,
            tidy: async () => {
              if (!placement || !thing) return false;
              const key = deskThingKey(thing);
              tidying.add(key);
              try {
                const applied = await placement.tidy([thing]);
                if (applied) anchors.delete(key);
                return applied;
              } finally {
                tidying.delete(key);
              }
            },
          },
        ];
      }),
    ),
  );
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

<svelte:window bind:innerHeight />

{@render children(groups, keyboard, laid.first)}
