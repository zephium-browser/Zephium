<script lang="ts">
  import ZephiumTile from "$shared/ui/ZephiumTile";

  let { title, at = "foot" }: { title: string; at?: "foot" | "head" } = $props();
</script>

<!-- The agent's mark on the corner of what it is using. -->
<span class="badge" data-at={at} {title}><ZephiumTile size={at === "foot" ? 10 : 9} /></span>

<style>
  .badge {
    position: absolute;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: var(--color-raised);
  }

  .badge[data-at="foot"] {
    inset-block-end: -4px;
    inset-inline-end: -5px;
    inline-size: 13px;
    block-size: 13px;
  }

  .badge[data-at="head"] {
    inset-block-start: 4px;
    inset-inline-end: 4px;
    inline-size: 12px;
    block-size: 12px;
  }
</style>
