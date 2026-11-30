<script lang="ts">
  import Icon from "$shared/ui/Icon";
  import Menu from "$shared/ui/Menu";
  import { Add01Icon, ArrowDown01Icon, Folder01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { progress } from "$domain/tasks";
  import type {
    ProjectState,
    ProjectSummary_Serialize as ProjectSummary,
  } from "$shared/ipc/bindings";
  import type { TasksModel } from "../../lib/model.svelte";
  import { DAY_WORDS, PROJECT_STATE_LABEL } from "../../lib/labels";
  import { fullDayName, shortDay } from "../../lib/calendar";
  import WeekStrip from "./WeekStrip.svelte";

  let { model, today, oninbox }: { model: TasksModel; today: string; oninbox: () => void } =
    $props();

  let place = $derived(model.place);
  let searching = $derived(!!model.query.trim());
  let area = $derived(place.kind === "area" ? model.areas.find(place.area) : undefined);
  let project = $derived(place.kind === "project" ? model.projects.find(place.project) : undefined);
  let projects = $derived(
    place.kind === "area"
      ? model.projects
          .inArea(place.area)
          .toSorted(
            (a, b) =>
              Number(a.project.state === "done") - Number(b.project.state === "done") ||
              (a.project.sort_key ?? "~").localeCompare(b.project.sort_key ?? "~") ||
              a.project.title.localeCompare(b.project.title),
          )
      : [],
  );
  let needsYou = $derived(model.view.counts?.needs_you ?? 0);
  let naming = $state(false);
  let name = $state("");

  let rules = $derived.by(() => {
    const set = area?.settings.rules;
    if (!set) return null;
    const parts = [
      set.start_on_ready ? m.tasks_rules_start() : m.tasks_rules_none(),
      set.review_finished ? m.tasks_rules_review() : null,
    ];
    return parts.filter(Boolean).join(" · ");
  });
  let connections = $derived(
    area
      ? [
          ...area.settings.connections.repos.map((repo) => `${repo.owner}/${repo.repo}`),
          ...area.settings.connections.folders.map((folder) => folder.name),
        ]
      : [],
  );

  const STATES: ProjectState[] = ["planned", "active", "paused", "done"];

  function dates(summary: ProjectSummary) {
    const { start, target } = summary.project;
    if (start && target)
      return m.tasks_project_dates({
        start: shortDay(start, today, DAY_WORDS),
        target: shortDay(target, today, DAY_WORDS),
      });
    return target ? m.tasks_project_target({ day: shortDay(target, today, DAY_WORDS) }) : "";
  }

  async function create() {
    const title = name.trim();
    if (!title || place.kind !== "area") return;
    const outcome = await model.createProject(place.area, title);
    if (outcome.kind === "project") {
      naming = false;
      name = "";
    }
  }
</script>

{#snippet ring(value: number)}
  <svg class="ring" viewBox="0 0 16 16" aria-hidden="true">
    <circle cx="8" cy="8" r="6" class="track" />
    <circle
      cx="8"
      cy="8"
      r="6"
      class="fill"
      pathLength="100"
      stroke-dasharray={`${Math.round(value * 100)} 100`}
    />
  </svg>
{/snippet}

{#if searching}
  <header class="place"><h2 class="title">{m.tasks_results()}</h2></header>
{:else if place.kind === "today"}
  <header class="place">
    <h2 class="title">{m.tasks_place_today()}</h2>
    <p class="sub">{fullDayName(today)}</p>
    {#if needsYou > 0}<button type="button" class="link" onclick={oninbox}
        >{needsYou === 1 ? m.tasks_decision_one() : m.tasks_decisions({ count: needsYou })}</button
      >{/if}
  </header>
{:else if place.kind === "upcoming"}
  <header class="place">
    <h2 class="title">{m.tasks_place_upcoming()}</h2>
    <WeekStrip {model} {today} />
  </header>
{:else if place.kind === "agents"}
  <header class="place"><h2 class="title">{m.tasks_place_agents()}</h2></header>
{:else if place.kind === "area" && area}
  <header class="place">
    <h2 class="title">{area.space.name}</h2>
    {#if rules}<p class="sub">{rules}</p>{/if}
    {#if connections.length}<ul class="connections" aria-label={m.tasks_place_areas()}>
        {#each connections as connection, index (index)}<li>{connection}</li>{/each}
      </ul>{/if}
    <section class="projects" aria-label={m.tasks_section_projects()}>
      <div class="projects-head">
        <h3>{m.tasks_section_projects()}</h3>
        <button
          type="button"
          class="icon"
          aria-label={m.tasks_new_project()}
          onclick={() => (naming = !naming)}><Icon icon={Add01Icon} size={13} /></button
        >
      </div>
      {#if naming}<form
          class="name"
          onsubmit={(event) => {
            event.preventDefault();
            void create();
          }}
        >
          <input
            aria-label={m.tasks_project_name()}
            placeholder={m.tasks_project_name()}
            maxlength={200}
            bind:value={name}
            onkeydown={(event) => {
              if (event.key !== "Escape") return;
              event.preventDefault();
              event.stopPropagation();
              naming = false;
            }}
            {@attach (node) => node.focus()}
          />
        </form>{/if}
      {#each projects as summary (summary.project.id)}<button
          type="button"
          class="project"
          data-done={summary.project.state === "done" || undefined}
          onclick={() => model.go({ kind: "project", project: summary.project.id })}
        >
          {@render ring(progress(summary))}
          <span class="project-title">{summary.project.title}</span>
          <span class="project-meta"
            >{#if summary.project.state !== "active"}{PROJECT_STATE_LABEL[
                summary.project.state
              ]()}{/if}
            {dates(summary)}</span
          >
        </button>{/each}
      <p class="soon">
        <span>{m.tasks_section_routines()}</span><span class="badge">{m.tasks_soon()}</span>
      </p>
    </section>
  </header>
{:else if place.kind === "project" && project}
  <header class="place">
    <button
      type="button"
      class="crumb"
      onclick={() => model.go({ kind: "area", area: project.project.area })}
      ><Icon icon={Folder01Icon} size={12} /><span
        >{model.names.area(project.project.area) ?? ""}</span
      ></button
    >
    <h2 class="title">{project.project.title}</h2>
    {#if project.project.goal}<p class="sub">{project.project.goal}</p>{/if}
    <div class="facts">
      <Menu
        label={m.tasks_project_state()}
        entries={STATES.map((state) => ({
          kind: "item",
          id: state,
          label: PROJECT_STATE_LABEL[state](),
          checked: project.project.state === state,
        }))}
        triggerClass="fact"
        onselect={(id) =>
          void model.updateProject(project.project, [
            { field: "state", value: id as ProjectState },
          ])}
        >{#snippet trigger()}{@render ring(progress(project))}<span
            >{PROJECT_STATE_LABEL[project.project.state]()}</span
          ><Icon icon={ArrowDown01Icon} size={11} />{/snippet}</Menu
      >
      {#if dates(project)}<span class="fact static">{dates(project)}</span>{/if}
      <span class="fact static"
        >{m.task_completed_count({ done: project.done, total: project.open + project.done })}</span
      >
    </div>
  </header>
{:else if place.kind === "done"}
  <header class="place"><h2 class="title">{m.tasks_place_done()}</h2></header>
{:else if place.kind === "trash"}
  <header class="place"><h2 class="title">{m.tasks_place_trash()}</h2></header>
{/if}

<style>
  .place {
    display: grid;
    gap: 4px;
    padding: 6px 10px;
  }

  .title {
    margin: 0;
    color: var(--color-text);
    font-size: 20px;
    font-weight: 650;
    letter-spacing: -0.02em;
    line-height: 26px;
  }

  :global(.task-list[data-sheet]) .title {
    font-size: 24px;
    line-height: 30px;
  }

  .sub {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .link {
    justify-self: start;
    margin: 2px 0 0 -6px;
    padding: 2px 6px;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-warning);
    font: inherit;
    font-size: var(--text-label);
    font-weight: 550;
    cursor: default;
  }

  .link:hover {
    background: var(--color-fill-hover);
  }

  .connections {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin: 2px 0 0;
    padding: 0;
    list-style: none;
  }

  .connections li {
    padding: 1px 8px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .projects {
    display: grid;
    margin: 10px -10px 0;
  }

  .projects-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 6px 2px 10px;
  }

  h3 {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 550;
  }

  .icon {
    display: grid;
    place-items: center;
    inline-size: 22px;
    block-size: 22px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-muted);
    cursor: default;
  }

  .icon:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .name {
    padding: 2px 8px 4px;
  }

  .name input {
    box-sizing: border-box;
    inline-size: 100%;
    block-size: 28px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--radius-field);
    background: var(--color-field);
    box-shadow: var(--shadow-field);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    outline: none;
  }

  .name input:focus {
    box-shadow: var(--shadow-field-focus);
  }

  .project {
    display: flex;
    align-items: center;
    gap: 10px;
    block-size: 34px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    text-align: start;
    cursor: default;
  }

  .project:hover {
    background: var(--color-fill-hover);
  }

  .project[data-done] {
    color: var(--color-muted);
  }

  .project-title {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .project-meta {
    flex: none;
    color: var(--color-faint);
    font-size: var(--text-label);
  }

  .ring {
    flex: none;
    inline-size: 16px;
    block-size: 16px;
    transform: rotate(-90deg);
  }

  .ring circle {
    fill: none;
    stroke-width: 2;
  }

  .track {
    stroke: var(--color-fill-strong);
  }

  .fill {
    stroke: var(--color-lit);
    stroke-linecap: round;
  }

  .soon {
    display: flex;
    align-items: center;
    gap: 8px;
    block-size: 30px;
    margin: 0;
    padding: 0 10px 0 36px;
    color: var(--color-faint);
    font-size: var(--text-label);
  }

  .badge {
    padding: 0 6px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    font-size: var(--text-caption);
  }

  .crumb {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    justify-self: start;
    margin-inline-start: -6px;
    padding: 2px 6px;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .crumb:hover {
    background: var(--color-fill-hover);
  }

  .facts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
    margin: 4px 0 0 -6px;
  }

  .facts :global(.fact) {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    block-size: 24px;
    padding: 0 8px 0 6px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .facts :global(button.fact:hover),
  .facts :global(.fact[data-state="open"]) {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .link:focus-visible,
  .icon:focus-visible,
  .project:focus-visible,
  .crumb:focus-visible,
  .facts :global(.fact:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }
</style>
