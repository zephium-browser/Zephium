<script lang="ts">
  import type { IconSvgElement } from "@hugeicons/svelte";
  import {
    ArrangeIcon,
    Calendar03Icon,
    Cancel01Icon,
    CheckListIcon,
    Cursor01Icon,
    HandIcon,
    StickyNote03Icon,
    MinusSignSquareIcon,
    GridTableIcon,
  } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import KeyHint from "$shared/ui/KeyHint";
  import * as m from "$shared/i18n/messages";
  import type { DeskElementKind } from "$domain/desks";

  let {
    mode,
    chosen = 0,
    removable = false,
    tidyable = false,
    busy = false,
    onprimarywidth,
    onmode,
    onadd,
    ontidy,
    onremove,
    onclear,
  }: {
    mode: "move" | "select";
    /** How many things are selected. */
    chosen?: number;
    /** Every selected thing is one the person put on the desk, and can be taken off it. */
    removable?: boolean;
    /** Something in view of Tidy stands where the person put it. */
    tidyable?: boolean;
    busy?: boolean;
    onprimarywidth: (width: number, rtl: boolean) => void;
    onmode: (mode: "move" | "select") => void;
    onadd: (kind: DeskElementKind) => void;
    ontidy: () => void;
    onremove: () => void;
    onclear: () => void;
  } = $props();

  const MODES = [
    { mode: "move", icon: HandIcon, label: m.desk_tool_move, key: "H" },
    { mode: "select", icon: Cursor01Icon, label: m.desk_tool_select, key: "V" },
  ] as const;
  const ADDS: { kind: DeskElementKind; icon: IconSvgElement; label: () => string; key: string }[] =
    [
      { kind: "note", icon: StickyNote03Icon, label: m.desk_add_note, key: "N" },
      { kind: "checklist", icon: CheckListIcon, label: m.desk_add_checklist, key: "L" },
      { kind: "table", icon: GridTableIcon, label: m.desk_add_table, key: "T" },
      { kind: "calendar", icon: Calendar03Icon, label: m.desk_add_calendar, key: "C" },
    ];

  let bar = $state<HTMLElement>();
  let primary = $state<HTMLElement>();
  $effect(() => {
    void m.desk_tools();
    if (bar && primary)
      onprimarywidth(primary.offsetWidth, getComputedStyle(bar).direction === "rtl");
  });
  // One stop for the whole bar; the arrows go along it.
  function rove(event: KeyboardEvent) {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    const all = [...(bar?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    if (at < 0) return;
    event.preventDefault();
    const rtl = getComputedStyle(bar!).direction === "rtl";
    const step = (event.key === "ArrowRight") !== rtl ? 1 : -1;
    all[(at + step + all.length) % all.length]?.focus();
  }

  // The bar's keys, wherever nothing is being written.
  function keys(event: KeyboardEvent) {
    if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) return;
    const target = event.target instanceof HTMLElement ? event.target : null;
    if (target?.closest("input, textarea, select, [contenteditable], [role='dialog']")) return;
    if (event.key === "Escape" && chosen > 0) {
      event.preventDefault();
      return onclear();
    }
    const key = event.key.toUpperCase();
    const to = MODES.find((one) => one.key === key);
    const add = ADDS.find((one) => one.key === key);
    if (to) onmode(to.mode);
    else if (add && !busy) onadd(add.kind);
    else return;
    event.preventDefault();
  }
</script>

<svelte:window onkeydown={keys} />

{#snippet tool(
  icon: IconSvgElement,
  label: string,
  key: string | null,
  onclick: () => void,
  pressed?: boolean,
  disabled = false,
)}
  <button
    type="button"
    class="tool"
    aria-label={label}
    aria-pressed={pressed}
    aria-keyshortcuts={key ?? undefined}
    {disabled}
    {onclick}
  >
    <Icon {icon} size={18} strokeWidth={1.6} />
    <span class="hint" aria-hidden="true"
      >{label}{#if key}<KeyHint keys={[key]} />{/if}</span
    >
  </button>
{/snippet}

<div
  class="desk-tools"
  role="toolbar"
  tabindex="-1"
  aria-label={m.desk_tools()}
  bind:this={bar}
  onkeydown={rove}
>
  <div class="primary" bind:this={primary}>
    <div class="modes" data-mode={mode}>
      <span class="thumb" aria-hidden="true"></span>
      {#each MODES as one (one.mode)}{@render tool(
          one.icon,
          one.label(),
          one.key,
          () => onmode(one.mode),
          mode === one.mode,
        )}{/each}
    </div>
    <span class="rule" aria-hidden="true"></span>
    {#each ADDS as one (one.kind)}{@render tool(
        one.icon,
        one.label(),
        one.key,
        () => onadd(one.kind),
        undefined,
        busy,
      )}{/each}
  </div>
  {#if chosen > 0 || tidyable}
    <div class="actions">
      <span class="rule" aria-hidden="true"></span>
      {#if chosen > 0}
        <span class="chosen" role="status">{m.desk_chosen({ count: chosen })}</span>
        {#if tidyable}{@render tool(ArrangeIcon, m.desk_tool_tidy(), null, ontidy)}{/if}
        {#if removable}{@render tool(
            MinusSignSquareIcon,
            m.desk_tool_remove(),
            null,
            onremove,
          )}{/if}
        {@render tool(Cancel01Icon, m.desk_tool_clear(), "Esc", onclear)}
      {:else}
        {@render tool(ArrangeIcon, m.desk_tool_tidy_hint(), null, ontidy)}
      {/if}
    </div>
  {/if}
</div>

<style>
  .desk-tools {
    display: flex;
    align-items: center;
    min-inline-size: 0;
    block-size: 100%;
    outline: none;
  }

  .primary,
  .actions {
    display: flex;
    align-items: center;
    gap: 2px;
  }

  .primary {
    flex: none;
    padding-inline: 6px;
  }

  .actions {
    min-inline-size: 0;
    padding-inline-end: 6px;
  }

  .modes {
    position: relative;
    display: flex;
    gap: 2px;
  }

  /* The mode in use: a plate of the window's own fill that slides between the two. */
  .thumb {
    position: absolute;
    inset-block: 0;
    inset-inline-start: 0;
    inline-size: 36px;
    border-radius: var(--radius-control-compact);
    background: var(--color-fill-active);
    transition: translate var(--motion-base) var(--ease-spring);
  }

  .modes[data-mode="select"] .thumb {
    translate: 38px 0;
  }

  :global([dir="rtl"]) .modes[data-mode="select"] .thumb {
    translate: -38px 0;
  }

  .tool {
    position: relative;
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 36px;
    block-size: 36px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .tool:disabled {
    color: var(--color-faint);
  }

  .tool:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .tool:hover:not(:disabled) {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .tool[aria-pressed="true"],
  .tool[aria-pressed="true"]:hover {
    background: transparent;
    color: var(--color-text);
  }

  .rule {
    flex: none;
    inline-size: 1px;
    block-size: 18px;
    margin-inline: 6px;
    background: var(--color-border-strong);
  }

  .chosen {
    min-inline-size: 0;
    overflow: hidden;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    font-weight: 550;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  /* What a tool is and its key, once the pointer has rested on it. */
  .hint {
    position: absolute;
    z-index: 1;
    inset-block-end: calc(100% + 12px);
    inset-inline-start: 50%;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 5px 6px 5px 10px;
    border-radius: var(--radius-control-compact);
    background: var(--color-float);
    box-shadow: var(--shadow-menu);
    color: var(--color-text);
    font-size: var(--text-label);
    font-weight: 500;
    white-space: nowrap;
    opacity: 0;
    pointer-events: none;
    translate: -50% 3px;
    transition:
      opacity var(--motion-fast) var(--ease-exit),
      translate var(--motion-fast) var(--ease-exit);
  }

  .tool:focus-visible .hint,
  .tool:hover:not(:disabled) .hint {
    opacity: 1;
    translate: -50% 0;
    transition:
      opacity var(--motion-base) var(--ease-out) 450ms,
      translate var(--motion-base) var(--ease-out) 450ms;
  }

  @media (prefers-reduced-motion: reduce) {
    .thumb,
    .tool,
    .hint {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .desk-tools .modes .thumb,
  :global(:root[data-reduce-motion="true"]) .desk-tools .tool,
  :global(:root[data-reduce-motion="true"]) .desk-tools .tool .hint {
    transition: none;
  }

  @media (forced-colors: active) {
    .thumb {
      outline: 2px solid Highlight;
    }
  }
</style>
