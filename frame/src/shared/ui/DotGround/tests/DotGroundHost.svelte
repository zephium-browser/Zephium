<script lang="ts">
  import DotGround from "../DotGround.svelte";

  let { onpaint }: { onpaint: () => void } = $props();
</script>

<div class="host" style:--ground-dot="rgb(16 24 32)">
  <DotGround focus={{ x: 0.5, y: 0.5, rx: 0.5, ry: 0.5 }} {onpaint} />
</div>

<style>
  .host {
    position: relative;
    inline-size: 320px;
    block-size: 220px;
  }
</style>
