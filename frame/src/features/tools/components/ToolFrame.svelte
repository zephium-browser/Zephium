<script lang="ts">
  import type { Snippet } from "svelte";
  import { onMount } from "svelte";
  import type { PanelHostProps } from "./tool-views";
  import { tools } from "../components/tool-views";
  import Icon from "$shared/ui/Icon";
  import SegmentedControl from "$shared/ui/SegmentedControl";
  import PanelHeader, { type PanelAction, type PanelMenu } from "$shared/ui/PanelHeader";
  import type { MenuEntry } from "$shared/ui/Menu";
  import { Add01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import "./tools.css";
  let {
    tool,
    state: draft,
    edit,
    onclose,
    title,
    views,
    primary,
    canCompose = false,
    searchLabel,
    searchFocus = true,
    onsearchdismiss,
    filters,
    sheet,
    more = [],
    moreLabel,
    onmore,
    onback,
    backLabel,
    caption = true,
    scrolls = true,
    children,
    footer,
  }: PanelHostProps & {
    /** Replaces the tool's name, as a place inside the tool does. */
    title?: string;
    /** The title opens these: the places or views the tool can show. */
    views?: PanelMenu;
    /** The tool's one primary action; New note or New task where it composes. */
    primary?: PanelAction;
    canCompose?: boolean;
    /** A real field under the title, there whenever the tool can be searched. */
    searchLabel?: string;
    /** Opening the tool puts the caret in the field. */
    searchFocus?: boolean;
    onsearchdismiss?: () => void;
    filters?: { value: string; label: string }[];
    /** Grown into a sheet over the main view, the way back is the header's last control. */
    sheet?: { expanded: boolean; toggle: () => void };
    /** The tool's own actions; a menu only once there are three of them. */
    more?: MenuEntry[];
    moreLabel?: string;
    onmore?: (id: string) => void;
    /** Leaves a place inside the tool, such as an open note, for its list. */
    onback?: () => void;
    backLabel?: string;
    /** A finished tool does not describe itself as a layout study. */
    caption?: boolean;
    /** Set false when the view owns a scroller of its own, so the frame does
     *  not nest one inside another and swallow the child's height. */
    scrolls?: boolean;
    children?: Snippet;
    footer?: Snippet;
  } = $props();
  let meta = $derived(tools[tool]);
  const compose = $derived<PanelAction | undefined>(
    primary ??
      (canCompose
        ? {
            icon: Add01Icon,
            label: tool === "notes" ? m.tool_add_note() : m.tool_add_task(),
            onclick: () => edit({ composing: !draft.composing }),
          }
        : undefined),
  );
  const overflow = $derived<PanelMenu | undefined>(
    more.length && onmore
      ? { label: moreLabel ?? m.tool_more(), entries: more, onselect: onmore }
      : undefined,
  );
  const back = $derived(sheet?.expanded ? sheet.toggle : onback);
  const backName = $derived(sheet?.expanded ? m.tool_fold() : backLabel);

  let content: HTMLElement;
  let scrolled = $state(false);
  onMount(() => {
    content.scrollTop = draft.scrollTop;
  });
</script>

{#snippet filterRow()}{#if filters}<SegmentedControl
      label={meta.title()}
      full
      value={draft.filter}
      options={filters}
      onchange={(filter) => edit({ filter })}
    />{/if}{/snippet}

<section class="shared-tool" data-tool={tool} aria-label={meta.title()}>
  <PanelHeader
    title={title ?? meta.title()}
    {views}
    primary={compose}
    more={overflow}
    {onclose}
    onback={back}
    backLabel={backName}
    {scrolled}
    search={searchLabel
      ? {
          label: searchLabel,
          value: draft.query,
          autofocus: searchFocus,
          oninput: (query) => edit({ query }),
          onescape: onsearchdismiss,
        }
      : undefined}
    children={filters ? filterRow : undefined}
  />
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
