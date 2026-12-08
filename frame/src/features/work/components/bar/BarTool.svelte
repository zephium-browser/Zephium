<script lang="ts">
  import { Popover } from "bits-ui";
  import type { Snippet } from "svelte";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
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
    /** Its shortcut, said with its name in the tooltip. */
    keys?: string[];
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
  let host = $state<HTMLElement | null>(null);
  /** The panel stands above the sheet the tool is on, whatever height the field has grown to. */
  const sheet = $derived(host?.closest<HTMLElement>(".surface, [data-island]") ?? undefined);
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

{#snippet mark()}
  {#if glyph}<span class="glyph">{@render glyph()}</span>{:else if icon}{#key icon}<span
        class="glyph"
        class:turned><Icon {icon} size={small ? 16 : 17} strokeWidth={1.6} /></span
      >{/key}{/if}
{/snippet}

{#snippet tool(props: Record<string, unknown>)}
  <IconButton
    {...props}
    {mark}
    {label}
    {text}
    {disabled}
    shape="circle"
    buttonSize={small ? 32 : 34}
    shortcut={keys.length ? keys : undefined}
    tooltipSide="top"
    aria-keyshortcuts={keys.length ? keys.join("+") : undefined}
    class="bar-tool"
    onclick={(props.onclick as ((event: MouseEvent) => void) | undefined) ?? (() => onclick?.())}
  />
{/snippet}

{#snippet menuTool({ props }: { props: Record<string, unknown> })}{@render tool(props)}{/snippet}

<!-- The tool and what it opens hang from the sheet it is on. -->
<span class="host" bind:this={host}>
  {#if entries}
    <Menu
      {label}
      {entries}
      {disabled}
      side="top"
      contentClass="island-menu"
      open={menuOpen}
      returnFocus={() => !open}
      onopenchange={(next) => onmenuchange?.(next)}
      onselect={(id) => onselect?.(id)}
      control={menuTool}
    />
    {#if content}
      <Popover.Root {open} onOpenChange={(next) => onopenchange?.(next)}>
        <Popover.Content
          class={popoverClass}
          side="top"
          align="start"
          customAnchor={sheet ?? host}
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
        {#snippet child({ props })}{@render tool(props)}{/snippet}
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
  {:else}{@render tool({})}{/if}
</span>

<style>
  .host {
    display: contents;
  }

  .glyph {
    display: grid;
    place-items: center;
  }

  .glyph.turned {
    animation: glyph-in var(--motion-base) var(--ease-spring);
  }

  @keyframes glyph-in {
    from {
      opacity: 0;
      transform: scale(0.7) rotate(-12deg);
    }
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
