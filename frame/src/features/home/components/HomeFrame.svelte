<script lang="ts">
  import { onMount, untrack, type Component, type ComponentProps, type Snippet } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import Button from "$shared/ui/Button";
  import * as m from "$shared/i18n/messages";
  import type { MapTarget } from "$shared/ipc/bindings";
  import type { Rect, Viewport } from "$shared/canvas";
  import {
    home,
    threads,
    type Entry,
    type HomeModel,
    type Place,
    type Refused,
    type Search,
  } from "$domain/home";
  import { favicons } from "$domain/favicons";
  import { tabs } from "$domain/tabs";
  import {
    desks,
    deskRefusalText,
    type DeskElementKind,
    type DeskRefusal,
    type DeskThing,
  } from "$domain/desks";
  import { latest as shownByNative, taken as shownTaken } from "$session/home-show.svelte";
  import * as deskFollow from "$session/desk-follow";
  import type HomeCanvas from "./HomeCanvas.svelte";
  import { Front } from "../lib/front.svelte";
  import type { HomeIntent } from "../lib/intent";
  import type { ElementView } from "../lib/context";
  import type { DeskResources } from "../lib/desk-resources.svelte";
  import { ELEMENT } from "../lib/elements";
  import { homeDesk } from "../lib/editing.svelte";
  const loadDeskTools = () => import("./DeskTools.svelte");
  import type { MapHost } from "../lib/map/host.svelte";
  import { loadMapKit } from "../lib/map/kit";
  import { EngineWell } from "../lib/map/well.svelte";
  import { deskDays } from "../lib/desk-days";
  // Fetched once the desk holds something of the person's, or they put something on it.
  const loadResources = () => import("../lib/desk-resources.svelte");

  import type { HomeSearchStage } from "../lib/search-stage";

  type Canvas = Component<ComponentProps<typeof HomeCanvas>>;
  let {
    top = 0,
    foot = 82,
    rest = null,
    rested = 0,
    kept = true,
    load = () => import("./HomeCanvas.svelte"),
    onfield,
    onask,
    onsearching,
    onready,
    onviewport,
    onwork,
    element = null,
    ontools,
    integrated,
    scope,
    onattach,
  }: {
    /** How much of the top the field's band covers. */
    top?: number;
    integrated?: Snippet<[HomeSearchStage]>;
    scope?: { profile: string; space: string; desk: string | null };
    /** How much of the foot the page's figures cover. */
    foot?: number;
    /** Where the trail starts on a day with no searches yet, under the day's words. */
    rest?: number | null;
    /** Counted each time the person asks for the desk while it is in front. */
    rested?: number;
    /** False in a private window, where nothing searched is remembered. */
    kept?: boolean;
    load?: () => Promise<{ default: Canvas }>;
    /** Gives the keyboard back to the field. */
    onfield?: () => void;
    /** Asks the same words again, as the field would. */
    onask?: (text: string) => void;
    /** Whether there are searches to draw, and whether the day is still untouched with none open. */
    onsearching?: (searching: boolean, fresh: boolean) => void;
    /** Hands over the way in from the field. */
    onready?: (enter: () => void) => void;
    /** Where the desk is seen from, as it pans and zooms. */
    onviewport?: (view: Readonly<Viewport>) => void;
    /** Where what is drawn stands on the desk; null once nothing is. */
    onwork?: (work: Readonly<Rect> | null) => void;
    /** Draws what a thing the person put on the desk holds, by what owns its kind. */
    element?: ElementView | null;
    /** Hands the desk's tools up to the window that stands them in its foot. */
    ontools?: (tools: Snippet<[(width: number, rtl: boolean) => void]> | null) => void;
    /** Attaches destinations of a map to the field, to ask the agent about; absent while agents are off. */
    onattach?: (attach: { kind: "destination"; search: string; ids: readonly string[] }) => void;
  } = $props();

  onMount(() => home.retain());

  const scoped = $derived(!scope || home.matches(scope.profile, scope.space, scope.desk));
  let model: HomeModel = $derived(scoped ? home.model() : home.emptyModel());

  let entries = $derived<readonly Entry[]>(
    [model.today, ...model.earlier].flatMap((day) => day.entries),
  );
  // When each entry was asked, from its day and its minutes into it.
  let started = $derived(
    new Map(
      [model.today, ...model.earlier].flatMap((day) => {
        const [year, month, date] = day.key.split("-").map(Number);
        return day.entries.map(
          (entry) => [entry.id, new Date(year!, month! - 1, date!, 0, entry.at).getTime()] as const,
        );
      }),
    ),
  );
  // Maps, their card and their quick look are fetched the first time native names destinations.
  const loadMapLayer = () => import("./map/MapLayer.svelte");
  let maps = $state.raw<MapHost | null>(null);
  let kit: Promise<void> | null = null;
  $effect(() => {
    if (maps || kit || !home.wantsMaps()) return;
    kit = loadMapKit().then(
      ({ domain, MapHost }) => {
        maps = new MapHost({
          entries: () => entries,
          intent: (intent) => {
            if (scoped) act(intent);
          },
          canAsk: () => !!onattach,
          domain,
        });
        domain.start();
      },
      () => {
        kit = null;
      },
    );
  });
  onMount(() => () => maps?.dispose());
  // Only maps drawn open, or contracting from open, are held whole; native sends the rest light.
  const drawnOpen = $derived(
    maps
      ? entries
          .filter(
            (entry) =>
              entry.kind === "map" &&
              !maps!.folded.has(entry.id) &&
              !(entry.light && maps!.folding.has(entry.id)),
          )
          .map((entry) => entry.id)
          .join(" ")
      : "",
  );
  $effect(() => {
    const ids = drawnOpen;
    return home.showMaps(ids ? ids.split(" ") : []);
  });
  // A search that arrives while the desk is drawn counts from that moment: its
  // asked minute alone would fall behind a touch on the older map that minute.
  const arrivals = new SvelteMap<string, number>();
  let arrivalsFor: string | null | undefined;
  let newestAsked = -Infinity;
  $effect(() => {
    const host = maps;
    if (!host) return;
    void [entries, host.pointer, host.look, host.shown(), tabs.activeId()];
    const front = tabs.activeId();
    untrack(() => {
      const switched = arrivalsFor !== desk;
      const first = switched || arrivals.size === 0;
      for (const id of arrivals.keys()) {
        if (switched || !started.has(id)) {
          host.forget(id);
          arrivals.delete(id);
        }
      }
      if (switched) {
        arrivalsFor = desk;
        newestAsked = -Infinity;
      }
      let arrived: string | null = null;
      for (const entry of entries) {
        if (arrivals.has(entry.id)) continue;
        const at = started.get(entry.id) ?? 0;
        const fresh = !first && at >= newestAsked;
        arrivals.set(entry.id, fresh ? Math.max(at, Date.now()) : at);
        newestAsked = Math.max(newestAsked, at);
        if (fresh && entry.kind !== "address") arrived ??= entry.id;
      }
      if (arrived) {
        const from = deskFollow.recent();
        if (from && from.moment !== arrived) nodes.set(arrived, from.node);
        const joined = from && threadOf.get(from.moment);
        host.foldUnder(arrived, front, (search) => !!joined && threadOf.get(search) === joined);
        overview = false;
      }
      host.sweep((entry) => arrivals.get(entry.id) ?? 0, front, inOpenThread);
    });
  });
  let days = $derived(deskDays(model));
  let desk = $derived(scope ? scope.desk : home.deskId());
  let placements = $derived(kept && desk ? desks.placements(desk) : null);
  $effect(() => {
    if (kept && desk) return desks.showPlacements(desk);
  });
  let things = $derived(placements?.things ?? []);
  let searched = $derived(entries.length > 0 || things.length > 0);
  // Said once native has answered, so the welcome does not flash back while Home is read again.
  const front = new Front();
  // The desk's threads: the one in front open, every other settled on the spine.
  // Read again from native whenever what the desk draws changes: a search, a page or a frame.
  const drawn = $derived(
    entries
      .map((entry) =>
        entry.kind === "address"
          ? ""
          : `${entry.id}:${entry.pages.map((page) => `${page.id}${page.picture ?? ""}`).join(",")}`,
      )
      .join(";"),
  );
  $effect(() => {
    void drawn;
    return threads.follow(kept ? desk : null);
  });
  /** Where each follow-up was drawn from on the desk; which moment it follows is native's. */
  const nodes = new SvelteMap<string, string>();
  const spine = $derived(threads.deskThreads(model, threads.native(desk), nodes));
  const threadOf = $derived(
    new Map(
      spine.threads.flatMap((thread) => thread.moments.map((one) => [one.id, thread.id] as const)),
    ),
  );
  const current = $derived(
    (front.lead && threadOf.get(front.lead)) || spine.threads.at(-1)?.id || null,
  );
  // On the desk the thread drawn open shows its maps whole; only threads on the spine fold.
  const inOpenThread = (search: string) => !!integrated && threadOf.get(search) === current;
  const openMoments = $derived(
    integrated
      ? (spine.threads
          .find((thread) => thread.id === current)
          ?.moments.map((one) => one.id)
          .join(" ") ?? "")
      : "",
  );
  $effect(() => {
    const host = maps;
    const moments = openMoments;
    if (!host || !moments) return;
    untrack(() => {
      for (const id of moments.split(" ")) host.unfold(id);
    });
  });
  let overview = $state(false);
  let fit = $state(0);
  // An engine's own page shows inside its moment only on a desk native keeps.
  const well = untrack(() => integrated) ? new EngineWell(() => (kept ? desk : null)) : null;
  onMount(() => () => well?.dispose());
  /** The node last in the person's hand: a search asked soon after grows from it. */
  const hold = (moment: string, node: string) => deskFollow.hold(moment, node);
  $effect(() => {
    const aimed = maps?.aimed();
    if (aimed) hold(aimed.search, `d:${aimed.search}/${aimed.id}`);
  });
  function openThread(id: string, moment?: string) {
    const thread = spine.threads.find((one) => one.id === id);
    if (!thread) return;
    overview = false;
    marked = null;
    for (const one of spine.threads)
      for (const { id: search } of one.moments)
        if (one.id === id) maps?.unfold(search);
        else if (!maps?.held(search, tabs.activeId())) maps?.fold(search);
    front.show(moment ?? thread.moments.at(-1)!.id);
  }
  function step(by: -1 | 1) {
    const order = spine.threads.flatMap((thread) => thread.moments).toSorted((a, b) => a.at - b.at);
    const at = order.findIndex((one) => one.id === front.lead);
    const next = order[at < 0 ? order.length - 1 : at + by];
    if (next) openThread(next.thread, next.id);
  }
  $effect(() => {
    if (home.ready())
      onsearching?.(searched, model.today.entries.length === 0 && front.lead === null);
  });
  let asked: number | null = null;
  $effect(() => {
    const now = rested;
    if (asked !== null && now !== asked) untrack(() => front.rest());
    asked = now;
  });
  // A search that arrived while Home was drawn: its results page may stand in for it, once.
  let fresh = $state.raw<{ search: string; acted: boolean } | null>(null);
  const resulted = new SvelteSet<string>();
  // Native shows a search after a page of it closes or its group title is clicked.
  let marked = $state.raw<{ search: string; entry: string } | null>(null);
  let notice = $state<Refused | null>(null);
  let pageRefusal = $state<DeskRefusal | null>(null);
  let reopening = $state(false);
  let reopenSerial = 0;
  let toolNotice = $state<"made" | "added" | "removed" | null>(null);
  // Declared before this: a pre-effect runs as it is made, and a desk opened while the
  // searches are already read resets them at once.
  let previousDesk: string | null = null;
  $effect.pre(() => {
    if (!home.ready()) return;
    const active = desk;
    const newest = days[0]?.entries.find((entry) => entry.kind !== "address")?.id ?? null;
    const held = new Set(days.flatMap((day) => day.entries.map((entry) => entry.id)));
    untrack(() => {
      if (active !== previousDesk) {
        previousDesk = active;
        front.reset();
        fresh = null;
        marked = null;
        notice = null;
        pageRefusal = null;
        reopenSerial++;
        reopening = false;
        toolNotice = null;
        overview = false;
        deskFollow.drop();
        nodes.clear();
        resulted.clear();
      }
      if (front.follow(newest, held) && newest) {
        fresh = { search: newest, acted: false };
        if (integrated) front.show(newest);
      }
    });
  });
  // Anything the person does after a search arrives is theirs to have done.
  $effect(() => {
    if (!fresh || fresh.acted) return;
    const acted = () => {
      if (fresh) fresh = { ...fresh, acted: true };
    };
    document.addEventListener("pointerdown", acted, true);
    document.addEventListener("keydown", acted, true);
    return () => {
      document.removeEventListener("pointerdown", acted, true);
      document.removeEventListener("keydown", acted, true);
    };
  });
  const nothingDrawn = (search: Search) =>
    search.kind === "place"
      ? search.place.state === "failed"
      : search.kind === "compare" && search.places.every((place) => place.state === "failed");
  // A map that found nothing to draw leaves its results page to show, once, and only untouched.
  $effect(() => {
    const waiting = fresh;
    if (!waiting || waiting.acted || untrack(() => resulted.has(waiting.search))) return;
    if (front.lead !== waiting.search) return;
    const search = entries.find((entry) => entry.id === waiting.search);
    if (!search || search.kind === "address" || !nothingDrawn(search)) return;
    resulted.add(waiting.search);
    void home.openResults(waiting.search);
  });

  $effect(() => {
    if (maps) maps.marked = marked;
  });
  // Maps stand open by their own rule; any other search by which one is in front.
  let open = $derived(
    entries.flatMap((entry) =>
      entry.kind === "map"
        ? (maps?.isOpen(entry.id) ?? true)
          ? [entry.id]
          : []
        : front.open.includes(entry.id)
          ? [entry.id]
          : [],
    ),
  );
  $effect(() => {
    const shown = shownByNative();
    if (!shown || !home.ready()) return;
    if (!entries.some((entry) => entry.id === shown.search)) return;
    untrack(() => {
      maps?.unfold(shown.search);
      front.show(shown.search);
      marked = shown.row ? { search: shown.search, entry: shown.row.entry } : null;
    });
    shownTaken(shown.serial);
  });

  const said = (refused: Refused | null) => {
    notice = refused;
  };
  const opening = (search: string, target: MapTarget, slot?: number) =>
    void home.open(search, target, slot).then(said);
  const find = (id: string) => entries.find((entry) => entry.id === id);
  function act(intent: HomeIntent) {
    notice = null;
    pageRefusal = null;
    if (intent.kind === "destination" || intent.kind === "sub" || intent.kind === "keep")
      hold(intent.search, `d:${intent.search}/${intent.id}`);
    if (intent.kind === "destination" || intent.kind === "sub")
      maps?.opening(intent.search, intent.background);
    else if (intent.kind === "row" || intent.kind === "site" || intent.kind === "social")
      maps?.opening(intent.search);
    else if (intent.kind === "ask" && intent.ids[0])
      hold(intent.search, `d:${intent.search}/${intent.ids[0]}`);
    switch (intent.kind) {
      case "row":
        return opening(intent.search, { kind: "entry", id: intent.row });
      case "inside":
        return void home.openInside(intent.search, intent.row);
      case "fold":
        return home.foldInside(intent.search, intent.row);
      case "site":
        return opening(intent.search, { kind: "site" }, Number(intent.place));
      case "social":
        return opening(
          intent.search,
          { kind: "social", network: intent.network },
          Number(intent.place),
        );
      case "result":
        return opening(intent.search, { kind: "also", index: Number(intent.result) }, 0);
      case "retryResults":
        return void home.retryResults(intent.search).then(said);
      case "results": {
        const entry = find(intent.search);
        if (entry?.kind === "map" && (entry.failure === "challenge" || entry.failure === "consent"))
          return void home.openResults(intent.search).then(said);
        const page = home.savedRoot(intent.search);
        return page ? reopen(page) : void home.openResults(intent.search).then(said);
      }
      case "page": {
        const entry = find(intent.search);
        const page =
          entry && entry.kind !== "address"
            ? entry.pages.find((one) => one.id === intent.page)
            : undefined;
        if (page && home.isKeptPage(intent.search, page.id)) reopen(page.id);
        else if (page?.tab) tabs.activate(page.tab);
        return;
      }
      case "address": {
        const entry = find(intent.entry);
        if (entry?.kind !== "address") return;
        if (entry.page) reopen(entry.page);
        else if (entry.tab) tabs.activate(entry.tab);
        return;
      }
      case "forget":
        return void home.forget(intent.search).then(said);
      case "again": {
        const entry = find(intent.search);
        if (entry && entry.kind !== "address") onask?.(entry.text);
        return;
      }
      case "field":
        return onfield?.();
      case "detach":
        return void detach(intent.element);
      case "destination": {
        const tab = destinationOf(intent.search, intent.id)?.opened?.tab ?? null;
        return void maps?.domain
          .openDestination(intent.search, intent.id, tab, intent.background)
          .then(said);
      }
      case "sub": {
        const tab = destinationOf(intent.search, intent.id)?.subs.get(intent.sub) ?? null;
        return void maps?.domain
          .openSub(intent.search, intent.id, intent.sub, tab, intent.background)
          .then(said);
      }
      case "keep":
        return void maps?.domain.keepDestination(intent.search, intent.id).then(said);
      case "ask":
        return onattach?.({ kind: "destination", search: intent.search, ids: intent.ids });
      case "unfold":
        maps?.unfold(intent.search);
        return front.show(intent.search);
      case "mapCard":
        return maps?.show(intent.search, intent.id);
      case "pathResults":
        return maps?.showResults(intent.search);
      case "thread":
        return openThread(intent.thread);
    }
  }
  const destinationOf = (search: string, id: string) => {
    const entry = find(search);
    return entry?.kind === "map" ? entry.destinations.find((one) => one.id === id) : undefined;
  };

  // What the person puts on the desk themselves: their notes, and objects of their own.
  const profile = $derived(kept ? (tabs.profile()?.id ?? null) : null);
  let wanted = $state(false);
  const needed = $derived(!!profile && (wanted || things.length > 0));
  let resources = $state.raw<DeskResources | null>(null);
  const activeResources = $derived(resources?.profile === profile ? resources : null);
  let pending: { profile: string; load: Promise<DeskResources | null> } | null = null;
  function ensure(): Promise<DeskResources | null> {
    const id = profile;
    if (!id) return Promise.resolve(null);
    if (resources?.profile === id) return Promise.resolve(resources);
    if (pending?.profile === id) return pending.load;
    const load = loadResources()
      .then(({ DeskResources }) => {
        if (pending?.load !== load || profile !== id) return null;
        resources?.stop();
        resources = new DeskResources(id);
        return resources;
      })
      .catch(() => null)
      .finally(() => {
        if (pending?.load === load) pending = null;
      });
    pending = { profile: id, load };
    return load;
  }
  $effect(() => {
    if (needed && profile) untrack(() => void ensure());
  });
  $effect(() => {
    const id = profile;
    return () => {
      if (pending?.profile === id) pending = null;
      if (resources && resources.profile === id) {
        resources.stop();
        resources = null;
      }
    };
  });
  $effect(() => {
    const store = activeResources?.owned;
    const ids = things.flatMap((one) => (one.kind === "note" ? [] : [one.resource]));
    if (store && ids.length) untrack(() => void store.load(ids));
  });
  let landing = $state<string | null>(null);
  let freshTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(freshTimer));
  let making = $state(false);
  const tools = $derived(kept && !!placements?.connected);

  async function add(kind: DeskElementKind) {
    const writer = placements;
    if (!writer || making || writer.adding) return;
    const owner = desk;
    making = true;
    toolNotice = null;
    notice = null;
    try {
      const at = homeDesk.spot(ELEMENT[kind]) ?? { x: 0, y: 0 };
      wanted = true;
      const store = await ensure();
      const resource = store ? await store.make(kind).catch(() => null) : null;
      if (owner !== desk) return;
      if (!resource) {
        toolNotice = "made";
        return;
      }
      landing = resource;
      if (await writer.add(kind, resource, at)) settleFresh();
      else if (owner === desk) toolNotice = "added";
    } finally {
      making = false;
    }
  }
  async function retryAdd() {
    const writer = placements;
    const again = writer?.unattached;
    if (!writer || !again) return;
    toolNotice = null;
    landing = again.resource;
    if (await writer.retry()) settleFresh();
    else toolNotice = "added";
  }
  function settleFresh() {
    clearTimeout(freshTimer);
    freshTimer = setTimeout(() => (landing = null), 1500);
  }
  async function detach(element: string) {
    const writer = placements;
    if (!writer) return;
    toolNotice = null;
    if (!(await writer.remove(element)) && writer === placements) toolNotice = "removed";
  }
  const isElement = (thing: DeskThing): thing is { element: string } => thing.element !== undefined;
  const chosen = $derived(homeDesk.chosen);
  const removable = $derived(chosen.length > 0 && chosen.every(isElement));
  const tidyable = $derived(
    chosen.length
      ? chosen.some((thing) => placements?.position(thing) !== undefined)
      : homeDesk.placed,
  );
  async function removeChosen() {
    const elements = chosen.filter(isElement).map((thing) => thing.element);
    homeDesk.clear();
    for (const element of elements) await detach(element);
  }
  $effect(() => {
    if (!tools || !ontools) return;
    const hand = ontools;
    hand(deskTools);
    return () => hand(null);
  });
  const TOOL_NOTICE = {
    made: m.desk_thing_not_made,
    added: m.desk_thing_not_added,
    removed: m.desk_thing_not_removed,
  } as const;
  // It opens in the centre of what is visible of the desk, under the field's band.
  let homeElement = $state<HTMLElement>();
  let canvasElement = $state<HTMLElement>();
  let integratedElement = $state<HTMLElement>();
  let homeRect = $state.raw<DOMRect | null>(null);
  const opened = $derived(!!maps?.look || (!!maps && maps.card.mode !== "idle"));
  $effect(() => {
    const element = homeElement;
    if (!element || !opened) return;
    const measure = () => (homeRect = element.getBoundingClientRect());
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    window.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  });
  const focusBounds = $derived(
    homeRect &&
      new DOMRect(
        homeRect.left,
        homeRect.top + top,
        homeRect.width,
        Math.max(0, homeRect.height - top),
      ),
  );
  // A map's card keeps clear of the field above and the foot below as well.
  const cardRoom = $derived(
    homeRect &&
      new DOMRect(
        homeRect.left,
        homeRect.top + top,
        homeRect.width,
        Math.max(0, homeRect.height - top - foot),
      ),
  );
  const mark = (place: Place) => favicons.image(place.icon);
  // A page kept from before comes back from its captured frame, in its own place on the desk.
  const reopen = (page: string) => {
    if (!desk || !kept || !desks.available || reopening) return;
    reopening = true;
    const serial = ++reopenSerial;
    void desks.restorePage(desk, page).then((done) => {
      if (serial !== reopenSerial) return;
      reopening = false;
      if (!done.ok && "refusal" in done) pageRefusal = done.refusal;
    });
  };

  let Canvas = $state<Canvas | null>(null);
  let failed = $state(false);
  let attempt = $state(0);
  // The canvas is asked for once the field has been painted, and only once there is something to draw.
  $effect(() => {
    void attempt;
    if (integrated || !searched || Canvas || failed) return;
    let live = true;
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        if (!live) return;
        void load().then(
          (module) => {
            if (live) Canvas = module.default;
          },
          () => {
            if (live) failed = true;
          },
        );
      }),
    );
    return () => {
      live = false;
    };
  });

  // The way in from the field goes onto the canvas once it is drawn.
  let into: (() => void) | null = null;
  let waiting = false;
  function enter() {
    if (into) return into();
    if (searched) waiting = true;
  }
  function ready(next: () => void) {
    into = next;
    if (!waiting) return;
    waiting = false;
    next();
  }
  onMount(() => onready?.(enter));

  const NOTICE: Record<Refused, () => string> = {
    gone: m.home_refused_gone,
    busy: m.home_refused_busy,
    unavailable: m.home_open_failed,
    failed: m.home_open_failed,
  };
</script>

{#snippet deskTools(
  onprimarywidth: (width: number, rtl: boolean) => void,
)}{#await loadDeskTools() then { default: DeskTools }}<DeskTools
      mode={homeDesk.mode}
      chosen={chosen.length}
      {removable}
      {tidyable}
      busy={making || !!placements?.adding}
      {onprimarywidth}
      onmode={(next) => homeDesk.setMode(next)}
      onadd={(kind) => void add(kind)}
      ontidy={() => homeDesk.tidy(chosen.length ? "selection" : "all")}
      onremove={() => void removeChosen()}
      onclear={() => homeDesk.clear()}
    />{/await}{/snippet}

<div
  class="home"
  bind:this={homeElement}
  style:--home-top={`${top}px`}
  style:--home-foot={`${foot}px`}
>
  {#if integrated}
    <div class="integrated" bind:this={integratedElement}>
      {@render integrated({
        home: model,
        placements,
        open,
        map: maps,
        lead: front.lead,
        centre: front.centre,
        marked,
        onopen: (search) => {
          marked = null;
          front.show(search);
        },
        onintent: (intent) => {
          if (scoped) act(intent);
        },
        mark,
        saved: home.searchMark,
        threads: spine.threads,
        current,
        overview,
        fit,
        onoverview: (next) => {
          overview = next;
          if (next) fit++;
          else if (current) openThread(current, front.lead ?? undefined);
        },
        onstep: step,
        well,
        ledger: async (moment) => {
          if (!desk) return null;
          const answer = await threads.threadCommands.momentLedger(desk, moment);
          return answer.ok ? answer.value : null;
        },
      })}
    </div>
  {:else if searched}
    <div class="canvas" bind:this={canvasElement}>
      {#if Canvas}{#key desk}<Canvas
            home={model}
            {placements}
            elements={element
              ? {
                  view: element,
                  owned: activeResources?.owned ?? null,
                  notes: activeResources?.notes ?? null,
                  fresh: landing,
                }
              : null}
            {open}
            map={maps}
            lead={front.lead}
            centre={front.centre}
            {marked}
            onopen={(search) => {
              marked = null;
              front.choose(search);
            }}
            onintent={act}
            {mark}
            saved={home.searchMark}
            inset={{ top, bottom: foot }}
            {rest}
            rested={front.rested}
            onready={ready}
            {onviewport}
            {onwork}
          />{/key}{/if}
    </div>
  {/if}
  {#if maps}
    {@const host = maps}
    {#await loadMapLayer() then { default: MapLayer }}
      <MapLayer
        {host}
        layer={homeElement ?? null}
        bounds={focusBounds}
        room={cardRoom}
        behind={(integrated ? integratedElement : canvasElement) ?? null}
        icon={(ref) => favicons.image(ref)}
      />
    {/await}
  {/if}
  {#if failed}
    <p class="status" role="status">
      <span>{m.home_canvas_failed()}</span>
      <Button
        variant="quiet"
        onclick={() => {
          failed = false;
          attempt++;
        }}>{m.home_try_again()}</Button
      >
    </p>
  {:else if toolNotice}
    <p class="status" role="status">
      <span>{TOOL_NOTICE[toolNotice]()}</span>
      {#if toolNotice === "added" && placements?.unattached}<Button
          variant="quiet"
          onclick={() => void retryAdd()}>{m.home_try_again()}</Button
        >{/if}
    </p>
  {:else if placements?.failure}
    <p class="status" role="status"><span>{deskRefusalText[placements.failure]()}</span></p>
  {:else if pageRefusal}
    <p class="status" role="status"><span>{deskRefusalText[pageRefusal]()}</span></p>
  {:else if reopening}
    <p class="status" role="status"><span>{m.desk_waiting()}</span></p>
  {:else if notice}
    <p class="status" role="status"><span>{NOTICE[notice]()}</span></p>
  {:else if !kept}
    <p class="status quiet">{m.home_private()}</p>
  {/if}
</div>

<style>
  .home {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  .canvas,
  .integrated,
  .status {
    pointer-events: auto;
  }

  .integrated {
    position: absolute;
    inset: 0;
  }

  /* Cards go out under the figures rather than meeting them. */
  .canvas {
    position: absolute;
    inset: 0;
    mask-image: linear-gradient(
      to bottom,
      black calc(100% - var(--home-foot) - 48px),
      transparent calc(100% - var(--home-foot) + 16px)
    );
  }

  .status {
    position: absolute;
    z-index: 1;
    inset-block-start: calc(var(--home-top) + 16px);
    inset-inline: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 8px;
    inline-size: max-content;
    max-inline-size: calc(100% - 24px);
    margin: 0 auto;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .quiet {
    color: var(--color-faint);
    pointer-events: none;
  }
</style>
