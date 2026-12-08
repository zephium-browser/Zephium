<script lang="ts">
  import type { Snippet } from "svelte";
  import { onMount } from "svelte";
  import type { PanelHostProps } from "./tool-views";
  import { tools } from "../components/tool-views";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import SegmentedControl from "$shared/ui/SegmentedControl";
  import Disclosure from "$shared/ui/Disclosure";
  import type { MenuEntry } from "$shared/ui/Menu";
  import {
    Add01Icon,
    ArrowExpand01Icon,
    ArrowShrink02Icon,
    Cancel01Icon,
    FullScreenIcon,
    MoreHorizontalIcon,
    Search01Icon,
  } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { isComposing } from "$shared/lib/keyboard";
  import { parkCaret } from "$shared/lib/parked-caret";
  import "./tools.css";
  let {
    tool,
    state: draft,
    edit,
    onclose,
    searchLabel,
    searchOpen = true,
    searchFocus = true,
    onsearchdismiss,
    onsearchidle,
    heading,
    filters,
    actions,
    canCompose = false,
    marked = true,
    onexpand,
    sheet,
    more = [],
    moreLabel,
    onmore,
    caption = true,
    scrolls = true,
    children,
    footer,
  }: PanelHostProps & {
    searchLabel?: string;
    /** False keeps the search field out of the frame until it is asked for, so
     *  a tool that rarely needs it does not spend a band on it. */
    searchOpen?: boolean;
    /** False where the field is always shown, so opening the tool does not pull
     *  focus away from wherever the reader already is. */
    searchFocus?: boolean;
    onsearchdismiss?: () => void;
    /** The field was left empty: a tool that opened it on request may fold it away. */
    onsearchidle?: () => void;
    /** Replaces the tool's name, for a tool whose title is also a control. */
    heading?: Snippet;
    filters?: { value: string; label: string }[];
    /** Tool-specific header controls, placed before the shared ones. */
    actions?: Snippet;
    canCompose?: boolean;
    /** The tool's glyph before its title. */
    marked?: boolean;
    /** Opens the tool as a page of its own, where it has one. */
    onexpand?: () => void;
    /** Grows the panel into a sheet over the main view and folds it back. */
    sheet?: { expanded: boolean; toggle: () => void };
    /** The tool's own entries in its More menu, above opening it as a page
     *  and closing it. */
    more?: MenuEntry[];
    moreLabel?: string;
    onmore?: (id: string) => void;
    /** A finished tool does not describe itself as a layout study. */
    caption?: boolean;
    /** Set false when the view owns a scroller of its own, so the frame does
     *  not nest one inside another and swallow the child's height. */
    scrolls?: boolean;
    children?: Snippet;
    footer?: Snippet;
  } = $props();
  let meta = $derived(tools[tool]);
  let menu = $derived<MenuEntry[]>([
    ...more,
    ...(more.length ? [{ kind: "separator" as const }] : []),
    ...(onexpand
      ? [
          {
            kind: "item" as const,
            id: "frame:expand",
            label: m.tool_open_full(),
            icon: FullScreenIcon,
          },
        ]
      : []),
  ]);
  function chose(id: string) {
    if (id === "frame:expand") onexpand?.();
    else onmore?.(id);
  }
  let content: HTMLElement;
  /** The header earns its hairline once the body has scrolled under it. */
  let scrolled = $state(false);
  // The field only exists while it is open, so mounting it is opening it, and
  // asking for it is asking to type in it.
  const takeFocus = (node: HTMLInputElement) => {
    if (searchFocus) node.focus();
    // A blinking caret keeps WebKit drawing; an idle empty field parks it.
    return { destroy: parkCaret(node) };
  };
  onMount(() => {
    content.scrollTop = draft.scrollTop;
  });
</script>

<section class="shared-tool" data-tool={tool} aria-label={meta.title()}>
  <header
    role="group"
    aria-label={meta.title()}
    class="shared-tool-header"
    data-scrolled={scrolled || undefined}
  >
    {#if marked}<span class="shared-tool-icon"><Icon icon={meta.icon} size={16} /></span>{/if}
    {#if heading}{@render heading()}{:else}<h2>{meta.title()}</h2>{/if}
    {#if actions}{@render actions()}{/if}{#if canCompose}<IconButton
        icon={Add01Icon}
        label={tool === "notes" ? m.tool_add_note() : m.tool_add_task()}
        onclick={() => edit({ composing: !draft.composing })}
      />{/if}{#if menu.length > 0}<Disclosure
        label={moreLabel ?? m.tool_more()}
        menu
        align="end"
        triggerClass="tool-overflow"
        panelClass="tool-more"
      >
        {#snippet trigger()}<Icon icon={MoreHorizontalIcon} size={16} />{/snippet}
        {#each menu as entry, index (index)}{#if entry.kind === "separator"}<div
              class="tool-more-rule"
              role="separator"
            ></div>{:else if entry.kind === "item"}<button
              type="button"
              role="menuitem"
              class="ui-menu-item"
              data-danger={entry.danger || undefined}
              disabled={entry.disabled}
              onclick={() => chose(entry.id)}
              >{#if entry.icon}<span class="ui-menu-icon" aria-hidden="true"
                  ><Icon icon={entry.icon} size={15} /></span
                >{/if}<span>{entry.label}</span></button
            >{/if}{/each}
      </Disclosure>{/if}{#if sheet}<IconButton
        icon={sheet.expanded ? ArrowShrink02Icon : ArrowExpand01Icon}
        label={sheet.expanded ? m.tool_fold() : m.tool_expand()}
        onclick={sheet.toggle}
      />{/if}<IconButton icon={Cancel01Icon} label={m.tool_close()} onclick={onclose} />
  </header>
  {#if (searchLabel && searchOpen) || filters}<div
      class="shared-tool-controls"
      data-tauri-drag-region="false"
    >
      {#if searchLabel && searchOpen}<div class="shared-tool-search">
          <Icon icon={Search01Icon} size={14} /><input
            use:takeFocus
            type="search"
            aria-label={searchLabel}
            placeholder={searchLabel}
            value={draft.query}
            maxlength={1024}
            oninput={(event) => edit({ query: event.currentTarget.value })}
            onblur={(event) => {
              if (!event.currentTarget.value) onsearchidle?.();
            }}
            onkeydown={(event) => {
              if (isComposing(event)) return;
              // An empty field lets Escape through to the host.
              if (event.key !== "Escape" || !onsearchdismiss || !event.currentTarget.value) return;
              event.preventDefault();
              event.stopPropagation();
              onsearchdismiss();
            }}
          />{#if draft.query}<button
              type="button"
              class="shared-tool-clear"
              aria-label={m.tool_search_clear()}
              onclick={(event) => {
                edit({ query: "" });
                event.currentTarget.parentElement?.querySelector("input")?.focus();
              }}><Icon icon={Cancel01Icon} size={10} strokeWidth={2.4} /></button
            >{/if}
        </div>{/if}{#if filters}<SegmentedControl
          label={meta.title()}
          full
          value={draft.filter}
          options={filters}
          onchange={(filter) => edit({ filter })}
        />{/if}
    </div>{/if}
  <div
    class="shared-tool-content"
    class:shared-tool-content-hosted={!scrolls}
    data-tauri-drag-region="false"
    bind:this={content}
    onscroll={() => edit({ scrollTop: content.scrollTop })}
    onscrollcapture={(event) => {
      if (event.target instanceof HTMLElement) scrolled = event.target.scrollTop > 0;
    }}
  >
    {#if children}{@render children()}{:else}<div class="shared-tool-empty">
        <span><Icon icon={meta.icon} size={28} /></span>
        <h3>{meta.empty()}</h3>
        <p>{meta.description()}</p>
      </div>{/if}
  </div>
  {#if footer}{@render footer()}{/if}
  {#if caption}<footer class="shared-tool-caption">{m.tool_preview()}</footer>{/if}
</section>
