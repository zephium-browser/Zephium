<script lang="ts" module>
  // Rows past the first screenful share the last beat anyway; leaving them
  // out of the entrance keeps launch from animating hundreds of layers.
  const CASCADE_ROWS = 15;
</script>

<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import { tabFallbackIcon } from "../lib/tab-icon";
  import type { TabView } from "$shared/ipc/bindings";
  import FavIcon from "$shared/ui/FavIcon";
  import { favicons } from "$domain/favicons";
  import Icon from "$shared/ui/Icon";
  import CaptureControl from "$shared/ui/CaptureControl";
  import AudioControl from "$shared/ui/AudioControl";
  import { tabs } from "$domain/tabs";
  import { closeOnMiddleClick } from "../lib/middle-click";

  let {
    cascade = 0,
    tab,
    active,
    grouped = false,
    selected = false,
    multiSelecting = false,
    depth = 0,
    closable = true,
    class: className = "",
    splitCandidate,
    onSelect,
    onClose,
    onContextMenu,
    onPointerDown,
    onPointerMove,
    onPointerUp,
    onPointerCancel,
  }: {
    /** This row's place in the launch cascade. */
    cascade?: number;
    tab: TabView;
    active: boolean;
    grouped?: boolean;
    selected?: boolean;
    multiSelecting?: boolean;
    depth?: number;
    closable?: boolean;
    class?: string;
    splitCandidate: boolean;
    onSelect: (id: string, event: MouseEvent) => void;
    onClose: (id: string) => void;
    onContextMenu: (event: MouseEvent, tab: TabView) => void;
    onPointerDown: (event: PointerEvent, tab: TabView) => void;
    onPointerMove: (event: PointerEvent) => void;
    onPointerUp: (event: PointerEvent) => void;
    onPointerCancel: (event: PointerEvent) => void;
  } = $props();

  function closeTab(event: MouseEvent) {
    event.stopPropagation();
    onClose(tab.id);
  }

  // A tab with no page yet is a different thing from a page whose site simply
  // supplies no icon, and the row should say which.
  let fallback = $derived(tabFallbackIcon(tab.content));
  let indent = $derived(grouped ? 8 : 8 + Math.min(depth, 8) * 13);
  let split = $derived(tabs.splitMembership(tab));
  let splitCells = $derived(split ? Array.from({ length: split.count }, (_, cell) => cell) : []);
</script>

<li
  data-motion-key={`tab:${tab.id}`}
  data-plate
  data-zephium-tab-id={tab.id}
  data-zephium-tab-url={tab.url ?? ""}
  data-zephium-projection-revision={tab.projection_revision}
  data-audio-host
  class={["browse-tab", grouped && "browse-tab-grouped", className]}
  data-selected={active}
  data-multi-selected={selected || undefined}
  data-split={split ? split.count : undefined}
  data-split-candidate={splitCandidate}
  data-split-sibling={split ? !split.focused : undefined}
  data-cascade={cascade < CASCADE_ROWS || undefined}
  style:--cascade={cascade}
>
  <button
    type="button"
    class="tab-open"
    style:padding-inline-start={`${indent}px`}
    aria-current={active ? "page" : undefined}
    aria-pressed={multiSelecting ? selected : undefined}
    aria-label={tab.title || m.untitled_tab()}
    oncontextmenu={(event) => onContextMenu(event, tab)}
    onpointerdown={(event) => onPointerDown(event, tab)}
    onpointermove={onPointerMove}
    onpointerup={onPointerUp}
    onpointercancel={onPointerCancel}
    onclick={(event) => onSelect(tab.id, event)}
    {...closable ? closeOnMiddleClick(() => onClose(tab.id)) : {}}
  >
    <FavIcon
      image={favicons.image(tab.icon)}
      tone={favicons.tone(tab.icon)}
      loading={tab.loading}
      size={16}
      lit={active}
      {fallback}
      notched={!!tab.audio}
    />
    {#if split}
      <span
        class="tab-split"
        data-split-focused={split.focused}
        data-split-index={split.index}
        data-split-count={split.count}
        role="img"
        aria-label={`Split view (${split.index + 1} of ${split.count})`}
        title={`Split view (${split.index + 1} of ${split.count})`}
      >
        <svg viewBox="0 0 14 12" width="13" height="11" aria-hidden="true" focusable="false">
          <rect
            x="0.75"
            y="1.25"
            width="12.5"
            height="9.5"
            rx="2"
            fill="none"
            stroke="currentColor"
            stroke-width="1.2"
          />
          {#each splitCells as cell (cell)}
            <rect
              class="tab-split-cell"
              data-active={cell === split.index}
              x={1.6 + cell * (10.8 / split.count)}
              y="2.1"
              width={10.8 / split.count - 0.7}
              height="7.8"
              rx="1"
              fill="currentColor"
              fill-opacity={cell === split.index ? 1 : 0.35}
            />
          {/each}
        </svg>
      </span>
    {/if}
    <span data-zephium-tab-label class="tab-label">{tab.title}</span>
  </button>
  {#if tab.audio}
    <AudioControl
      audio={tab.audio}
      size={16}
      offset={indent}
      onToggle={(muted) => void tabs.setMuted(tab.id, muted)}
    />
  {/if}
  {#if tab.capture}
    <span class="tab-status" style:margin-inline-end={closable ? "28px" : "4px"}>
      <CaptureControl
        site={tab.url ?? tab.title}
        capture={tab.capture}
        onOpen={(x, y) => tabs.openMediaMenu(tab.id, x, y)}
      />
    </span>
  {/if}
  {#if closable}
    <button
      type="button"
      aria-label={m.close_named_tab({ title: tab.title || m.untitled_tab() })}
      title={m.close_tab()}
      class="tab-close"
      onclick={closeTab}
    >
      <Icon icon={Cancel01Icon} size={12} />
    </button>
  {/if}
</li>

<style>
  /*
    The close control is absolutely positioned rather than reserved in the
    layout. Reserving it cost 28px of every row permanently to a button that
    is invisible until hover, which at 240px is the difference between a
    readable title and one that dies mid-word.
  */
  .browse-tab {
    position: relative;
    display: flex;
    align-items: center;
    height: var(--row-sidebar);
    border-radius: var(--radius-row);
    color: var(--color-label-secondary);
    font-size: var(--sidebar-row-text);
    font-weight: var(--sidebar-row-weight);
    letter-spacing: -0.005em;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      box-shadow var(--motion-fast) var(--ease-out),
      color var(--motion-base) var(--ease-out);
  }

  .browse-tab-grouped {
    border-radius: 0;
  }

  .browse-tab:not([data-selected="true"]):hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  /* Only the current tab is fully lit, and it is the one row genuinely above
     the column. The rest sit a step back so the list reads as one surface. */
  .browse-tab[data-selected="true"] {
    background: var(--row-active);
    color: var(--color-row-current, var(--color-text));
    font-weight: var(--sidebar-row-weight-current);
  }

  .browse-tab[data-selected="true"]:not(.browse-tab-grouped) {
    box-shadow: var(--row-rim);
  }

  .browse-tab[data-split-candidate="true"] {
    box-shadow: inset 0 0 0 1px var(--color-accent);
  }

  /* A sibling of the focused pane hints at its pairing on hover only. */
  .browse-tab[data-split-sibling="true"]:not([data-selected="true"]):hover {
    background: color-mix(in srgb, var(--color-accent) 8%, transparent);
  }

  /* Icon-only split membership glyph: the focused pane's tab carries the
     accent, siblings stay muted; the active cell marks its slot. */
  .tab-split {
    display: inline-flex;
    flex: none;
    align-items: center;
    color: var(--color-faint);
  }

  .tab-split[data-split-focused="true"] {
    color: var(--color-accent);
  }

  .browse-tab[data-multi-selected="true"],
  .browse-tab[data-multi-selected="true"]:hover {
    background: color-mix(in srgb, var(--color-accent) 16%, var(--row-active));
    box-shadow: inset 0 0 0 1px var(--color-accent);
    color: var(--color-text);
  }

  .browse-tab[data-multi-selected="true"][data-selected="true"] {
    box-shadow: inset 0 0 0 2px var(--color-accent);
  }

  .tab-open {
    display: flex;
    flex: 1;
    align-items: center;
    align-self: stretch;
    gap: 10px;
    min-width: 0;
    padding-inline-end: 4px;
    border: 0;
    border-radius: inherit;
    background: transparent;
    color: inherit;
    font: inherit;
    text-align: start;
    cursor: default;
  }

  /* The ring sits inside the row: outside it, it would collide with the
     rows above and below at a 4px gap. */
  .tab-open:focus-visible {
    outline-offset: -2px;
  }

  /*
    A title clipped with an ellipsis reads as a failure; the same title
    dissolving into the row's edge reads as a deliberate edge. The fade is
    always applied — on a short title the gradient falls past the last glyph,
    so it costs nothing and needs no overflow measurement.
  */
  .tab-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    mask-image: var(--mask-fade-end);
  }

  .tab-label:dir(rtl) {
    mask-image: var(--mask-fade-end-rtl);
  }

  /* While the close control shows, the title dissolves before it rather than
     running underneath it. */
  .browse-tab:is(:hover, :focus-within) .tab-label,
  :global([data-close-buttons="always"]) .browse-tab:has(.tab-close) .tab-label {
    margin-inline-end: 22px;
  }

  .browse-tab[data-split] .tab-open .tab-label {
    display: none;
  }

  .browse-tab[data-split]:is(:hover, :focus-within) .tab-label,
  :global([data-close-buttons="always"]) .browse-tab[data-split] .tab-label {
    margin-inline-end: 0;
  }

  .tab-status {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
  }

  .tab-close {
    position: absolute;
    inset-inline-end: 5px;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 21px;
    height: 21px;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-faint);
    opacity: 0;
    cursor: default;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .tab-close:hover {
    background: var(--row-pressed);
    color: var(--color-text);
  }

  :global([data-close-buttons="always"]) .tab-close,
  .tab-close:focus-visible {
    opacity: 1;
  }

  .browse-tab:hover .tab-close {
    opacity: 1;
  }

  /* A split cell is a compact slot: only the favicon and one trailing
     control live in it. The split glyph and the close button share that
     exact trailing slot, so hovering swaps them without shifting anything. */
  .browse-tab[data-split] .tab-open {
    gap: 0;
    padding-inline: 8px 22px;
  }

  .browse-tab[data-split] .tab-split {
    position: absolute;
    inset-block-start: 50%;
    inset-inline-end: 4px;
    justify-content: center;
    width: 18px;
    translate: 0 -50%;
    pointer-events: none;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .browse-tab[data-split] .tab-close {
    inset-block-start: 50%;
    inset-inline-end: 4px;
    width: 18px;
    height: 18px;
    translate: 0 -50%;
    pointer-events: none;
  }

  .browse-tab[data-split]:is(:hover, :focus-within) .tab-split,
  :global([data-close-buttons="always"]) .browse-tab[data-split] .tab-split {
    opacity: 0;
  }

  .browse-tab[data-split]:is(:hover, :focus-within) .tab-close,
  :global([data-close-buttons="always"]) .browse-tab[data-split] .tab-close {
    opacity: 1;
    pointer-events: auto;
  }

  @media (forced-colors: active) {
    .browse-tab[data-multi-selected="true"] {
      outline: 2px solid Highlight;
      outline-offset: -2px;
    }

    .tab-label {
      mask-image: none;
    }
  }
</style>
