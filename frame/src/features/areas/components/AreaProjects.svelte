<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { Delete02Icon } from "@hugeicons/core-free-icons";
  import type { ProjectState, SpaceId } from "$shared/ipc/bindings";
  import type { ResourceIntent } from "$shared/ipc/resource-wire";
  import { TaskWrites, type ProjectsSession } from "$domain/tasks";
  import Icon from "$shared/ui/Icon";
  import SegmentedControl from "$shared/ui/SegmentedControl";
  import { persistentProfile } from "../lib/sessions.svelte";

  let { space, session }: { space: SpaceId; session: ProjectsSession | null } = $props();

  const STATES: { value: ProjectState; label: string }[] = [
    { value: "planned", label: m.area_project_planned() },
    { value: "active", label: m.area_project_active() },
    { value: "paused", label: m.area_project_paused() },
    { value: "done", label: m.area_project_done() },
  ];
  const profile = $derived(persistentProfile());
  /** The project opened to change its state; one at a time. */
  let opened = $state<string | null>(null);
  const writes = $derived(profile ? new TaskWrites(profile) : null);
  const live = $derived(session?.inArea(space) ?? []);
  const trashed = $derived(
    session?.projects.filter((one) => one.project.area === space && one.project.trashed) ?? [],
  );

  function run(id: string, intent: ResourceIntent) {
    void writes?.run(id, intent);
  }
  const setState = (id: string, revision: string, value: string) => {
    const state = STATES.find((one) => one.value === value)?.value;
    if (state)
      run(id, {
        kind: "update_project",
        id,
        expected_revision: revision,
        set: [{ field: "state", value: state }],
      });
  };
  const trash = (id: string, revision: string) =>
    run(id, { kind: "trash_project", id, expected_revision: revision });
  const restore = (id: string, revision: string) =>
    run(id, { kind: "restore_project", id, expected_revision: revision });
</script>

<div class="view-body" aria-busy={!session || session.loading || undefined}>
  {#if !session || (session.loading && !session.projects.length)}
    <p class="quiet">{m.area_loading()}</p>
  {:else if session.error && !session.projects.length}
    <p class="problem" role="alert">{m.area_unavailable()}</p>
    <button type="button" class="link" data-view-focus onclick={() => void session.refresh()}
      >{m.area_try_again()}</button
    >
  {:else if !live.length && !trashed.length}
    <p class="quiet">{m.area_projects_empty()}</p>
  {:else}
    <ul class="items">
      {#each live as summary (summary.project.id)}
        {@const project = summary.project}
        {@const total = summary.open + summary.done}
        {@const failure = writes?.failure(project.id)}
        {@const open = opened === project.id}
        <li class="project" data-open={open || undefined}>
          <div class="item" aria-busy={writes?.pending(project.id) || undefined}>
            <button
              type="button"
              class="item-open"
              aria-expanded={open}
              aria-controls={`area-project-${project.id}`}
              onclick={() => (opened = open ? null : project.id)}
            >
              <span class="item-name">{project.title}</span>
              <span class="item-meta"
                >{[
                  STATES.find((one) => one.value === project.state)?.label,
                  total > 0
                    ? m.area_project_progress({ done: String(summary.done), total: String(total) })
                    : null,
                ]
                  .filter(Boolean)
                  .join(" · ")}</span
              >
            </button>
            <button
              type="button"
              class="item-remove"
              aria-label={m.area_project_trash({ name: project.title })}
              title={m.area_project_trash({ name: project.title })}
              disabled={writes?.pending(project.id)}
              onclick={() => trash(project.id, project.revision)}
              ><Icon icon={Delete02Icon} size={13} /></button
            >
          </div>
          {#if open}
            <div class="item-state" id={`area-project-${project.id}`}>
              <SegmentedControl
                label={m.area_project_state_label({ name: project.title })}
                options={STATES}
                value={project.state}
                size="compact"
                full
                disabled={writes?.pending(project.id)}
                onchange={(value) => setState(project.id, project.revision, value)}
              />
            </div>
          {/if}
          {#if failure}<p class="problem" role="alert">
              {m.area_project_failed({ name: project.title })}
            </p>{/if}
        </li>
      {/each}
    </ul>
    {#if trashed.length}
      <p class="block-head">{m.area_projects_trashed()}</p>
      <ul class="items">
        {#each trashed as summary (summary.project.id)}
          {@const project = summary.project}
          <li class="item gone" aria-busy={writes?.pending(project.id) || undefined}>
            <span class="item-name">{project.title}</span>
            <button
              type="button"
              class="restore"
              disabled={writes?.pending(project.id)}
              onclick={() => restore(project.id, project.revision)}
              >{m.area_project_restore()}</button
            >
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</div>

<style>
  .view-body {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    padding: 8px 12px 14px;
  }

  .items {
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .item {
    display: flex;
    align-items: center;
    gap: 6px;
    min-block-size: 36px;
    padding: 4px 2px 4px 6px;
    border-radius: var(--radius-inset);
    transition:
      background-color var(--motion-instant) var(--ease-out),
      opacity var(--motion-fast) var(--ease-out);
  }

  .project:not([data-open]) .item:hover,
  .project:not([data-open]) .item:focus-within,
  .gone:hover {
    background: var(--row-hover);
  }

  .item[aria-busy] {
    opacity: 0.55;
  }

  .project {
    display: flex;
    flex-direction: column;
    gap: 4px;
    border-radius: var(--radius-inset);
  }

  .project[data-open] {
    padding-block-end: 6px;
    background: var(--row-hover);
  }

  .item-open {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: flex-start;
    min-width: 0;
    padding: 0;
    border: 0;
    background: transparent;
    font: inherit;
    text-align: start;
  }

  .item-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--color-text);
    font-size: var(--text-body);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .gone .item-name {
    color: var(--color-muted);
  }

  .item-meta {
    color: var(--color-faint);
    font-size: var(--text-label);
    font-variant-numeric: tabular-nums;
  }

  .item-state {
    padding-inline: 6px;
  }

  .item-remove {
    display: grid;
    flex: none;
    inline-size: 24px;
    block-size: 24px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-faint);
    opacity: 0;
    place-items: center;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      background-color var(--motion-instant) var(--ease-out);
  }

  .item-remove:hover,
  .item-remove:focus-visible {
    outline: none;
    background: var(--row-pressed);
    color: var(--color-text);
    opacity: 1;
  }

  .item:is(:hover, :focus-within) .item-remove {
    opacity: 1;
  }

  .restore,
  .link {
    padding: 0 6px;
    border: 0;
    background: none;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    font-weight: 550;
  }

  .link {
    align-self: flex-start;
    padding: 0;
  }

  .restore:hover,
  .restore:focus-visible,
  .link:hover,
  .link:focus-visible {
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .block-head {
    padding: 8px 2px 0;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 550;
    letter-spacing: 0.01em;
  }

  .quiet {
    color: var(--color-faint);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .problem {
    color: var(--color-danger);
    font-size: var(--text-label);
    line-height: 16px;
  }

  @media (prefers-reduced-motion: reduce) {
    .item,
    .item-remove {
      transition: none;
    }
  }
</style>
