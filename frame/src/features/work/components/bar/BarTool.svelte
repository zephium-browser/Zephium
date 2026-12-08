<script lang="ts">
  import { Popover } from "bits-ui";
  import type { Snippet } from "svelte";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import Icon from "$shared/ui/Icon";
  import KeyHint from "$shared/ui/KeyHint";
  import Menu, { type MenuEntry } from "$shared/ui/Menu";
  import "$shared/ui/Shine/shine.css";

  let {
    icon,
    label,
    text,
    open = false,
    disabled = false,
    small = false,
    wide = false,
    menu = false,
    keys = [],
    pressed,
    also,
    content,
    glyph,
    entries,
    menuOpen = false,
    onselect,
    onmenuchange,
    onopenchange,
    onclick,
  }: {
    icon?: IconSvgElement;
    label: string;
    /** Its name written beside the icon, for a tool that reads better named. */
    text?: string;
    open?: boolean;
    disabled?: boolean;
    /** The field's own controls: a size down from the bar's tools. */
    small?: boolean;
    wide?: boolean;
    /** A short list of choices: as wide as its rows. */
    menu?: boolean;
    /** Its shortcut, shown with its name while the pointer rests on it. */
    keys?: string[];
    /** A mode it switches on: shown pressed. */
    pressed?: boolean;
    /** What a click turns it into, named in its hint after its own name. */
    also?: { label: string; keys: string[] };
    /** What the tool opens; with `entries`, what a chosen row goes on to open. */
    content?: Snippet;
    /** A mark of its own drawn in place of the icon, such as an agent's. */
    glyph?: Snippet;
    /** The tool opens the shared menu of these rows. */
    entries?: MenuEntry[];
    menuOpen?: boolean;
    onselect?: (id: string) => void;
    onmenuchange?: (open: boolean) => void;
    onopenchange?: (open: boolean) => void;
    onclick?: () => void;
  } = $props();
  let button = $state<HTMLElement | null>(null);
  let anchor = $state<HTMLElement | null>(null);
  /** The panel stands above the sheet the tool is on, whatever height the field has grown to. */
  const sheet = $derived(
    (button ?? anchor)?.closest<HTMLElement>(".surface, [data-island]") ?? undefined,
  );
  /** The icon turns in only when it changes, never as the bar first draws. */
  let turned = $state(false);
  let seen: IconSvgElement | undefined;
  $effect(() => {
    if (seen && seen !== icon) turned = true;
    seen = icon;
  });
  const popoverClass = $derived(
    [
      "work-popover",
      "ui-shine-sheet",
      wide && "work-popover-wide",
      menu && !wide && "work-popover-menu",
    ]
      .filter(Boolean)
      .join(" "),
  );
</script>

{#snippet inner()}
  {#if glyph}<span class="glyph">{@render glyph()}</span>{:else if icon}{#key icon}<span
        class="glyph"
        class:turned><Icon {icon} size={small ? 16 : 17} strokeWidth={1.6} /></span
      >{/key}{/if}
  {#if text}<span class="text">{text}</span>{/if}
  <span class="hint" aria-hidden="true"
    >{label}{#if keys.length}<KeyHint {keys} />{/if}{#if also}<span class="also"
        >{also.label}<KeyHint keys={also.keys} /></span
      >{/if}</span
  >
{/snippet}

{#snippet face(props: Record<string, unknown>)}
  <button
    {...props}
    bind:this={button}
    type="button"
    class="bar-tool"
    class:small
    class:named={!!text}
    class:ui-shine={small}
    class:ui-shine-press={small}
    aria-label={label}
    aria-pressed={pressed}
    aria-keyshortcuts={keys.length ? keys.join("+") : undefined}
    {disabled}
    onclick={content ? (props.onclick as (event: MouseEvent) => void) : onclick}
  >
    {@render inner()}
  </button>
{/snippet}

{#if entries}
  <!-- The shared menu; what a row goes on to open hangs from the same sheet. -->
  <span class="menu-host" bind:this={anchor}>
    <Menu
      {label}
      {entries}
      {disabled}
      side="top"
      triggerClass={text ? "bar-tool named" : "bar-tool"}
      contentClass="island-menu"
      open={menuOpen}
      returnFocus={() => !open}
      onopenchange={(next) => onmenuchange?.(next)}
      onselect={(id) => onselect?.(id)}
      trigger={inner}
    />
  </span>
  {#if content}
    <Popover.Root {open} onOpenChange={(next) => onopenchange?.(next)}>
      <Popover.Content
        class={popoverClass}
        side="top"
        align="start"
        customAnchor={sheet ?? anchor}
        sideOffset={10}
        collisionPadding={12}
        preventScroll={false}
        aria-label={label}
        inert={!open}
      >
        {#if open}{@render content()}{/if}
      </Popover.Content>
    </Popover.Root>
  {/if}
{:else if content}
  <Popover.Root {open} onOpenChange={(next) => onopenchange?.(next)}>
    <Popover.Trigger {disabled}>
      {#snippet child({ props })}{@render face(props)}{/snippet}
    </Popover.Trigger>
    <Popover.Content
      class={popoverClass}
      side="top"
      align="start"
      customAnchor={sheet}
      sideOffset={sheet ? 10 : 12}
      collisionPadding={12}
      preventScroll={false}
      aria-label={label}
      inert={!open}
    >
      {#if open}{@render content()}{/if}
    </Popover.Content>
  </Popover.Root>
{:else}{@render face({})}{/if}

<style>
  .menu-host {
    display: contents;
  }

  /* Global: the shared menu draws its own trigger, which wears the tool's look too. */
  :global(.bar-tool) {
    position: relative;
    display: grid;
    place-items: center;
    flex: none;
    inline-size: 34px;
    block-size: 34px;
    padding: 0;
    border: 0;
    color: var(--color-label-secondary);
    font: inherit;
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out),
      scale var(--motion-base) var(--ease-spring);
  }

  :global(.bar-tool:not(.small)) {
    border-radius: var(--radius-control-compact);
    background: transparent;
  }

  /* Named: the icon and its word, as wide as they are. */
  :global(.bar-tool.named) {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    inline-size: auto;
    padding-inline: 10px 12px;
  }

  .text {
    font-size: var(--text-label);
    font-weight: 500;
    white-space: nowrap;
  }

  .glyph {
    display: grid;
    place-items: center;
  }

  .glyph.turned {
    animation: glyph-in var(--motion-base) var(--ease-spring);
  }

  .also {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding-inline-start: 10px;
    border-inline-start: 1px solid var(--color-border);
    color: var(--color-muted);
  }

  @keyframes glyph-in {
    from {
      opacity: 0;
      transform: scale(0.7) rotate(-12deg);
    }
  }

  :global(.bar-tool[aria-pressed="true"]) {
    background: var(--color-fill-active);
    color: var(--color-text);
  }

  :global(.bar-tool:disabled) {
    color: var(--color-faint);
  }

  /* What the tool is and its key, after the pointer has rested a moment; gone
     at once when it leaves or the tool opens its panel. */
  .hint {
    position: absolute;
    inset-block-end: calc(100% + 10px);
    inset-inline-start: 50%;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 5px 6px 5px 10px;
    border-radius: var(--radius-control-compact);
    background: var(--color-float);
    box-shadow: var(--shadow-menu), var(--shine-top);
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

  :global(.bar-tool:focus-visible:not([data-state="open"])) .hint,
  :global(.bar-tool:hover:not(:disabled, [data-state="open"])) .hint {
    opacity: 1;
    translate: -50% 0;
    transition:
      opacity var(--motion-base) var(--ease-out) 450ms,
      translate var(--motion-base) var(--ease-out) 450ms;
  }

  :global(.bar-tool:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  /* The field's own +: the shine plate, round, the send button's twin across the field. */
  :global(.bar-tool.small) {
    --shine-radius: var(--radius-capsule);

    inline-size: 32px;
    block-size: 32px;
    color: var(--color-label-secondary);
  }

  :global(.bar-tool:not(.small):hover:not(:disabled)),
  :global(.bar-tool:not(.small)[data-state="open"]) {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  :global(.bar-tool.small:hover:not(:disabled)),
  :global(.bar-tool.small[data-state="open"]) {
    color: var(--color-text);
  }

  :global(.bar-tool:not(.small):active:not(:disabled)) {
    scale: 0.94;
    transition-duration: var(--motion-instant);
  }

  /* The island's menu rises from its tool, as wide as its rows. */
  :global(.island-menu) {
    min-inline-size: 188px;
  }

  :global(.work-popover) {
    z-index: 40;
    box-sizing: border-box;
    inline-size: min(380px, calc(100vw - 24px));
    max-block-size: calc(100vh - 120px);
    overflow: auto;
    padding: 8px;
    border-radius: var(--radius-menu);
    background: var(--color-float);
    box-shadow: var(--shadow-menu);
    color: var(--color-text);
    font-size: var(--text-body);
    outline: none;
    transform-origin: var(--bits-floating-transform-origin, bottom);
    animation: work-popover-in var(--motion-slow) var(--ease-smooth);
  }

  :global(.work-popover-menu) {
    inline-size: min(232px, calc(100vw - 24px));
    padding: 6px;
  }

  :global(.work-popover-wide) {
    inline-size: min(460px, calc(100vw - 24px));
  }

  /* A closing panel is inert, so out of reach and out of the tree at once, and
     paints nothing once its exit has run, however long it stays mounted. */
  :global(.work-popover[data-state="closed"]) {
    animation: work-popover-out var(--motion-fast) var(--ease-exit) forwards;
  }

  @keyframes work-popover-in {
    from {
      opacity: 0;
      transform: scale(0.96) translateY(4px);
    }
  }

  @keyframes work-popover-out {
    to {
      visibility: hidden;
      opacity: 0;
      transform: scale(0.99);
    }
  }

  @media (forced-colors: active) {
    :global(.work-popover) {
      border: 1px solid ButtonText;
      backdrop-filter: none;
    }
  }
</style>
