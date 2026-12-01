<script lang="ts">
  import { Search01Icon } from "@hugeicons/core-free-icons";
  import { tick, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type { HomeModel } from "$domain/home";
  import type { DeskTask } from "$domain/desk-tasks";
  import { preferences } from "$domain/preferences";
  import { currentPeriod, focus, localDay, reportCall } from "$domain/time";
  import { commands, type WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import { isComposing } from "$shared/lib/keyboard";
  import { WORDMARK } from "$shared/lib/wordmark";
  import Icon from "$shared/ui/Icon";
  import TaskState from "$shared/ui/TaskState";
  import { dayKey, focusSpan } from "../lib/clock";
  import {
    gridDestination,
    looseSearches,
    searchTime,
    todaySections,
    todayTasks,
    type TodaySearch,
  } from "../lib/today";
  import TaskCard from "./TaskCard.svelte";

  let {
    rows,
    home = null,
    snapshot = null,
    now,
    profile,
    top,
    onfield,
    onopen,
    onsearch,
    onputaway,
    onanswer,
    unanswered,
  }: {
    rows: readonly DeskTask[];
    home?: HomeModel | null;
    snapshot?: WorkEnvironmentSnapshot | null;
    now: Date;
    profile: string | null;
    top: number;
    onfield: () => void;
    onopen: (area: string, rect: DOMRect) => void;
    onsearch: (search: TodaySearch) => void;
    onputaway: () => void;
    onanswer: (task: DeskTask, option: string | null) => void;
    unanswered: (task: DeskTask) => boolean;
  } = $props();

  const NAME = 248;
  const letters =
    `scale(${NAME / WORDMARK.width}) translate(${-WORDMARK.x} ${-WORDMARK.y}) ` +
    `scale(${WORDMARK.scaleX} ${WORDMARK.scaleY})`;
  const full = new SvelteSet<string>();
  const sections = $derived(todayTasks(rows, now));
  const searches = $derived(home ? looseSearches(home, snapshot) : []);
  const empty = $derived(
    !searches.length && Object.values(sections).every((tasks) => !tasks.length),
  );
  const day = $derived(localDay(now));
  const formatDate = $derived(
    new Intl.DateTimeFormat(undefined, {
      weekday: "long",
      day: "numeric",
      month: "long",
    }).format(now),
  );
  let seconds = $state<{ browse: number; focused: number } | null>(null);

  $effect(() => {
    const owner = profile;
    const today = day;
    const period = currentPeriod(
      "day",
      untrack(() => now),
    );
    if (!owner || empty || !preferences.enabled("time")) {
      seconds = null;
      return;
    }
    let live = true;
    const browse = commands.timeCall(owner, reportCall(period));
    const focused = commands.timeCall(owner, { kind: "focus_days", from_day: today, days: 1 });
    void Promise.allSettled([browse, focused]).then(([web, sessions]) => {
      if (!live) return;
      seconds = {
        browse:
          web.status === "fulfilled" && web.value.kind === "report"
            ? web.value.buckets.reduce((total, bucket) => total + bucket.browse, 0)
            : 0,
        focused:
          sessions.status === "fulfilled" && sessions.value.kind === "focus_days"
            ? (sessions.value.days[0]?.seconds ?? 0)
            : 0,
      };
    });
    return () => {
      live = false;
      seconds = null;
    };
  });

  const focused = $derived.by(() => {
    const session = focus.session();
    return (seconds?.focused ?? 0) + (session ? focus.focusedSeconds(session, now.getTime()) : 0);
  });

  function keydown(event: KeyboardEvent) {
    if (
      event.defaultPrevented ||
      isComposing(event) ||
      event.shiftKey ||
      event.altKey ||
      event.metaKey ||
      event.ctrlKey ||
      !event.key.startsWith("Arrow")
    )
      return;
    if (!(event.target instanceof HTMLElement) || !event.target.matches("[data-today-stop]"))
      return;
    const stops = [
      ...(event.currentTarget as HTMLElement).querySelectorAll<HTMLElement>("[data-today-stop]"),
    ];
    const index = stops.indexOf(event.target);
    const to = gridDestination(
      stops.map((stop) => (stop.closest("article") ?? stop).getBoundingClientRect()),
      index,
      event.key,
    );
    if (to === null) return;
    event.preventDefault();
    if (to >= 0) stops[to]?.focus();
    else if (event.key === "ArrowUp") onfield();
  }
</script>

{#if empty}
  <div class="wordmark">
    <svg
      role="img"
      aria-label="Zephium"
      width={NAME}
      height={(NAME * WORDMARK.height) / WORDMARK.width}
    >
      <path d={WORDMARK.d} transform={letters} />
    </svg>
  </div>
{:else}
  <section
    class="today-scroll"
    aria-label={m.desk_today()}
    style:--today-top={`${top + 24}px`}
    data-today-overview
    tabindex="-1"
  >
    <div class="overview" role="presentation" onkeydown={keydown}>
      <header class="date">
        <time datetime={dayKey(now)}>{formatDate}</time>
        {#if seconds && (seconds.browse > 0 || focused > 0)}
          <span
            >{m.desk_time_line({
              web: focusSpan(seconds.browse / 60),
              focus: focusSpan(focused / 60),
            })}</span
          >
        {/if}
      </header>
      {#each todaySections as section (section.id)}
        {@const tasks = sections[section.id]}
        {#if tasks.length}
          <section class="task-section" aria-label={section.label()}>
            <header>
              <TaskState state={section.glyph} size={12} />
              <h2>{section.label()}</h2>
              <span class="count">{tasks.length}</span>
              {#if section.id === "done"}
                <button class="quiet end" type="button" onclick={onputaway}
                  >{m.desk_put_away_done()}</button
                >
              {/if}
            </header>
            <div class="cards">
              {#each full.has(section.id) ? tasks : tasks.slice(0, 8) as task (task.area)}
                <TaskCard {task} {now} {onopen} {onanswer} pending={!unanswered(task)} />
              {/each}
            </div>
            {#if tasks.length > 8 && !full.has(section.id)}
              <button
                class="quiet more"
                type="button"
                onclick={(event) => {
                  const sectionElement = event.currentTarget.closest("section");
                  full.add(section.id);
                  void tick().then(() =>
                    sectionElement?.querySelectorAll<HTMLElement>("[data-today-stop]")[8]?.focus(),
                  );
                }}>{m.desk_show_all({ count: tasks.length })}</button
              >
            {/if}
          </section>
        {/if}
      {/each}
      {#if searches.length}
        <section class="task-section" aria-label={m.desk_searches()}>
          <header>
            <Icon icon={Search01Icon} size={12} />
            <h2>{m.desk_searches()}</h2>
            <span class="count">{searches.length}</span>
          </header>
          {#each searches as entry (entry.search.id)}
            {@const when = searchTime(entry, now)}
            <button
              class="search-row"
              type="button"
              data-today-stop
              onclick={() => onsearch(entry)}
            >
              <Icon icon={Search01Icon} size={14} />
              <span class="query">{entry.search.text}</span>
              {#if entry.search.pages.length}
                <span
                  >{entry.search.pages.length === 1
                    ? m.desk_pages_one()
                    : m.desk_pages({ count: entry.search.pages.length })}</span
                >
              {/if}
              {#if when}<span>{when}</span>{/if}
            </button>
          {/each}
        </section>
      {/if}
    </div>
  </section>
{/if}

<style>
  .wordmark {
    position: absolute;
    inset-block-start: 34%;
    inset-inline: 24px;
    display: grid;
    justify-items: center;
    fill: var(--color-text);
    opacity: 0.94;
  }

  .today-scroll {
    position: absolute;
    inset: var(--today-top) 0 72px;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding-inline: 32px;
    pointer-events: auto;
  }

  .overview {
    display: grid;
    gap: 16px;
    max-inline-size: 1040px;
    margin-inline: auto;
  }

  header {
    display: flex;
    align-items: center;
    gap: 8px;
    min-block-size: 28px;
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 600;
  }

  .date {
    justify-content: space-between;
    min-block-size: 24px;
  }

  .date > span,
  .count {
    color: var(--color-faint);
    font-weight: 400;
  }

  h2 {
    margin: 0;
    font: inherit;
  }

  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, var(--task-card-min)), 1fr));
    gap: 12px;
  }

  .quiet,
  .search-row {
    padding: 0 8px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .quiet {
    min-block-size: 24px;
    font-weight: 600;
  }

  .search-row {
    display: flex;
    align-items: center;
    gap: 8px;
    inline-size: 100%;
    block-size: 36px;
    text-align: start;
  }

  .quiet:hover,
  .search-row:hover {
    background: var(--row-hover);
  }

  .quiet:focus-visible,
  .search-row:focus-visible {
    outline: 2px solid var(--color-ring);
  }

  .end {
    margin-inline-start: auto;
  }

  .more {
    margin-block-start: 8px;
  }

  .query {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    color: var(--color-text);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @media (width < 720px) {
    .today-scroll {
      padding-inline: 16px;
    }
  }
</style>
