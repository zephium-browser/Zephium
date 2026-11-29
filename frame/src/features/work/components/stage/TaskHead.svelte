<script lang="ts">
  import { IS_MAC } from "$shared/platform";
  import { isComposing } from "$shared/lib/keyboard";
  import { SvelteDate } from "svelte/reactivity";
  import { stage } from "$domain/work-environment";
  import { tick, untrack } from "svelte";
  import { deskTasks, type DeskTask } from "$domain/desk-tasks";
  import TaskState from "$shared/ui/TaskState";
  import AgentStack from "$shared/ui/AgentStack";
  import Menu from "$shared/ui/Menu";
  import Icon from "$shared/ui/Icon";
  import { Tick02Icon } from "../../lib/icons";
  import * as m from "$shared/i18n/messages";
  let {
    task,
    empty,
    ondue,
    onwrite,
  }: {
    task: DeskTask;
    empty: boolean;
    ondue: (id: string) => void;
    onwrite: (write: () => Promise<boolean>) => void;
  } = $props();
  const pasteKeys = IS_MAC ? "⌘V" : "Ctrl+V";
  const labels = {
    todo: m.desk_state_todo,
    running: m.desk_state_running,
    waiting: m.desk_state_waiting,
    needs_you: m.desk_state_needs,
    done: m.desk_state_done,
  };
  let editing = $state(false),
    draft = $state(""),
    input = $state<HTMLInputElement>(),
    title = $state<HTMLButtonElement>();
  async function rename() {
    draft = task.title;
    editing = true;
    await tick();
    input?.focus({ preventScroll: true });
    input?.select();
  }
  $effect(() => {
    if (stage.takeTitleEdit(task.area)) untrack(() => void rename());
  });
  function finish(save: boolean, returnFocus = true) {
    if (!editing) return;
    editing = false;
    const value = draft.trim(),
      area = task.area;
    if (save && value && value !== task.title) onwrite(() => deskTasks.rename(area, value));
    if (returnFocus) void tick().then(() => title?.focus({ preventScroll: true }));
  }
  function act(id: string) {
    const { area, state } = task;
    if (id === "rename") void rename();
    else if (id === "due" && task.task) ondue(task.task);
    else if (id === "done") onwrite(() => deskTasks.complete(area, state !== "done"));
    else if (id === "waiting") onwrite(() => deskTasks.waiting(area, state !== "waiting"));
    else if (id === "remove") onwrite(() => deskTasks.remove(area));
  }
  const due = $derived.by(() => {
    if (!task.due) return null;
    const date = new Date(task.due.date + "T00:00:00"),
      today = new SvelteDate();
    today.setHours(0, 0, 0, 0);
    const days = Math.round((date.getTime() - today.getTime()) / 86400000);
    return Number.isFinite(days)
      ? {
          label:
            days === 0
              ? m.desk_today()
              : date.toLocaleDateString(
                  undefined,
                  days > 0 && days < 7 ? { weekday: "short" } : { day: "numeric", month: "short" },
                ),
          overdue: days < 0,
        }
      : null;
  });
</script>

<header class="head nodrag nopan" data-task-head={task.area}>
  <div class="heading">
    {#if editing}<input
        size={Math.max(1, Math.min(40, draft.length))}
        bind:this={input}
        bind:value={draft}
        aria-label={m.desk_task_rename()}
        maxlength="160"
        onblur={() => finish(true, false)}
        onkeydown={(e) => {
          if (isComposing(e)) return;
          if (e.key === "Escape" || e.key === "Enter") {
            e.preventDefault();
            e.stopPropagation();
            finish(e.key === "Enter");
          }
        }}
      />
    {:else}<button
        class="title"
        bind:this={title}
        data-canvas-stop="task-head"
        onmousedown={(event) => {
          if (event.button !== 0) return;
          event.preventDefault();
          event.currentTarget.focus({ preventScroll: true });
        }}
        ondblclick={rename}
        onkeydown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            void rename();
          }
        }}>{task.title}</button
      >{/if}
    <button
      class="done"
      class:filled={task.state === "done"}
      aria-label={task.state === "done" ? m.desk_task_reopen() : m.desk_task_mark_done()}
      onclick={() => act("done")}><Icon icon={Tick02Icon} size={14} /></button
    >
    <Menu
      label={m.desk_tasks()}
      align="end"
      entries={[
        { kind: "item", id: "rename", label: m.desk_task_rename() },
        {
          kind: "item",
          id: "done",
          label: task.state === "done" ? m.desk_task_reopen() : m.desk_task_mark_done(),
        },
        {
          kind: "item",
          id: "waiting",
          label: task.state === "waiting" ? m.desk_task_back_todo() : m.desk_task_waiting(),
        },
        { kind: "item", id: "due", label: m.desk_task_due(), disabled: !task.task },
        { kind: "item", id: "remove", label: m.desk_task_remove(), danger: true },
      ]}
      onselect={act}>{#snippet trigger()}<span class="more">···</span>{/snippet}</Menu
    >
  </div>
  <div class="meta">
    <span class="state" data-state={task.state}
      ><TaskState state={task.state} size={12} />{labels[task.state]()}</span
    ><AgentStack agents={task.agents} />
    {#if due}<span class:overdue={due.overdue}>{due.label}</span>{/if}
  </div>
  {#if empty}<p>{m.desk_task_empty_hint({ keys: pasteKeys })}</p>{/if}
</header>

<style>
  .head {
    width: 560px;
    color: var(--color-text);
  }

  .heading {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .title,
  input {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    max-width: 100%;
    margin: 0;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    font-size: var(--text-title);
    line-height: 28px;
    font-weight: 650;
    text-align: start;
    overflow-wrap: anywhere;
  }

  input {
    display: block;
    min-width: 1ch;
    appearance: none;
    outline: none;
    box-shadow: none;
  }

  .meta,
  .state {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .meta {
    height: 24px;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .state {
    gap: 4px;
    font-weight: 600;
    color: var(--color-state-todo);
  }

  [data-state="running"] {
    color: var(--color-state-running);
  }

  [data-state="done"] {
    color: var(--color-state-done);
  }

  [data-state="needs_you"] {
    color: var(--color-state-needs);
  }

  .overdue {
    color: var(--color-danger);
  }

  .done,
  .more {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
  }

  .done {
    flex: none;
    border: 1px solid var(--color-border);
    border-radius: 50%;
    background: transparent;
    color: var(--color-muted);
  }

  .filled {
    background: var(--color-state-done);
    color: var(--color-canvas);
  }

  p {
    margin: 4px 0 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  button:focus-visible {
    outline: 2px solid var(--color-ring);
  }
</style>
