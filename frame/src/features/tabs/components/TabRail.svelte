<script lang="ts">
  import { rememberScroll } from "$shared/ui/scroll-memory";
  import type { TabView } from "$shared/ipc/bindings";
  import { tabs } from "$domain/tabs";
  import HomeEntry from "./HomeEntry.svelte";
  import FavIcon from "$shared/ui/FavIcon";
  import { favicons } from "$domain/favicons";
  import { Add01Icon, Cancel01Icon, GridViewIcon } from "@hugeicons/core-free-icons";
  import { tabFallbackIcon } from "../lib/tab-icon";
  import { homeRailTabs } from "../lib/sidebar-model";
  import Icon from "$shared/ui/Icon";
  import * as m from "$shared/i18n/messages";
  import { untrack, type Snippet } from "svelte";
  import { ListMotion } from "$shared/lib/list-motion";
  import * as tabDrag from "$session/tab-drag.svelte";
  import { RowDrag } from "$session/row-drag.svelte";
  import DragMark from "$shared/ui/DragMark";
  import AudioControl from "$shared/ui/AudioControl";
  import CaptureControl from "$shared/ui/CaptureControl";
  import SpacePeek from "./SpacePeek.svelte";
  import RailSpaces from "./RailSpaces.svelte";
  import { uiCommands as ui } from "$domain/ui-commands";
  import { remember } from "../lib/space-memory";
  import * as requests from "../lib/space-requests.svelte";
  import { arrive, spaceSwipe, stepSpace } from "../lib/space-swipe";
  import { closeOnMiddleClick, openOnBackgroundMiddleClick } from "../lib/middle-click";

  let {
    entries,
    closable = new Set<string>(),
    onSelect,
    switcher,
    spaces = true,
    roomy = false,
    system = false,
    folded = false,
    lead,
    deskRequest,
    onDeskClose,
    onDeskSelect,
  }: {
    entries: TabView[];
    /** Tabs the expanded list shows a close button for. */
    closable?: ReadonlySet<string>;
    onSelect: (id: string) => void;
    /** Beside a tool the rail keeps only the current tab, and this opens the
     *  switcher onto all of them in place of the new tab row. */
    switcher?: () => void;
    /** Work has no spaces of its own; Browse leads with them. */
    spaces?: boolean;
    /** With room beside it, the spaces open as a menu that names them. */
    roomy?: boolean;
    /** Desks lead the rail; the page in front is listed wherever it belongs. */
    system?: boolean;
    /** Beside an open tool: every open page as given, and nothing else. */
    folded?: boolean;
    /** Under the area: Tasks and Automations, as icons. */
    lead?: Snippet;
    deskRequest?: { serial: number; create?: () => boolean } | null;
    onDeskClose?: (opened?: boolean) => void;
    onDeskSelect?: (id: string) => void;
  } = $props();

  function handleContextMenu(event: MouseEvent, tab: TabView) {
    event.preventDefault();
    drag.abandon();
    tabs.openTabMenu(tab.id, event.clientX, event.clientY);
  }

  // Order and membership, never content: see TabList.
  let list = $state<HTMLUListElement>();
  // The rail's rows reorder in place like the list's; let go over the kept
  // sites and the tab is kept, anywhere else and native decides (a page).
  const drag = new RowDrag({
    list: () => list,
    region: () => scroller,
    reorder: () => ({ essential: false }),
    drop: ({ id, x, y, over, before, page }) => {
      const essential = !!over?.closest("[data-essentials-drop]");
      // A tab that cannot be kept goes back where it was.
      if (essential && !tabDrag.keepable(id)) return;
      if (tabs.inSplit(id) && (essential || over?.closest("[data-tabs-drop]")))
        void tabDrag.leaveSplit(id, essential || before ? { essential, before } : null);
      else if (essential) void tabDrag.move(id, true, before);
      else if (page) tabs.dropTab(id, x, y);
    },
  });
  const motion = new ListMotion({ enter: () => "rise" });
  const backgroundClick = openOnBackgroundMiddleClick(tabs.open);

  const space = $derived(tabs.profile()?.kind === "incognito" ? undefined : tabs.activeSpace());
  const order = $derived(tabs.spaces().map((entry) => entry.id));
  let scroller = $state<HTMLElement>();
  let stage = $state<HTMLElement>();
  let sheet = $state<HTMLElement>();
  let peeking = $state(false);
  const at = $derived(order.indexOf(tabs.activeSpaceId() ?? ""));
  const before = $derived(at > 0 ? tabs.spaces()[at - 1] : undefined);
  const after = $derived(at !== -1 ? tabs.spaces()[at + 1] : undefined);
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
    return space !== undefined && at !== -1 && at + step >= 0 && at + step < order.length;
  };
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
  // Making or editing a space from a menu opens the column in place for it.
  $effect(() => {
    const command = ui.uiCommand();
    if (command.id !== "space.new" && command.id !== "space.edit") return;
    untrack(() => {
      if (!requests.claim(command.seq) || space === undefined) return;
      requests.openInColumn(command.id === "space.new" ? "new" : "edit");
    });
  });
  let homed = $derived(tabs.homeOn());
  const listed = $derived(system || folded ? entries : entries.filter(tabs.isListed));
  let shown = $derived(homed ? homeRailTabs(listed, tabs.activeId()) : listed);
  const detachedDesk = $derived(homed && !shown.some((tab) => tab.home));
  let shape = $derived(shown.map((tab) => tab.id).join(" "));
  $effect.pre(() => {
    void shape;
    untrack(() => {
      motion.capture(list);
      const dragged = tabs.tabs().find((tab) => tab.id === tabDrag.draggedId());
      if (dragged && !system && !folded && !tabs.isListed(dragged)) drag.abandon();
      drag.landed();
    });
  });
  $effect(() => {
    void shape;
    untrack(() => motion.play(list));
  });
  $effect(() => () => drag.abandon());
  const loadDesks = () => import("./RailDesks.svelte");
</script>

{#snippet otherDesks()}{#await loadDesks() then { default: RailDesks }}<RailDesks
      request={deskRequest}
      onclose={onDeskClose}
    />{/await}{/snippet}

<!--
  The rail starts with the spaces and ends with the row that opens a new tab.
  `title` gives a real OS tooltip, which is the only label that can appear
  outside the chrome WebView's rectangle.
-->
{#snippet row(tab: TabView)}
  {@const active = tab.id === tabs.activeId()}
  {@const home = homed && !!tab.home}
  <!-- Each search's pages start under a hairline, as their title does in the list;
       beside a tool the pages stand as one run, between the way back and the apps. -->
  {@const at = shown.indexOf(tab)}
  {@const opens =
    homed && !folded && !!tab.search && shown[at - 1]?.search?.id !== tab.search.id && at > 0}
  <li
    class:rail-group={opens}
    data-cascade
    style:--cascade={at + 1}
    data-motion-key={`tab:${tab.id}`}
    data-zephium-tab-id={tab.id}
    data-zephium-tab-url={tab.url ?? ""}
    data-zephium-projection-revision={tab.projection_revision}
    data-audio-host
  >
    {#if home}
      <HomeEntry onSelect={onDeskSelect ?? onSelect} />
    {:else}
      <button
        type="button"
        class="rail-item"
        data-plate
        title={tab.title || m.untitled_tab()}
        aria-current={active ? "page" : undefined}
        aria-label={tab.title || m.untitled_tab()}
        oncontextmenu={(event) => handleContextMenu(event, tab)}
        onpointerdown={(event) => drag.down(event, tab.id)}
        onpointermove={(event) => drag.move(event)}
        onpointerup={(event) => drag.up(event)}
        onpointercancel={(event) => drag.cancel(event)}
        onclick={() => !drag.swallowClick() && onSelect(tab.id)}
        {...closable.has(tab.id) ? closeOnMiddleClick(() => tabs.close(tab.id)) : {}}
      >
        <FavIcon
          image={favicons.image(tab.icon)}
          tone={favicons.tone(tab.icon)}
          loading={tab.loading}
          lit={active}
          size={16}
          fallback={tabFallbackIcon(tab.content)}
          notched={!!tab.audio}
        />
      </button>
    {/if}
    <span data-zephium-tab-label class="sr-only" aria-hidden="true">{tab.title}</span>
    {#if tab.capture}<span class="rail-capture"
        ><CaptureControl
          badge
          site={tab.url ?? tab.title}
          capture={tab.capture}
          onOpen={(x, y) => tabs.openMediaMenu(tab.id, x, y)}
        /></span
      >{/if}
    {#if tab.audio}<AudioControl
        audio={tab.audio}
        size={16}
        onToggle={(muted) => void tabs.setMuted(tab.id, muted)}
      />{/if}
    <!-- A rail has no row to put a close control in, so it rides the
           mark's corner, the way a notification's does. -->
    {#if !home && !tabs.loneNewTab(tab.id)}<button
        type="button"
        class="rail-close"
        title={m.close_tab()}
        aria-label={m.close_named_tab({ title: tab.title || m.untitled_tab() })}
        onclick={() => tabs.close(tab.id)}
        ><Icon icon={Cancel01Icon} size={8} strokeWidth={2.4} /></button
      >{/if}
  </li>
{/snippet}

{#if space && spaces}<div class="rail-spaces-slot" data-cascade style:--cascade={0}>
    <RailSpaces active={space} {roomy} />
    {@render lead?.()}
  </div>{/if}

<div
  bind:this={stage}
  class="rail-stage"
  use:spaceSwipe={{ canStep, step: stepSpace, sheet: () => sheet, peek: (on) => (peeking = on) }}
>
  <div bind:this={sheet} class="rail-sheet">
    {#if peeking && before}<SpacePeek space={before} side="prev" rail />{/if}
    <div
      bind:this={scroller}
      data-sheet="current"
      use:rememberScroll={`${tabs.profile()?.id}/${tabs.activeSpaceId()}/rail`}
      class="rail-scroller scroll-edges"
      data-under-panel
      data-glide-scroller
      {...backgroundClick}
    >
      <ul
        bind:this={list}
        class="rail-list"
        data-tabs-drop
        data-tab-list-background
        role="list"
        aria-label={m.open_tabs()}
      >
        {#if detachedDesk}<li>
            <HomeEntry onSelect={onDeskSelect ?? onSelect} />
          </li>{/if}
        {#if detachedDesk && system}{@render otherDesks()}{/if}
        {#each shown as tab (tab.id)}{@render row(
            tab,
          )}{#if system && homed && tab.home}{@render otherDesks()}{/if}
        {/each}
        <li data-cascade style:--cascade={shown.length + 1} hidden={folded}>
          {#if switcher}{@const label = m.tab_switcher_all({
              count: tabs.listedTabs().length,
            })}<button
              type="button"
              class="rail-item rail-new"
              title={label}
              aria-label={label}
              onclick={switcher}
            >
              <Icon icon={GridViewIcon} size={16} />
            </button>{:else}<button
              type="button"
              class="rail-item rail-new"
              title={m.new_tab()}
              aria-label={m.new_tab()}
              onclick={tabs.open}
            >
              <Icon icon={Add01Icon} size={16} />
            </button>{/if}
        </li>
      </ul>
    </div>
    {#if peeking && after}<SpacePeek space={after} side="next" rail />{/if}
  </div>
</div>

{#if drag.ghost}{@const held = tabs.tabs().find((tab) => tab.id === drag.ghost?.id)}<DragMark
    x={drag.ghost.x}
    y={drag.ghost.y}
    image={favicons.image(held?.icon)}
    tone={favicons.tone(held?.icon)}
    title={held?.title}
  />{/if}

<style>
  /* Close under the head's rule, so the spaces read as the first thing of
     the column rather than a thing apart from it. */
  .rail-spaces-slot {
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: center;
    gap: var(--sidebar-row-gap);
    padding-block: 0 2px;
  }

  .rail-stage {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    overflow: clip;
  }

  .rail-sheet {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .rail-scroller {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding-block: 4px 8px;
  }

  /* The expanded list's own pitch, row for row, so a tab sits at the same
     height in both shapes of the column. */
  .rail-list {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--sidebar-row-gap);
  }

  /* A search's pages begin under a hairline, the rail's form of their title. */
  .rail-group {
    position: relative;
    margin-block-start: 7px;
  }

  .rail-group::before {
    position: absolute;
    inset-block-start: -5px;
    inset-inline: 25%;
    block-size: 1px;
    background: var(--color-border);
    content: "";
  }

  /* The expanded row with its label taken away: the same plate, corner, rim
     and fills, never a disc of its own, and square at the row's height. */
  :global(.rail-item) {
    position: relative;
    display: grid;
    place-items: center;
    width: var(--row-sidebar);
    height: var(--row-sidebar);
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-faint);
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      box-shadow var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out),
      scale var(--motion-slow) var(--ease-spring);
  }

  :global(.rail-item:hover),
  :global(.rail-item[data-state="open"]) {
    background: var(--row-hover);
    color: var(--color-label-secondary);
  }

  :global(.rail-item:active) {
    scale: 0.94;
    transition-duration: var(--motion-instant);
  }

  :global(.rail-item[aria-current="page"]) {
    background: var(--row-active);
  }

  .rail-list > li {
    position: relative;
  }

  .rail-capture {
    position: absolute;
    inset-block-end: -3px;
    inset-inline-start: -3px;
  }

  /* A small raised disc on the mark's corner: it waits a beat before it
     appears, so running the pointer down the rail does not set every one off. */
  .rail-close {
    position: absolute;
    inset-block-start: -3px;
    inset-inline-end: -3px;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-float);
    box-shadow: var(--shadow-badge);
    color: var(--color-muted);
    opacity: 0;
    scale: 0.6;
    pointer-events: none;
    cursor: default;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      scale var(--motion-base) var(--ease-spring),
      color var(--motion-instant) var(--ease-out);
  }

  .rail-close:focus-visible {
    opacity: 1;
    scale: 1;
    pointer-events: auto;
  }

  .rail-close:hover {
    color: var(--color-text);
  }

  .rail-list > li:hover .rail-close {
    opacity: 1;
    scale: 1;
    pointer-events: auto;
    transition-delay: 160ms, 160ms, 0ms;
  }

  .rail-list > li:hover .rail-close:active {
    scale: 0.9;
  }
</style>
