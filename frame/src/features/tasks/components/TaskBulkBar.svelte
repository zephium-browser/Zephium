<script lang="ts">
  import Icon from "$shared/ui/Icon";
  import Menu from "$shared/ui/Menu";
  import {
    Calendar03Icon,
    Cancel01Icon,
    Delete02Icon,
    Folder01Icon,
    Tick02Icon,
    UserIcon,
  } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { TasksModel } from "../lib/model.svelte";
  import { dayEntries, homeEntries, ownerEntries, readChoice } from "../lib/menus";

  let { model, today }: { model: TasksModel; today: string } = $props();
  let ids = $derived([...model.selection.marked]);

  function pick(id: string) {
    const choice = readChoice(id);
    const first = ids[0] ? model.row(ids[0]) : undefined;
    if (choice && first && choice.kind !== "pick-day") model.choose(first, choice, ids);
  }
</script>

<div class="bulk" role="toolbar" aria-label={m.tasks_selected({ count: ids.length })}>
  <span class="count">{m.tasks_selected({ count: ids.length })}</span>
  <button type="button" class="tool" onclick={() => void model.bulkComplete(ids)}
    ><Icon icon={Tick02Icon} size={14} /><span>{m.tasks_complete()}</span></button
  >
  <Menu
    label={m.task_due_schedule()}
    entries={dayEntries(today, null).filter(
      (entry) => entry.kind !== "item" || entry.id !== "pick-day",
    )}
    side="top"
    triggerClass="tool"
    onselect={pick}
    >{#snippet trigger()}<Icon icon={Calendar03Icon} size={14} /><span>{m.task_due_schedule()}</span
      >{/snippet}</Menu
  >
  <Menu
    label={m.tasks_move()}
    entries={homeEntries(
      model.areas.areas,
      model.projects.projects,
      { area: "", project: "" },
      false,
    )}
    side="top"
    triggerClass="tool"
    onselect={pick}
    >{#snippet trigger()}<Icon icon={Folder01Icon} size={14} /><span>{m.tasks_move()}</span
      >{/snippet}</Menu
  >
  <Menu
    label={m.tasks_owner()}
    entries={ownerEntries("you", null).map((entry) =>
      entry.kind === "item" ? { ...entry, checked: undefined } : entry,
    )}
    side="top"
    triggerClass="tool"
    onselect={pick}
    >{#snippet trigger()}<Icon icon={UserIcon} size={14} /><span>{m.tasks_owner()}</span
      >{/snippet}</Menu
  >
  <button type="button" class="tool danger" onclick={() => void model.bulkTrash(ids)}
    ><Icon icon={Delete02Icon} size={14} /><span>{m.task_delete()}</span></button
  >
  <button
    type="button"
    class="tool clear"
    aria-label={m.task_selection_clear()}
    onclick={() => model.selection.clear()}><Icon icon={Cancel01Icon} size={12} /></button
  >
</div>

<style>
  .bulk {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 2px;
    margin: 0 8px 8px;
    padding: 4px;
    border-radius: var(--radius-control-large);
    background: var(--color-float);
    box-shadow: var(--shadow-float);
    font-size: var(--text-label);
  }

  .count {
    padding: 0 8px;
    color: var(--color-muted);
    font-variant-numeric: tabular-nums;
  }

  .bulk :global(.tool) {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    block-size: 26px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    cursor: default;
  }

  .bulk :global(.tool:hover),
  .bulk :global(.tool[data-state="open"]) {
    background: var(--color-fill-hover);
  }

  .bulk :global(.tool:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .bulk :global(.danger) {
    color: var(--color-danger);
  }

  .clear {
    margin-inline-start: auto;
  }
</style>
