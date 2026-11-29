<script lang="ts">
  import type { IconSvgElement } from "@hugeicons/svelte";
  import Icon from "$shared/ui/Icon";
  import Morph from "./Morph.svelte";
  import {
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
  import * as m from "$shared/i18n/messages";
  import type { Snippet } from "svelte";

  export type BlockKind = "note" | "checklist" | "table" | "calendar";
  let {
    busy = false,
    view = $bindable("blocks"),
    notes,
    onpick,
  }: {
    busy?: boolean;
    /** What the panel shows: the kinds of block, or the person's notes to put on the canvas. */
    view?: "blocks" | "notes";
    /** The notes list, when notes are on: Note opens it in place instead of making a blank one. */
    notes?: Snippet<[() => void]>;
    onpick: (kind: BlockKind) => void;
  } = $props();
  /** Every block, live or planned, from one list: a new block is one more row. */
  const BLOCKS: { kind: BlockKind | null; icon: IconSvgElement; name: () => string }[] = [
    { kind: "table", icon: Table01Icon, name: m.work_block_table },
    { kind: "checklist", icon: CheckListIcon, name: m.work_block_checklist },
    { kind: "calendar", icon: Calendar03Icon, name: m.work_block_calendar },
    { kind: "note", icon: StickyNote03Icon, name: m.work_block_note },
    { kind: null, icon: ChartColumnIcon, name: m.work_block_chart },
    { kind: null, icon: KanbanIcon, name: m.work_block_board },
    { kind: null, icon: ChartGanttIcon, name: m.work_block_timeline },
    { kind: null, icon: MapIcon, name: m.work_block_map },
    { kind: null, icon: Image01Icon, name: m.work_block_gallery },
    { kind: null, icon: CodeSquareIcon, name: m.work_block_embed },
  ];
  const id = $props.id();
</script>

<!-- Things the person can put on the canvas themselves; the agent fills them when asked. -->
<Morph view={view === "notes" && notes ? "notes" : "blocks"} order={view === "notes" ? 1 : 0}>
  {#if view === "notes" && notes}
    {@render notes(() => (view = "blocks"))}
  {:else}<ul class="blocks" aria-label={m.work_tool_blocks()}>
      {#each BLOCKS as block (block.name)}{@const kind = block.kind}
        <li>
          {#if kind}<button
              type="button"
              class="tile"
              disabled={busy}
              onclick={() => (kind === "note" && notes ? (view = "notes") : onpick(kind))}
            >
              <Icon icon={block.icon} size={20} strokeWidth={1.6} />
              <span class="name">{block.name()}</span>
            </button>
          {:else}<button
              type="button"
              class="tile planned"
              aria-disabled="true"
              aria-describedby={`${id}-soon`}
            >
              <Icon icon={block.icon} size={20} strokeWidth={1.6} />
              <span class="name">{block.name()}</span>
              <span class="soon" aria-hidden="true">{m.work_block_soon()}</span>
            </button>{/if}
        </li>{/each}
    </ul>
    <span class="sr-only" id={`${id}-soon`}>{m.work_block_soon()}</span>{/if}
</Morph>

<style>
  .blocks {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .tile {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    inline-size: 100%;
    block-size: 68px;
    padding: 0 6px;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-label-secondary);
    font: inherit;
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out),
      scale var(--motion-base) var(--ease-spring);
  }

  .name {
    color: var(--color-text);
    font-size: var(--text-label);
    font-weight: 500;
  }

  .tile:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .tile:disabled {
    opacity: 0.45;
  }

  .tile:not(.planned):hover:not(:disabled) {
    background: var(--row-active);
    color: var(--color-text);
  }

  .tile:not(.planned):active:not(:disabled) {
    scale: 0.96;
    transition-duration: var(--motion-instant);
  }

  /* Planned: on the panel so the person sees what is coming, plainly not yet there. */
  .planned > :global(svg),
  .planned .name {
    opacity: 0.4;
  }

  .soon {
    position: absolute;
    inset-block-start: 6px;
    inset-inline-end: 6px;
    padding: 1px 5px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-muted);
    font-size: 10px;
    font-weight: 550;
    line-height: 14px;
  }

  .sr-only {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }

  @media (prefers-reduced-motion: reduce) {
    .tile:not(.planned):active:not(:disabled) {
      scale: 1;
    }
  }
</style>
