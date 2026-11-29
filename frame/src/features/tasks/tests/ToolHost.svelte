<script lang="ts">
  import { untrack } from "svelte";
  import { TasksModel } from "../lib/model.svelte";
  import TasksTool from "../components/TasksTool.svelte";

  let {
    profile,
    sheet = false,
    privateWindow = false,
    onready,
  }: {
    profile: string;
    sheet?: boolean;
    privateWindow?: boolean;
    onready?: (model: TasksModel) => void;
  } = $props();

  const model = untrack(() => new TasksModel(profile));
  let composing = $state(false);
  $effect(() => {
    void model.start();
    onready?.(model);
    return () => model.dispose();
  });
</script>

<div class="host" style:block-size="640px" style:inline-size={sheet ? "1100px" : "400px"}>
  <TasksTool
    {model}
    {sheet}
    {composing}
    {privateWindow}
    oncompose={(open) => (composing = open)}
    onsearch={() => {}}
    oninbox={() => {}}
    onexpand={() => {}}
  />
</div>

<style>
  .host {
    display: flex;
    background: var(--color-surface);
  }
</style>
