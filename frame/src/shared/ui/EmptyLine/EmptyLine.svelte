<script lang="ts">
  import type { IconSvgElement } from "@hugeicons/svelte";
  import Icon from "../Icon/Icon.svelte";
  import KeyHint from "../KeyHint/KeyHint.svelte";

  let {
    text,
    icon,
    action,
  }: {
    /** One line: what is here, or how something comes to be. */
    text: string;
    icon?: IconSvgElement;
    /** The one thing worth doing from here. */
    action?: { label: string; hint?: string[]; onclick: () => void };
  } = $props();
</script>

<!-- An empty place, said quietly where the list would be, with the one way on. -->
<div class="empty-line" role="status">
  {#if icon}<span class="glyph" aria-hidden="true"><Icon {icon} size={20} /></span>{/if}
  <p>{text}</p>
  {#if action}<button type="button" onclick={action.onclick}
      >{action.label}{#if action.hint}<KeyHint keys={action.hint} />{/if}</button
    >{/if}
</div>

<style>
  .empty-line {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    min-block-size: clamp(160px, 36vh, 320px);
    padding: 24px 16px;
    text-align: center;
  }

  .glyph {
    display: grid;
    place-items: center;
    color: var(--color-faint);
  }

  p {
    max-inline-size: 32ch;
    margin: 0;
    color: var(--color-muted);
    font-size: 13px;
    line-height: 18px;
    text-wrap: balance;
  }

  button {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    block-size: 28px;
    margin-block-start: 4px;
    padding-inline: 12px 10px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    font-size: 13px;
    font-weight: 500;
    cursor: default;
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  button:hover {
    background: var(--color-fill-hover);
  }

  button:active {
    background: var(--color-fill-active);
  }

  button:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  @media (prefers-reduced-motion: reduce) {
    button {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) button {
    transition: none;
  }

  @media (forced-colors: active) {
    button {
      border: 1px solid ButtonText;
    }
  }
</style>
