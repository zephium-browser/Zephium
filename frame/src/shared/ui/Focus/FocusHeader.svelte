<script lang="ts" module>
  /** The one thing to do with what is open: Open page, Save as note, Make tasks. */
  export type FocusAction = {
    label: string;
    onclick?: () => void;
    disabled?: boolean;
    title?: string;
  };
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import Icon from "$shared/ui/Icon";
  import Button from "$shared/ui/Button";
  import HostGlyph from "$shared/ui/data/Artifact/HostGlyph.svelte";
  let {
    kind,
    title,
    meta = "",
    host = "",
    url = "",
    icon,
    leading,
    whole = false,
    onhost,
    primary,
    actions,
  }: {
    kind: string;
    /** Without one the header is a single line over a view that names itself. */
    title?: string;
    /** One line: date · status, whatever the kind has. */
    meta?: string;
    /** Where it lives, drawn with the site's mark when its owner provides site marks. */
    host?: string;
    url?: string;
    /** The host reads as a quiet link to the thing's own page. */
    onhost?: () => void;
    icon?: IconSvgElement;
    leading?: Snippet;
    /** The title reads whole; otherwise it clamps to two lines. */
    whole?: boolean;
    primary?: FocusAction;
    actions?: Snippet;
  } = $props();
</script>

<header class="focus-header">
  {#if leading || icon}<span class="glyph" aria-hidden="true">
      {#if leading}{@render leading()}{:else if icon}<Icon {icon} size={16} />{/if}
    </span>{/if}
  <div class="titles" class:eyebrow={!title}>
    <p class="kind">{kind}</p>
    {#if title}<h2 class:whole dir="auto">{title}</h2>{/if}
    {#if host || meta}<p class="meta">
        {#if host && onhost}<button
            type="button"
            class="host link"
            title={url || host}
            onclick={onhost}>{host}</button
          >{:else if host}<span class="host"><HostGlyph {host} {url} size={14} />{host}</span>{/if}
        {#if meta}<span class="text" dir="auto">{meta}</span>{/if}
      </p>{/if}
  </div>
  {#if primary || actions}<div class="actions">
      {#if actions}{@render actions()}{/if}
      {#if primary}<Button
          variant="primary"
          size="compact"
          disabled={primary.disabled}
          title={primary.title}
          onclick={primary.onclick}>{primary.label}</Button
        >{/if}
    </div>{/if}
</header>

<style>
  /* Mark, kind, title, where it lives, actions; it stays at the top of the
     well while the body scrolls under it, clear of the view's own controls. */
  .focus-header {
    position: sticky;
    inset-block-start: calc(-1 * var(--focus-pad, 0px));
    z-index: 3;
    display: flex;
    align-items: flex-start;
    gap: 12px;
    margin: calc(-1 * var(--focus-pad, 0px)) calc(-1 * var(--focus-pad, 0px)) 0;
    padding-block: 24px 12px;
    padding-inline: 24px calc(24px + var(--focus-controls, 0px));
    background: var(--color-surface);
    transition: box-shadow var(--motion-fast) var(--ease-out);
  }

  :global([data-focus-scrolled]) .focus-header {
    box-shadow: 0 1px 0 var(--color-border);
  }

  .glyph {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 28px;
    block-size: 28px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    color: var(--color-label-secondary);
    overflow: hidden;
  }

  .titles {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 4px;
    min-inline-size: 0;
  }

  .kind,
  .meta {
    margin: 0;
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 13px;
  }

  .meta {
    display: flex;
    align-items: center;
    gap: 8px;
    min-inline-size: 0;
    color: var(--color-muted);
  }

  /* Kind and where it came from on one line, level with the mark. */
  .titles.eyebrow {
    flex-direction: row;
    align-items: center;
    gap: 8px;
    min-block-size: 28px;
  }

  .eyebrow .kind {
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    font-weight: 600;
  }

  .eyebrow .meta::before {
    color: var(--color-faint);
    content: "·";
  }

  .host {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 6px;
    max-inline-size: 60%;
    overflow: hidden;
    white-space: nowrap;
  }

  .link {
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    text-decoration: underline;
    text-decoration-color: transparent;
    text-underline-offset: 2px;
    cursor: default;
    transition:
      color var(--motion-fast) var(--ease-out),
      text-decoration-color var(--motion-fast) var(--ease-out);
  }

  .link:hover {
    color: var(--color-text);
    text-decoration-color: currentcolor;
  }

  .link:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
    border-radius: var(--radius-inset);
  }

  .text {
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  h2 {
    display: -webkit-box;
    margin: 0;
    font-size: var(--text-page-title);
    font-weight: 600;
    line-height: 1.35;
    overflow: hidden;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  h2.whole {
    display: block;
    white-space: pre-wrap;
  }

  .actions {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
  }
</style>
