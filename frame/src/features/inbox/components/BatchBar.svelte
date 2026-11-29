<script lang="ts">
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import Button from "$shared/ui/Button";
  import IconButton from "$shared/ui/IconButton";
  import * as m from "$shared/i18n/messages";
  import { optionFor, verbsFor } from "../lib/model";
  import type { InboxTriage } from "../lib/triage.svelte";
  import { optionLabel } from "../lib/words";

  let { triage }: { triage: InboxTriage } = $props();

  let items = $derived(triage.selectedItems);
  let verbs = $derived(verbsFor(items));
  let affirm = $derived(optionFor(items, "affirm"));
  let negate = $derived(optionFor(items, "negate"));
  let working = $state(false);

  async function run(verb: "affirm" | "negate" | "dismiss") {
    if (working) return;
    working = true;
    try {
      await triage.batch(verb, items);
    } finally {
      working = false;
    }
  }
</script>

<div class="bar" role="toolbar" aria-label={m.inbox_selected({ count: items.length })}>
  <span class="count">{m.inbox_selected({ count: items.length })}</span>
  {#if verbs.includes("affirm") && affirm}<Button
      size="compact"
      variant="primary"
      pending={working}
      onclick={() => void run("affirm")}>{optionLabel(affirm.label)}</Button
    >{/if}
  {#if verbs.includes("negate") && negate}<Button
      size="compact"
      disabled={working}
      onclick={() => void run("negate")}>{optionLabel(negate.label)}</Button
    >{/if}
  {#if verbs.includes("dismiss")}<Button
      size="compact"
      variant="ghost"
      disabled={working}
      onclick={() => void run("dismiss")}>{m.inbox_option_dismiss()}</Button
    >{/if}
  <IconButton
    icon={Cancel01Icon}
    label={m.inbox_clear_selection()}
    buttonSize={26}
    size={14}
    onclick={() => triage.selected.clear()}
  />
</div>

<style>
  .bar {
    display: flex;
    flex: none;
    align-items: center;
    gap: 6px;
    margin: 0 8px 8px;
    padding: 6px 6px 6px 12px;
    border-radius: var(--radius-card);
    background: var(--color-float);
    box-shadow: var(--shadow-float);
    animation: bar-in var(--motion-fast) var(--ease-out) both;
  }

  .count {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    color: var(--color-text);
    font-size: var(--text-label);
    font-weight: 550;
    font-variant-numeric: tabular-nums;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @keyframes bar-in {
    from {
      opacity: 0;
      translate: 0 4px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .bar {
      animation: none;
    }
  }
</style>
