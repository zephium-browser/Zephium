<script lang="ts">
  import Chip from "$shared/ui/Chip";
  import Field from "$shared/ui/Field";
  import SegmentedControl from "$shared/ui/SegmentedControl";
  import type { TriggerV1 } from "$shared/ipc/bindings";
  import { watchable } from "$domain/automations";
  import * as m from "$shared/i18n/messages";
  import { weekday } from "../lib/words";

  type Repeat = "daily" | "weekdays" | "days" | "page";

  let {
    trigger,
    onchange,
  }: {
    trigger: TriggerV1;
    onchange: (trigger: TriggerV1) => void;
  } = $props();

  const WORKDAYS = [1, 2, 3, 4, 5];
  const pad = (n: number) => String(n).padStart(2, "0");

  // The last time and page chosen, kept while the person tries the other kind.
  // svelte-ignore state_referenced_locally
  let time = $state(
    trigger.kind === "schedule" ? `${pad(trigger.hour)}:${pad(trigger.minute)}` : "09:00",
  );
  // svelte-ignore state_referenced_locally
  let page = $state(trigger.kind === "page_change" ? trigger.url : "");
  // svelte-ignore state_referenced_locally
  let days = $state<number[]>(
    trigger.kind === "schedule" && trigger.weekdays.length ? [...trigger.weekdays] : [1],
  );

  const repeat = $derived<Repeat>(
    trigger.kind === "page_change"
      ? "page"
      : trigger.kind !== "schedule" || !trigger.weekdays.length
        ? "daily"
        : trigger.weekdays.length === 5 && WORKDAYS.every((d) => trigger.weekdays.includes(d))
          ? "weekdays"
          : "days",
  );
  const pageError = $derived(
    repeat === "page" && page.trim() && !watchable(page) ? m.automation_page_invalid() : undefined,
  );

  function schedule(weekdays: number[]): TriggerV1 {
    const [hour, minute] = time.split(":").map(Number);
    return {
      kind: "schedule",
      hour: Number.isInteger(hour) ? hour! : 9,
      minute: Number.isInteger(minute) ? minute! : 0,
      weekdays,
    };
  }

  function choose(next: string) {
    if (next === "page") {
      onchange({
        kind: "page_change",
        url: watchable(page) ?? page.trim(),
        selector: null,
        threshold: 0,
      });
      return;
    }
    onchange(schedule(next === "weekdays" ? WORKDAYS : next === "days" ? days : []));
  }

  function toggle(day: number) {
    const next = days.includes(day) ? days.filter((one) => one !== day) : [...days, day];
    if (!next.length) return;
    days = next.sort((a, b) => a - b);
    onchange(schedule(days));
  }

  function setTime(value: string) {
    time = value;
    if (!/^\d{2}:\d{2}$/u.test(value) || trigger.kind !== "schedule") return;
    onchange(schedule(trigger.weekdays));
  }

  function setPage(value: string) {
    page = value;
    onchange({
      kind: "page_change",
      url: watchable(value) ?? value.trim(),
      selector: null,
      threshold: 0,
    });
  }
</script>

<div class="when">
  <SegmentedControl
    label={m.automation_repeat()}
    size="compact"
    value={repeat}
    options={[
      { value: "daily", label: m.automation_repeat_daily() },
      { value: "weekdays", label: m.automation_repeat_weekdays() },
      { value: "days", label: m.automation_repeat_days() },
      { value: "page", label: m.automation_repeat_page() },
    ]}
    onchange={choose}
  />
  {#if repeat === "page"}
    <Field
      label={m.automation_page()}
      labelHidden
      type="url"
      inputmode="url"
      spellcheck="false"
      autocomplete="off"
      placeholder="https://"
      maxlength={2048}
      value={page}
      error={pageError}
      oninput={(event) => setPage(event.currentTarget.value)}
    />
  {:else}
    <div class="line">
      {#if repeat === "days"}
        <div class="days" role="group" aria-label={m.automation_repeat_days()}>
          {#each [1, 2, 3, 4, 5, 6, 7] as day (day)}<Chip
              size="compact"
              label={weekday(day, "short")}
              selected={days.includes(day)}
              onclick={() => toggle(day)}
            />{/each}
        </div>
      {/if}
      <div class="time">
        <Field
          label={m.automation_time()}
          labelHidden
          type="time"
          value={time}
          oninput={(event) => setTime(event.currentTarget.value)}
        />
      </div>
    </div>
  {/if}
</div>

<style>
  .when {
    display: grid;
    gap: 10px;
    justify-items: start;
  }

  .when > :global(.ui-field) {
    inline-size: 100%;
  }

  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
  }

  .days {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .time {
    inline-size: 120px;
  }
</style>
