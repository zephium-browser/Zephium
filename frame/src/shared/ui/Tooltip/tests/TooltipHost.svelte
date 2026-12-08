<script lang="ts">
  import { ArrowLeft02Icon, ArrowRight02Icon, Cancel01Icon } from "@hugeicons/core-free-icons";
  import IconButton from "$shared/ui/IconButton";
  import Tooltip from "../Tooltip.svelte";
  import TooltipLayer from "../TooltipLayer.svelte";
  let { layer = true }: { layer?: boolean } = $props();
</script>

{#snippet row()}
  <div style="display: flex; gap: 4px; padding: 40px;">
    <IconButton icon={ArrowLeft02Icon} label="Back" shortcut="⌘[" />
    <IconButton icon={ArrowRight02Icon} label="Forward" shortcut={["Ctrl", "]"]} />
    <IconButton icon={Cancel01Icon} label="Close" disabled />
    <Tooltip label="Spread this page" side="right">
      {#snippet child({ props })}<button {...props} type="button" aria-label="Spread">S</button
        >{/snippet}
    </Tooltip>
    <input aria-label="Elsewhere" />
  </div>
  <div style="display: flex; gap: 4px; padding: 0 40px;">
    <button type="button" aria-label="Pin to desk"><svg width="12" height="12"></svg></button>
    <button type="button" title="Reload this page" data-testid="reload"
      ><svg width="12" height="12"></svg></button
    >
    <button type="button" aria-label="Words">Words</button>
    <button type="button" aria-label="Quiet" data-no-tooltip
      ><svg width="12" height="12"></svg></button
    >
    <div role="toolbar" aria-orientation="vertical">
      <button type="button" aria-label="Upright"><svg width="12" height="12"></svg></button>
    </div>
  </div>
{/snippet}

{#if layer}<TooltipLayer>{@render row()}</TooltipLayer>{:else}{@render row()}{/if}
