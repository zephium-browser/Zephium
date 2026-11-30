<script lang="ts">
  import { getContext } from "svelte";
  import { ArrowDown01Icon, ArrowUp01Icon } from "@hugeicons/core-free-icons";
  import { focusStop } from "$shared/canvas";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "more" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  let item = $derived(data.item);
</script>

<Button
  variant="ghost"
  class={["more", top.arrived(id) && "arrive"]}
  style={`inline-size: ${item.box.width}px; block-size: ${item.box.height}px`}
  {@attach at(id)}
  onclick={() => top.activate(id)}
>
  <span>{item.count ? m.home_more({ count: item.count }) : m.home_fewer()}</span>
  <Icon icon={item.count ? ArrowDown01Icon : ArrowUp01Icon} size={11} />
</Button>
