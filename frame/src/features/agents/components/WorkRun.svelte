<script lang="ts">
  import { ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { AgentItemV1 } from "$shared/ipc/bindings";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import { Shimmer } from "$shared/ui/presence";
  import { workCounts } from "../lib/turns";
  import { workSummary } from "../lib/words";
  import WorkStep from "./WorkStep.svelte";

  let { items, live = false }: { items: readonly AgentItemV1[]; live?: boolean } = $props();
  const SHOWN_LIVE = 5;
  let chosen = $state<boolean | null>(null);
  const open = $derived(chosen ?? false);
  const summary = $derived(workSummary(workCounts(items)));
  const latest = $derived(items.at(-1));
  const recent = $derived(live && !open ? items.slice(-SHOWN_LIVE) : items);
  const hidden = $derived(items.length - recent.length);
</script>

{#if items.length === 1 && !live}
  <WorkStep item={items[0]!} />
{:else}
  <div class="run" class:live class:open>
    <Button variant="ghost" size="compact" aria-expanded={open} onclick={() => (chosen = !open)}>
      <span class="text"
        >{#if live && latest?.status === "running"}<Shimmer
            text={summary}
          />{:else}{summary}{/if}</span
      >
      <span class="chevron" aria-hidden="true"
        ><Icon icon={ArrowRight01Icon} size={12} strokeWidth={2} /></span
      >
    </Button>
    {#if open || live}
      <div class="steps">
        {#if hidden > 0}<span class="earlier"
            ><Button variant="ghost" size="compact" onclick={() => (chosen = true)}
              >{m.agent_work_earlier({ count: hidden })}</Button
            ></span
          >{/if}
        {#each recent as item (item.id)}
          <WorkStep {item} live={live && item === latest} />
        {/each}
      </div>
    {/if}
  </div>
{/if}

<style>
  .run {
    min-inline-size: 0;
  }

  .text {
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .chevron {
    display: grid;
    color: var(--color-faint);
    place-items: center;
    transition: rotate var(--motion-fast) var(--ease-out);
  }

  .open .chevron {
    rotate: 90deg;
  }

  .steps {
    display: grid;
    margin-block-start: 2px;
    margin-inline-start: 14px;
    padding-inline-start: 6px;
    border-inline-start: 1px solid var(--color-border);
  }

  .earlier {
    justify-self: start;
  }

  @media (prefers-reduced-motion: reduce) {
    .chevron {
      transition: none;
    }
  }
</style>
