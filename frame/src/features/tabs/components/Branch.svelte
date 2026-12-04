<script lang="ts">
  import type { Branch } from "../lib/desk-tree";

  let { branch }: { branch: Branch } = $props();
</script>

<!-- A row's place in its desk's tree: thin lines with one soft right-angle turn. -->
<span class="branch" aria-hidden="true">
  {#each branch.rails as x, index (index)}<span class="rail" style:--x={`${x}px`}></span>{/each}
  {#if !branch.last}<span class="rail" style:--x={`${branch.x}px`}></span>{/if}
  <span
    class="elbow"
    style:--x={`${branch.x}px`}
    style:--reach={`${Math.max(4, branch.to - branch.x)}px`}
  ></span>
</span>

<style>
  .branch {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  .rail,
  .elbow {
    position: absolute;
    inset-inline-start: var(--x);
    border: 0 solid var(--color-border);
  }

  .rail {
    inset-block: calc(var(--sidebar-row-gap) / -2);
    border-inline-start-width: 1px;
  }

  .elbow {
    inset-block-start: calc(var(--sidebar-row-gap) / -2);
    block-size: calc(50% + var(--sidebar-row-gap) / 2 + 0.5px);
    inline-size: var(--reach);
    border-inline-start-width: 1px;
    border-block-end-width: 1px;
    border-end-start-radius: 5px;
  }

  @media (forced-colors: active) {
    .rail,
    .elbow {
      border-color: CanvasText;
    }
  }
</style>
