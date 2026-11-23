<script lang="ts">
  import { getContext } from "svelte";
  import { ArrowDown01Icon, ArrowUp01Icon } from "@hugeicons/core-free-icons";
  import { focusStop } from "$shared/canvas";
  import Icon from "$shared/ui/Icon";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "more" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  let item = $derived(data.item);
</script>

<button
  type="button"
  class="more"
  class:arrive={top.arrived(id)}
  style:inline-size={`${item.box.width}px`}
  style:block-size={`${item.box.height}px`}
  {@attach at(id)}
  onclick={() => top.activate(id)}
>
  <span>{item.count ? m.home_more({ count: item.count }) : m.home_fewer()}</span>
  <Icon icon={item.count ? ArrowDown01Icon : ArrowUp01Icon} size={11} />
</button>

<style>
  /* Quiet words on the ground: the rest is there when it is asked for. */
  .more {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-faint);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .more:hover {
    background: var(--color-fill);
    color: var(--color-muted);
  }
</style>
