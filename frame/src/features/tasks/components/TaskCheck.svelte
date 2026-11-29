<script lang="ts">
  import Icon from "$shared/ui/Icon";
  import { Tick02Icon } from "@hugeicons/core-free-icons";
  import type { TaskState as TaskStatus } from "$domain/tasks";

  let {
    status,
    label,
    size = "regular",
    disabled = false,
    pending = false,
    tabindex = -1,
    ontoggle,
  }: {
    status: TaskStatus;
    size?: "regular" | "small";
    /** Already carries the state, so a reader hears what the box means. */
    label: string;
    disabled?: boolean;
    /** A write is on its way: the box dims until native answers, and never ticks early. */
    pending?: boolean;
    tabindex?: number;
    ontoggle: () => void;
  } = $props();
  let closed = $derived(status === "done" || status === "cancelled");
</script>

<!--
  The single most-pressed control in the feature, so it is a real control: the
  checkbox recipe from the kit, not a glyph in a button. A task an agent holds
  keeps the same box — the reader can always take it back by ticking it.
-->
<button
  type="button"
  class="task-check"
  role="checkbox"
  aria-checked={closed}
  aria-label={label}
  title={label}
  data-status={status}
  data-size={size}
  data-pending={pending || undefined}
  aria-busy={pending || undefined}
  {disabled}
  {tabindex}
  onclick={() => {
    if (!pending) ontoggle();
  }}
>
  {#if status === "cancelled"}<span class="dash" aria-hidden="true"></span>{:else if closed}<span
      class="mark"
      aria-hidden="true"
      ><Icon icon={Tick02Icon} size={size === "small" ? 10 : 12} strokeWidth={2.6} /></span
    >{:else if status === "running" || status === "waiting" || status === "needs_you"}<span
      class="state"
      aria-hidden="true"
    ></span>{/if}
</button>

<style>
  .task-check {
    display: grid;
    place-items: center;
    flex: none;
    box-sizing: border-box;
    position: relative;
    width: 18px;
    height: 18px;
    padding: 0;
    border: 1.5px solid var(--color-faint);
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-on-lit);
    box-shadow: var(--shadow-control);
    cursor: default;
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      box-shadow var(--motion-instant) var(--ease-smooth),
      scale var(--motion-slow) var(--ease-smooth);
  }

  .task-check::before {
    position: absolute;
    inset: -5px;
    content: "";
  }

  .task-check[data-size="small"] {
    width: 15px;
    height: 15px;
    border-width: 1.25px;
  }

  .task-check:disabled {
    opacity: 0.5;
  }

  .task-check[data-pending] {
    opacity: 0.6;
  }

  .task-check:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 3px;
  }

  .task-check:active:not(:disabled) {
    scale: 0.92;
    transition-duration: var(--motion-fast);
  }

  .task-check:not([data-status="done"]):hover:not(:disabled) {
    background: var(--color-control-hover);
  }

  .task-check[data-status="done"] {
    background: var(--color-lit);
    border-color: var(--color-lit);
  }

  /* A finished box stays filled under the pointer; it only brightens. */
  .task-check[data-status="done"]:hover:not(:disabled) {
    background: var(--color-lit-hover);
    border-color: var(--color-lit-hover);
  }

  /* An agent is working on it: the ring breathes, slowly enough to read past.
     A hidden panel draws nothing, so it costs nothing there. */
  .task-check[data-status="running"] {
    border-color: var(--color-state-running);
    animation: task-breathe 2.4s var(--ease-in-out) infinite;
  }

  .task-check[data-status="running"] .state {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-capsule);
    background: var(--color-state-running);
  }

  @keyframes task-breathe {
    50% {
      border-color: color-mix(in srgb, var(--color-state-running) 35%, transparent);
    }
  }

  .dash {
    width: 8px;
    height: 1.5px;
    border-radius: var(--radius-capsule);
    background: currentcolor;
  }

  .task-check[data-status="cancelled"] {
    background: var(--color-fill-strong);
    border-color: transparent;
    color: var(--color-muted);
  }

  /* The one place a task list earns colour: it stopped and needs a person. */
  .task-check[data-status="needs_you"] {
    border-color: var(--color-warning);
  }

  /* Waiting on someone or something else: a quiet dot. */
  .task-check[data-status="waiting"] .state {
    width: 7px;
    height: 7px;
    border-radius: var(--radius-capsule);
    background: var(--color-faint);
  }

  .task-check[data-status="needs_you"] .state {
    width: 7px;
    height: 7px;
    border-radius: var(--radius-capsule);
    background: var(--color-warning);
  }

  .mark {
    display: grid;
    place-items: center;
    animation: task-mark var(--motion-slow) var(--ease-spring);
  }

  @keyframes task-mark {
    from {
      opacity: 0;
      transform: scale(0.4);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .mark,
    .task-check[data-status="running"] {
      animation: none;
    }
  }

  @media (forced-colors: active) {
    .task-check {
      border: 1px solid ButtonText;
    }

    .task-check[data-status="done"] {
      background: Highlight;
      color: HighlightText;
    }
  }
</style>
