<script lang="ts" module>
  // Rows past the first screenful share the last beat anyway; leaving them
  // out of the entrance keeps launch from animating hundreds of layers.
  const CASCADE_ROWS = 15;
</script>

<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import DeskMark from "./DeskMark.svelte";
  import { tabFallbackIcon } from "../lib/tab-icon";
  import type { TabView } from "$shared/ipc/bindings";
  import FavIcon from "$shared/ui/FavIcon";
  import { favicons } from "$domain/favicons";
  import Icon from "$shared/ui/Icon";
  import CaptureControl from "$shared/ui/CaptureControl";
  import AudioControl from "$shared/ui/AudioControl";
  import { tabs } from "$domain/tabs";
  import { deskAgents } from "$domain/desk-agents";
  import { controlledTabs } from "$domain/control";
  import Button from "$shared/ui/Button";
  import { closeOnMiddleClick } from "../lib/middle-click";
  import type { Snippet } from "svelte";
  import type { Branch } from "../lib/desk-tree";
  import BranchLines from "./Branch.svelte";

  let {
    cascade = 0,
    tab,
    active,
    grouped = false,
    selected = false,
    multiSelecting = false,
    depth = 0,
    branch,
    closable = true,
    class: className = "",
    home = false,
    name,
    mark,
    trailing,
    drop,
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
    /** Its place in a desk's tree, which steps it in to its own inset. */
    branch?: Branch;
    closable?: boolean;
    class?: string;
    /** The space's Home: named Home, while its row still carries the tab's own title for native. */
    home?: boolean;
    /** What the desk in front is called, for the space's Home. */
    name?: string;
    /** The desk's own glyph, drawn where Home's mark would be. */
    mark?: Snippet;
    /** Set at the row's end, beside the button that opens it. */
    trailing?: Snippet;
    /** A desk a page dropped on this row moves to. */
    drop?: string;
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
  let indent = $derived(branch ? branch.to + 3 : grouped ? 8 : 8 + Math.min(depth, 8) * 13);
  // A page the agent is using now carries its mark until it lets go.
  let driven = $derived(!home && !!deskAgents.current?.driving.includes(tab.id));
  const client = $derived(home ? null : controlledTabs.client(tab.id));
  const controlled = $derived(client ? m.control_browser_controlled_by({ client }) : null);
  const unlabelled = $derived(home && !controlled);
  let openButton: HTMLButtonElement;
  // The mark is fetched the first time a page is the agent's, so startup never pays for it.
  const loadBadge = () => import("./AgentBadge.svelte");
</script>

<li
  data-motion-key={`tab:${tab.id}`}
  data-plate
  data-zephium-tab-id={tab.id}
  data-zephium-tab-url={tab.url ?? ""}
  data-zephium-projection-revision={tab.projection_revision}
  data-audio-host
  data-desk-drop={drop}
  class={["browse-tab", grouped && "browse-tab-grouped", className]}
  data-selected={active}
  data-controlled={!!controlled || undefined}
  data-multi-selected={selected || undefined}
  data-split-candidate={splitCandidate}
  data-cascade={cascade < CASCADE_ROWS || undefined}
  style:--cascade={cascade}
>
  {#if branch}<BranchLines {branch} />{/if}
  <button
    bind:this={openButton}
    type="button"
    class="tab-open"
    style:padding-inline-start={`${indent}px`}
    aria-current={active ? "page" : undefined}
    aria-pressed={multiSelecting ? selected : undefined}
    aria-label={home
      ? (name ?? m.desk_name())
      : [tab.title || m.untitled_tab(), controlled ?? (driven ? m.agent_driving() : null)]
          .filter(Boolean)
          .join(". ")}
    oncontextmenu={(event) => onContextMenu(event, tab)}
    onpointerdown={(event) => onPointerDown(event, tab)}
    onpointermove={onPointerMove}
    onpointerup={onPointerUp}
    onpointercancel={onPointerCancel}
    onclick={(event) => onSelect(tab.id, event)}
    {...closable ? closeOnMiddleClick(() => onClose(tab.id)) : {}}
  >
    {#if home}<span class="home-mark"
        >{#if mark}{@render mark()}{:else}<DeskMark />{/if}</span
      ><span class="tab-label" aria-hidden="true">{name ?? m.desk_name()}</span>{:else}<span
        class="icon"
        ><FavIcon
          image={favicons.image(tab.icon)}
          tone={favicons.tone(tab.icon)}
          loading={tab.loading}
          size={16}
          lit={active}
          {fallback}
          notched={!!tab.audio}
        />{#if driven}{#await loadBadge() then { default: AgentBadge }}<AgentBadge
              title={m.agent_driving()}
            />{/await}{/if}</span
      >{/if}
    <span class="tab-copy" class:stacked={!!controlled}>
      <span data-zephium-tab-label class="tab-label" class:sr-only={unlabelled}>{tab.title}</span>
      {#if controlled}<span class="tab-control-label" title={controlled}>{controlled}</span>{/if}
    </span>
  </button>
  {#if controlled}
    <div class="tab-takeover">
      <Button
        variant="ghost"
        size="compact"
        disabled={controlledTabs.pending === tab.id}
        onclick={(event) => {
          void controlledTabs.takeOver(tab.id).then((applied) => {
            if (applied) {
              onSelect(tab.id, event);
              openButton?.focus();
            }
          });
        }}>{m.control_browser_take_over()}</Button
      >
      {#if controlledTabs.failed === tab.id}
        <span class="sr-only" role="alert">{m.control_browser_take_over_failed()}</span>
      {/if}
    </div>
  {/if}
  {@render trailing?.()}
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
      color var(--motion-base) var(--ease-out);
  }

  .browse-tab-grouped {
    border-radius: 0;
  }

  .browse-tab[data-controlled] {
    height: calc(var(--row-sidebar) + 10px);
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

  .browse-tab[data-split-candidate="true"] {
    background: color-mix(in srgb, var(--color-accent) 14%, var(--row-hover));
  }

  .browse-tab[data-multi-selected="true"],
  .browse-tab[data-multi-selected="true"]:hover {
    background: color-mix(in srgb, var(--color-accent) 16%, var(--row-active));
    color: var(--color-text);
  }

  .browse-tab[data-multi-selected="true"][data-selected="true"] {
    background: color-mix(in srgb, var(--color-accent) 26%, var(--row-active));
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
    transition: margin-inline-end var(--motion-fast) var(--ease-out);
  }

  .tab-copy {
    display: contents;
  }

  .tab-copy.stacked {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .tab-control-label {
    overflow: hidden;
    color: var(--color-label-secondary);
    font-size: var(--text-caption);
    font-weight: normal;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tab-takeover {
    flex: none;
    margin-inline-end: 4px;
  }

  .browse-tab:has(.tab-close) .tab-takeover {
    margin-inline-end: 28px;
  }

  .icon {
    position: relative;
    display: inline-flex;
    flex: none;
  }

  .home-mark {
    display: grid;
    flex: none;
    place-items: center;
    width: 16px;
    height: 16px;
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
