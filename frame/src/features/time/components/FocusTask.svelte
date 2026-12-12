<!--
  The task a focus round is for: picked from Tasks before it starts, kept on
  the card while it runs, and offered back as done or kept afterwards. The
  Tasks listing is opened lazily, so a card that never picks one does not
  carry it.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import { Cancel01Icon, CheckmarkCircle02Icon, Task01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { focus } from "$domain/time";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import { readFocusTask, writeFocusTask, type FocusTask as PickedTask } from "$session/focus-task";

  let {
    profile,
    surface = "panel",
  }: {
    /** The profile whose tasks are offered, and whose picked task is shown. */
    profile: string;
    /** Keeps two cards' pickers from sharing one listing. */
    surface?: string;
  } = $props();

  let picked = $state.raw<PickedTask | null>(null);
  let choosing = $state(false);
  let settling = $state(false);
  let running = $derived(focus.session() !== null);

  // The stored task follows the profile; a switch reads the other one's.
  $effect(() => {
    const owner = profile;
    untrack(() => (picked = readFocusTask(owner)));
  });

  function pick(id: string, title: string) {
    picked = { id, title };
    writeFocusTask(profile, picked);
    choosing = false;
  }

  async function done() {
    if (picked === null || settling) return;
    settling = true;
    try {
      const { completeFocusTask } = await import("../lib/focus-task-actions");
      if (await completeFocusTask(profile, surface, picked.id)) {
        picked = null;
        writeFocusTask(profile, null);
        choosing = false;
      }
    } finally {
      settling = false;
    }
  }

  function clear() {
    picked = null;
    writeFocusTask(profile, null);
    choosing = false;
  }
</script>

<div class="focus-task" data-running={running || undefined}>
  <div class="row">
    {#if picked === null}
      <button
        type="button"
        class="choose"
        aria-expanded={choosing}
        onclick={() => (choosing = !choosing)}
        ><Icon icon={Task01Icon} size={12} />{m.focus_task_choose()}</button
      >
    {:else if running}
      <p class="picked" title={picked.title}>
        <Icon icon={Task01Icon} size={12} /><span>{picked.title}</span>
      </p>
    {:else}
      <span class="mark"><Icon icon={Task01Icon} size={12} /></span>
      <button
        type="button"
        class="title"
        title={picked.title}
        aria-expanded={choosing}
        onclick={() => (choosing = !choosing)}>{picked.title}</button
      >
      <IconButton
        icon={CheckmarkCircle02Icon}
        label={m.focus_task_done()}
        size={13}
        buttonSize={22}
        disabled={settling}
        onclick={done}
      />
      <IconButton
        icon={Cancel01Icon}
        label={m.focus_task_clear()}
        size={13}
        buttonSize={22}
        disabled={settling}
        onclick={clear}
      />
    {/if}
  </div>
  {#if choosing}
    {#await import("./FocusTaskPicker.svelte") then { default: Picker }}
      <Picker {profile} {surface} onpick={pick} />
    {:catch}
      <p class="quiet">{m.task_failed()}</p>
    {/await}
  {/if}
</div>

<style>
  .focus-task {
    display: grid;
    gap: 8px;
    inline-size: 100%;
    min-width: 0;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .mark {
    display: inline-flex;
    flex: none;
    color: var(--color-muted);
  }

  .choose,
  .title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    padding: 0;
    border: 0;
    background: none;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    text-align: start;
    cursor: pointer;
  }

  .title {
    flex: 1;
    overflow: hidden;
    color: var(--color-text);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .choose:hover,
  .title:hover {
    color: var(--color-text);
  }

  .choose:focus-visible,
  .title:focus-visible {
    border-radius: 4px;
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .picked {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    margin: 0;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
  }

  .picked span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .quiet {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }
</style>
