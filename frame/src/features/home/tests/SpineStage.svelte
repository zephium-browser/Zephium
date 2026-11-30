<script lang="ts">
  import { bounds } from "$shared/canvas";
  import type { HomeTop } from "../lib/context";
  import type { HomeNode } from "../lib/layout";
  import HomeSearchGroup from "../components/HomeSearchGroup.svelte";

  let {
    nodes,
    top,
    scale = 1,
  }: { nodes: readonly HomeNode[]; top: HomeTop; scale?: number } = $props();
  const box = $derived(bounds(nodes.map((node) => node.box))!);
</script>

<div class="stage">
  <div
    class="plane"
    style:inline-size={`${box.width}px`}
    style:block-size={`${box.height}px`}
    style:zoom={scale}
  >
    <HomeSearchGroup {nodes} {box} head={undefined} {top} />
  </div>
</div>

<style>
  .stage {
    box-sizing: border-box;
    min-block-size: 100vh;
    padding: 40px;
    background: var(--color-canvas);
  }

  .plane {
    position: relative;
  }
</style>
