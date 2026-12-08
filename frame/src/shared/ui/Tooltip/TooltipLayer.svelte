<script lang="ts">
  import type { Snippet } from "svelte";
  import { installAutoTooltips, type TipHost } from "./auto";
  import type { Tip } from "./context";
  import { layer } from "./layer.svelte";
  import TooltipFloat from "./TooltipFloat.svelte";

  let { children }: { children: Snippet } = $props();

  type Shown = { node: HTMLElement; tip: Tip } | null;

  /** Narrower than this, the chrome is a column of icons beside a page. */
  const NARROW = 200;
  let width = $state(window.innerWidth);
  const native = $derived(width < NARROW);
  layer.mounted += 1;
  layer.native = window.innerWidth < NARROW;
  $effect(() => {
    layer.native = native;
  });
  $effect(() => () => {
    layer.mounted -= 1;
  });

  let shown = $state<Shown>(null);
  const host: TipHost = {
    show(node, tip) {
      shown = { node, tip };
    },
    hide() {
      shown = null;
    },
    get open() {
      return shown !== null;
    },
  };

  // Escape puts the tooltip away and still reaches whatever else it closes.
  $effect(() => {
    const away = (event: KeyboardEvent) => {
      if (event.key === "Escape") shown = null;
    };
    window.addEventListener("keydown", away, true);
    return () => window.removeEventListener("keydown", away, true);
  });

  $effect(() => {
    if (native) return;
    const stop = installAutoTooltips(host);
    return () => {
      stop();
      shown = null;
    };
  });
</script>

<svelte:window bind:innerWidth={width} />

<!-- One tooltip for the whole window: controls hand it their name, so moving
     between neighbours carries it over at once instead of waiting again. -->
{@render children()}
<TooltipFloat {shown} />
