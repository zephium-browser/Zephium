<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { createVirtualWindow } from "$shared/lib/virtual-window.svelte";
  import { ListMotion } from "$shared/lib/list-motion";
  import { reducedMotion } from "$shared/lib/motion";
  import Icon from "$shared/ui/Icon";
  import { ArrowDown01Icon, ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { TaskRow_Serialize as TaskRow } from "$shared/ipc/bindings";
  import type { TasksModel } from "../lib/model.svelte";
  import { dayOf, sectionId, type Entry } from "../lib/entries";
  import { DAY_WORDS, sectionTitle } from "../lib/labels";
  import { readChoice, rowEntries } from "../lib/menus";
  import { writePlace } from "../lib/place";
  import { dayName, shortDay } from "../lib/calendar";
  import TaskRowView from "./TaskRow.svelte";
  import DatePicker from "./pickers/DatePicker.svelte";

  let {
    model,
    entries,
    today,
    sheet = false,
    crossArea = false,
    label,
    picking = $bindable(null),
    menuFor = $bindable(null),
    header,
    onopen,
  }: {
    model: TasksModel;
    entries: Entry[];
    today: string;
    sheet?: boolean;
    /** Rows say which area they are in. */
    crossArea?: boolean;
    label: string;
    /** The row whose calendar is open. */
    picking?: string | null;
    /** The row whose menu is open from the keyboard. */
    menuFor?: string | null;
    header?: Snippet;
    onopen: (id: string) => void;
  } = $props();

  const HEADING = 32;
  const GAP = 28;
  const MORE = 32;
  let scroller = $state<HTMLElement>();
  let top = $state(0);
  let hovered = $state<string | null>(null);

  function heightOf(entry: Entry): number {
    if (entry.kind === "heading") return HEADING;
    if (entry.kind === "gap") return GAP;
    if (entry.kind === "more") return MORE;
    const two = !!(entry.row.live?.line || entry.row.next_action);
    return (sheet ? 40 : 36) + (two ? 16 : 0);
  }

  const virtual = createVirtualWindow({
    threshold: 60,
    heights: () => [top, ...entries.map(heightOf)],
  });
  /** The window's slice in entry indices, the header being index 0. */
  let slice = $derived({
    first: Math.max(0, virtual.window.first - 1),
    last: Math.max(0, virtual.window.last - 1),
  });
  let shown = $derived(entries.slice(slice.first, slice.last));

  let names = $derived(model.names);
  let marked = $derived(model.selection.marked);
  let active = $derived(model.selection.active);
  let trashed = $derived(model.place.kind === "trash" && !model.query);

  function entriesFor(row: TaskRow) {
    return () =>
      rowEntries(row, {
        today,
        trashed,
        areas: model.areas.areas,
        projects: model.projects.projects,
      });
  }

  function pick(row: TaskRow, id: string) {
    const choice = readChoice(id);
    if (!choice) return;
    const targets = marked.has(row.id) ? [...marked] : [row.id];
    const asked = model.choose(row, choice, targets);
    if (asked === "open") onopen(row.id);
    else if (asked === "pick-day") requestAnimationFrame(() => (picking = row.id));
  }

  function press(row: TaskRow, event: MouseEvent | KeyboardEvent) {
    const ids = entries.flatMap((entry) => (entry.kind === "row" ? [entry.row.id] : []));
    if (event.shiftKey) model.selection.range(ids, row.id);
    else if (event.metaKey || event.ctrlKey) model.selection.toggle(row.id);
    else {
      model.selection.clear();
      model.selection.set(row.id);
      onopen(row.id);
    }
  }

  function more(entry: Extract<Entry, { kind: "more" }>) {
    if (entry.section === "finished") model.go({ kind: "agents" });
    else {
      const area = entries.find(
        (one) => one.kind === "row" && sectionId(one.section) === sectionId(entry.section),
      );
      if (area?.kind === "row" && area.row.area) model.go({ kind: "area", area: area.row.area });
    }
  }

  function moreLabel(entry: Extract<Entry, { kind: "more" }>) {
    if (entry.section !== "ready") return m.tasks_more({ count: entry.hidden });
    const first = entries.find((one) => one.kind === "row" && one.section === "ready");
    const area = first?.kind === "row" && first.row.area ? names.area(first.row.area) : null;
    return area ? m.tasks_show_all_in({ area }) : m.tasks_more({ count: entry.hidden });
  }

  function fold(entry: Extract<Entry, { kind: "heading" }>) {
    const id = sectionId(entry.section);
    if (model.unfolded.has(id)) model.unfolded.delete(id);
    else model.unfolded.add(id);
  }

  function gapLabel(entry: Extract<Entry, { kind: "gap" }>) {
    return entry.from === entry.to
      ? m.tasks_gap_one({ day: shortDay(entry.from, today, DAY_WORDS) })
      : m.tasks_gap({ from: dayName(entry.from, "short"), to: dayName(entry.to, "short") });
  }

  // Rows that are finished, moved or added travel to their new places; a new place or
  // search is a different list and arrives as itself. A long list scrolls in a window,
  // where rows come and go by scrolling, so it does not animate.
  const motion = new ListMotion();
  let scope = $derived(`${writePlace(model.place)}\n${model.query}`);
  let drawnScope = "";
  $effect.pre(() => {
    void entries;
    untrack(() => {
      if (scope === drawnScope && !virtual.active) motion.capture(scroller);
    });
  });
  $effect(() => {
    void entries;
    untrack(() => {
      if (scope === drawnScope && !virtual.active) motion.play(scroller);
      drawnScope = scope;
    });
  });

  // The next page is asked for as the reader nears the end, never before.
  function scrolled() {
    const node = scroller;
    if (!node || !model.view.more || model.view.loading) return;
    if (node.scrollHeight - node.scrollTop - node.clientHeight < 240) void model.view.loadMore();
  }

  // A day asked for from the week strip: its heading, or the first one after it.
  $effect(() => {
    const day = model.jump;
    if (day === null) return;
    const at = entries.findIndex(
      (entry) =>
        entry.kind === "heading" &&
        typeof entry.section === "object" &&
        "day" in entry.section &&
        (entry.section.day ?? "") >= day,
    );
    if (at >= 0 && scroller) {
      const offset = top + entries.slice(0, at).reduce((sum, entry) => sum + heightOf(entry), 0);
      scroller.scrollTo({ top: offset, behavior: reducedMotion() ? "auto" : "smooth" });
    }
    model.jump = null;
  });

  // The keyboard's row is kept in view, drawn or not.
  $effect(() => {
    const id = active;
    if (id === null) return;
    const at = entries.findIndex((entry) => entry.kind === "row" && entry.row.id === id);
    if (at >= 0) virtual.scrollToIndex(at + 1);
  });
</script>

<div
  class="task-list"
  role="listbox"
  tabindex="0"
  aria-label={label}
  aria-multiselectable="true"
  aria-activedescendant={active ? `task-row-${active}` : undefined}
  data-tool-focus
  data-sheet={sheet || undefined}
  bind:this={scroller}
  use:virtual.attach
  onscroll={scrolled}
>
  {#if header}<div class="task-list-header" bind:offsetHeight={top}>{@render header()}</div>{/if}
  {#if virtual.active}<div
      aria-hidden="true"
      style:block-size={`${Math.max(0, virtual.window.before - top)}px`}
    ></div>{/if}
  {#each shown as entry (entry.key)}
    {#if entry.kind === "heading"}
      <div
        class="heading"
        role="presentation"
        data-motion-key={entry.key}
        data-first={entry === entries[0] || undefined}
      >
        {#if entry.folded !== null}<button
            type="button"
            class="fold"
            aria-expanded={!entry.folded}
            onclick={() => fold(entry)}
            ><Icon icon={entry.folded ? ArrowRight01Icon : ArrowDown01Icon} size={12} /><span
              >{sectionTitle(entry.section, today, names)}</span
            ><span class="count">{entry.total}</span></button
          >{:else}<h3>{sectionTitle(entry.section, today, names)}</h3>
          {#if entry.total > 0}<span class="count">{entry.total}</span>{/if}{/if}
      </div>
    {:else if entry.kind === "gap"}
      <p class="gap" role="presentation" data-motion-key={entry.key}>{gapLabel(entry)}</p>
    {:else if entry.kind === "more"}
      <div class="more-line" role="presentation" data-motion-key={entry.key}>
        <button type="button" class="more" onclick={() => more(entry)}>{moreLabel(entry)}</button>
      </div>
    {:else}
      {@const row = entry.row}
      <TaskRowView
        {row}
        {today}
        {sheet}
        active={active === row.id}
        marked={marked.has(row.id)}
        pending={model.writes.pending(row.id)}
        area={crossArea && row.area ? names.area(row.area) : null}
        under={entry.section === "today" ? today : dayOf(entry.section)}
        armed={hovered === row.id || active === row.id || menuFor === row.id}
        bind:menuOpen={() => menuFor === row.id, (open) => (menuFor = open ? row.id : null)}
        entries={entriesFor(row)}
        onpick={(id) => pick(row, id)}
        onopen={() => onopen(row.id)}
        ontoggle={() => model.toggle(row)}
        onarm={() => (hovered = row.id)}
        onpress={(event) => press(row, event)}
      />
      {#if picking === row.id}<div class="picker-anchor">
          <DatePicker
            due={row.due_date}
            time={row.due_time}
            {today}
            label={m.task_due_schedule()}
            bind:open={
              () => picking === row.id,
              (open) => {
                if (!open) picking = null;
              }
            }
            onselect={(date, time) => {
              picking = null;
              model.schedule(row, date, time);
            }}
          >
            {#snippet trigger({ props })}<button
                {...props}
                type="button"
                class="picker-trigger"
                tabindex="-1"
                aria-label={m.task_due_schedule()}
              ></button>{/snippet}
          </DatePicker>
        </div>{/if}
    {/if}
  {/each}
  {#if virtual.active}<div
      aria-hidden="true"
      style:block-size={`${virtual.window.after}px`}
    ></div>{/if}
  {#if model.view.more}<p class="paging" role="status">
      {model.view.loading ? m.tasks_loading_more() : ""}
    </p>{/if}
</div>

<style>
  .task-list {
    flex: 1;
    min-block-size: 0;
    overflow-y: auto;
    padding: 0 8px 12px;
    outline: none;
    overscroll-behavior: contain;
    contain: content;
  }

  .heading {
    display: flex;
    align-items: center;
    gap: 6px;
    box-sizing: border-box;
    block-size: 32px;
    padding: 12px 10px 4px;
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 550;
  }

  .heading h3 {
    margin: 0;
    overflow: hidden;
    font: inherit;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .count {
    color: var(--color-faint);
    font-weight: 450;
    font-variant-numeric: tabular-nums;
  }

  .fold {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-inline-start: -4px;
    padding: 2px 4px;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: default;
  }

  .fold:hover {
    background: var(--color-fill-hover);
  }

  .more {
    block-size: 24px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .fold:focus-visible,
  .more:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .gap {
    box-sizing: border-box;
    block-size: 28px;
    margin: 0;
    padding: 6px 10px 0 38px;
    color: var(--color-faint);
    font-size: var(--text-label);
  }

  .more-line {
    box-sizing: border-box;
    block-size: 32px;
    padding: 4px 0 0 30px;
  }

  .more:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .picker-anchor {
    position: relative;
    block-size: 0;
  }

  .picker-trigger {
    position: absolute;
    inset-block-start: -8px;
    inset-inline-end: 12px;
    inline-size: 1px;
    block-size: 1px;
    padding: 0;
    border: 0;
    opacity: 0;
  }

  .paging {
    block-size: 24px;
    margin: 0;
    color: var(--color-faint);
    font-size: var(--text-label);
    text-align: center;
  }
</style>
