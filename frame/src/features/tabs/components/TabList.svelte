<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import * as tabDrag from "$session/tab-drag.svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type { SidebarSectionView, TabView } from "$shared/ipc/bindings";
  import { tabs } from "$domain/tabs";
  import { preferences } from "$domain/preferences";
  import type { Snippet } from "svelte";
  import type { TabTileProps } from "../lib/tab-tile";
  import FolderRow from "./FolderRow.svelte";
  import {
    sidebarDisplayUnits,
    collapsedSidebarUnits,
    homeDisplayUnits,
    type SidebarEntry,
  } from "../lib/sidebar-model";
  import SearchGroupHead from "./SearchGroupHead.svelte";
  import { deskTree } from "../lib/desk-tree";
  import SplitGroupRow from "./SplitGroupRow.svelte";
  import TabRow from "./TabRow.svelte";
  import { untrack } from "svelte";
  import { ListMotion } from "$shared/lib/list-motion";
  import { RowDrag } from "$session/row-drag.svelte";
  import { favicons } from "$domain/favicons";
  import DragMark from "$shared/ui/DragMark";
  import { IS_MAC } from "$shared/platform";
  import type { TabSelection } from "../lib/tab-selection.svelte";
  import { isSelectionModifier } from "../lib/tab-selection";
  import { moveToDesk } from "../lib/desk-moves";

  let {
    entries,
    section,
    variant = "list",
    essentialTile,
    label,
    splitting,
    cascadeFrom = 0,
    columns,
    flow = "up",
    onSelect,
    selection,
    rangeOrder,
    onVisibleOrder,
    selectionEscapeBlocked = false,
    desk,
    collapsed = false,
    nested = false,
  }: {
    /** Lay the tiles out in rows of this many even columns, filling upwards. */
    columns?: number;
    /** Which way a stack of tiles grows: up from a foot, or down from a head. */
    flow?: "up" | "down";
    selection?: TabSelection;
    rangeOrder?: readonly string[];
    onVisibleOrder?: (order: string[]) => void;
    selectionEscapeBlocked?: boolean;
    /** Where this list's first row falls in the launch cascade. */
    cascadeFrom?: number;
    entries: SidebarEntry[];
    section: SidebarSectionView;
    variant?: "list" | "essentials";
    essentialTile?: Snippet<[TabTileProps]>;
    label: string;
    splitting: boolean;
    onSelect: (id: string) => void;
    /** A desk's group in the left side, or "" for loose pages: every desk's
     *  pages are drawn, and a page dropped here joins it. */
    desk?: string;
    /** The group is folded: only the page in front still shows. */
    collapsed?: boolean;
    /** The pages of a desk, stepped in under its row. */
    nested?: boolean;
  } = $props();

  const grouped = $derived(desk !== undefined);
  // While Home is on, today's pages gather under the searches they came from.
  let homed = $derived(section === "today" && variant === "list" && tabs.homeOn());
  let laid = $derived.by(() => {
    const visible = grouped
      ? entries
      : entries.filter((entry) => entry.kind === "folder" || tabs.isListed(entry.tab));
    const units = sidebarDisplayUnits(section, visible, tabs.splitGroup());
    // A desk's own pages are its tree; Pages and the kept apps stay a list.
    if (homed && nested) return deskTree(units, tabs.activeId());
    return {
      units: homed ? homeDisplayUnits(units, tabs.activeId(), !grouped) : units,
      branches: null,
    };
  });
  let displayUnits = $derived(laid.units);
  let branches = $derived(laid.branches);
  const folded = new SvelteSet<string>();
  let hiddenUnits = $derived.by(() => {
    const active = tabs.activeId();
    const hidden = collapsedSidebarUnits(displayUnits, folded, active);
    if (collapsed)
      for (const unit of displayUnits)
        if (
          !(unit.kind === "tab" && unit.tab.id === active) &&
          !(unit.kind === "split" && unit.tabs.some((entry) => entry.tab.id === active))
        )
          hidden.add(unit.key);
    return hidden;
  });

  const selectable = $derived(selection !== undefined && variant === "list" && !splitting);
  const selectedIds = $derived(selectable ? (selection?.value.ids ?? []) : []);
  const visibleOrder = $derived(
    displayUnits.flatMap((unit) => {
      if (hiddenUnits.has(unit.key) || unit.kind === "folder" || unit.kind === "search") return [];
      return unit.kind === "split" ? unit.tabs.map((entry) => entry.tab.id) : [unit.tab.id];
    }),
  );
  $effect(() => {
    onVisibleOrder?.(visibleOrder);
  });
  $effect(() => {
    const current = selection;
    if (!current) return;
    const scope = JSON.stringify([tabs.profile()?.id, tabs.activeSpaceId(), tabs.selectedDeskId()]);
    const order = rangeOrder ?? visibleOrder;
    const ids = order;
    const split = splitting;
    untrack(() => {
      current.reconcile(scope, ids);
      if (split) current.clear();
    });
  });

  function escape(event: KeyboardEvent) {
    if (
      !selection ||
      selectionEscapeBlocked ||
      event.defaultPrevented ||
      event.key !== "Escape" ||
      isComposing(event) ||
      event.keyCode === 229
    )
      return;
    const selected = selection.value.ids.length > 0;
    if (!selected && !list?.contains(document.activeElement)) return;
    selection.clear();
    if (selected) {
      event.preventDefault();
      event.stopPropagation();
    }
  }

  const modified = (event: MouseEvent) => selectable && isSelectionModifier(event, IS_MAC);

  const drag = new RowDrag({
    list: () => list,
    // A desk's group reorders only within itself; past it, a drop moves the page.
    region: () =>
      (desk ? list?.closest<HTMLElement>("[data-desk-drop]") : null) ??
      list?.closest<HTMLElement>("[data-tabs-drop]") ??
      undefined,
    // Only open tabs reorder in place; native places anything dropped in
    // this list among them.
    reorder: () => (variant === "list" && section === "today" ? { essential: false } : null),
    drop: ({ id, x, y, over, before, page }) => {
      // A split's tabs share one row, so they never reorder in place; let go
      // anywhere in the sidebar and the tab leaves its split for there.
      // A tab that cannot be kept goes back where it was.
      if (over?.closest("[data-essentials-drop]") && !tabDrag.keepable(id)) return;
      if (tabs.inSplit(id) && over?.closest("[data-essentials-drop], [data-tabs-drop]")) {
        const essential = !!over.closest("[data-essentials-drop]");
        void tabDrag.leaveSplit(id, { essential, before });
        return;
      }
      if (over?.closest("[data-essentials-drop]")) {
        void tabDrag.move(id, true, before);
        return;
      }
      // Onto another desk, or among the loose pages: native moves it, or it stays.
      const onto = grouped ? over?.closest<HTMLElement>("[data-desk-drop]") : null;
      const target = onto ? onto.dataset.deskDrop || null : undefined;
      const tab = tabs.tabs().find((candidate) => candidate.id === id);
      if (target !== undefined && tab && (tab.desk_id ?? null) !== target) {
        void moveToDesk(id, target);
        return;
      }
      // Dropped among the open tabs from anywhere else: it joins them there.
      // Dropping onto a row does not pair the two; that is Split View's job,
      // from the menu or by dropping onto the page.
      if (over?.closest("[data-tabs-drop]") && section !== "today") {
        void tabDrag.move(id, false, before);
        return;
      }
      if (page) tabs.dropTab(id, x, y);
    },
  });
  const handlePointerDown = (event: PointerEvent, tab: TabView) => {
    if (drag.isForeignPointer(event.pointerId)) return;
    if (event.button === 0 && modified(event)) {
      drag.abandon();
      drag.swallowClick();
      return;
    }
    drag.down(event, tab.id);
  };
  const handlePointerMove = (event: PointerEvent) => drag.move(event);
  const handlePointerUp = (event: PointerEvent) => drag.up(event);
  const handlePointerCancel = (event: PointerEvent) => drag.cancel(event);

  // Motion follows the list's shape, not its content: a title or a loading
  // state changing moves nothing, so only a change of order or membership
  // is measured at all.
  let list = $state<HTMLUListElement>();
  const motion = new ListMotion({ enter: () => (variant === "essentials" ? "grow" : "rise") });
  let shape = $derived(
    `${displayUnits.map((unit) => unit.key).join(" ")}|${[...hiddenUnits].join(" ")}`,
  );
  $effect.pre(() => {
    void shape;
    untrack(() => {
      motion.capture(list);
      const dragged = tabs.tabs().find((tab) => tab.id === tabDrag.draggedId());
      if (dragged && !grouped && !tabs.isListed(dragged)) drag.abandon();
      // A drop's rows are held where they were drawn until the reordered
      // list arrives; the capture above has just recorded exactly that, so
      // the list's own motion lands them from there.
      drag.landed();
    });
  });
  $effect(() => {
    void shape;
    untrack(() => motion.play(list));
  });
  $effect(() => () => drag.abandon());

  function toggleFolder(key: string) {
    if (folded.has(key)) folded.delete(key);
    else folded.add(key);
  }

  function handleContextMenu(event: MouseEvent, tab: TabView) {
    // A DOM menu cannot reach past the chrome WebView, so the tab menu is a
    // real native popup owned by Rust.
    event.preventDefault();
    drag.abandon();
    tabs.openTabMenu(tab.id, event.clientX, event.clientY);
  }

  function select(id: string, event?: MouseEvent) {
    if (selection && event && modified(event)) {
      drag.swallowClick();
      const order = rangeOrder ?? visibleOrder;
      const active = tabs.activeId();
      if (event.shiftKey) selection.range(id, active, order);
      else selection.toggle(id, active !== null && order.includes(active) ? active : null);
      return;
    }
    if (drag.swallowClick()) return;
    selection?.plain(id);
    onSelect(id);
  }

  // A folded folder still shows as open while one of its own rows is shown;
  // only its subtree is looked at, which ends at the next row as shallow.
  function showsChild(position: number, depth: number): boolean {
    for (let next = position + 1; next < displayUnits.length; next++) {
      const child = displayUnits[next]!;
      if (child.depth <= depth) return false;
      if (!hiddenUnits.has(child.key)) return true;
    }
    return false;
  }
</script>

<!--
  Mounted even when empty, and hidden instead: the first site kept, or the
  first tab opened, is an arrival the list has to be present to see.
-->
<svelte:window onkeydown={escape} />

<nav
  class={["tab-list", variant === "essentials" && "tab-list-flush"]}
  aria-label={label}
  hidden={displayUnits.length === 0}
  data-desk-drop={section === "today" ? desk : undefined}
  data-close-buttons={preferences.value("tabs.close-button")}
  data-tab-list-background={variant === "list" || undefined}
  data-nested={nested || undefined}
>
  <ul
    bind:this={list}
    class:flex={variant === "list"}
    class:dock-row={variant === "essentials" && columns === undefined}
    class:dock-stack={variant === "essentials" && columns !== undefined}
    style:--dock-columns={columns}
    data-flow={columns !== undefined ? flow : undefined}
    class:flex-col={variant === "list"}
    class:tab-list-rows={variant === "list"}
    data-tab-list-background={variant === "list" || undefined}
    role="list"
  >
    {#each displayUnits as unit, index (unit.key)}
      {#if unit.kind === "folder"}
        <FolderRow
          motionKey={unit.key}
          expanded={!folded.has(unit.key) || showsChild(index, unit.depth)}
          ontoggle={() => toggleFolder(unit.key)}
          name={unit.node.kind.name}
          depth={unit.depth}
          class={[
            variant === "essentials" ? "col-span-full" : "",
            hiddenUnits.has(unit.key) ? "hidden" : "",
          ].join(" ")}
        />
      {:else if unit.kind === "search"}
        <SearchGroupHead
          motionKey={unit.key}
          search={unit.search}
          text={unit.text}
          quiet={grouped}
          branch={branches?.get(unit.key)}
          class={hiddenUnits.has(unit.key) ? "hidden" : ""}
        />
      {:else if unit.kind === "split"}
        <SplitGroupRow
          motionKey={unit.key}
          tabs={unit.tabs.map((entry) => entry.tab)}
          activeId={tabs.activeId()}
          {selectedIds}
          {splitting}
          closable={section === "today"}
          class={[
            variant === "essentials" ? "col-span-full" : "",
            hiddenUnits.has(unit.key) ? "hidden" : "",
          ].join(" ")}
          onSelect={select}
          onClose={tabs.close}
          onContextMenu={handleContextMenu}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          onPointerCancel={handlePointerCancel}
        />
      {:else if variant === "essentials" && unit.depth === 0 && essentialTile}
        {@render essentialTile({
          tab: unit.tab,
          active: unit.tab.id === tabs.activeId(),
          splitCandidate: splitting && unit.tab.id !== tabs.activeId(),
          onSelect: select,
          onContextMenu: handleContextMenu,
          onPointerDown: handlePointerDown,
          onPointerMove: handlePointerMove,
          onPointerUp: handlePointerUp,
          onPointerCancel: handlePointerCancel,
        })}
      {:else}
        <TabRow
          cascade={cascadeFrom + index}
          tab={unit.tab}
          active={unit.tab.id === tabs.activeId()}
          selected={selectedIds.includes(unit.tab.id)}
          multiSelecting={selectedIds.length >= 2}
          depth={unit.depth}
          branch={branches?.get(unit.key)}
          closable={unit.node.section === "today" && !tabs.loneNewTab(unit.tab.id)}
          class={[
            variant === "essentials" ? "col-span-full" : "",
            hiddenUnits.has(unit.key) ? "hidden" : "",
            homed && !branches && unit.depth > 0 ? "tree-leaf" : "",
          ].join(" ")}
          splitCandidate={splitting && unit.tab.id !== tabs.activeId()}
          onSelect={select}
          onClose={tabs.close}
          onContextMenu={handleContextMenu}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          onPointerCancel={handlePointerCancel}
        />
      {/if}
    {/each}
  </ul>
</nav>

{#if drag.ghost !== null}{@const held = tabs
    .tabs()
    .find((tab) => tab.id === drag.ghost?.id)}<DragMark
    x={drag.ghost.x}
    y={drag.ghost.y}
    image={favicons.image(held?.icon)}
    tone={favicons.tone(held?.icon)}
    title={held?.title}
  />{/if}

<style>
  .tab-list {
    padding-inline: var(--sidebar-inset);
    padding-block: 2px;
  }

  .tab-list[data-nested] {
    padding-block: 0;
    padding-inline-start: calc(var(--sidebar-inset) + 18px);
  }

  /* The dock owns the band's inset, so its site row adds none of its own. */
  .tab-list-flush {
    padding: 0;
  }

  /* The row beside the shelf: its sites share its width, so one alone
     fills it. The caller hands it only as many as fit. */
  .dock-row {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: minmax(0, 1fr);
    gap: var(--dock-gap);
  }

  /* Rows over the shelf's row: even columns, and wrapping upwards, so a row
     that is not yet full sits on top as a ragged edge rather than leaving a
     hole in the middle of the stack. */
  .dock-stack {
    display: flex;
    flex-wrap: wrap-reverse;
    gap: var(--dock-gap);
  }

  .dock-stack[data-flow="down"] {
    flex-wrap: wrap;
  }

  .dock-stack > :global(li) {
    flex: 0 0 calc((100% - (var(--dock-columns) - 1) * var(--dock-gap)) / var(--dock-columns));
  }

  /* A search's pages hang from it on one quiet thread, under its glyph. */
  .tab-list-rows > :global(li.tree-leaf) {
    position: relative;
  }

  .tab-list-rows > :global(li.tree-leaf)::before {
    content: "";
    position: absolute;
    inset-block: calc(var(--sidebar-row-gap) / -2);
    inset-inline-start: 15.5px;
    inline-size: 1px;
    background: var(--color-border);
    pointer-events: none;
  }

  /* A folded row leaves the flow; its own display would otherwise outrank the utility. */
  ul > :global(li.hidden) {
    display: none;
  }

  /* One pixel between rows read as a stack of stripes rather than a list. */
  .tab-list-rows {
    gap: var(--sidebar-row-gap);
  }
</style>
