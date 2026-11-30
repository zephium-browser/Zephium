<script lang="ts">
  import Icon from "$shared/ui/Icon";
  import { ArrowLeft01Icon, ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { TasksModel } from "../../lib/model.svelte";
  import { addDays, dayName, dayNumber, fullDayName } from "../../lib/calendar";
  import { UPCOMING_DAYS } from "../../lib/place";

  let { model, today }: { model: TasksModel; today: string } = $props();
  const WEEKS = Math.ceil(UPCOMING_DAYS / 7);
  let week = $state(0);
  let chosen = $state<string | null>(null);

  let counts = $derived(
    new Map(
      model.view.sections.flatMap((section) =>
        typeof section.key === "object" && "day" in section.key && section.key.day
          ? [[section.key.day, section.total] as const]
          : [],
      ),
    ),
  );
  let days = $derived(
    Array.from({ length: 7 }, (_unused, index) => addDays(today, week * 7 + index)),
  );

  function choose(day: string) {
    chosen = day;
    model.jump = day;
  }

  function keydown(event: KeyboardEvent, index: number) {
    const step = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    event.preventDefault();
    event.stopPropagation();
    const next = index + step;
    if (next < 0 && week > 0) week -= 1;
    else if (next > 6 && week < WEEKS - 1) week += 1;
    const target = (next + 7) % 7;
    requestAnimationFrame(() =>
      (event.currentTarget instanceof HTMLElement
        ? event.currentTarget.parentElement?.children[target]
        : null
      )
        ?.querySelector<HTMLButtonElement>("button")
        ?.focus(),
    );
  }
</script>

<div class="strip" role="group" aria-label={m.tasks_week({ day: fullDayName(days[0]!) })}>
  <button
    type="button"
    class="step"
    aria-label={m.tasks_week_previous()}
    disabled={week === 0}
    onclick={() => (week -= 1)}><Icon icon={ArrowLeft01Icon} size={13} /></button
  >
  <ol class="days">
    {#each days as day, index (day)}<li
        onkeydown={(event) => keydown(event, index)}
        role="presentation"
      >
        <button
          type="button"
          class="day"
          data-today={day === today || undefined}
          aria-pressed={chosen === day}
          aria-label={m.tasks_week_day({ day: fullDayName(day), count: counts.get(day) ?? 0 })}
          aria-current={day === today ? "date" : undefined}
          tabindex={(chosen ?? days[0]) === day ? 0 : -1}
          onclick={() => choose(day)}
        >
          <span class="name">{dayName(day, "short")}</span>
          <span class="number">{dayNumber(day)}</span>
          <span class="dots" aria-hidden="true"
            >{#each Array.from({ length: Math.min(3, counts.get(day) ?? 0) }) as _dot, dot (dot)}<i
              ></i>{/each}</span
          >
        </button>
      </li>{/each}
  </ol>
  <button
    type="button"
    class="step"
    aria-label={m.tasks_week_next()}
    disabled={week >= WEEKS - 1}
    onclick={() => (week += 1)}><Icon icon={ArrowRight01Icon} size={13} /></button
  >
</div>

<style>
  .strip {
    display: flex;
    align-items: center;
    gap: 2px;
    margin: 8px -6px 2px;
  }

  .days {
    display: grid;
    flex: 1;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .day {
    display: grid;
    justify-items: center;
    gap: 1px;
    inline-size: 100%;
    padding: 4px 0 5px;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    cursor: default;
  }

  .day:hover {
    background: var(--color-fill-hover);
  }

  .day[aria-pressed="true"] {
    background: var(--color-fill);
  }

  .name {
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .number {
    display: grid;
    place-items: center;
    min-inline-size: 22px;
    block-size: 22px;
    padding-inline: 3px;
    border-radius: var(--radius-capsule);
    font-size: 14px;
    font-weight: 550;
    font-variant-numeric: tabular-nums;
  }

  /* Today stands on the accent, as a calendar marks it. */
  .day[data-today] .name {
    color: var(--color-accent);
  }

  .day[data-today] .number {
    background: var(--color-accent);
    color: var(--color-on-accent);
  }

  @media (forced-colors: active) {
    .day[data-today] .number {
      outline: 1px solid CanvasText;
    }
  }

  .dots {
    display: flex;
    gap: 2px;
    block-size: 4px;
  }

  .dots i {
    inline-size: 4px;
    block-size: 4px;
    border-radius: var(--radius-capsule);
    background: var(--color-faint);
  }

  .step {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 22px;
    block-size: 40px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-muted);
    cursor: default;
  }

  .step:disabled {
    opacity: 0.35;
  }

  .day:focus-visible,
  .step:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .step:hover:not(:disabled) {
    background: var(--color-fill-hover);
  }
</style>
