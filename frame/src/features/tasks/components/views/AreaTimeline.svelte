<script lang="ts">
  import { SvelteMap } from "svelte/reactivity";
  import { progress } from "$domain/tasks";
  import type { ProjectSummary_Serialize as ProjectSummary } from "$shared/ipc/bindings";
  import SegmentedControl from "$shared/ui/SegmentedControl";
  import * as m from "$shared/i18n/messages";
  import type { TasksModel } from "../../lib/model.svelte";
  import {
    addDays,
    daysBetween,
    monthLabel,
    monthOf,
    shiftMonth,
    shortDay,
  } from "../../lib/calendar";
  import { DAY_WORDS, refusalText } from "../../lib/labels";

  let { model, today }: { model: TasksModel; today: string } = $props();

  type Zoom = "weeks" | "months" | "quarters";
  const SCALE: Record<Zoom, number> = { weeks: 28, months: 7, quarters: 2.4 };
  const DEBOUNCE_MS = 400;
  let zoom = $state<Zoom>("months");
  let scale = $derived(SCALE[zoom]);
  let selected = $state<string | null>(null);
  /** Dates shown while a move waits to be written and answered. */
  const drafts = new SvelteMap<string, { start: string; target: string }>();
  const failures = new SvelteMap<string, string>();
  const timers: Record<string, ReturnType<typeof setTimeout>> = {};

  let area = $derived(model.area);
  let projects = $derived(area ? model.projects.inArea(area) : []);
  const datesOf = (one: ProjectSummary) => {
    const draft = drafts.get(one.project.id);
    if (draft) return draft;
    const { start, target } = one.project;
    if (start && target) return { start, target };
    if (target) return { start: target, target };
    if (start) return { start, target: start };
    return null;
  };
  let dated = $derived(projects.filter((one) => datesOf(one) !== null));
  let undated = $derived(projects.filter((one) => datesOf(one) === null));

  let origin = $derived.by(() => {
    const starts = dated.map((one) => datesOf(one)!.start);
    const first = [addDays(today, -14), ...starts].sort()[0]!;
    const month = monthOf(first);
    return `${month.year}-${String(month.month + 1).padStart(2, "0")}-01`;
  });
  let end = $derived(
    [addDays(today, 120), ...dated.map((one) => addDays(datesOf(one)!.target, 30))].sort().at(-1)!,
  );
  let span = $derived(Math.max(1, daysBetween(origin, end) ?? 1));
  let months = $derived.by(() => {
    const list: { label: string; at: number }[] = [];
    let { year, month } = monthOf(origin);
    for (let guard = 0; guard < 60; guard++) {
      const day = `${year}-${String(month + 1).padStart(2, "0")}-01`;
      const at = daysBetween(origin, day) ?? 0;
      if (at > span) break;
      list.push({ label: monthLabel(year, month), at });
      ({ year, month } = shiftMonth(year, month, 1));
    }
    return list;
  });
  const x = (day: string) => (daysBetween(origin, day) ?? 0) * scale;

  function move(one: ProjectSummary, startBy: number, targetBy: number) {
    const dates = datesOf(one);
    if (!dates) return;
    let start = addDays(dates.start, startBy);
    const target = addDays(dates.target, targetBy);
    if (start > target) start = target;
    drafts.set(one.project.id, { start, target });
    failures.delete(one.project.id);
    clearTimeout(timers[one.project.id]);
    timers[one.project.id] = setTimeout(() => void commit(one), DEBOUNCE_MS);
  }

  async function commit(one: ProjectSummary) {
    const draft = drafts.get(one.project.id);
    if (!draft) return;
    delete timers[one.project.id];
    const outcome = await model.updateProject(one.project, [
      { field: "dates", start: draft.start, target: draft.target },
    ]);
    if (drafts.get(one.project.id) !== draft) return;
    drafts.delete(one.project.id);
    if (outcome.kind === "refused")
      failures.set(
        one.project.id,
        `${m.tasks_timeline_failed({ title: one.project.title })}: ${refusalText(outcome.error)}`,
      );
  }

  $effect(() => () => {
    for (const timer of Object.values(timers)) clearTimeout(timer);
  });

  // A press on a bar carries it; on either end, only that end.
  let carrying: {
    one: ProjectSummary;
    part: "both" | "start" | "target";
    from: number;
    moved: number;
  } | null = null;
  function press(event: PointerEvent, one: ProjectSummary) {
    if (event.button !== 0) return;
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const offset = event.clientX - box.left;
    const part = offset < 8 ? "start" : box.right - event.clientX < 8 ? "target" : "both";
    carrying = { one, part, from: event.clientX, moved: 0 };
    selected = one.project.id;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  }
  function drag(event: PointerEvent) {
    if (!carrying) return;
    const days = Math.round((event.clientX - carrying.from) / scale);
    const step = days - carrying.moved;
    if (!step) return;
    carrying.moved = days;
    const { one, part } = carrying;
    move(one, part === "target" ? 0 : step, part === "start" ? 0 : step);
  }
  function release() {
    carrying = null;
  }

  function keydown(event: KeyboardEvent) {
    const ids = dated.map((one) => one.project.id);
    const at = selected ? ids.indexOf(selected) : -1;
    const key = event.key;
    if (key === "j" || key === "ArrowDown" || key === "k" || key === "ArrowUp") {
      event.preventDefault();
      const next = at + (key === "j" || key === "ArrowDown" ? 1 : -1);
      selected = ids[Math.max(0, Math.min(ids.length - 1, next < 0 && at < 0 ? 0 : next))] ?? null;
      return;
    }
    const one = dated.find((entry) => entry.project.id === selected);
    if (!one) return;
    if (key === "Enter") {
      event.preventDefault();
      model.go({ kind: "project", project: one.project.id });
      return;
    }
    if (key !== "ArrowLeft" && key !== "ArrowRight") return;
    event.preventDefault();
    const days = (key === "ArrowRight" ? 1 : -1) * (event.shiftKey ? 7 : 1);
    if (event.altKey) move(one, 0, days);
    else move(one, days, days);
  }
</script>

<div class="timeline">
  <header class="head">
    <h2>{model.names.area(area ?? "") ?? ""}</h2>
    <SegmentedControl
      label={m.tasks_timeline_zoom()}
      value={zoom}
      options={[
        { value: "weeks", label: m.tasks_zoom_weeks() },
        { value: "months", label: m.tasks_zoom_months() },
        { value: "quarters", label: m.tasks_zoom_quarters() },
      ]}
      onchange={(value) => (zoom = value as Zoom)}
    />
  </header>
  <p class="help">{m.tasks_timeline_help()}</p>
  {#if !projects.length}<p class="empty">{m.tasks_timeline_empty()}</p>{:else}
    <div
      class="canvas"
      role="listbox"
      tabindex="0"
      aria-label={m.tasks_view_timeline()}
      aria-activedescendant={selected ? `timeline-${selected}` : undefined}
      data-tool-focus
      onkeydown={keydown}
    >
      <div class="track" style:inline-size={`${span * scale}px`}>
        <div class="months" aria-hidden="true">
          {#each months as month (month.at)}<span style:inset-inline-start={`${month.at * scale}px`}
              >{month.label}</span
            >{/each}
        </div>
        <div class="today" aria-hidden="true" style:inset-inline-start={`${x(today)}px`}></div>
        {#each dated as one (one.project.id)}
          {@const dates = datesOf(one)!}
          <div class="lane">
            <div
              id={`timeline-${one.project.id}`}
              class="bar"
              role="option"
              tabindex="-1"
              aria-selected={selected === one.project.id}
              aria-label={m.tasks_timeline_bar({
                title: one.project.title,
                start: shortDay(dates.start, today, DAY_WORDS),
                target: shortDay(dates.target, today, DAY_WORDS),
              })}
              data-pending={drafts.has(one.project.id) ||
                model.writes.pending(one.project.id) ||
                undefined}
              data-selected={selected === one.project.id || undefined}
              style:inset-inline-start={`${x(dates.start)}px`}
              style:inline-size={`${Math.max(scale, ((daysBetween(dates.start, dates.target) ?? 0) + 1) * scale)}px`}
              style:--progress={`${Math.round(progress(one) * 100)}%`}
              onpointerdown={(event) => press(event, one)}
              onpointermove={drag}
              onpointerup={release}
              onpointercancel={release}
              ondblclick={() => model.go({ kind: "project", project: one.project.id })}
            >
              <span class="bar-title">{one.project.title}</span>
            </div>
            {#if failures.get(one.project.id)}<p class="failure" role="alert">
                {failures.get(one.project.id)}
              </p>{/if}
          </div>
        {/each}
      </div>
    </div>
    {#if undated.length}<section class="undated" aria-label={m.tasks_timeline_no_dates()}>
        <h3>{m.tasks_timeline_no_dates()}</h3>
        {#each undated as one (one.project.id)}<button
            type="button"
            class="undated-item"
            aria-label={m.tasks_timeline_undated({ title: one.project.title })}
            onclick={() => model.go({ kind: "project", project: one.project.id })}
            >{one.project.title}</button
          >{/each}
      </section>{/if}
  {/if}
</div>

<style>
  .timeline {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-block-size: 0;
    padding: 0 16px 12px;
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 6px 0;
  }

  h2 {
    margin: 0;
    font-size: 24px;
    font-weight: 650;
    letter-spacing: -0.02em;
  }

  .help,
  .empty {
    margin: 0 0 10px;
    color: var(--color-faint);
    font-size: var(--text-label);
  }

  .canvas {
    flex: 1;
    min-block-size: 0;
    overflow: auto;
    border-radius: var(--radius-card);
    background: var(--color-fill);
    outline: none;
    overscroll-behavior: contain;
  }

  .canvas:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .track {
    position: relative;
    min-block-size: 100%;
    padding-block: 32px 12px;
  }

  .months {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  .months span {
    position: absolute;
    inset-block: 0;
    padding: 8px 8px 0;
    border-inline-start: 1px solid var(--color-border);
    color: var(--color-muted);
    font-size: var(--text-caption);
    white-space: nowrap;
  }

  .today {
    position: absolute;
    inset-block: 0;
    inline-size: 1.5px;
    background: var(--color-accent);
    pointer-events: none;
  }

  .lane {
    position: relative;
    block-size: 36px;
  }

  .bar {
    position: absolute;
    inset-block-start: 4px;
    display: flex;
    align-items: center;
    box-sizing: border-box;
    block-size: 28px;
    padding: 0 10px;
    overflow: hidden;
    border-radius: var(--radius-control);
    background: linear-gradient(
      to right,
      var(--color-lit-soft) var(--progress),
      var(--color-card) var(--progress)
    );
    box-shadow: var(--shadow-card);
    color: var(--color-text);
    font-size: var(--text-label);
    cursor: grab;
    touch-action: none;
    user-select: none;
  }

  .bar[data-selected] {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .bar[data-pending] {
    opacity: 0.6;
  }

  .bar-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .failure {
    position: absolute;
    inset-block-start: 30px;
    margin: 0;
    color: var(--color-danger);
    font-size: var(--text-caption);
  }

  .undated {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding-block-start: 10px;
  }

  h3 {
    margin: 0 6px 0 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 550;
  }

  .undated-item {
    block-size: 26px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .undated-item:hover {
    background: var(--color-fill-hover);
  }

  .undated-item:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 1px;
  }
</style>
