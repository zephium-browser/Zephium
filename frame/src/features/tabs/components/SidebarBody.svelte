<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { rememberScroll } from "$shared/ui/scroll-memory";
  import { Add01Icon } from "@hugeicons/core-free-icons";
  import { tabs } from "$domain/tabs";
  import Icon from "$shared/ui/Icon";
  import { deskLabel, desks } from "$domain/desks";
  import { groupByDesk, type SidebarEntry } from "../lib/sidebar-model";
  import { deskFolds } from "../lib/desk-folds.svelte";
  import TabList from "./TabList.svelte";
  import InboxRow from "./InboxRow.svelte";
  import DeskHome from "./DeskHome.svelte";
  import DeskGroupHead from "./DeskGroupHead.svelte";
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
    inbox,
    deskRequest,
    onDeskClose,
    onDeskSelect,
    agents,
  }: {
    pinned: SidebarEntry[];
    today: SidebarEntry[];
    splitting: boolean;
    onSelect: (id: string) => void;
    /** Set beside the way to open a tab: pinned extensions. */
    extras?: Snippet;
    /** Desks, Inbox and pages grouped by desk; off, the left side is the browser's alone. */
    system?: boolean;
    inbox?: { current: boolean; open: () => void };
    deskRequest?: { serial: number; create?: () => boolean } | null;
    onDeskClose?: (opened?: boolean) => void;
    /** Shows the desk in front. */
    onDeskSelect?: (id: string) => void;
    /** The current desk's agents, under its row. */
    agents?: Snippet;
  } = $props();

  // The list of desks loads after the first paint; its home row stands in until then.
  const loadDesks = () => import("./DeskList.svelte");
  const selection = new TabSelection();
  const backgroundClick = openOnBackgroundMiddleClick(tabs.open);
  export function clearSelection() {
    selection.clear();
  }

  const kept = $derived(tabs.profile()?.kind !== "incognito");
  // Every desk's pages, each under its desk; private browsing keeps no desks.
  const grouped = $derived(system && kept && tabs.homeOn());
  const deskGroups = $derived(
    grouped
      ? groupByDesk(
          { pinned, today },
          desks.all.map((desk) => desk.id),
          tabs.selectedDeskId() ?? null,
          tabs.activeId(),
        )
      : null,
  );
  const deskName = (id: string) => deskLabel(desks.all.find((desk) => desk.id === id) ?? null);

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
  let spacePanelOpen = $state(false);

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

<!--
  The only scrolling region in the chrome. Everything above it is pinned so a
  long tab list can never push a scrollbar up alongside the navigation row.

  Pinned tabs are separated by a rule rather than a heading: the rule says
  "these stay" without spending a row on a word, and the rows themselves carry
  the difference by having no close control.
-->
<!-- Opening a tab never scrolls away with the tabs it adds to. -->
{#if spaced}<SpaceBar {extras} onOpenChange={(open) => (spacePanelOpen = open)} />{:else}<div
    class="new-tab-slot"
    data-cascade
    style:--cascade={0}
  >
    <!-- With a desk, a new page starts there: the desk's own row is the way to it. -->
    {#if !tabs.homeOn()}<button type="button" class="new-tab" onclick={tabs.open}>
        <Icon icon={Add01Icon} size={16} />
        <span>{m.new_tab()}</span>
      </button>{/if}
    {@render extras?.()}
  </div>{/if}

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
      {#if system && kept && inbox}<div class="lead" data-cascade style:--cascade={1}>
          <InboxRow current={inbox.current} onopen={inbox.open} />
        </div>{/if}
      {#if tabs.homeOn()}{#await loadDesks()}<DeskHome
            onSelect={onDeskSelect ?? onSelect}
          />{:then { default: DeskList }}<DeskList
            onSelect={onDeskSelect ?? onSelect}
            request={deskRequest}
            onclose={onDeskClose}
            {agents}
          />{:catch}<DeskHome onSelect={onDeskSelect ?? onSelect} />{/await}{/if}
      <TabList
        {selection}
        {rangeOrder}
        onVisibleOrder={(order) => (pinnedOrder = order)}
        selectionEscapeBlocked={spacePanelOpen}
        entries={visiblePinned}
        section="pinned"
        label={m.pinned_tabs()}
        cascadeFrom={1}
        desk={grouped ? "" : undefined}
        {splitting}
        {onSelect}
      />

      {#if visiblePinned.length > 0}
        <div class="tab-divider" aria-hidden="true"></div>
      {/if}

      {#if deskGroups}
        {#each deskGroups.groups as group (group.key)}
          {#if group.desk}
            {@const name = deskName(group.desk)}
            {@const desk = group.desk}
            <DeskGroupHead
              {desk}
              {name}
              count={group.count}
              collapsed={deskFolds.has(desk)}
              controls={`left-${group.key}`}
              ontoggle={() => (deskFolds.has(desk) ? deskFolds.delete(desk) : deskFolds.add(desk))}
            />
            <div id={`left-${group.key}`} class="desk-pages">
              <TabList
                {selection}
                {rangeOrder}
                onVisibleOrder={(order) => keepOrder(group.key, order)}
                selectionEscapeBlocked={spacePanelOpen}
                entries={group.entries}
                section="today"
                label={m.left_desk_pages({ name })}
                cascadeFrom={visiblePinned.length + 1}
                {desk}
                collapsed={deskFolds.has(desk)}
                {splitting}
                {onSelect}
              />
            </div>
          {:else}
            <TabList
              {selection}
              {rangeOrder}
              onVisibleOrder={(order) => keepOrder(group.key, order)}
              selectionEscapeBlocked={spacePanelOpen}
              entries={group.entries}
              section="today"
              label={deskGroups.groups.length > 1 ? m.left_loose_pages() : m.open_tabs()}
              cascadeFrom={visiblePinned.length + 1}
              desk=""
              {splitting}
              {onSelect}
            />
          {/if}
        {/each}
      {:else}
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

  .lead {
    padding-inline: var(--sidebar-inset);
    padding-block: 2px 0;
  }

  /* A desk's head sits flush on its pages, as a heading does on its text. */
  .desk-pages > :global(.tab-list) {
    padding-block-start: 0;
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

  .new-tab:hover {
    background: var(--row-hover);
    color: var(--color-label-secondary);
  }
</style>
