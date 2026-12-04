<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { tabs } from "$domain/tabs";
  import { TasksModel } from "../lib/model.svelte";
  import TasksTool from "./TasksTool.svelte";

  /** The page that `browser.tasks` still opens: the tool at sheet size, until native opens the sheet. */
  let { lead }: { lead?: Snippet } = $props();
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

{#if model}<div class="tasks-page">
    <TasksTool
      {model}
      sheet
      {composing}
      privateWindow={tabs.profile()?.kind === "incognito"}
      oncompose={(open) => (composing = open)}
      onsearch={() => {}}
      {lead}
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
