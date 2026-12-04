<script lang="ts">
  import { untrack } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import type { InboxBadge } from "$domain/inbox";
  import { tabs } from "$domain/tabs";
  import * as tools from "$session/tools.svelte";
  import Icon from "$shared/ui/Icon";

  // What waits on the person, as native counts it; read once the column has drawn.
  let badge = $state.raw<InboxBadge | null>(null);
  const owner = $derived(tabs.profile()?.kind === "incognito" ? null : tabs.profile()?.id);
  $effect(() => {
    const profile = owner;
    if (!profile) return;
    return untrack(() => {
      let live = true;
      let heard: InboxBadge | null = null;
      void import("$domain/inbox")
        .then(({ InboxBadge }) => {
          if (!live) return;
          heard = badge = new InboxBadge(profile);
          void heard.start();
        })
        .catch(() => {});
      return () => {
        live = false;
        heard?.dispose();
        badge = null;
      };
    });
  });
  const count = $derived(badge?.value?.needs_you ?? 0);
  const words = $derived(
    count === 1 ? m.shell_needs_you_one() : m.shell_needs_you_many({ count: String(count) }),
  );
  const open = $derived(tools.activeTool() === "inbox");
</script>

{#if count > 0}
  <button
    type="button"
    class="needs-you"
    data-left-row
    data-under-panel
    aria-pressed={open}
    onclick={(event) => tools.toggle("inbox", { opener: event.currentTarget })}
  >
    <span class="words">{words}</span>
    <Icon icon={ArrowRight01Icon} size={12} strokeWidth={2} />
  </button>
{/if}

<style>
  .needs-you {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
    inline-size: 100%;
    block-size: 32px;
    margin-block-start: 6px;
    padding-inline: 10px 9px;
    border: 0;
    border-radius: var(--radius-row);
    background: var(--color-tile);
    box-shadow: var(--shadow-tile);
    color: var(--color-faint);
    font: inherit;
    font-size: var(--sidebar-row-text);
    text-align: start;
    cursor: default;
    animation: needs-in var(--motion-base) var(--ease-out) both;
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  .needs-you:hover,
  .needs-you[aria-pressed="true"] {
    background: var(--color-tile-hover);
  }

  .needs-you:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .words {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    color: var(--color-text);
    font-weight: var(--sidebar-row-weight-current);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @keyframes needs-in {
    from {
      opacity: 0;
      translate: 0 4px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .needs-you {
      animation: none;
      transition: none;
    }
  }
</style>
