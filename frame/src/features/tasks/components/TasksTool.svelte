<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { untrack, type Snippet } from "svelte";
  import Button from "$shared/ui/Button";
  import LazyView from "$shared/ui/LazyView";
  import EmptyLine from "$shared/ui/EmptyLine";
  import {
    Calendar03Icon,
    Delete02Icon,
    Folder01Icon,
    InboxIcon,
    Robot01Icon,
    Search01Icon,
    Sun03Icon,
    Tick02Icon,
  } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { IS_MAC } from "$shared/platform";
  import type { TasksModel } from "../lib/model.svelte";
  import { entriesOf, holdFinishing, rowIds, type Entry } from "../lib/entries";
  import { actionOf, typing } from "../lib/keyboard";
  import { refusalText } from "../lib/labels";
  import { placeTitle } from "../lib/nav";
  import { today as currentDay, watchToday } from "../lib/day.svelte";
  import { revealAsked, takeReveal } from "../lib/reveal.svelte";
  import TaskList from "./TaskList.svelte";
  import TasksNav from "./TasksNav.svelte";
  import TaskComposer from "./TaskComposer.svelte";
  import TaskNotice from "./TaskNotice.svelte";
  import TaskBulkBar from "./TaskBulkBar.svelte";
  import PlaceHeader from "./views/PlaceHeader.svelte";

  const loadDetail = () => import("./detail/TaskDetail.svelte");
  const loadBoard = () => import("./views/ProjectBoard.svelte");
  const loadTimeline = () => import("./views/AreaTimeline.svelte");

  let {
    model,
    sheet = false,
    composing = false,
    privateWindow = false,
    oncompose,
    onsearch,
    onexpand,
    lead,
  }: {
    model: TasksModel;
    /** Grown into the sheet over the main view: places beside the list, the task beside both. */
    sheet?: boolean;
    composing?: boolean;
    privateWindow?: boolean;
    oncompose: (open: boolean) => void;
    onsearch: () => void;
    /** Asks the host to grow into the sheet, where the board and timeline live. */
    onexpand: () => void;
    /** Above the list: what waits on the person, set by the page. */
    lead?: Snippet;
  } = $props();

  $effect(() => watchToday());
  // Another surface asked for a task: it opens here whatever the place shows.
  $effect(() => {
    if (!revealAsked(model.profile)) return;
    untrack(() => {
      const id = takeReveal(model.profile);
      if (id) open(id);
    });
  });
  let today = $derived(currentDay());
  let root = $state<HTMLElement>();
  let detail = $state<HTMLElement>();
  let picking = $state<string | null>(null);
  let menuFor = $state<string | null>(null);
  /** Which detail field to focus once it opens. */
  let focusField = $state<"next" | "link" | "repeat" | null>(null);
  /** Skeleton rows wait 150 ms, so a quick read never flashes them. */
  let slow = $state(false);

  let view = $derived(model.view);
  let place = $derived(model.place);
  let searching = $derived(!!model.query.trim());
  /** The list as last drawn, so a row native just finished can be held where it was. */
  let drawn: Entry[] = [];
  let entries = $derived(
    holdFinishing(
      entriesOf(view.sections, {
        unfolded: model.unfolded,
        paging: view.more,
        fold: !searching && (place.kind === "area" || place.kind === "project"),
      }),
      drawn,
      model.finishing,
    ),
  );
  $effect(() => {
    drawn = entries;
  });
  let ids = $derived(rowIds(entries));
  let crossArea = $derived(
    searching ||
      place.kind === "inbox" ||
      place.kind === "today" ||
      place.kind === "upcoming" ||
      place.kind === "agents" ||
      place.kind === "done" ||
      place.kind === "trash",
  );
  let board = $derived(sheet && model.layout === "board" && place.kind === "project" && !searching);
  let timeline = $derived(
    sheet && model.layout === "timeline" && place.kind === "area" && !searching,
  );
  let showList = $derived(sheet || model.opened === null);

  let context = $derived({
    area: model.area,
    project: place.kind === "project" ? place.project : null,
    page: null,
    selection: null,
  });

  $effect(() => {
    if (!view.loading || view.sections.length) {
      slow = false;
      return;
    }
    const timer = setTimeout(() => (slow = true), 150);
    return () => clearTimeout(timer);
  });

  // A place that went away while open says so and falls back to Today.
  $effect(() => {
    void model.areas.areas;
    void model.projects.projects;
    untrack(() => model.verifyPlace());
  });

  // Rows read again keep the keyboard where it was, or as near as the list allows.
  let previous: string[] = [];
  $effect(() => {
    const now = ids;
    untrack(() => model.selection.prune(now, previous));
    previous = now;
  });

  function emptyText(): string {
    if (searching) return m.tasks_empty_search({ query: model.query.trim() });
    switch (place.kind) {
      case "inbox":
        return m.tasks_empty_inbox();
      case "today":
        return m.tasks_empty_today();
      case "upcoming":
        return m.tasks_empty_upcoming();
      case "agents":
        return m.tasks_empty_agents();
      case "area":
        return m.tasks_empty_area();
      case "project":
        return m.tasks_empty_project();
      case "done":
        return m.tasks_empty_done();
      case "trash":
        return m.tasks_empty_trash();
    }
  }

  const EMPTY_ICON = {
    inbox: InboxIcon,
    today: Sun03Icon,
    upcoming: Calendar03Icon,
    agents: Robot01Icon,
    area: Folder01Icon,
    project: Folder01Icon,
    done: Tick02Icon,
    trash: Delete02Icon,
  } as const;
  /** Where a task can be added, an empty place offers that and nothing else. */
  let addsHere = $derived(
    !searching && place.kind !== "agents" && place.kind !== "done" && place.kind !== "trash",
  );

  function list(): HTMLElement | null {
    return root?.querySelector<HTMLElement>(".task-list") ?? null;
  }

  function open(id: string, field: typeof focusField = null) {
    model.selection.set(id);
    focusField = field;
    model.opened = id;
  }

  function closeDetail() {
    model.opened = null;
    focusField = null;
    requestAnimationFrame(() => list()?.focus({ preventScroll: true }));
  }

  /** Esc leaves the innermost thing first: a calendar, the detail, a selection, the composer. */
  function escape(): boolean {
    if (picking !== null) picking = null;
    else if (model.prompt) model.prompt = null;
    else if (model.opened !== null) closeDetail();
    else if (model.selection.marked.size) model.selection.clear();
    else if (composing) oncompose(false);
    else return false;
    return true;
  }

  function placeByNumber(n: 1 | 2 | 3 | 4) {
    if (n === 1) model.go({ kind: "today" });
    else if (n === 2) model.go({ kind: "upcoming" });
    else if (n === 4) model.go({ kind: "agents" });
    else {
      const area = model.area ?? model.areas.areas[0]?.space.id;
      if (area) model.go({ kind: "area", area });
    }
  }

  function layout(next: "board" | "timeline") {
    if (next === "board" && place.kind !== "project") return;
    if (next === "timeline" && place.kind !== "area") return;
    if (!sheet) onexpand();
    model.layout = model.layout === next && sheet ? "list" : next;
  }

  function keydown(event: KeyboardEvent) {
    if (event.defaultPrevented || isComposing(event)) return;
    if (event.key === "Escape") {
      if (typing(event.target)) return;
      if (escape()) event.preventDefault();
      return;
    }
    if (
      typing(event.target) ||
      (event.target as Element).closest?.("[role='menu'], [role='dialog'], [role='alertdialog']")
    )
      return;
    if (detail?.contains(event.target as Node)) return;
    if ((event.target as Element).closest?.("[data-tasks-lead]")) return;
    const action = actionOf(event, IS_MAC);
    if (action === null) return;
    const active = model.selection.active;
    const row = active ? model.row(active) : undefined;
    const targets = model.selection.targets();
    let handled = true;
    switch (action) {
      case "down":
      case "up":
        if (board || timeline) handled = false;
        else model.selection.move(ids, action === "down" ? 1 : -1);
        break;
      case "open":
        if (row) open(row.id);
        else handled = false;
        break;
      case "new":
        oncompose(true);
        break;
      case "toggle":
        if (targets.length > 1) void model.bulkComplete(targets);
        else if (row) model.toggle(row);
        break;
      case "priority-up":
      case "priority-down":
        if (row) model.shiftPriority(row, action === "priority-up" ? 1 : -1);
        break;
      case "move-up":
      case "move-down":
        if (row) void model.reorder(row, action === "move-up" ? -1 : 1);
        break;
      case "schedule":
        if (row) picking = row.id;
        break;
      case "move":
      case "owner":
        if (row) menuFor = row.id;
        break;
      case "repeat":
      case "next":
      case "link":
        if (row) open(row.id, action);
        break;
      case "delete":
        if (targets.length > 1) void model.bulkTrash(targets);
        else if (row) void model.trash(row);
        break;
      case "undo":
        void model.undo();
        break;
      case "search":
        onsearch();
        break;
      case "place-1":
      case "place-2":
      case "place-3":
      case "place-4":
        placeByNumber(Number(action.slice(-1)) as 1 | 2 | 3 | 4);
        break;
      case "inbox":
        model.go({ kind: "inbox" });
        break;
      case "board":
        layout("board");
        break;
      case "timeline":
        layout("timeline");
        break;
      case "start-agent":
        if (row) void model.startAgent(row);
        break;
      case "mark":
        if (row) model.selection.toggle(row.id);
        break;
      case "mark-range":
        if (row) model.selection.range(ids, row.id);
        break;
      default:
        handled = false;
    }
    if (handled) event.preventDefault();
  }
</script>

{#snippet header()}
  <PlaceHeader {model} {today} compact={!sheet} />
  {#if composing}<TaskComposer
      {model}
      {context}
      day={place.kind === "today" && !searching ? today : null}
      {today}
      onclose={() => {
        oncompose(false);
        requestAnimationFrame(() => list()?.focus({ preventScroll: true }));
      }}
    />{/if}
  {#if view.error && !view.sections.length}<div class="state" role="alert">
      <p>
        {view.error === "private" || view.error === "tasks_off"
          ? refusalText(view.error)
          : m.tasks_load_failed()}
      </p>
      {#if view.error !== "private" && view.error !== "tasks_off"}<Button
          variant="quiet"
          onclick={() => void view.refresh()}>{m.tasks_try_again()}</Button
        >{/if}
    </div>{:else if slow}<div class="skeleton" role="status" aria-label={m.task_loading()}>
      {#each [64, 48, 72, 40, 56] as width, index (index)}<span style:--row={`${width}%`}
        ></span>{/each}
    </div>{:else if !view.loading && !entries.some((entry) => entry.kind === "row" || entry.kind === "heading")}<EmptyLine
      text={emptyText()}
      icon={searching ? Search01Icon : EMPTY_ICON[place.kind]}
      action={addsHere
        ? { label: m.tasks_composer_label(), hint: ["C"], onclick: () => oncompose(true) }
        : undefined}
    />{/if}
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="tasks-tool"
  data-sheet={sheet || undefined}
  data-detail={model.opened !== null || undefined}
  bind:this={root}
  onkeydown={keydown}
>
  {#if privateWindow}<p class="state lone" role="status">{m.tasks_private()}</p>
  {:else}
    {#if sheet}<TasksNav {model} />{/if}
    {#if showList}<div class="main">
        {#if lead && !board && !timeline && !searching}<div class="lead" data-tasks-lead>
            {@render lead()}
          </div>{/if}
        {#if board}<LazyView
            loader={loadBoard}
            loadingLabel={m.panel_loading()}
            failureLabel={m.panel_load_failed()}
            retryLabel={m.panel_retry()}
            >{#snippet children(Board)}<Board {model} {today} onopen={(id: string) => open(id)}
                >{@render header()}</Board
              >{/snippet}</LazyView
          >{:else if timeline}<LazyView
            loader={loadTimeline}
            loadingLabel={m.panel_loading()}
            failureLabel={m.panel_load_failed()}
            retryLabel={m.panel_retry()}
            >{#snippet children(Timeline)}<Timeline {model} {today} />{/snippet}</LazyView
          >{:else}<TaskList
            {model}
            {entries}
            {today}
            {sheet}
            {crossArea}
            {header}
            bind:picking
            bind:menuFor
            label={m.tasks_list_label({ place: placeTitle(model) })}
            onopen={(id) => open(id)}
          />{/if}
        {#if model.selection.marked.size > 1}<TaskBulkBar {model} {today} />{:else}<TaskNotice
            {model}
          />{/if}
      </div>{/if}
    {#if model.opened !== null}<div class="detail" bind:this={detail}>
        {#key model.opened}<LazyView
            loader={loadDetail}
            loadingLabel={m.panel_loading()}
            failureLabel={m.panel_load_failed()}
            retryLabel={m.panel_retry()}
            >{#snippet children(Detail)}<Detail
                {model}
                id={model.opened!}
                {today}
                {sheet}
                focus={focusField}
                onclose={closeDetail}
              />{/snippet}</LazyView
          >{/key}
        {#if !sheet}<TaskNotice {model} />{/if}
      </div>{/if}
  {/if}
</div>

<style>
  .tasks-tool {
    display: flex;
    flex: 1;
    min-block-size: 0;
    min-inline-size: 0;
    container-type: inline-size;
  }

  .main {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-inline-size: 0;
    min-block-size: 0;
  }

  .lead {
    display: flex;
    flex: 0 1 auto;
    flex-direction: column;
    max-block-size: 40%;
    min-block-size: 0;
  }

  .lead:has(:global(li)) {
    padding-block: 10px 8px;
    border-block-end: 1px solid var(--color-border);
  }

  .detail {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-inline-size: 0;
    min-block-size: 0;
  }

  .tasks-tool[data-sheet] .detail {
    flex: none;
    inline-size: 420px;
    border-inline-start: 1px solid var(--color-border);
    animation: detail-in var(--motion-base) var(--ease-emphasized);
  }

  .tasks-tool[data-sheet] .main {
    border-inline-start: 1px solid var(--color-border);
  }

  .state {
    margin: 0;
    padding: 24px 10px 8px;
    color: var(--color-muted);
    font-size: var(--text-body);
    display: grid;
    gap: 10px;
    justify-items: start;
  }

  .lone {
    flex: 1;
    padding: 32px 18px;
  }

  .skeleton {
    display: grid;
    gap: 4px;
    padding: 8px 0;
  }

  .skeleton span {
    display: block;
    block-size: 36px;
    border-radius: var(--radius-row);
    background: linear-gradient(to right, var(--color-fill) var(--row), transparent var(--row));
    opacity: 0.6;
  }

  @keyframes detail-in {
    from {
      opacity: 0;
      transform: translateX(12px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .tasks-tool[data-sheet] .detail {
      animation: none;
    }
  }
</style>
