<script lang="ts" module>
  type DeskListView = typeof import("./DeskList.svelte").default;
  let loadedDesks: DeskListView | null = null;
</script>

<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { rememberScroll } from "$shared/ui/scroll-memory";
  import { Add01Icon } from "@hugeicons/core-free-icons";
  import { tabs } from "$domain/tabs";
  import Icon from "$shared/ui/Icon";
  import { deskLabel, desks } from "$domain/desks";
  import { groupByDesk, type SidebarEntry } from "../lib/sidebar-model";
  import TabList from "./TabList.svelte";
  import DeskHome from "./DeskHome.svelte";
  import TabSelectionBar from "./TabSelectionBar.svelte";
  import { TabSelection } from "../lib/tab-selection.svelte";
  import SpaceBar from "./SpaceBar.svelte";
  import SpacePeek from "./SpacePeek.svelte";
  import { remember } from "../lib/space-memory";
  import { arrive, spaceSwipe, stepSpace } from "../lib/space-swipe";
  import { openOnBackgroundMiddleClick } from "../lib/middle-click";
  import { untrack, type Snippet } from "svelte";

  let {
    pinned,
    today,
    splitting,
    onSelect,
    extras,
    system = false,
    lead,
    spaceInHead = false,
    areaOpen = false,
    deskRequest,
    onDeskClose,
    onDeskSelect,
  }: {
    pinned: SidebarEntry[];
    today: SidebarEntry[];
    splitting: boolean;
    onSelect: (id: string) => void;
    /** Set beside the way to open a tab: pinned extensions. */
    extras?: Snippet;
    /** Desks and pages under their desks; off, the left side is the browser's alone. */
    system?: boolean;
    /** What stands over the desks and stays while the list scrolls: Tasks and Automations. */
    lead?: Snippet;
    /** The space switcher stands in the window's top row. */
    spaceInHead?: boolean;
    /** That switcher's panel is open, and owns Escape. */
    areaOpen?: boolean;
    deskRequest?: { serial: number; create?: () => boolean } | null;
    onDeskClose?: (opened?: boolean) => void;
    /** Shows the desk in front. */
    onDeskSelect?: (id: string) => void;
  } = $props();

  // The list of desks loads after the first paint; its home row stands in until
  // then. Once loaded it is drawn at once, so a column drawn again has its rows
  // in the same pass, as native's check on a page's return expects.
  let Desks = $state.raw(loadedDesks);
  $effect(() => {
    if (Desks) return;
    let live = true;
    void import("./DeskList.svelte").then(
      (module) => {
        loadedDesks = module.default;
        if (live) Desks = module.default;
      },
      () => {},
    );
    return () => {
      live = false;
    };
  });
  const selection = new TabSelection();
  const backgroundClick = openOnBackgroundMiddleClick(tabs.open);
  export function clearSelection() {
    selection.clear();
  }

  const kept = $derived(tabs.profile()?.kind !== "incognito");
  // Every desk's pages, each under its desk; private browsing keeps no desks.
  const grouped = $derived(system && kept && tabs.homeOn());
  const ROW = ".tab-open, .desks .open, [data-left-row]";
  const deskGroups = $derived(
    grouped
      ? groupByDesk(
          { pinned, today },
          // Until the list of desks draws, its stand-in holds the desk in front alone.
          desks.all.flatMap((desk) =>
            Desks || desk.id === tabs.selectedDeskId() ? [desk.id] : [],
          ),
          tabs.selectedDeskId() ?? null,
          tabs.activeId(),
        )
      : null,
  );
  const deskName = (id: string) => deskLabel(desks.all.find((desk) => desk.id === id) ?? null);

  /** ↑ and ↓ walk the column's rows, whichever list they belong to. */
  function walk(event: KeyboardEvent) {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    if (event.defaultPrevented || event.altKey || event.metaKey || event.ctrlKey) return;
    const from = event.target;
    if (!(from instanceof HTMLButtonElement) || !from.matches(ROW)) return;
    const rows = [
      ...(event.currentTarget as HTMLElement).querySelectorAll<HTMLElement>(ROW),
    ].filter((row) => row.getClientRects().length > 0 && !row.closest("[inert], [hidden]"));
    const at = rows.indexOf(from);
    const next = rows[at + (event.key === "ArrowDown" ? 1 : -1)];
    if (at === -1 || !next) return;
    event.preventDefault();
    next.focus();
    next.scrollIntoView({ block: "nearest" });
  }

  let pinnedOrder = $state.raw<string[]>([]);
  let todayOrder = $state.raw<string[]>([]);
  let groupOrders = $state.raw<Record<string, string[]>>({});
  const rangeOrder = $derived([
    ...pinnedOrder,
    ...(deskGroups
      ? deskGroups.groups.flatMap((group) => groupOrders[group.key] ?? [])
      : todayOrder),
  ]);
  const keepOrder = (key: string, order: string[]) =>
    (groupOrders = { ...untrack(() => groupOrders), [key]: order });
  const visiblePinned = $derived(
    deskGroups?.pinned ??
      pinned.filter((entry) => entry.kind === "folder" || tabs.isListed(entry.tab)),
  );
  let barOpen = $state(false);
  const spacePanelOpen = $derived(barOpen || areaOpen);
  const deskCount = (desk: string) =>
    deskGroups?.groups.find((group) => group.desk === desk)?.count ?? 0;
  const loose = $derived(deskGroups?.groups.find((group) => group.desk === null) ?? null);

  // Private browsing keeps one space, so it has no switcher.
  const spaced = $derived(kept && tabs.activeSpace() !== undefined);
  const order = $derived(tabs.spaces().map((space) => space.id));
  let stage = $state<HTMLElement>();
  let sheet = $state<HTMLElement>();
  // The neighbours are drawn only while a swipe has them in view.
  let peeking = $state(false);
  const at = $derived(order.indexOf(tabs.activeSpaceId() ?? ""));
  const before = $derived(at > 0 ? tabs.spaces()[at - 1] : undefined);
  const after = $derived(at !== -1 ? tabs.spaces()[at + 1] : undefined);
  // What a space shows is kept, so that it can be drawn beside the next one.
  $effect(() => {
    const id = tabs.activeSpaceId();
    const nodes = tabs.sidebarNodes();
    const all = tabs.listedTabs();
    const active = tabs.activeId();
    const spaces = tabs.spaces();
    if (id) untrack(() => remember(id, { nodes, tabs: all, active }, spaces));
  });
  const canStep = (step: 1 | -1) => {
    const at = order.indexOf(tabs.activeSpaceId() ?? "");
    return spaced && at !== -1 && at + step >= 0 && at + step < order.length;
  };
  // Whatever moved the window to another space, the list arrives from the
  // side that space stands on.
  let shownSpace: string | null = null;
  $effect(() => {
    const next = tabs.activeSpaceId();
    untrack(() => {
      const from = shownSpace === null ? -1 : order.indexOf(shownSpace);
      const to = next === null ? -1 : order.indexOf(next);
      if (shownSpace !== null && next !== shownSpace && from !== -1 && to !== -1)
        arrive(stage, to > from ? 1 : -1);
      shownSpace = next;
    });
  });
</script>

{#snippet deskPages(desk: string, open: boolean)}
  {@const group = deskGroups?.groups.find((one) => one.desk === desk)}
  {#if group}<TabList
      {selection}
      {rangeOrder}
      onVisibleOrder={(order) => keepOrder(group.key, order)}
      selectionEscapeBlocked={spacePanelOpen}
      entries={group.entries}
      section="today"
      label={m.left_desk_pages({ name: deskName(desk) })}
      cascadeFrom={2}
      {desk}
      nested
      collapsed={!open}
      {splitting}
      {onSelect}
    />{/if}
{/snippet}

<!--
  The only scrolling region in the chrome. Tasks and Automations stand over it,
  so a long list never pushes them out of reach; desks lead the list, each with
  its pages, and pages that belong to no desk close it.
-->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="left-rows" onkeydown={walk}>
  {#if spaced && !spaceInHead}<SpaceBar
      {extras}
      onOpenChange={(open) => (barOpen = open)}
    />{:else}<div class="new-tab-slot" data-cascade style:--cascade={0}>
      <!-- With a desk, a new page starts there: the desk's own row is the way to it. -->
      {#if !tabs.homeOn()}<button type="button" class="new-tab" data-left-row onclick={tabs.open}>
          <Icon icon={Add01Icon} size={16} />
          <span>{m.new_tab()}</span>
        </button>{/if}
      {@render extras?.()}
    </div>{/if}
  {#if lead}<div class="lead" data-cascade style:--cascade={1}>{@render lead()}</div>{/if}

  <div
    bind:this={stage}
    class="space-stage"
    use:spaceSwipe={{ canStep, step: stepSpace, sheet: () => sheet, peek: (on) => (peeking = on) }}
  >
    <div bind:this={sheet} class="space-sheet">
      {#if peeking && before}<SpacePeek space={before} side="prev" />{/if}
      <div
        data-sheet="current"
        data-tabs-drop
        data-under-panel
        use:rememberScroll={`${tabs.profile()?.id}/${tabs.activeSpaceId()}/tabs`}
        class="tab-scroller scroll-edges"
        data-glide-scroller
        {...backgroundClick}
      >
        {#if tabs.homeOn()}{#if Desks}<Desks
              onSelect={onDeskSelect ?? onSelect}
              request={deskRequest}
              onclose={onDeskClose}
              pages={deskGroups ? deskPages : undefined}
              count={deskGroups ? deskCount : undefined}
            />{:else}<DeskHome
              onSelect={onDeskSelect ?? onSelect}
              pages={deskGroups ? deskPages : undefined}
              count={deskGroups ? deskCount : undefined}
            />{/if}{/if}
        {#if deskGroups}
          {#if visiblePinned.length > 0 || (loose && loose.count > 0)}<h2 class="pages-head">
              {m.left_pages()}
            </h2>{/if}
          <TabList
            {selection}
            {rangeOrder}
            onVisibleOrder={(order) => (pinnedOrder = order)}
            selectionEscapeBlocked={spacePanelOpen}
            entries={visiblePinned}
            section="pinned"
            label={m.pinned_tabs()}
            cascadeFrom={3}
            desk=""
            {splitting}
            {onSelect}
          />
          {#if loose}<TabList
              {selection}
              {rangeOrder}
              onVisibleOrder={(order) => keepOrder(loose.key, order)}
              selectionEscapeBlocked={spacePanelOpen}
              entries={loose.entries}
              section="today"
              label={m.left_pages()}
              cascadeFrom={visiblePinned.length + 3}
              desk=""
              {splitting}
              {onSelect}
            />{/if}
        {:else}
          <TabList
            {selection}
            {rangeOrder}
            onVisibleOrder={(order) => (pinnedOrder = order)}
            selectionEscapeBlocked={spacePanelOpen}
            entries={visiblePinned}
            section="pinned"
            label={m.pinned_tabs()}
            cascadeFrom={1}
            {splitting}
            {onSelect}
          />
          {#if visiblePinned.length > 0}
            <div class="tab-divider" aria-hidden="true"></div>
          {/if}
          <TabList
            {selection}
            {rangeOrder}
            onVisibleOrder={(order) => (todayOrder = order)}
            selectionEscapeBlocked={spacePanelOpen}
            entries={today}
            section="today"
            label={m.open_tabs()}
            cascadeFrom={visiblePinned.length + 1}
            {splitting}
            {onSelect}
          />
        {/if}
      </div>
      <TabSelectionBar {selection} />
      {#if peeking && after}<SpacePeek space={after} side="next" />{/if}
    </div>
  </div>
</div>

<style>
  /* The spaces side by side as one sheet; only the middle one is the list. */
  .space-stage {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    overflow: clip;
  }

  .space-sheet {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .tab-scroller {
    min-height: 0;
    flex: 1;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding-block-end: 4px;
  }

  .left-rows {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .lead {
    flex: none;
    padding-inline: var(--sidebar-inset);
    padding-block: 2px 4px;
  }

  .pages-head {
    margin: 0;
    padding: 12px calc(var(--sidebar-inset) + 8px) 2px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 600;
    line-height: 20px;
  }

  .tab-divider {
    height: 1px;
    margin: 5px calc(var(--sidebar-inset) + 8px);
    background: var(--color-border);
  }

  .new-tab-slot {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    padding-inline: var(--sidebar-inset);
    padding-block: 2px calc(var(--sidebar-row-gap) + 2px);
  }

  .new-tab-slot:not(:has(*)) {
    display: none;
  }

  .new-tab {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    height: var(--row-sidebar);
    padding-inline: 8px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--sidebar-row-text);
    font-weight: var(--sidebar-row-weight);
    letter-spacing: -0.005em;
    text-align: start;
    cursor: default;
    outline: none;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .new-tab:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .new-tab:hover {
    background: var(--row-hover);
    color: var(--color-label-secondary);
  }
</style>
