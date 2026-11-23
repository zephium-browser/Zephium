<script lang="ts">
  import { CheckListIcon, Clock01Icon, Shield01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { commands } from "$shared/ipc/bindings";
  import { events } from "$shared/ipc/native-events";
  import { preferences } from "$domain/preferences";
  import { taskCounts } from "$domain/resources";
  import { tabs } from "$domain/tabs";
  import { focus, localDay } from "$domain/time";
  import Icon from "$shared/ui/Icon";
  import { greetingFor } from "../lib/greeting";
  import { dayKey, focusSpan, untilNextMinute } from "../lib/clock";

  let {
    open,
    ontasks,
    ontime,
  }: {
    /** Nothing is on the desk: the day stands in the middle of it. Else it is one line at the foot. */
    open: boolean;
    ontasks?: () => void;
    ontime?: () => void;
  } = $props();

  let now = $state(new Date());
  $effect(() => {
    let timer: ReturnType<typeof setTimeout>;
    const tick = () => {
      now = new Date();
      timer = setTimeout(tick, untilNextMinute(Date.now()));
    };
    timer = setTimeout(tick, untilNextMinute(Date.now()));
    return () => clearTimeout(timer);
  });

  let profile = $derived(tabs.profile()?.id ?? null);
  let showTrackers = $derived(preferences.value("ui.newtab-trackers") !== "false");
  let showFocus = $derived(
    preferences.enabled("time") && preferences.value("ui.newtab-focus") !== "false",
  );
  let showDue = $derived(preferences.enabled("tasks"));
  let firstName = $derived((tabs.profile()?.name ?? "").trim().split(/\s+/u)[0] ?? "");
  let greeting = $derived.by(() => {
    const words = greetingFor(now);
    return preferences.value("ui.newtab-name") === "true" && firstName
      ? m.ntp_greeting_named({ greeting: words, name: firstName })
      : words;
  });
  let date = $derived(
    new Intl.DateTimeFormat(undefined, { weekday: "long", month: "long", day: "numeric" }).format(
      now,
    ),
  );
  const number = new Intl.NumberFormat();

  // Read when the desk opens and with the minute's redraw, so it keeps up
  // with browsing in other tabs without a timer of its own.
  let blocked = $state<number | null>(null);
  $effect(() => {
    const owner = profile;
    void now;
    if (!owner || !showTrackers) {
      blocked = null;
      return;
    }
    let live = true;
    void commands.blockerStats(owner).then(
      (result) => {
        if (live) blocked = result.status === "ok" ? result.data.today : null;
      },
      () => {},
    );
    return () => {
      live = false;
    };
  });

  // Focus finished earlier today; a running session adds to it live.
  let focusedBefore = $state(0);
  let running = $derived(focus.session());
  $effect(() => {
    const owner = profile;
    const day = localDay(now);
    void running?.rounds;
    if (!owner || !showFocus) {
      focusedBefore = 0;
      return;
    }
    let live = true;
    void commands.timeCall(owner, { kind: "focus_days", from_day: day, days: 1 }).then(
      (result) => {
        if (live && result.kind === "focus_days") focusedBefore = result.days[0]?.seconds ?? 0;
      },
      () => {},
    );
    return () => {
      live = false;
    };
  });
  let focusMinutes = $derived(
    (focusedBefore + (running === null ? 0 : focus.focusedSeconds(running, now.getTime()))) / 60,
  );

  // What is due today, overdue included: read once, then whenever a task changes.
  let due = $state({ today: 0, overdue: 0 });
  let today = $derived(dayKey(now));
  $effect(() => {
    const owner = profile;
    const day = today;
    if (!owner || !showDue) {
      due = { today: 0, overdue: 0 };
      return;
    }
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const read = () =>
      void taskCounts(owner, day).then(
        (counts) => {
          if (live && counts) due = { today: counts.today, overdue: counts.overdue };
        },
        () => {},
      );
    read();
    const listening = events.resourceChanged.listen(({ payload }) => {
      if (payload.profile !== owner || payload.kind !== "task") return;
      clearTimeout(timer);
      timer = setTimeout(read, 250);
    });
    return () => {
      live = false;
      clearTimeout(timer);
      void listening.then((stop) => stop());
    };
  });
</script>

{#snippet figures()}
  {#if showTrackers}
    <span class="figure">
      <Icon icon={Shield01Icon} size={14} /><span class="value">{number.format(blocked ?? 0)}</span
      ><span class="name">{m.ntp_trackers_blocked()}</span>
    </span>
  {/if}
  {#if showFocus}
    <button type="button" class="figure" onclick={ontime}>
      <Icon icon={Clock01Icon} size={14} /><span class="value">{focusSpan(focusMinutes)}</span><span
        class="name">{m.ntp_focused()}</span
      >
    </button>
  {/if}
  {#if showDue}
    <button type="button" class="figure" class:late={due.overdue > 0} onclick={ontasks}>
      <Icon icon={CheckListIcon} size={14} /><span class="value">{due.today}</span><span class="name"
        >{m.ntp_due_today()}</span
      >
    </button>
  {/if}
{/snippet}

{#if open}
  <div class="day">
    <p class="greeting">{greeting}</p>
    <p class="date">{date}</p>
    <div class="figures">{@render figures()}</div>
  </div>
{:else}
  <div class="line">{@render figures()}</div>
{/if}

<style>
  /* The day on an empty desk: said once, in the middle, then its figures. */
  .day {
    position: absolute;
    inset-inline: 24px;
    inset-block-start: 34%;
    display: grid;
    justify-items: center;
    gap: 6px;
    pointer-events: none;
    animation: day-in var(--motion-page) var(--ease-emphasized) 60ms backwards;
  }

  .greeting {
    margin: 0;
    color: var(--color-text);
    font-size: 30px;
    font-weight: 600;
    letter-spacing: -0.022em;
    line-height: 36px;
  }

  .date {
    margin: 0;
    color: var(--color-muted);
    font-size: 14px;
    line-height: 20px;
  }

  .figures {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 4px;
    margin-block-start: 22px;
    pointer-events: auto;
  }

  /* With work on the desk the day is one quiet line along its foot. */
  .line {
    position: absolute;
    z-index: 2;
    inset-block-end: 8px;
    inset-inline-start: 10px;
    display: flex;
    gap: 2px;
  }

  .figure {
    display: flex;
    align-items: center;
    gap: 6px;
    block-size: 30px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .line .figure {
    block-size: 26px;
    padding: 0 8px;
    color: var(--color-faint);
    font-size: var(--text-caption);
  }

  .figure :global(svg) {
    flex: none;
    color: var(--color-faint);
  }

  .value {
    color: var(--color-text);
    font-variant-numeric: tabular-nums;
    font-weight: 600;
  }

  .line .value {
    color: var(--color-label-secondary);
  }

  .late .value {
    color: var(--color-danger);
  }

  button.figure {
    cursor: default;
    outline: none;
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  button.figure:hover {
    background: color-mix(in srgb, var(--color-text) 7%, transparent);
  }

  button.figure:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  @keyframes day-in {
    from {
      opacity: 0;
      translate: 0 6px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .day {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .day {
    animation: none;
  }
</style>
