<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { InboxIcon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";

  let {
    current = false,
    rail = false,
    onopen,
  }: {
    /** The Inbox is open in the tool panel. */
    current?: boolean;
    rail?: boolean;
    onopen: () => void;
  } = $props();
</script>

<!-- What waits on the person. Its count arrives with the Inbox itself; the
     slot is held now so the name never shifts when it does. -->
{#if rail}
  <button
    type="button"
    class="rail-item inbox-glyph"
    data-plate
    title={m.left_inbox()}
    aria-label={m.left_inbox()}
    aria-pressed={current}
    data-state={current ? "open" : undefined}
    onclick={onopen}
    ><Icon icon={InboxIcon} size={16} /><span class="dot" aria-hidden="true"></span></button
  >
{:else}
  <button
    type="button"
    class="inbox"
    data-current={current || undefined}
    aria-pressed={current}
    onclick={onopen}
  >
    <span class="glyph" aria-hidden="true"><Icon icon={InboxIcon} size={16} /></span>
    <span class="label">{m.left_inbox()}</span>
    <span class="count" aria-hidden="true"></span>
  </button>
{/if}

<style>
  .inbox {
    display: flex;
    flex: none;
    align-items: center;
    gap: 10px;
    inline-size: 100%;
    block-size: var(--row-sidebar);
    padding-inline: 8px 4px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-label-secondary);
    font: inherit;
    font-size: var(--sidebar-row-text);
    font-weight: var(--sidebar-row-weight);
    letter-spacing: -0.005em;
    text-align: start;
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .inbox:hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .inbox:active {
    background: var(--row-pressed);
  }

  .inbox[data-current] {
    background: var(--row-active);
    color: var(--color-text);
    font-weight: var(--sidebar-row-weight-current);
  }

  .inbox:focus-visible {
    outline-offset: -2px;
  }

  .glyph {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 16px;
    color: var(--color-muted);
  }

  .label {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .count {
    flex: none;
    inline-size: 28px;
  }

  .inbox-glyph {
    position: relative;
  }

  .dot {
    position: absolute;
    inset-block-start: 8px;
    inset-inline-end: 8px;
    inline-size: 6px;
    block-size: 6px;
  }

  @media (prefers-reduced-motion: reduce) {
    .inbox {
      transition: none;
    }
  }
</style>
