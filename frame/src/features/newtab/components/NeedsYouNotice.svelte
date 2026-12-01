<script lang="ts">
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import type { DeskTask } from "$domain/desk-tasks";
  import { askText } from "$session/desk-chrome";
  import * as m from "$shared/i18n/messages";
  import { isComposing } from "$shared/lib/keyboard";
  import AgentStack from "$shared/ui/AgentStack";
  import IconButton from "$shared/ui/IconButton";
  import TaskAskActions from "./TaskAskActions.svelte";

  let {
    task,
    more,
    pending,
    onanswer,
    onopen,
    ontoday,
    ondismiss,
  }: {
    task: DeskTask;
    more: number;
    pending: boolean;
    onanswer: (task: DeskTask, choice: string | null) => void;
    onopen: (area: string, rect: DOMRect) => void;
    ontoday: () => void;
    ondismiss: () => void;
  } = $props();
  let notice = $state<HTMLElement>();
  let text = $derived(askText(task.ask) ?? task.line);
  const open = () => {
    if (notice) onopen(task.area, notice.getBoundingClientRect());
  };
</script>

<svelte:window
  onkeydown={(event) => {
    if (event.key !== "Escape" || event.defaultPrevented || isComposing(event)) return;
    event.preventDefault();
    ondismiss();
  }}
/>

<section class="notice" aria-label={m.desk_state_needs()} bind:this={notice}>
  <header>
    <AgentStack agents={task.agents.slice(0, 1)} />
    <span class="title">{task.title}</span>
    <IconButton
      icon={Cancel01Icon}
      size={12}
      buttonSize={24}
      label={m.task_notice_dismiss()}
      onclick={ondismiss}
    />
  </header>
  {#if text}<p>{text}</p>{/if}
  <div class="actions">
    <TaskAskActions
      {task}
      {pending}
      {onanswer}
      onopen={!task.ask ||
      (task.ask.kind === "work" && !task.ask.options.length) ||
      (task.ask.kind === "session" && !task.ask.ask.options.length)
        ? open
        : undefined}
    />
    {#if more > 0}<button type="button" class="more" onclick={ontoday}>
        {m.desk_more_need_you({ count: more })}
      </button>{/if}
  </div>
</section>

<style>
  .notice {
    --stack-ring: var(--color-state-needs-soft);

    margin: 4px var(--sidebar-inset);
    padding: 8px;
    border-radius: var(--radius-card);
    background: var(--color-state-needs-soft);
  }

  header,
  .actions {
    display: flex;
    align-items: center;
    gap: 4px;
    min-inline-size: 0;
  }

  .actions {
    flex-wrap: wrap;
  }

  .title {
    flex: 1;
    overflow: hidden;
    font-size: var(--text-label);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  p {
    display: -webkit-box;
    overflow: hidden;
    margin: 0 0 6px;
    font-size: var(--text-label);
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .more {
    margin-inline-start: auto;
    padding: 4px;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .more:hover {
    background: var(--row-hover);
  }

  .more:focus-visible {
    outline: 2px solid var(--color-ring);
  }
</style>
