<script lang="ts">
  import type { NodeProps, Node } from "@xyflow/svelte";
  import type { CanvasItem } from "../lib/canvas-model";

  let { data }: NodeProps<Node<CanvasItem, "agent">> = $props();
</script>

<!-- Where the agent is working: the view follows it, and it draws nothing of its own. -->
<div class="anchor" role="status" aria-label={data.status}></div>

<style>
  .anchor {
    inline-size: 24px;
    block-size: 24px;
    pointer-events: none;
  }
</style>
