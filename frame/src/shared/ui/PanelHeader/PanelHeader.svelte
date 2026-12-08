<script lang="ts" module>
  import type { IconSvgElement } from "@hugeicons/svelte";
  import type { MenuEntry } from "../Menu/Menu.svelte";

  export type PanelAction = {
    icon: IconSvgElement;
    label: string;
    shortcut?: string | string[];
    disabled?: boolean;
    pressed?: boolean;
    onclick?: (event: MouseEvent) => void;
    /** One action with a few kinds, such as Add: a page, a link or a folder. */
    menu?: { entries: MenuEntry[]; onselect: (id: string) => void };
  };

  export type PanelMenu = {
    label: string;
    entries: MenuEntry[];
    onselect: (id: string) => void;
  };

  export type PanelSearch = {
    label: string;
    value: string;
    oninput: (value: string) => void;
    /** Escape on a field with words in it; an empty field lets Escape through. */
    onescape?: () => void;
    /** Takes the caret when the header mounts. */
    autofocus?: boolean;
    maxlength?: number;
  };
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import {
    ArrowDown01Icon,
    ArrowLeft01Icon,
    Cancel01Icon,
    MoreHorizontalIcon,
    Search01Icon,
  } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { isComposing } from "$shared/lib/keyboard";
  import { parkCaret } from "$shared/lib/parked-caret";
  import Icon from "../Icon/Icon.svelte";
  import IconButton from "../IconButton/IconButton.svelte";
  import type MenuComponent from "../Menu/Menu.svelte";
  import Tooltip from "../Tooltip/Tooltip.svelte";
  import { overflowAllowed } from "./rules";

  let {
    title,
    views,
    primary,
    more,
    onclose,
    closeLabel = m.tool_close(),
    onback,
    backLabel = m.ui_back(),
    search,
    searchRef = $bindable(),
    scrolled = false,
    children,
  }: {
    title: string;
    /** The title opens a menu of the panel's views, marked with a chevron. */
    views?: PanelMenu;
    /** The panel's one primary action, such as New task. */
    primary?: PanelAction;
    /** Everything else; drawn only once there are three real actions in it. */
    more?: PanelMenu;
    onclose?: () => void;
    closeLabel?: string;
    /** Leaves for where the panel came from; takes Close's place at the end. */
    onback?: () => void;
    backLabel?: string;
    /** A real field under the title row, never an icon that opens one. */
    search?: PanelSearch;
    searchRef?: HTMLInputElement;
    /** The body has scrolled under the header, which earns a hairline. */
    scrolled?: boolean;
    /** Under the title row and the field: filters and the like. */
    children?: Snippet;
  } = $props();

  const overflow = $derived(more && overflowAllowed(more.entries) ? more : undefined);
  $effect(() => {
    if (import.meta.env.DEV && more && !overflow)
      console.warn(`PanelHeader "${title}": an overflow menu needs three or more actions.`);
  });

  // The menus load once a header has one, so a tool without menus never pays for them.
  let Menu = $state<typeof MenuComponent | null>(null);
  let asked = false;
  $effect(() => {
    if (asked || !(views || primary?.menu || overflow)) return;
    asked = true;
    void import("../Menu/Menu.svelte").then(
      (module) => (Menu = module.default),
      () => (asked = false),
    );
  });

  const field = (node: HTMLInputElement) => {
    if (search?.autofocus) node.focus();
    // A blinking caret keeps WebKit drawing; an idle empty field parks it.
    return { destroy: parkCaret(node) };
  };
</script>

<header class="ui-panel-header" data-scrolled={scrolled || undefined}>
  <div class="ui-panel-row">
    <h2 class="ui-panel-title">
      {#if views && Menu}<Menu
          label={`${title}, ${views.label}`}
          entries={views.entries}
          side="bottom"
          align="start"
          triggerClass="ui-panel-views"
          onselect={views.onselect}
        >
          {#snippet trigger()}<span class="ui-panel-name">{title}</span><Icon
              icon={ArrowDown01Icon}
              size={13}
              strokeWidth={2}
            />{/snippet}
        </Menu>{:else}<span class="ui-panel-name">{title}</span>{/if}
    </h2>
    <span class="ui-panel-actions">
      {#if primary?.menu && Menu}<Menu
          label={primary.label}
          entries={primary.menu.entries}
          side="bottom"
          align="end"
          triggerClass="ui-panel-more"
          disabled={primary.disabled}
          onselect={primary.menu.onselect}
          tooltip={primary.label}
        >
          {#snippet trigger()}<Icon icon={primary.icon} size={16} />{/snippet}
        </Menu>{:else if primary}<IconButton
          icon={primary.icon}
          label={primary.label}
          shortcut={primary.shortcut}
          disabled={primary.disabled}
          active={primary.pressed}
          onclick={primary.menu ? undefined : primary.onclick}
          pending={!!primary.menu}
          data-panel-primary
        />{/if}
      {#if overflow && Menu}<Menu
          label={overflow.label}
          entries={overflow.entries}
          side="bottom"
          align="end"
          triggerClass="ui-panel-more"
          onselect={overflow.onselect}
          tooltip={overflow.label}
        >
          {#snippet trigger()}<Icon icon={MoreHorizontalIcon} size={16} />{/snippet}
        </Menu>{:else if overflow}<IconButton
          icon={MoreHorizontalIcon}
          label={overflow.label}
          pending
        />{/if}
      {#if onback}<IconButton icon={ArrowLeft01Icon} label={backLabel} onclick={onback} />
      {:else if onclose}<IconButton icon={Cancel01Icon} label={closeLabel} onclick={onclose} />{/if}
    </span>
  </div>
  {#if search}{@const find = search}
    <div class="ui-panel-search" data-tauri-drag-region="false">
      <Icon icon={Search01Icon} size={14} />
      <input
        bind:this={searchRef}
        use:field
        type="search"
        aria-label={find.label}
        placeholder={find.label}
        value={find.value}
        maxlength={find.maxlength ?? 1024}
        autocomplete="off"
        spellcheck="false"
        oninput={(event) => find.oninput(event.currentTarget.value)}
        onkeydown={(event) => {
          if (isComposing(event)) return;
          if (event.key !== "Escape" || !event.currentTarget.value) return;
          event.preventDefault();
          event.stopPropagation();
          if (find.onescape) find.onescape();
          else find.oninput("");
        }}
      />
      {#if find.value}<Tooltip label={m.tool_search_clear()}>
          {#snippet child({ props })}<button
              {...props}
              type="button"
              class="ui-panel-clear"
              aria-label={m.tool_search_clear()}
              onclick={() => {
                find.oninput("");
                searchRef?.focus();
              }}><Icon icon={Cancel01Icon} size={10} strokeWidth={2.4} /></button
            >{/snippet}
        </Tooltip>{/if}
    </div>
  {/if}
  {#if children}<div class="ui-panel-below" data-tauri-drag-region="false">
      {@render children()}
    </div>{/if}
</header>

<style>
  .ui-panel-header {
    display: grid;
    flex: none;
    gap: 2px;
    padding-block-end: 8px;
    color: var(--color-text);
    user-select: none;
    box-shadow: inset 0 -1px 0 transparent;
    transition: box-shadow var(--motion-ui-fast) var(--ease-ui);
  }

  .ui-panel-header[data-scrolled] {
    box-shadow: inset 0 -1px 0 var(--color-border);
  }

  /* Title on the leading edge; at most three controls on the trailing one. */
  .ui-panel-row {
    display: flex;
    align-items: center;
    gap: 2px;
    min-block-size: 44px;
    padding-inline: 16px 10px;
  }

  .ui-panel-title {
    display: flex;
    flex: 1;
    min-inline-size: 0;
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    letter-spacing: -0.01em;
    line-height: 20px;
  }

  .ui-panel-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ui-panel-actions {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    margin-inline-start: auto;
    color: var(--color-muted);
  }

  :global(.ui-panel-views) {
    display: flex;
    align-items: center;
    gap: 4px;
    min-inline-size: 0;
    max-inline-size: 100%;
    block-size: 28px;
    margin-inline-start: -8px;
    padding-inline: 8px 6px;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    letter-spacing: inherit;
    text-align: start;
    cursor: default;
    outline: none;
    transition: background-color var(--motion-ui-fast) var(--ease-ui);
  }

  :global(.ui-panel-views) > :global(svg) {
    flex: none;
    color: var(--color-faint);
  }

  :global(.ui-panel-views:hover),
  :global(.ui-panel-views[data-state="open"]) {
    background: var(--color-fill-hover);
  }

  :global(.ui-panel-views:focus-visible),
  :global(.ui-panel-more:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  :global(.ui-panel-more) {
    display: grid;
    place-items: center;
    flex: none;
    inline-size: 28px;
    block-size: 28px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    cursor: default;
    outline: none;
    transition:
      background-color var(--motion-ui-fast) var(--ease-ui),
      color var(--motion-ui-fast) var(--ease-ui);
  }

  :global(.ui-panel-more:hover),
  :global(.ui-panel-more[data-state="open"]) {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .ui-panel-search {
    display: flex;
    align-items: center;
    gap: 8px;
    box-sizing: border-box;
    block-size: 32px;
    margin-inline: 12px;
    padding-inline: 10px 6px;
    border-radius: var(--radius-field);
    background: var(--color-field);
    color: var(--color-faint);
    transition:
      background-color var(--motion-ui-fast) var(--ease-ui),
      box-shadow var(--motion-ui-fast) var(--ease-ui);
  }

  .ui-panel-search:hover {
    background: var(--color-field-hover);
  }

  .ui-panel-search:focus-within,
  .ui-panel-search:has(:global(input[data-caret-parked])) {
    background: var(--color-field-hover);
    box-shadow: var(--shadow-field-focus);
    color: var(--color-muted);
  }

  .ui-panel-search input {
    flex: 1;
    min-inline-size: 0;
    block-size: 100%;
    padding: 0;
    border: 0;
    outline: none;
    background: none;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    /* stylelint-disable-next-line property-no-vendor-prefix */
    -webkit-user-select: text;
    user-select: text;
  }

  .ui-panel-search input::placeholder {
    color: var(--color-faint);
  }

  .ui-panel-search input::-webkit-search-decoration,
  .ui-panel-search input::-webkit-search-cancel-button {
    appearance: none;
  }

  .ui-panel-clear {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 16px;
    block-size: 16px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-fill-hover);
    color: var(--color-muted);
    cursor: default;
  }

  .ui-panel-clear:hover {
    color: var(--color-text);
  }

  .ui-panel-clear:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 1px;
  }

  .ui-panel-below {
    display: grid;
    gap: 8px;
    padding: 6px 12px 0;
  }

  @media (forced-colors: active) {
    .ui-panel-search {
      border: 1px solid CanvasText;
    }
  }
</style>
