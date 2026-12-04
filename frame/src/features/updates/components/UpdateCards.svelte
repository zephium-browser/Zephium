<!--
  The foot of the full-width column: a notice card, then the update waiting
  on a restart as one quiet line, both just above the tools.
-->
<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
  import SidebarCard from "$shared/ui/SidebarCard";
  import * as notices from "../lib/notices.svelte";
  import { PILL_ICON, activatePill, cardView, pillBusy, pillLabel } from "../lib/present";

  let selected = $derived(notices.current());
  let card = $derived(
    selected.card && selected.card.kind !== "welcome" ? cardView(selected.card) : null,
  );
  let pill = $derived(selected.pill);
</script>

{#if card || pill}
  <div class="update-stack" data-under-panel>
    {#if card}
      {#key card.key}<SidebarCard
          title={card.title}
          detail={card.detail}
          items={card.items}
          actions={card.actions}
          dismissLabel={m.update_dismiss()}
          ondismiss={card.dismiss}
          expires={card.expires}
        />{/key}
    {/if}
    {#if pill}
      {@const busy = pillBusy(pill)}
      <button
        type="button"
        class="update-line"
        data-left-row
        aria-busy={busy || undefined}
        disabled={busy}
        onclick={() => {
          if (pill) activatePill(pill);
        }}
      >
        <span class="glyph" data-turning={busy || undefined}
          ><Icon icon={PILL_ICON} size={14} strokeWidth={1.8} /></span
        >
        <span class="words">{pillLabel(pill)}</span>
      </button>
    {/if}
  </div>
{/if}

<style>
  .update-stack {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: 6px;
    margin: 6px var(--sidebar-inset) 0;
  }

  .update-line {
    display: flex;
    align-items: center;
    gap: 10px;
    inline-size: 100%;
    block-size: 30px;
    padding-inline: 10px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-label-secondary);
    font: inherit;
    font-size: var(--sidebar-row-text);
    text-align: start;
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .update-line:disabled {
    color: var(--color-faint);
  }

  .update-line:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .update-line:hover:not(:disabled) {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .glyph {
    display: grid;
    flex: none;
    inline-size: 16px;
    color: var(--color-muted);
    place-items: center;
  }

  .glyph[data-turning] {
    animation: turn 1.4s linear infinite;
  }

  .words {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @keyframes turn {
    to {
      rotate: 360deg;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .update-line {
      transition: none;
    }

    .glyph[data-turning] {
      animation: none;
    }
  }
</style>
