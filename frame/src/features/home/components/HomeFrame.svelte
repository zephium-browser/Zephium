<script lang="ts">
  import { onMount, untrack, type Component, type ComponentProps, type Snippet } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import * as m from "$shared/i18n/messages";
  import AgentMark from "$shared/ui/AgentMark";
  import type { DeskAgentNativeAskV1, MapTarget } from "$shared/ipc/bindings";
  import type { Rect, Viewport } from "$shared/canvas";
  import {
    home,
    suggest,
    type Entry,
    type HomeField,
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
  import { deskAgents, type AgentFailure } from "$domain/desk-agents";
  import { latest as shownByNative, taken as shownTaken } from "$session/home-show.svelte";
  import type HomeCanvas from "./HomeCanvas.svelte";
  import { Front } from "../lib/front.svelte";
  import type { HomeIntent } from "../lib/intent";
  import type { ElementView, MadeView } from "../lib/context";
  import type { DeskResources } from "../lib/desk-resources.svelte";
  import { ELEMENT } from "../lib/elements";
  import { homeDesk } from "../lib/editing.svelte";
  const loadDeskTools = () => import("./DeskTools.svelte");
  import { MADE_WORD, visitAt } from "../lib/agent";
  import type { MapHost } from "../lib/map/host.svelte";
  import { loadMapKit } from "../lib/map/kit";
  import { deskDays } from "../lib/desk-days";
  // Fetched the first time something the agent made is opened.
  const loadFocus = () => import("$shared/ui/Focus");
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
    onheld,
    onready,
    onviewport,
    onwork,
    made = null,
    onsettings,
    onreview,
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
    /** What the field may offer from Home: the rows of the search in front first. */
    onheld?: (held: HomeField | null) => void;
    /** Hands over the way in from the field. */
    onready?: (enter: () => void) => void;
    /** Where the desk is seen from, as it pans and zooms. */
    onviewport?: (view: Readonly<Viewport>) => void;
    /** Where what is drawn stands on the desk; null once nothing is. */
    onwork?: (work: Readonly<Rect> | null) => void;
    /** Draws what the agent made, on the desk and full size, by what owns its kinds. */
    made?: MadeView | null;
    /** Opens Settings, where the agent's model is chosen. */
    onsettings?: () => void;
    onreview?: (target: DeskAgentNativeAskV1) => Promise<boolean>;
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
  let deskWidth = $state(0);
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
          width: () => deskWidth || window.innerWidth,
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
  $effect(() => {
    const host = maps;
    if (!host) return;
    void [entries, host.pointer, host.look, host.shown(), tabs.activeId()];
    const front = tabs.activeId();
    untrack(() => host.sweep((entry) => started.get(entry.id) ?? 0, front));
  });
  // The agent keeps nothing in a private window, so nothing of it is drawn there.
  let agents = $derived((kept && !integrated && deskAgents.current?.requests) || []);
  let days = $derived(deskDays(model, agents));
  let desk = $derived(scope ? scope.desk : home.deskId());
  let placements = $derived(kept && desk ? desks.placements(desk) : null);
  $effect(() => {
    if (kept && desk) return desks.showPlacements(desk);
  });
  let things = $derived(placements?.things ?? []);
  let searched = $derived(entries.length > 0 || agents.length > 0 || things.length > 0);
  // Said once native has answered, so the welcome does not flash back while Home is read again.
  const front = new Front();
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
        resulted.clear();
        showing = null;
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

  // Native shows a search after a page of it closes or its group title is clicked.
  let marked = $state.raw<{ search: string; entry: string } | null>(null);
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
      front.show(shown.search);
      marked = shown.row ? { search: shown.search, entry: shown.row.entry } : null;
    });
    shownTaken(shown.serial);
  });

  let notice = $state<Refused | null>(null);
  let agentNotice = $state<string | null>(null);
  let agentAction = 0;
  const agentController = $derived(kept && !integrated ? deskAgents.current : null);
  const stale = $derived(!!agentController?.stale);
  $effect(() => {
    void desk;
    untrack(() => {
      agentAction++;
      agentNotice = null;
      showing = null;
    });
  });
  async function settleAgent(
    action: () => Promise<AgentFailure | { kind: "admitted" | "applied" }>,
  ) {
    const owner = agentController;
    if (!owner) return;
    const current = owner.watch();
    const serial = ++agentAction;
    agentNotice = null;
    const result = await action();
    if (!current() || serial !== agentAction) return;
    if (result.kind === "failed") agentNotice = owner.refusalText("ipc");
    if (result.kind === "refused" && result.refusal && result.refusal !== "expired")
      agentNotice = owner.refusalText(result.refusal);
  }
  let pageRefusal = $state<DeskRefusal | null>(null);
  let reopening = $state(false);
  let reopenSerial = 0;
  const said = (refused: Refused | null) => {
    notice = refused;
  };
  const opening = (search: string, target: MapTarget, slot?: number) =>
    void home.open(search, target, slot).then(said);
  const find = (id: string) => entries.find((entry) => entry.id === id);
  function act(intent: HomeIntent) {
    notice = null;
    pageRefusal = null;
    agentNotice = null;
    const agent = agentController;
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
      case "results": {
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
      case "visit":
        return agent && void settleAgent(() => agent.openVisit(intent.request, intent.visit));
      case "reply":
      case "made": {
        const request = agents.find((one) => one.id === intent.request);
        const thing =
          intent.kind === "made" ? request?.made.find((one) => one.id === intent.made) : null;
        if (request && thing !== undefined && made)
          showing = { request: request.id, made: thing?.id ?? null };
        return;
      }
      case "stop":
        return agent && void settleAgent(() => agent.stop(intent.request));
      case "answer":
        return (
          agent && void settleAgent(() => agent.answer(intent.request, intent.ask, intent.choice))
        );
      case "review": {
        const ask = agents
          .find((one) => one.id === intent.request)
          ?.asks.find((one) => one.id === intent.ask);
        if (!agent || stale || ask?.state !== "decide_elsewhere" || !ask.elsewhere || !onreview)
          return;
        const target = ask.elsewhere;
        const review = onreview;
        return void settleAgent(async () => ({
          kind: (await review(target)) ? "applied" : "failed",
        }));
      }
      case "forgetAgent":
        return agent && void settleAgent(() => agent.forget(intent.request));
      case "way":
        return wayOn(intent.request);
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
        return maps?.unfold(intent.search);
      case "mapCard":
        return maps?.show(intent.search, intent.id);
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
  let toolNotice = $state<"made" | "added" | "removed" | null>(null);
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
  /** The one way on from how a request ended. */
  function wayOn(id: string) {
    const request = agents.find((one) => one.id === id);
    const end = request?.end;
    const agent = agentController;
    if (!request || !agent) return;
    if (end?.kind === "budget") return void settleAgent(() => agent.keepGoing(id));
    if (end?.kind === "provider" && end.fix === "settings") return onsettings?.();
    if (end?.kind === "unknown") {
      const visit = visitAt(request, end.site);
      return visit ? void settleAgent(() => agent.openVisit(id, visit.id)) : undefined;
    }
    return void settleAgent(() => agent.again(id));
  }
  // What the agent made, open full size over the desk, by ids so it follows what native reports.
  let showing = $state.raw<{ request: string; made: string | null } | null>(null);
  let shown = $derived.by(() => {
    if (!showing) return null;
    const request = agents.find((one) => one.id === showing!.request);
    if (!request) return null;
    if (showing.made === null) return request.reply ? { request, made: null } : null;
    const thing = request.made.find((one) => one.id === showing!.made);
    return thing ? { request, made: thing } : null;
  });
  // It opens in the centre of what is visible of the desk, under the field's band.
  let homeElement = $state<HTMLElement>();
  let canvasElement = $state<HTMLElement>();
  let integratedElement = $state<HTMLElement>();
  let homeRect = $state.raw<DOMRect | null>(null);
  const opened = $derived(!!shown || !!maps?.look || (!!maps && maps.card.mode !== "idle"));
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
  const mark = (place: Place) => favicons.image(place.icon);
  // A page kept from before opens again in its own place on the desk.
  const reopen = (page: string) => {
    if (!desk || !kept || !desks.available || reopening) return;
    reopening = true;
    const serial = ++reopenSerial;
    void desks.openPage(desk, page).then((done) => {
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
  onMount(() => {
    onheld?.({
      suggest: (query) => (scoped ? suggest(model, front.lead, query) : []),
      run: (suggestion) => {
        notice = null;
        if (suggestion.kind === "row")
          opening(suggestion.search, { kind: "entry", id: suggestion.entry });
        else void home.focus(suggestion.search).then(said);
      },
    });
    return () => onheld?.(null);
  });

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
  bind:clientWidth={deskWidth}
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
            {agents}
            {made}
            reviewAsk={!!onreview}
            settling={(request) => stale || !!agentController?.pending.has(request)}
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
        behind={(integrated ? integratedElement : canvasElement) ?? null}
        icon={(ref) => favicons.image(ref)}
      />
    {/await}
  {/if}
  {#if shown && made && focusBounds}
    {@const kind = shown.made ? MADE_WORD[shown.made.kind]() : m.agent_hover_reply()}
    {@const title = shown.made?.title || shown.request.reply?.headline || ""}
    {#await Promise.all( [loadFocus(), made()] ) then [{ FocusView, FocusHeader }, { default: View }]}<FocusView
        source={shown.made ? `gm:${shown.request.id}/${shown.made.id}` : `gr:${shown.request.id}`}
        bounds={focusBounds}
        behind={canvasElement}
        kind={shown.made ? `made:${shown.made.kind}` : "reply"}
        preferred={{ width: 920, height: focusBounds.height }}
        hug={false}
        flush
        title={title || kind}
        onclose={() => (showing = null)}
        ><FocusHeader {kind} title={title || undefined} meta={shown.request.text}
          >{#snippet leading()}<AgentMark size={16} />{/snippet}</FocusHeader
        ><View request={shown.request} made={shown.made} /></FocusView
      >{:catch}<p class="status" role="status">{m.agent_made_unreadable()}</p>{/await}
  {/if}
  {#if failed}
    <p class="status" role="status">
      <span>{m.home_canvas_failed()}</span>
      <button
        type="button"
        onclick={() => {
          failed = false;
          attempt++;
        }}>{m.home_try_again()}</button
      >
    </p>
  {:else if toolNotice}
    <p class="status" role="status">
      <span>{TOOL_NOTICE[toolNotice]()}</span>
      {#if toolNotice === "added" && placements?.unattached}<button
          type="button"
          onclick={() => void retryAdd()}>{m.home_try_again()}</button
        >{/if}
    </p>
  {:else if placements?.failure}
    <p class="status" role="status"><span>{deskRefusalText[placements.failure]()}</span></p>
  {:else if stale || agentNotice}
    <p class="status" role="status">
      {#if agentNotice}<span>{agentNotice}</span>{/if}
      {#if stale}<span>{m.desk_agent_stale()}</span>
        <button type="button" onclick={() => void agentController?.refresh()}
          >{m.home_try_again()}</button
        >
      {/if}
    </p>
  {:else if agentController?.incomplete}
    <p class="status" role="status"><span>{m.desk_agent_incomplete()}</span></p>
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

  .status button {
    block-size: 26px;
    padding-inline: 10px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    cursor: default;
  }

  .status button:hover {
    background: var(--color-fill-hover);
  }
</style>
