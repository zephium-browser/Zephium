<script lang="ts">
  import { Shimmer } from "$shared/ui/presence";
  import * as m from "$shared/i18n/messages";
  import type { HomeNode } from "../../lib/layout";

  let { data }: { data: { item: Extract<HomeNode, { kind: "pending" }> } } = $props();
  let item = $derived(data.item);
</script>

<p
  class="pending"
  role="status"
  style:inline-size={`${item.box.width}px`}
  style:block-size={`${item.box.height}px`}
>
  <Shimmer text={m.home_reading_site({ host: item.place.host })} />
</p>

<style>
  /* Where the rest of a site will stand while it is read: the one thinking motion, and nothing drawn yet. */
  .pending {
    box-sizing: border-box;
    display: flex;
    align-items: center;
    margin: 0;
    padding: 0 14px;
    color: var(--color-faint);
    font-size: var(--text-label);

    --shimmer-rest: var(--color-faint);
    --shimmer-lit: var(--color-text);
  }
</style>
