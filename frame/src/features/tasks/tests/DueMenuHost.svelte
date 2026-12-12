<script lang="ts">
  import DueMenu from "../components/DueMenu.svelte";
  let { onselect = () => {} }: { onselect?: (day: string | null, time: string | null) => void } =
    $props();
</script>

<DueMenu due={null} today="2026-12-10" label="Due" {onselect}>
  {#snippet trigger({ props })}<button {...props}>Due</button>{/snippet}
</DueMenu>
