<script lang="ts">
  import "$styles/global.css";
  import type { Snippet } from "svelte";
  import type { ToolKind } from "$session/tools.svelte";
  import { TooltipLayer } from "$shared/ui/Tooltip";
  import ToolSlot from "../components/ToolSlot.svelte";
  let {
    tool,
    width = 380,
    height = 760,
    children,
  }: { tool?: ToolKind; width?: number; height?: number; children?: Snippet } = $props();
</script>

<!-- A tool as the window hosts it: a panel over the chrome's ground, or a page in the content. -->
<TooltipLayer>
  <div class="host" style:width="{width}px" style:height="{height}px">
    {#if tool}<div class="sidebar-columns">
        <div class="sidebar-tool-host">
          <ToolSlot {tool} profile="p" onclose={() => {}} />
        </div>
      </div>{:else if children}<div class="page">{@render children()}</div>{/if}
  </div>
</TooltipLayer>

<style>
  .host {
    display: flex;
    min-width: 0;
    background: var(--color-chrome);
    color: var(--color-text);
  }

  .page {
    display: flex;
    flex: 1;
    min-width: 0;
    margin: 8px 8px 8px 0;
    overflow: hidden;
    border-radius: var(--radius-card);
    background: var(--color-surface);
  }
</style>
