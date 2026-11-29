<script lang="ts">
  import type { DeskTask } from "$domain/desk-tasks";
  import { askText, taskDue, taskStateLabel } from "$session/desk-chrome";
  import { thumbSrc } from "$shared/canvas/frame-thumbs";
  import * as m from "$shared/i18n/messages";
  import AgentStack from "$shared/ui/AgentStack";
  import { Shimmer } from "$shared/ui/presence";
  import TaskState from "$shared/ui/TaskState";
  import { activityTime, taskPicture } from "../lib/today";
  import TaskAskActions from "./TaskAskActions.svelte";

  let {
    task,
    now,
    pending,
    onopen,
    onanswer,
  }: {
    task: DeskTask;
    now: Date;
    pending: boolean;
    onopen: (area: string, rect: DOMRect) => void;
    onanswer: (task: DeskTask, option: string | null) => void;
  } = $props();

  let card = $state<HTMLElement>();
  let picture = $state<HTMLElement>();
  let pictureWidth = $state(0);
  let failed = $state<string | null>(null);
  const stateLabel = $derived(taskStateLabel[task.state]());
  const due = $derived(taskDue(task.due, now));
  const at = $derived(activityTime(task.activity, now));
  const image = $derived(taskPicture(task.picture));
  const line = $derived(
    task.state === "needs_you"
      ? (askText(task.ask) ?? task.line)
      : task.state === "waiting" || task.state === "todo"
        ? task.finished
          ? task.line
          : null
        : task.line,
  );
  const open = () => {
    if (card) onopen(task.area, card.getBoundingClientRect());
  };

  $effect(() => {
    if (!picture || !image) return;
    const observer = new IntersectionObserver(([entry]) => {
      pictureWidth = entry?.isIntersecting ? entry.boundingClientRect.width : 0;
    });
    observer.observe(picture);
    return () => {
      observer.disconnect();
      pictureWidth = 0;
    };
  });
</script>

<article bind:this={card} class="card" data-state={task.state}>
  {#if image && failed !== image}
    <div class="picture" bind:this={picture}>
      {#if pictureWidth > 0}
        {#key image}<img
            src={thumbSrc(image, (2 * pictureWidth) / Math.min(2, window.devicePixelRatio || 1))}
            alt=""
            decoding="async"
            onerror={() => (failed = image)}
          />{/key}
      {/if}
    </div>
  {/if}
  <div class="body">
    <div class="meta">
      <TaskState state={task.state} size={12} />
      <span class="state">{stateLabel}</span>
      {#if at}<span class="time">{at}</span>{/if}
    </div>
    <button
      type="button"
      class="task-title"
      data-today-stop
      onclick={open}
      aria-label={`${task.title}, ${stateLabel}`}
    >
      {#if task.finished}<span class="unseen" aria-label={m.desk_finished()}></span>{/if}
      <span>{task.title}</span>
    </button>
    {#if line}<div class="line">
        {#if task.state === "running"}<Shimmer text={line} />{:else}{line}{/if}
      </div>{/if}
    {#if task.agents.length || due || task.state === "needs_you"}
      <div class="foot">
        <AgentStack agents={task.agents} />
        {#if due}<span class="due" class:late={due.late}>{due.text}</span>{/if}
        {#if task.state === "needs_you"}
          <span class="actions">
            <TaskAskActions {task} {pending} {onanswer} onopen={open} />
          </span>
        {/if}
      </div>
    {/if}
  </div>
</article>

<style>
  .card {
    --stack-ring: var(--color-card);
    --state-ink: var(--color-state-todo);

    position: relative;
    min-inline-size: 0;
    min-block-size: 96px;
    border-radius: var(--radius-card);
    background: var(--color-card);
    box-shadow: var(--shadow-card);
  }

  .card[data-state="needs_you"] {
    --stack-ring: var(--color-state-needs-soft);
    --state-ink: var(--color-state-needs);

    background: var(--color-state-needs-soft);
  }

  .card[data-state="running"] {
    --state-ink: var(--color-state-running);
  }

  .card[data-state="waiting"] {
    --state-ink: var(--color-state-waiting);
  }

  .card[data-state="done"] {
    --state-ink: var(--color-state-done);
  }

  .picture {
    aspect-ratio: 16 / 9;
    overflow: hidden;
    margin: 6px 6px 0;
    border-radius: var(--radius-row);
    background: var(--color-tile);
  }

  .picture img {
    display: block;
    inline-size: 100%;
    block-size: 100%;
    object-fit: cover;
  }

  .body {
    display: grid;
    gap: 6px;
    padding: 14px;
  }

  .meta,
  .foot,
  .actions {
    display: flex;
    align-items: center;
    gap: 6px;
    min-inline-size: 0;
  }

  .foot {
    flex-wrap: wrap;
  }

  .actions {
    position: relative;
    z-index: 1;
    flex: 1 1 auto;
    justify-content: end;
  }

  .state {
    color: var(--state-ink);
    font-size: var(--text-caption);
    font-weight: 600;
  }

  .time {
    margin-inline-start: auto;
    color: var(--color-faint);
    font-size: var(--text-caption);
  }

  .task-title {
    display: flex;
    align-items: baseline;
    gap: 6px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--color-text);
    text-align: start;
    font-size: var(--text-card-title);
    font-weight: 650;
    line-height: 20px;
  }

  .task-title::after {
    position: absolute;
    inset: 0;
    border-radius: var(--radius-card);
    content: "";
  }

  .task-title:focus-visible {
    outline: none;
  }

  .task-title:focus-visible::after {
    outline: 2px solid var(--color-ring);
  }

  .card:hover .task-title::after {
    box-shadow: inset 0 0 0 1px var(--lift-hover, var(--row-hover));
  }

  .task-title > span:last-child {
    display: -webkit-box;
    overflow: hidden;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .unseen {
    flex: none;
    inline-size: 6px;
    block-size: 6px;
    margin-block: auto;
    border-radius: var(--radius-capsule);
    background: var(--color-state-running);
  }

  .line {
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-label);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  [data-state="needs_you"] .line {
    color: var(--color-text);
  }

  .due {
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .due.late {
    color: var(--color-danger);
  }
</style>
