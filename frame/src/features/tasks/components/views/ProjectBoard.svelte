<script lang="ts">
  import type { Snippet } from "svelte";
  import { field } from "$domain/tasks";
  import type {
    TaskRow_Serialize as TaskRow,
    TaskState_Serialize as TaskState,
  } from "$shared/ipc/bindings";
  import { createPointerDrag } from "$shared/lib/pointer-drag.svelte";
  import * as m from "$shared/i18n/messages";
  import type { TasksModel } from "../../lib/model.svelte";
  import { STATE_LABEL, dueOf, settable } from "../../lib/labels";
  import { orderBetween, placement } from "../../lib/task-order";
  import TaskCheck from "../TaskCheck.svelte";

  let {
    model,
    today,
    onopen,
    children,
  }: { model: TasksModel; today: string; onopen: (id: string) => void; children?: Snippet } =
    $props();

  let cancelled = $state(false);
  let over = $state<TaskState | null>(null);
  let columns = $derived<TaskState[]>([
    "ready",
    "running",
    "waiting",
    "needs_you",
    "done",
    ...(cancelled ? (["cancelled"] as const) : []),
  ]);
  let cards = $derived(
    new Map(columns.map((state) => [state, model.view.rows.filter((row) => row.status === state)])),
  );
  let active = $derived(model.selection.active);

  const drag = createPointerDrag<TaskRow>({
    ondrop: (row, target, at) => {
      over = null;
      const column = target?.closest<HTMLElement>("[data-column]")?.dataset.column as
        TaskState | undefined;
      if (!column) return;
      if (!settable(column)) {
        model.notice = { kind: "refused", text: m.tasks_agents_set_this(), retry: null };
        return;
      }
      if (column !== row.status) {
        model.setState(row, column);
        return;
      }
      const card = target?.closest<HTMLElement>("[data-card]");
      const list = cards.get(column) ?? [];
      const box = card?.getBoundingClientRect();
      const slot = placement(
        list.map((one) => one.id),
        row.id,
        card?.dataset.card ?? null,
        box ? at.y > box.top + box.height / 2 : true,
      );
      const key = (id: string | null) => list.find((one) => one.id === id)?.sort_key ?? null;
      const between = orderBetween(key(slot.before), key(slot.after));
      if (between !== null) void model.update(row, [field.position(between)], [], null);
    },
  });

  function hover(event: PointerEvent) {
    drag.move(event);
    if (!drag.item) return;
    const column = document
      .elementFromPoint(event.clientX, event.clientY)
      ?.closest<HTMLElement>("[data-column]")?.dataset.column as TaskState | undefined;
    over = column ?? null;
  }

  /** ←/→ carry the selected card across the columns a person may set; ↑/↓ walk its column. */
  function keydown(event: KeyboardEvent) {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const row = active ? model.row(active) : undefined;
    const key = event.key;
    if (key === "ArrowLeft" || key === "ArrowRight") {
      if (!row) return;
      event.preventDefault();
      const order = columns.filter(settable);
      const at = order.indexOf(row.status);
      const next = order[at < 0 ? 0 : at + (key === "ArrowRight" ? 1 : -1)];
      if (next && next !== row.status) model.setState(row, next);
      return;
    }
    if (key === "Enter" && row) {
      event.preventDefault();
      onopen(row.id);
      return;
    }
    if (key === "ArrowDown" || key === "ArrowUp" || key === "j" || key === "k") {
      event.preventDefault();
      const column = row ? (cards.get(row.status) ?? []) : (cards.get("ready") ?? []);
      model.selection.move(
        column.map((one) => one.id),
        key === "ArrowDown" || key === "j" ? 1 : -1,
      );
    }
  }
</script>

<div class="board-wrap">
  {@render children?.()}
  <div class="tools">
    <button
      type="button"
      class="toggle"
      aria-pressed={cancelled}
      onclick={() => (cancelled = !cancelled)}
      >{cancelled ? m.tasks_hide_cancelled() : m.tasks_show_cancelled()}</button
    >
  </div>
  <div
    class="board"
    role="grid"
    tabindex="0"
    aria-label={m.task_board()}
    aria-activedescendant={active ? `task-card-${active}` : undefined}
    data-tool-focus
    onkeydown={keydown}
  >
    <div role="row" class="columns">
      {#each columns as state (state)}
        {@const list = cards.get(state) ?? []}
        <div
          class="column"
          data-column={state}
          data-over={over === state || undefined}
          data-locked={!settable(state) || undefined}
        >
          <header>
            <h3>{STATE_LABEL[state]()}</h3>
            <span class="count">{list.length}</span>
            {#if over === state && !settable(state)}<span class="locked"
                >{m.tasks_agents_set_this()}</span
              >{/if}
          </header>
          <div class="cards">
            {#each list as row (row.id)}
              {@const due = dueOf(row.due_date ?? row.deadline, today)}
              <div
                id={`task-card-${row.id}`}
                class="card"
                role="gridcell"
                tabindex="-1"
                data-card={row.id}
                data-active={active === row.id || undefined}
                data-carried={drag.item?.id === row.id || undefined}
                aria-selected={active === row.id}
                onpointerdown={(event) => drag.begin(event, row)}
                onpointermove={hover}
                onpointerup={(event) => drag.end(event)}
                onpointercancel={(event) => drag.cancel(event)}
                onclick={(event) => {
                  if (drag.absorbClick() || (event.target as Element).closest("button")) return;
                  model.selection.set(row.id);
                  onopen(row.id);
                }}
                onkeydown={(event) => {
                  if (event.key === "Enter") onopen(row.id);
                }}
              >
                <TaskCheck
                  status={row.status}
                  size="small"
                  label={m.tasks_check({ title: row.title, state: STATE_LABEL[row.status]() })}
                  pending={model.writes.pending(row.id)}
                  ontoggle={() => model.toggle(row)}
                />
                <span class="card-title">{row.title}</span>
                {#if due}<span class="card-due" data-tone={due.tone}>{due.label}</span>{/if}
                {#if row.live?.line}<p class="card-line">{row.live.line}</p>{/if}
              </div>
            {:else}<p class="empty">{m.task_column_empty()}</p>{/each}
          </div>
        </div>
      {/each}
    </div>
  </div>
</div>

<style>
  .board-wrap {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-block-size: 0;
    padding: 0 8px;
  }

  .tools {
    display: flex;
    justify-content: flex-end;
    padding: 0 4px 6px;
  }

  .toggle {
    block-size: 24px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .toggle:hover {
    background: var(--color-fill-hover);
  }

  .board {
    flex: 1;
    min-block-size: 0;
    overflow: auto;
    outline: none;
    overscroll-behavior: contain;
  }

  .columns {
    display: grid;
    grid-auto-columns: minmax(200px, 1fr);
    grid-auto-flow: column;
    gap: 8px;
    min-block-size: 100%;
    padding-block-end: 12px;
  }

  .column {
    display: flex;
    flex-direction: column;
    min-inline-size: 0;
    padding: 6px;
    border-radius: var(--radius-card);
    background: var(--color-fill);
    transition: background-color var(--motion-fast) var(--ease-smooth);
  }

  .column[data-over]:not([data-locked]) {
    background: var(--color-fill-hover);
  }

  .column[data-over][data-locked] {
    opacity: 0.7;
  }

  header {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 6px 8px;
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 550;
  }

  h3 {
    margin: 0;
    font: inherit;
  }

  .count {
    color: var(--color-faint);
    font-weight: 450;
  }

  .locked {
    margin-inline-start: auto;
    color: var(--color-faint);
    font-weight: 450;
  }

  .cards {
    display: grid;
    align-content: start;
    gap: 6px;
  }

  .card {
    display: grid;
    grid-template-columns: auto 1fr auto;
    align-items: start;
    gap: 4px 8px;
    padding: 9px 10px;
    border-radius: var(--radius-control-large);
    background: var(--color-card);
    box-shadow: var(--shadow-card);
    color: var(--color-text);
    font-size: var(--text-body);
    line-height: 18px;
    cursor: default;
    touch-action: none;
    user-select: none;
  }

  .card :global(.task-check) {
    margin-block-start: 1px;
  }

  .card[data-active] {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .card[data-carried] {
    opacity: 0.5;
  }

  .card-title {
    min-inline-size: 0;
    overflow-wrap: anywhere;
  }

  .card-due {
    color: var(--color-muted);
    font-size: var(--text-label);
    white-space: nowrap;
  }

  .card-due[data-tone="overdue"] {
    color: var(--color-danger);
  }

  .card-line {
    grid-column: 2 / -1;
    margin: 0;
    overflow: hidden;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .empty {
    margin: 0;
    padding: 10px;
    color: var(--color-faint);
    font-size: var(--text-label);
    text-align: center;
  }

  .toggle:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  @media (prefers-reduced-motion: reduce) {
    .column {
      transition: none;
    }
  }
</style>
