<script lang="ts">
  import SiteCard from "./SiteCard.svelte";
  import type { CanvasItem } from "../../lib/canvas-model";
  let props: { item: CanvasItem; selected: boolean; onplay?: () => void } = $props();
</script>

<SiteCard {...props} />
