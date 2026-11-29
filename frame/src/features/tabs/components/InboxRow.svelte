<script lang="ts">
  import { untrack } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { InboxIcon } from "@hugeicons/core-free-icons";
  import type { InboxBadge } from "$domain/inbox";
  import { tabs } from "$domain/tabs";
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

  // The counts native carries with each Inbox change; a private window has none.
  // The Inbox's model loads after the column has drawn, never on its first frame.
  let badge = $state.raw<InboxBadge | null>(null);
  const owner = $derived(tabs.profile()?.kind === "incognito" ? null : tabs.profile()?.id);
  $effect(() => {
    const profile = owner;
    if (!profile) return;
    return untrack(() => {
      let live = true;
      let current: InboxBadge | null = null;
      void import("$domain/inbox")
        .then(({ InboxBadge }) => {
          if (!live) return;
          current = new InboxBadge(profile);
          badge = current;
          void current.start();
        })
        .catch(() => {});
      return () => {
        live = false;
        current?.dispose();
        if (badge === current) badge = null;
      };
    });
  });
  const needs = $derived(badge?.value?.needs_you ?? 0);
  const rest = $derived(
    badge?.value ? badge.value.results + badge.value.updates + badge.value.captures : 0,
  );
  const spoken = $derived(
    [
      needs === 1 ? m.inbox_count_needs_one() : needs ? m.inbox_count_needs({ count: needs }) : "",
      rest ? m.inbox_count_waiting({ count: rest }) : "",
    ]
      .filter(Boolean)
      .join(", "),
  );
  const label = $derived(spoken ? m.inbox_row_label({ counts: spoken }) : m.left_inbox());
</script>

<!-- What waits on the person: Needs you tinted, the rest plain, nothing at zero.
     The slot is held so the name never shifts when a count arrives. -->
{#if rail}
  <button
    type="button"
    class="rail-item inbox-glyph"
    data-plate
    title={label}
    aria-label={label}
    aria-pressed={current}
    data-state={current ? "open" : undefined}
    onclick={onopen}
    ><Icon icon={InboxIcon} size={16} /><span
      class="dot"
      data-tone={needs ? "needs" : rest ? "rest" : undefined}
      aria-hidden="true"
    ></span></button
  >
{:else}
  <button
    type="button"
    class="inbox"
    data-current={current || undefined}
    data-idle={needs || rest ? undefined : ""}
    aria-label={label}
    aria-pressed={current}
    onclick={onopen}
  >
    <span class="glyph" aria-hidden="true"><Icon icon={InboxIcon} size={16} /></span>
    <span class="label">{m.left_inbox()}</span>
    <span class="count" aria-hidden="true"
      >{#if needs}{#key needs}<span class="needs">{needs}</span
          >{/key}{/if}{#if rest}{#key rest}<span class="rest">{rest}</span>{/key}{/if}</span
    >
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

  /* At zero the name steps back; something waiting brings it forward. */
  .inbox:not([data-idle]) {
    color: var(--color-text);
  }

  .count {
    display: flex;
    flex: none;
    justify-content: flex-end;
    gap: 6px;
    min-inline-size: 28px;
    padding-inline-end: 4px;
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
  }

  .count > span {
    animation: count-in var(--motion-fast) var(--ease-out) both;
  }

  .needs {
    color: var(--color-accent);
    font-weight: 600;
  }

  .rest {
    color: var(--color-faint);
  }

  @keyframes count-in {
    from {
      opacity: 0;
    }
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
    border-radius: 50%;
  }

  .dot[data-tone="needs"] {
    background: var(--color-accent);
  }

  .dot[data-tone="rest"] {
    background: var(--color-faint);
  }

  @media (prefers-reduced-motion: reduce) {
    .inbox {
      transition: none;
    }

    .count > span {
      animation: none;
    }
  }
</style>
