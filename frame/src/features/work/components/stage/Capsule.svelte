<script module lang="ts">
  export type BlockKind = "note" | "checklist" | "table" | "calendar";
</script>

<script lang="ts">
  import { Popover } from "bits-ui";
  import { tick, type Snippet } from "svelte";
  import { sessions, type SessionAgent } from "$domain/sessions";
  import Icon from "$shared/ui/Icon";
  import SessionMark from "../session/SessionMark.svelte";
  import {
    PlusSignIcon,
    Calendar03Icon,
    ChartColumnIcon,
    ChartGanttIcon,
    CheckListIcon,
    CodeSquareIcon,
    Image01Icon,
    KanbanIcon,
    MapIcon,
    StickyNote03Icon,
    Table01Icon,
  } from "../../lib/icons";
  import type { AttachKind } from "../bar/AttachPanel.svelte";
  import * as m from "$shared/i18n/messages";
  let {
    today,
    zoom,
    busy,
    open = $bindable(false),
    onzoom,
    onnew,
    onblock,
    onagent,
    onkind,
    attach,
    notes,
  }: {
    today: boolean;
    zoom: number;
    busy: boolean;
    open?: boolean;
    onzoom: () => void;
    onnew: () => void;
    onblock: (kind: BlockKind) => void;
    onagent: (agent: SessionAgent | null) => void;
    onkind: (kind: AttachKind) => void;
    attach: Snippet;
    notes: Snippet<[() => void]>;
  } = $props();
  let view = $state<"add" | "content" | "notes">("add"),
    menu: HTMLElement;
  const blocks = [
    ["note", StickyNote03Icon, m.work_block_note],
    ["checklist", CheckListIcon, m.work_block_checklist],
    ["table", Table01Icon, m.work_block_table],
    ["calendar", Calendar03Icon, m.work_block_calendar],
  ] as const;
  const planned = [
    [ChartColumnIcon, m.work_block_chart],
    [KanbanIcon, m.work_block_board],
    [ChartGanttIcon, m.work_block_timeline],
    [MapIcon, m.work_block_map],
    [Image01Icon, m.work_block_gallery],
    [CodeSquareIcon, m.work_block_embed],
  ] as const;
  const content = [
    ["link", m.desk_add_link],
    ["document", m.desk_add_file],
    ["image", m.desk_add_image],
    ["folder", m.desk_add_folder],
    ["tabs", m.desk_add_tab],
  ] as const;
  const agents = [
    ["zephium", m.work_agent_zephium],
    ["claude_code", m.work_agent_claude],
    ["codex", m.work_agent_codex],
    ["gemini", m.work_agent_gemini],
  ] as const;
  function pick(fn: () => void) {
    open = false;
    void tick().then(fn);
  }
  function keys(e: KeyboardEvent) {
    if (!e.key.startsWith("Arrow") || e.target instanceof HTMLInputElement) return;
    const buttons = Array.from(menu.querySelectorAll<HTMLButtonElement>("button:not(:disabled)"));
    const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
    const stride = e.target instanceof Element && e.target.closest(".grid") ? 4 : 1;
    const offset =
      e.key === "ArrowDown"
        ? stride
        : e.key === "ArrowUp"
          ? -stride
          : e.key === "ArrowRight"
            ? 1
            : -1;
    buttons[(current + offset + buttons.length) % buttons.length]?.focus();
    e.preventDefault();
  }
</script>

<div class="capsule">
  <Popover.Root
    bind:open
    onOpenChange={(v) => {
      if (v) view = "add";
    }}
    ><Popover.Trigger class="add"
      ><Icon icon={PlusSignIcon} size={16} />{m.desk_add()}</Popover.Trigger
    ><Popover.Content
      class="add-menu"
      side="top"
      align="center"
      sideOffset={8}
      trapFocus={open}
      preventScroll={false}
      onCloseAutoFocus={(event) => {
        if (
          document.activeElement?.closest("dialog[open], input, textarea, [contenteditable=true]")
        )
          event.preventDefault();
      }}
      onkeydown={keys}
      aria-label={m.desk_add()}
    >
      <div class="menu" bind:this={menu}>
        {#if view === "notes"}{@render notes(
            () => (view = "add"),
          )}{:else if view === "content"}<button onclick={() => (view = "add")}
            >{m.desk_add()}</button
          >{@render attach()}{:else}
          {#if today}<button disabled={busy} onclick={() => pick(onnew)}>{m.desk_task_new()}</button
            >{/if}
          <h3>{m.desk_add_blocks()}</h3>
          <div class="grid">
            {#each blocks as [kind, icon, label] (kind)}<button
                disabled={busy}
                onclick={() => pick(() => onblock(kind))}><Icon {icon} size={20} />{label()}</button
              >{/each}
          </div>
          <div class="planned">
            {#each planned as [icon, label] (label)}<span title={m.desk_soon()}
                ><Icon {icon} size={16} />{label()}</span
              >{/each}
          </div>
          <h3>{m.desk_add_content()}</h3>
          {#each content as [kind, label] (kind)}<button
              disabled={busy}
              onclick={() => {
                onkind(kind);
                view = "content";
              }}>{label()}</button
            >{/each}<button onclick={() => (view = "notes")}>{m.desk_add_notes()}</button>
          <h3>{m.desk_add_agents()}</h3>
          {#each agents as [agent, label] (agent)}<button onclick={() => pick(() => onagent(agent))}
              ><SessionMark {agent} />{label()}{#if agent !== "zephium" && !sessions.source}<small
                  >{m.desk_agent_setup()}</small
                >{/if}</button
            >{/each}
          <button onclick={() => pick(() => onagent(null))}>{m.assist_continue()}</button>{/if}
      </div></Popover.Content
    ></Popover.Root
  >{#if !today}<button class="zoom" title={m.desk_zoom_reset()} onclick={onzoom}
      >{Math.round(zoom * 100)}%</button
    >{/if}
</div>

<style>
  .capsule {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 40px;
    box-sizing: border-box;
    padding: 4px;
    border-radius: var(--radius-capsule);
    background: var(--color-float);
    box-shadow: var(--shadow-float);
    pointer-events: auto;
  }

  .capsule :global(.add),
  .zoom,
  .menu button {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 12px;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: 13px;
    font-weight: 600;
  }

  .zoom {
    font-size: var(--text-label);
    font-variant-numeric: tabular-nums;
  }

  .capsule :global(.add:hover),
  .zoom:hover,
  .menu :where(button:hover) {
    background: var(--row-hover);
  }

  .menu {
    width: 320px;
    max-height: var(--bits-popover-content-available-height, 75vh);
    box-sizing: border-box;
    overflow: auto;
    padding: var(--menu-pad);
    border-radius: var(--radius-menu);
    background: var(--color-menu);
    box-shadow: var(--shadow-menu);
    color: var(--color-text);
  }

  h3 {
    padding: 4px 8px;
    margin: 4px 0;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .menu button {
    width: 100%;
    height: 36px;
    font-weight: 500;
  }

  .grid,
  .planned {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 4px;
  }

  .grid button,
  .planned span {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    height: 64px;
    font-size: 12px;
  }

  .planned {
    grid-template-columns: repeat(6, 1fr);
    opacity: 0.4;
  }

  .planned span {
    height: 40px;
    font-size: var(--text-caption);
  }

  small {
    margin-inline-start: auto;
    color: var(--color-faint);
  }

  .menu button:focus-visible,
  .capsule :global(button:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }
</style>
