<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { preferences } from "$domain/preferences";
  import { tabs } from "$domain/tabs";
  import { TaskViewSession } from "$domain/tasks";
  import * as tools from "$session/tools.svelte";
  import Button from "$shared/ui/Button";
  import * as m from "$shared/i18n/messages";
  import { WORDMARK } from "$shared/lib/wordmark";
  import { PICTURE, placeSky, releaseSky, scene as skyScene, seen, SkyPrint } from "$shared/sky";
  import type { Scene } from "$shared/sky";
  import { clockFace, clockFormat, observeClock } from "../lib/clock";
  import { readSystemClock, systemHour24 } from "../lib/system-clock.svelte";

  let {
    width,
    height,
    notch,
    incognito = false,
  }: {
    width: number;
    height: number;
    /** The field's notch, which the name and the time stand clear of. */
    notch: { height: number };
    incognito?: boolean;
  } = $props();

  const scene = $derived(skyScene());
  // The clouds thin into the desk before its foot, where the island stands.
  const horizon = $derived(Math.round(height * 0.84));
  const sky = $derived(placeSky(width, horizon));
  let shown = $state<Scene | null>(null);
  $effect.pre(() => {
    if (shown === null && seen(scene)) shown = scene;
  });
  // The desk keeps nothing of the sky once work stands on it.
  onDestroy(releaseSky);

  // As the new tab has it: the name, the sky's one large figure, centred over the time and
  // the date, the group standing a little above the middle of the sky.
  const WHEN = { gap: 16, height: 20 };
  const showClock = $derived(preferences.value("ui.newtab-clock") !== "false");
  const showMark = $derived(preferences.value("ui.newtab-wordmark") !== "false");
  const mark = $derived.by(() => {
    const w = Math.round(Math.min(480, Math.max(260, width * 0.36)));
    const h = showMark ? Math.ceil((w * WORDMARK.height) / WORDMARK.width) : 0;
    const group = h + (showClock ? (showMark ? WHEN.gap : 0) + WHEN.height : 0);
    const centre = notch.height + (height * 0.6 - notch.height) * 0.74;
    const y = Math.max(notch.height + 72, Math.round(centre - group / 2));
    return { x: Math.round((width - w) / 2), y, w, h };
  });
  const when = $derived(mark.y + mark.h + (showMark ? WHEN.gap : 0));
  // The sky is held quieter behind the name and the time, so they read on cloud as on open sky.
  const quiet = $derived.by(() => {
    const top = mark.y;
    const bottom = showClock ? when + WHEN.height : top + mark.h;
    if (bottom <= top) return null;
    const ry = (bottom - top) * 1.4 + 24;
    return { x: width / 2, y: (top + bottom) / 2, rx: Math.max(mark.w, 320) * 0.85, ry };
  });
  const letters = $derived(
    `scale(${mark.w / WORDMARK.width}) translate(${-WORDMARK.x} ${-WORDMARK.y}) ` +
      `scale(${WORDMARK.scaleX} ${WORDMARK.scaleY})`,
  );

  const clockSetting = $derived(clockFormat(preferences.value("ui.newtab-clock-format")));
  let now = $state(new Date());
  const face = $derived(clockFace(now, clockSetting, undefined, systemHour24()));
  $effect(() => observeClock(showClock, (value) => (now = value)));
  $effect(() => {
    if (showClock && clockSetting === "system") void readSystemClock();
  });
  const date = $derived(
    new Intl.DateTimeFormat(undefined, { weekday: "long", month: "long", day: "numeric" }).format(
      now,
    ),
  );

  // Today's open tasks, read while the desk is empty and let go with it.
  const profile = $derived(tabs.profile()?.id ?? null);
  const showTasks = $derived(
    !incognito && preferences.enabled("tasks") && preferences.value("ui.newtab-tasks") !== "false",
  );
  let today = $state.raw<TaskViewSession | null>(null);
  $effect(() => {
    const owner = profile;
    if (!owner || !showTasks) {
      today = null;
      return;
    }
    return untrack(() => {
      const session = new TaskViewSession(owner, { view: "today" });
      today = session;
      void session.start();
      return () => session.dispose();
    });
  });
  const SHOWN = 3;
  const open = $derived(
    (today?.rows ?? []).filter((row) => row.status !== "done" && row.status !== "cancelled"),
  );
  const named = $derived(open.slice(0, SHOWN));
  const more = $derived(open.length - named.length);
</script>

<!-- A new desk is the new tab: the sky, the name, the time and what today holds. It recedes
     into the desk the moment work stands on it. -->
<div class="rest" data-sky={scene} data-ready={shown === scene || undefined}>
  <div class="sky" aria-hidden="true">
    {#if width > 0 && height > 0}<SkyPrint
        {scene}
        {width}
        {height}
        {sky}
        {horizon}
        {quiet}
        pictureHorizon={PICTURE.horizon}
        onready={(printed) => (shown = printed)}
      />{/if}
  </div>
  {#if showMark && mark.h > 0}<svg
      class="mark"
      role="img"
      aria-label="Zephium"
      width={mark.w}
      height={mark.h}
      style:inset-inline-start={`${mark.x}px`}
      style:inset-block-start={`${mark.y}px`}
    >
      <path d={WORDMARK.d} transform={letters} />
    </svg>{/if}
  <div class="day" style:inset-block-start={`${showClock ? when : mark.y + mark.h + WHEN.gap}px`}>
    {#if showClock}<p class="when">
        <time class="time" datetime={now.toISOString()}
          >{#if face.period !== null && face.periodLeading}<span class="period"
              >{`${face.period} `}</span
            >{/if}{face.time}{#if face.period !== null && !face.periodLeading}<span class="period"
              >{` ${face.period}`}</span
            >{/if}</time
        ><span class="date">{date}</span>
      </p>{/if}
    {#if named.length}<p class="tasks" aria-label={m.desk_rest_tasks()}>
        <span class="lead">{m.desk_rest_today()}</span>
        {#each named as task (task.id)}<Button
            size="compact"
            variant="link"
            onclick={(event) => tools.open("tasks", { opener: event.currentTarget })}
            ><span class="task">{task.title}</span></Button
          >{/each}
        {#if more > 0}<Button
            size="compact"
            variant="link"
            onclick={(event) => tools.open("tasks", { opener: event.currentTarget })}
            >{m.desk_rest_more({ count: more })}</Button
          >{/if}
      </p>{/if}
  </div>
</div>

<style>
  .rest {
    --sky-ink: var(--sky-day-ink);
    --sky-name: var(--sky-day-name);
    --sky-type-edge: var(--sky-day-type-edge);
    --sky-type-halo: var(--sky-day-type-halo);

    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  .rest[data-sky="night"] {
    --sky-ink: var(--sky-night-ink);
    --sky-name: var(--sky-night-name);
    --sky-type-edge: var(--sky-night-type-edge);
    --sky-type-halo: var(--sky-night-type-halo);
  }

  .sky {
    position: absolute;
    inset: 0;
    overflow: hidden;
    opacity: 0;
    transition: opacity var(--motion-slow) var(--ease-out);
  }

  .rest[data-ready] .sky {
    opacity: 1;
  }

  .mark {
    position: absolute;
    overflow: visible;
    fill: var(--sky-name);
    animation: rest-in var(--motion-slow) var(--ease-out) backwards;
  }

  .day {
    position: absolute;
    inset-inline: 0;
    display: grid;
    justify-items: center;
    gap: 10px;
    padding-inline: 24px;
    color: var(--sky-ink);
    text-shadow:
      0 0 1px var(--sky-type-edge),
      0 1px 5px var(--sky-type-edge),
      0 1px 18px var(--sky-type-halo);
    animation: rest-in var(--motion-slow) var(--ease-out) backwards;
  }

  .when {
    display: flex;
    align-items: baseline;
    justify-content: center;
    gap: 8px;
    margin: 0;
    font-size: 16px;
    line-height: 20px;
  }

  .time {
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.01em;
  }

  .period {
    font-size: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.08em;
    opacity: 0.86;
  }

  .date {
    font-weight: 400;
    opacity: 0.86;
  }

  .date::before {
    content: "";
    display: inline-block;
    inline-size: 3px;
    block-size: 3px;
    margin-inline-end: 8px;
    border-radius: var(--radius-capsule);
    background: currentcolor;
    vertical-align: middle;
    opacity: 0.6;
  }

  .tasks {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    align-items: baseline;
    gap: 2px 12px;
    max-inline-size: 560px;
    margin: 0;
    font-size: var(--text-label);
    line-height: 18px;
    opacity: 0.86;
    pointer-events: auto;
  }

  .lead {
    opacity: 0.8;
  }

  .task {
    display: inline-block;
    max-inline-size: 200px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    vertical-align: bottom;
  }

  @keyframes rest-in {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
  }

  @keyframes rest-fade {
    from {
      opacity: 0;
    }
  }

  :global(:root[data-reduce-motion="true"]) :is(.day, .mark) {
    animation-name: rest-fade;
  }

  @media (prefers-reduced-motion: reduce) {
    :is(.day, .mark) {
      animation-name: rest-fade;
    }
  }

  @media (forced-colors: active) {
    .sky {
      display: none;
    }

    .mark {
      fill: CanvasText;
    }

    .day {
      color: CanvasText;
      text-shadow: none;
    }
  }
</style>
