<script lang="ts">
  import { ContextMenu } from "bits-ui";
  import { tick, untrack } from "svelte";
  import { Add01Icon, ArrowDown01Icon } from "@hugeicons/core-free-icons";
  import type { DeskTask } from "$domain/desk-tasks";
  import { taskDue, taskStateLabel } from "$session/desk-chrome";
  import * as m from "$shared/i18n/messages";
  import "$shared/ui/Menu/popover.css";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import TaskState from "$shared/ui/TaskState";
  import AgentStack from "$shared/ui/AgentStack";
  import { isComposing } from "$shared/lib/keyboard";
  import { ListMotion } from "$shared/lib/list-motion";

  let {
    rows,
    current,
    now,
    onopen,
    onnew,
    onrename,
    oncomplete,
    onwaiting,
    onremove,
  }: {
    rows: readonly DeskTask[];
    current: string | null;
    now: Date;
    onopen: (area: string, rect: DOMRect) => void;
    onnew: () => void;
    onrename: (area: string, title: string) => void;
    oncomplete: (area: string, done: boolean) => void;
    onwaiting: (area: string, waiting: boolean) => void;
    onremove: (area: string) => void;
  } = $props();

  let collapsed = $state(false);
  let list = $state<HTMLElement>();
  let editing = $state<string | null>(null);
  let editor = $state<HTMLInputElement>();
  let draft = $state("");
  let pointerInside = false;
  let rowFocused = false;
  let restoringFocus = false;
  let heldOrder = $state.raw<readonly string[] | null>(null);
  const displayed = $derived.by(() => {
    const held = heldOrder;
    if (!held) return rows;
    const byArea = new Map(rows.map((row) => [row.area, row]));
    return [
      ...held.flatMap((area) => {
        const row = byArea.get(area);
        return row ? [row] : [];
      }),
      ...rows.filter((row) => !held.includes(row.area)),
    ];
  });
  const order = $derived(displayed.map((row) => row.area));
  const shape = $derived(JSON.stringify(order));
  const motion = new ListMotion({ moveDuration: "fast" });
  let previousOrder: readonly string[] = [];
  $effect.pre(() => {
    void shape;
    untrack(() => {
      const next = order;
      if (previousOrder.length === next.length && next.every((id) => previousOrder.includes(id)))
        motion.capture(list);
      previousOrder = next;
    });
  });
  $effect(() => {
    void shape;
    untrack(() => {
      motion.play(list);
      if (heldOrder) {
        rowFocused = restoringFocus || !!list?.contains(document.activeElement);
        holdOrder();
        if (heldOrder && JSON.stringify(heldOrder) !== shape) heldOrder = order;
      }
    });
  });

  function holdOrder() {
    if (pointerInside || rowFocused || editing || restoringFocus) heldOrder ??= order;
    else heldOrder = null;
  }

  async function rename(row: DeskTask) {
    draft = row.title;
    editing = row.area;
    holdOrder();
    await tick();
    editor?.focus();
    editor?.select();
  }

  function finish(area: string, save: boolean, focus: boolean) {
    if (editing !== area) return;
    if (save && draft.trim() && draft.trim() !== rows.find((row) => row.area === area)?.title)
      onrename(area, draft.trim());
    restoringFocus = focus;
    editing = null;
    if (focus)
      void tick().then(() => {
        rowElement(area)?.focus({ preventScroll: true });
        restoringFocus = false;
        rowFocused = !!list?.contains(document.activeElement);
        holdOrder();
      });
    else holdOrder();
  }

  const rowElement = (area: string) =>
    list?.querySelector<HTMLButtonElement>(`button[data-task-row="${CSS.escape(area)}"]`);

  function keydown(event: KeyboardEvent, row: DeskTask) {
    if (isComposing(event) || event.defaultPrevented) return;
    if (event.key === "F2") {
      event.preventDefault();
      void rename(row);
      return;
    }
    const step = event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : 0;
    if (!step || event.altKey || event.metaKey || event.ctrlKey || event.shiftKey) return;
    const next = displayed[displayed.indexOf(row) + step];
    if (!next) return;
    event.preventDefault();
    rowElement(next.area)?.focus();
  }
</script>

<section class="tasks" aria-label={m.desk_tasks()}>
  <div class="heading">
    <button
      class="toggle"
      type="button"
      aria-expanded={!collapsed}
      onclick={() => {
        collapsed = !collapsed;
        if (collapsed) {
          pointerInside = rowFocused = false;
          holdOrder();
        }
      }}
    >
      {m.desk_tasks()}
      <Icon icon={ArrowDown01Icon} size={12} />
    </button>
    <span class="new" class:empty={rows.length === 0}>
      <IconButton
        icon={Add01Icon}
        size={14}
        buttonSize={24}
        label={m.desk_task_new()}
        onclick={onnew}
      />
    </span>
  </div>
  <div
    bind:this={list}
    role="group"
    hidden={collapsed}
    onpointerenter={(event) => {
      if (event.pointerType === "touch") return;
      pointerInside = true;
      holdOrder();
    }}
    onpointerleave={() => {
      pointerInside = false;
      holdOrder();
    }}
    onfocusin={() => {
      rowFocused = true;
      holdOrder();
    }}
    onfocusout={(event) => {
      rowFocused =
        event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget);
      holdOrder();
    }}
  >
    {#each displayed as row (row.area)}
      {@const state = taskStateLabel[row.state]()}
      {@const label = `${row.title}, ${state}`}
      {@const due = taskDue(row.due, now)}
      {#if editing === row.area}
        <input
          class="task-rename"
          data-motion-key={row.area}
          aria-label={m.desk_task_rename()}
          bind:this={editor}
          bind:value={draft}
          onblur={() => finish(row.area, true, false)}
          onkeydown={(event) => {
            if (isComposing(event) || !["Enter", "Escape"].includes(event.key)) return;
            event.preventDefault();
            finish(row.area, event.key === "Enter", true);
          }}
        />
      {:else}
        <ContextMenu.Root>
          <ContextMenu.Trigger>
            {#snippet child({ props })}
              <button
                {...props}
                class="task-row"
                type="button"
                data-task-row={row.area}
                data-motion-key={row.area}
                data-done={row.state === "done" || undefined}
                aria-current={current === row.area ? "true" : undefined}
                aria-label={label}
                title={label}
                onclick={(event) => onopen(row.area, event.currentTarget.getBoundingClientRect())}
                onkeydown={(event) => keydown(event, row)}
              >
                <span class="task-plate" aria-hidden="true"></span>
                <TaskState state={row.state} />
                <span class="title">{row.title}</span>
                <AgentStack agents={row.agents} />
                {#if due}<span class="due" class:late={due.late}>{due.text}</span>{/if}
              </button>
            {/snippet}
          </ContextMenu.Trigger>
          <ContextMenu.Portal>
            <ContextMenu.Content class="ui-menu" data-menu-material="opaque" collisionPadding={8}>
              <ContextMenu.Item class="ui-menu-item" onSelect={() => void rename(row)}>
                {m.desk_task_rename()}
              </ContextMenu.Item>
              <ContextMenu.Item
                class="ui-menu-item"
                onSelect={() => oncomplete(row.area, row.state !== "done")}
              >
                {row.state === "done" ? m.desk_task_reopen() : m.desk_task_mark_done()}
              </ContextMenu.Item>
              <ContextMenu.Item
                class="ui-menu-item"
                onSelect={() => onwaiting(row.area, row.state !== "waiting")}
              >
                {row.state === "waiting" ? m.desk_task_back_todo() : m.desk_task_waiting()}
              </ContextMenu.Item>
              <ContextMenu.Item class="ui-menu-item" onSelect={() => onremove(row.area)}>
                {m.desk_task_remove()}
              </ContextMenu.Item>
            </ContextMenu.Content>
          </ContextMenu.Portal>
        </ContextMenu.Root>
      {/if}
    {:else}
      <button class="task-row empty-row" type="button" onclick={onnew}>
        <Icon icon={Add01Icon} size={14} />
        {m.desk_task_new()}
      </button>
    {/each}
  </div>
</section>

<style>
  .tasks {
    padding-inline: var(--sidebar-inset);
  }

  .heading {
    display: flex;
    align-items: center;
    block-size: 28px;
    padding-inline: 8px 2px;
  }

  .toggle {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 4px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--color-muted);
    text-align: start;
    font-size: var(--text-caption);
    font-weight: 600;
  }

  .toggle :global(svg),
  .new:not(.empty) {
    opacity: 0;
  }

  .toggle[aria-expanded="false"] :global(svg) {
    rotate: -90deg;
  }

  .heading:is(:hover, :focus-within) :is(.toggle :global(svg), .new) {
    opacity: 1;
  }

  .task-row,
  .task-rename {
    display: flex;
    align-items: center;
    gap: 8px;
    inline-size: 100%;
    block-size: var(--row-sidebar);
    padding-inline: 8px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    text-align: start;
    font-size: var(--text-body);
  }

  .task-row {
    --stack-ring: var(--color-canvas);

    position: relative;
    isolation: isolate;
    color: var(--color-text);
  }

  .task-plate {
    position: absolute;
    z-index: -1;
    inset: 0;
    border-radius: inherit;
    background: var(--row-active);
    opacity: 0;
    pointer-events: none;
  }

  .task-row:hover {
    --stack-ring: var(--row-hover);

    background: var(--row-hover);
  }

  .task-row[aria-current] {
    --stack-ring: var(--row-active);

    background: var(--row-active);
    font-weight: 600;
  }

  .task-row[data-done]:not([aria-current]) {
    opacity: 0.6;
  }

  :is(.task-row, .task-rename, .toggle):focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .title {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .due {
    flex: none;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .due.late {
    color: var(--color-danger);
  }

  .empty-row {
    color: var(--color-faint);
  }
</style>
