<script lang="ts">
  import type { DeskTask } from "$domain/desk-tasks";
  import * as m from "$shared/i18n/messages";

  let {
    task,
    pending = false,
    onanswer,
    onopen,
  }: {
    task: DeskTask;
    pending?: boolean;
    onanswer: (task: DeskTask, option: string | null) => void;
    onopen?: () => void;
  } = $props();

  const options = $derived(
    (task.ask?.kind === "session"
      ? task.ask.ask.options
      : task.ask?.kind === "work"
        ? task.ask.options
        : []
    ).slice(0, 2),
  );
</script>

{#each options as option (option.id)}
  <button
    type="button"
    class="choice"
    data-tone={option.tone}
    disabled={pending}
    onclick={() => onanswer(task, option.id)}>{option.label}</button
  >
{/each}
{#if task.ask?.kind === "failed"}
  <button
    type="button"
    class="choice"
    data-tone="primary"
    disabled={pending}
    onclick={() => onanswer(task, null)}>{m.surface_retry()}</button
  >
{/if}
{#if onopen}<button type="button" class="choice" onclick={onopen}>{m.desk_session_open()}</button
  >{/if}

<style>
  .choice {
    min-inline-size: 0;
    min-block-size: 24px;
    overflow: hidden;
    padding-inline: 8px;
    border: 0;
    border-radius: var(--radius-control);
    background: var(--row-hover);
    color: var(--color-text);
    font-size: var(--text-caption);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .choice[data-tone="primary"] {
    background: var(--row-active);
  }

  .choice[data-tone="danger"] {
    color: var(--color-danger);
  }

  .choice:where(:not(:disabled)):hover {
    background: var(--row-pressed);
  }

  .choice:disabled {
    opacity: 0.6;
  }

  .choice:focus-visible {
    outline: 2px solid var(--color-ring);
  }
</style>
