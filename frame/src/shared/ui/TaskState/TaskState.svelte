<script lang="ts" module>
  import * as m from "$shared/i18n/messages";

  const labels = {
    todo: m.desk_state_todo,
    running: m.desk_state_running,
    needs_you: m.desk_state_needs,
    waiting: m.desk_state_waiting,
    done: m.desk_state_done,
  };
</script>

<script lang="ts">
  import { watchStill } from "$shared/lib/still";

  let still = $state(true);
  const watchRunning = (glyph: SVGSVGElement) => watchStill(glyph, (next) => (still = next));

  let { state: taskState, size = 16 }: { state: keyof typeof labels; size?: 12 | 16 } = $props();
</script>

<svg
  class="glyph"
  class:still
  data-state={taskState}
  {@attach taskState === "running" ? watchRunning : undefined}
  width={size}
  height={size}
  viewBox="0 0 16 16"
  role="img"
  aria-label={labels[taskState]()}
  focusable="false"
  fill="none"
  stroke="currentColor"
  stroke-width="1.5"
  stroke-linecap="round"
  stroke-linejoin="round"
>
  <title>{labels[taskState]()}</title>
  {#if taskState === "running"}
    <path class="turn" d="M8 1.5a6.5 6.5 0 1 1-6.5 6.5" />
  {:else if taskState === "needs_you"}
    <circle cx="8" cy="8" r="8" fill="var(--color-state-needs-soft)" stroke="none" />
    <circle cx="8" cy="8" r="4" fill="currentColor" stroke="none" />
  {:else if taskState === "waiting"}
    <path d="M8 1.5a6.5 6.5 0 0 1 0 13" />
    <path d="M8 4v4l-3 2" />
  {:else if taskState === "done"}
    <circle cx="8" cy="8" r="7.5" fill="currentColor" stroke="none" />
    <path class="check" d="m4.5 8 2.25 2.25 4.75-5" />
  {:else}
    <circle cx="8" cy="8" r="6.5" vector-effect="non-scaling-stroke" />
  {/if}
</svg>

<style>
  .glyph {
    display: block;
    flex: none;
  }

  [data-state="todo"] {
    color: var(--color-state-todo);
  }

  [data-state="running"] {
    color: var(--color-state-running);
  }

  [data-state="needs_you"] {
    color: var(--color-state-needs);
  }

  [data-state="waiting"] {
    color: var(--color-state-waiting);
  }

  [data-state="done"] {
    color: var(--color-state-done);
  }

  .check {
    stroke: var(--color-canvas);
  }

  .turn {
    transform-origin: 8px 8px;
    animation: turn var(--motion-task-running) linear infinite;
  }

  .still .turn {
    animation-play-state: paused;
  }

  @keyframes turn {
    to {
      transform: rotate(1turn);
    }
  }

  @media (forced-colors: active) {
    .glyph {
      color: CanvasText;
    }

    .check {
      stroke: Canvas;
    }
  }
</style>
