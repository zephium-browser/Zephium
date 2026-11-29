<script lang="ts">
  import { untrack } from "svelte";
  import { loadTasksHost, loadTasksTool, type Place, type TasksModel } from "$features/tasks";
  import * as tools from "$session/tools.svelte";
  import IconButton from "$shared/ui/IconButton";
  import LazyView from "$shared/ui/LazyView";
  import { Add01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";

  /**
   * The person's tasks over the canvas, as the Tasks tool has them: a place
   * picked at the top (Today, Upcoming, Agent work or an area), then the Tasks
   * feature's own list, composer and inline detail.
   */
  let { profile }: { profile: string } = $props();

  let model = $state.raw<TasksModel | null>(null);
  let composing = $state(false);
  $effect(() => {
    const owner = profile;
    return untrack(() => {
      let current: TasksModel | null = null;
      let live = true;
      void loadTasksHost().then((host) => {
        if (!live) return;
        current = new host.TasksModel(owner);
        model = current;
        void current.start();
      });
      return () => {
        live = false;
        current?.dispose();
        model = null;
      };
    });
  });

  const PLACES: { place: Place; label: () => string }[] = [
    { place: { kind: "today" }, label: m.tasks_place_today },
    { place: { kind: "upcoming" }, label: m.tasks_place_upcoming },
    { place: { kind: "agents" }, label: m.tasks_place_agents },
  ];
  let areas = $derived(model?.areas.areas ?? []);
  const current = (place: Place) =>
    !!model &&
    model.place.kind === place.kind &&
    (place.kind !== "area" || (model.place.kind === "area" && model.place.area === place.area));
</script>

<div class="tasks-panel">
  <div class="views" role="tablist" aria-label={m.panel_tasks()}>
    {#each PLACES as entry (entry.place.kind)}<button
        type="button"
        role="tab"
        class="view"
        aria-selected={current(entry.place)}
        onclick={() => model?.go(entry.place)}>{entry.label()}</button
      >{/each}
    {#if areas.length}<span class="rule" aria-hidden="true"></span>{/if}
    {#each areas as area (area.space.id)}<button
        type="button"
        role="tab"
        class="view"
        aria-selected={current({ kind: "area", area: area.space.id })}
        onclick={() => model?.go({ kind: "area", area: area.space.id })}>{area.space.name}</button
      >{/each}
    <span class="add"
      ><IconButton
        icon={Add01Icon}
        label={m.tool_add_task()}
        onclick={() => (composing = !composing)}
      /></span
    >
  </div>
  <div class="body">
    {#if model}{@const tool = model}<LazyView
        loader={loadTasksTool}
        loadingLabel={m.panel_loading()}
        failureLabel={m.panel_load_failed()}
        retryLabel={m.panel_retry()}
        >{#snippet children(Tasks)}<Tasks
            model={tool}
            {composing}
            oncompose={(open: boolean) => (composing = open)}
            onsearch={() => {}}
            oninbox={() => tools.open("inbox")}
            onexpand={() => tools.open("tasks", { expanded: true })}
          />{/snippet}</LazyView
      >{/if}
  </div>
</div>

<style>
  .tasks-panel {
    display: flex;
    flex-direction: column;
    gap: 6px;
    block-size: min(520px, calc(100vh - 160px));
    min-block-size: 0;
  }

  /* The views as quiet tabs, the lists after a hairline, scrolling sideways when many. */
  .views {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    padding: 2px 2px 6px;
    overflow-x: auto;
    border-block-end: 1px solid var(--color-border);
    scrollbar-width: none;
  }

  .view {
    flex: none;
    block-size: 26px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    font-weight: 500;
    white-space: nowrap;
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .view:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .view[aria-selected="true"] {
    background: var(--color-fill-active);
    color: var(--color-text);
  }

  .view:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .add {
    position: sticky;
    inset-inline-end: 0;
    margin-inline-start: auto;
  }

  .rule {
    flex: none;
    inline-size: 1px;
    block-size: 14px;
    margin-inline: 6px;
    background: var(--color-border);
  }

  .body {
    display: flex;
    flex: 1;
    min-block-size: 0;
  }
</style>
