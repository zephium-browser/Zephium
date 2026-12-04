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
    field,
    notch,
    incognito = false,
  }: {
    width: number;
    height: number;
    /** The field's notch: its width, its height and the flare of its feet. */
    field: number;
    notch: { height: number; flare: number };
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

  const MARK = { height: 14, gap: 14, margin: 16 };
  const markWidth = Math.round((MARK.height * WORDMARK.width) / WORDMARK.height);
  const mark = $derived.by(() => {
    if (preferences.value("ui.newtab-wordmark") === "false") return null;
    const x = Math.round((width - field) / 2 - notch.flare - MARK.gap - markWidth);
    return x >= MARK.margin ? { x, y: Math.round((notch.height - MARK.height) / 2) } : null;
  });
  const letters =
    `scale(${markWidth / WORDMARK.width}) translate(${-WORDMARK.x} ${-WORDMARK.y}) ` +
    `scale(${WORDMARK.scaleX} ${WORDMARK.scaleY})`;

  const showClock = $derived(preferences.value("ui.newtab-clock") !== "false");
  const clockSetting = $derived(clockFormat(preferences.value("ui.newtab-clock-format")));
  let now = $state(new Date());
  const face = $derived(clockFace(now, clockSetting, undefined, systemHour24()));
  $effect(() => observeClock(showClock, (value) => (now = value)));
  $effect(() => {
    if (showClock && clockSetting === "system") void readSystemClock();
  });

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
  const size = $derived(width < 720 ? 40 : 52);
  const top = $derived(Math.max(notch.height + 64, Math.round(height * 0.36)));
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
        pictureHorizon={PICTURE.horizon}
        onready={(printed) => (shown = printed)}
      />{/if}
  </div>
  {#if mark}<svg
      class="mark"
      role="img"
      aria-label="Zephium"
      width={markWidth}
      height={MARK.height}
      style:inset-inline-start={`${mark.x}px`}
      style:inset-block-start={`${mark.y}px`}
    >
      <path d={WORDMARK.d} transform={letters} />
    </svg>{/if}
  <div class="day" style:inset-block-start={`${top}px`}>
    {#if showClock}<time class="time" datetime={now.toISOString()} style:font-size={`${size}px`}
        >{#if face.period !== null && face.periodLeading}<span class="period"
            >{`${face.period} `}</span
          >{/if}{face.time}{#if face.period !== null && !face.periodLeading}<span class="period"
            >{` ${face.period}`}</span
          >{/if}</time
      >{/if}
    {#if named.length}<p class="tasks" aria-label={m.desk_rest_tasks()}>
        <span class="lead">{m.desk_rest_today()}</span>
        {#each named as task (task.id)}<Button
            size="compact"
            variant="ghost"
            onclick={(event) => tools.open("tasks", { opener: event.currentTarget })}
            ><span class="task">{task.title}</span></Button
          >{/each}
        {#if more > 0}<Button
            size="compact"
            variant="ghost"
            onclick={(event) => tools.open("tasks", { opener: event.currentTarget })}
            >{m.desk_rest_more({ count: more })}</Button
          >{/if}
      </p>{/if}
  </div>
</div>

<style>
  .rest {
    position: absolute;
    inset: 0;
    pointer-events: none;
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
    fill: var(--color-muted);
  }

  .day {
    position: absolute;
    inset-inline: 0;
    display: grid;
    justify-items: center;
    gap: 10px;
    padding-inline: 24px;
    animation: rest-in var(--motion-slow) var(--ease-out) backwards;
  }

  .time {
    color: var(--color-text);
    font-weight: 500;
    line-height: 1.1;
    font-variant-numeric: tabular-nums;
    letter-spacing: -0.02em;
  }

  .period {
    font-size: 0.4em;
    font-weight: 600;
    letter-spacing: 0.06em;
    color: var(--color-muted);
  }

  .tasks {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    align-items: baseline;
    gap: 2px 4px;
    max-inline-size: 560px;
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 18px;
    pointer-events: auto;
  }

  .lead {
    margin-inline-end: 4px;
    color: var(--color-faint);
  }

  .task {
    display: block;
    max-inline-size: 200px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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

  :global(:root[data-reduce-motion="true"]) .day {
    animation-name: rest-fade;
  }

  @media (prefers-reduced-motion: reduce) {
    .day {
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
  }
</style>
