<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { tabs } from "$domain/tabs";
  import * as tools from "$session/tools.svelte";
  import { TasksModel } from "../lib/model.svelte";
  import TasksTool from "./TasksTool.svelte";

  /** The page that `browser.tasks` still opens: the tool at sheet size, until native opens the sheet. */
  let { lead }: { lead?: Snippet } = $props();
  let page = $state<HTMLElement>();
  let profile = $derived(tabs.profile()?.id ?? "unbound");
  let model = $state.raw<TasksModel | null>(null);
  let composing = $state(false);
  $effect(() => {
    const owner = profile;
    return untrack(() => {
      const current = new TasksModel(owner);
      model = current;
      void current.start();
      return () => current.dispose();
    });
  });
</script>

{#if model}<div class="tasks-page" bind:this={page}>
    <TasksTool
      {model}
      sheet
      {composing}
      privateWindow={tabs.profile()?.kind === "incognito"}
      oncompose={(open) => (composing = open)}
      onsearch={() => {}}
      {lead}
      oninbox={() => {
        // What waits on the person heads this page; the Inbox opens only without it.
        const waiting = page?.querySelector<HTMLElement>("[data-tasks-lead] [data-row] [tabindex]");
        if (waiting) waiting.focus();
        else tools.open("inbox");
      }}
      onexpand={() => {}}
    />
  </div>{/if}

<style>
  .tasks-page {
    display: flex;
    block-size: 100%;
    min-block-size: 0;
    background: var(--color-surface);
  }
</style>
