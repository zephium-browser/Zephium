<script lang="ts">
  import { setContext, untrack } from "svelte";
  import type { Rect } from "$shared/canvas";
  import { homeTop, type HomeTop } from "../lib/context";
  import type { HomeNode } from "../lib/layout";
  import AddressNode from "./nodes/AddressNode.svelte";
  import ChildNode from "./nodes/ChildNode.svelte";
  import FoldedNode from "./nodes/FoldedNode.svelte";
  import Lines from "./nodes/Lines.svelte";
  import MoreNode from "./nodes/MoreNode.svelte";
  import PageNode from "./nodes/PageNode.svelte";
  import PendingNode from "./nodes/PendingNode.svelte";
  import RequestNode from "./nodes/RequestNode.svelte";
  import ResultNode from "./nodes/ResultNode.svelte";
  import ResultsNode from "./nodes/ResultsNode.svelte";
  import SectionNode from "./nodes/SectionNode.svelte";
  import SiteNode from "./nodes/SiteNode.svelte";
  import TrailCard from "./nodes/TrailCard.svelte";
  import MapLazy from "./map/MapLazy.svelte";
  let {
    nodes,
    box,
    head,
    top,
  }: {
    nodes: readonly HomeNode[];
    box: Rect;
    head: string | undefined;
    top: HomeTop;
  } = $props();
  setContext(
    homeTop,
    untrack(() => top),
  );
</script>

{#each nodes as item (item.id)}
  <div
    class="search-node"
    class:work-drag-handle={item.id === head && item.kind !== "map" && item.kind !== "trail"}
    class:lines={item.kind === "lines" || item.kind === "map"}
    style:left={`${item.box.x - box.x}px`}
    style:top={`${item.box.y - box.y}px`}
    style:width={`${item.box.width}px`}
    style:height={`${item.box.height}px`}
  >
    {#if item.kind === "address"}<AddressNode id={item.id} data={{ item }} />
    {:else if item.kind === "child"}<ChildNode id={item.id} data={{ item }} />
    {:else if item.kind === "folded"}<FoldedNode id={item.id} data={{ item }} />
    {:else if item.kind === "lines"}<Lines data={{ item }} />
    {:else if item.kind === "more"}<MoreNode id={item.id} data={{ item }} />
    {:else if item.kind === "page"}<PageNode id={item.id} data={{ item }} />
    {:else if item.kind === "pending"}<PendingNode data={{ item }} />
    {:else if item.kind === "request"}<RequestNode id={item.id} data={{ item }} />
    {:else if item.kind === "result"}<ResultNode id={item.id} data={{ item }} />
    {:else if item.kind === "results"}<ResultsNode id={item.id} data={{ item }} />
    {:else if item.kind === "section"}<SectionNode id={item.id} data={{ item }} />
    {:else if item.kind === "site"}<SiteNode id={item.id} data={{ item }} />
    {:else if item.kind === "trail"}<TrailCard id={item.id} data={{ item }} />
    {:else if item.kind === "map" || item.kind === "chip"}<MapLazy id={item.id} data={{ item }} />
    {/if}
  </div>
{/each}

<style>
  .search-node {
    position: absolute;
    pointer-events: auto;
  }

  .search-node.lines {
    pointer-events: none;
  }

  .search-node :global([data-canvas-stop]:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: 3px;
  }
</style>
