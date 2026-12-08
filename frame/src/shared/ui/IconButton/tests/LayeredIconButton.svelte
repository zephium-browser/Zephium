<script lang="ts">
  import type { ComponentProps } from "svelte";
  import { TooltipLayer } from "$shared/ui/Tooltip";
  import IconButton from "../IconButton.svelte";
  let props: ComponentProps<typeof IconButton> = $props();
</script>

<TooltipLayer><IconButton {...props} /></TooltipLayer>
