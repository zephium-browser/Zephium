<script lang="ts">
  import { getContext } from "svelte";
  import { workTasksKey, type WorkTasks } from "../../lib/work-tasks";
  import * as m from "$shared/i18n/messages";
  import { canvasOpenTasks } from "../../lib/canvas-context";
  let { id }: { id: string } = $props();
  const tasks = getContext<WorkTasks | undefined>(workTasksKey);
  const action = $derived(tasks?.action(id));
  const openTasks = getContext<(() => void) | undefined>(canvasOpenTasks);
</script>

<!-- Once made, the steps are the tasks: they show their own ticks, and the way to them is one quiet link. -->
{#if !action}{#if openTasks && tasks?.state(id) === "made"}<button
      type="button"
      class="open nodrag nopan"
      onclick={() => openTasks?.()}>{m.work_open_in_tasks()}</button
    >{/if}{:else}<button
    type="button"
    class="make nodrag nopan"
    disabled={action.disabled}
    title={action.title}
    onclick={action.onclick}>{action.label}</button
  >{/if}

<style>
  .make {
    block-size: 26px;
    padding: 0 12px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: var(--color-lit);
    color: var(--color-on-lit);
    font: inherit;
    font-size: var(--text-label);
    font-weight: 600;
    cursor: default;
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  .open {
    block-size: 26px;
    padding: 0 12px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: var(--color-control);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    font-weight: 500;
    cursor: default;
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  .open:hover {
    background: var(--color-control-hover);
  }

  .make:disabled {
    background: var(--color-fill);
    color: var(--color-muted);
  }

  .make:hover:not(:disabled) {
    background: var(--color-lit-hover);
  }
</style>
