<script lang="ts">
  import { CodeIcon, ComputerIcon, GlobalIcon } from "@hugeicons/core-free-icons";
  import { dnsMark } from "$shared/brand/dns";
  import BrandMark from "$shared/ui/BrandMark";
  import Icon from "$shared/ui/Icon";

  /** A preset id, `system`, `custom`, or any future id (which gets the fallback). */
  let { id, size = 28 }: { id: string; size?: number } = $props();

  let mark = $derived(dnsMark(id));
  let icon = $derived(id === "system" ? ComputerIcon : id === "custom" ? CodeIcon : GlobalIcon);
  // The mark sits inside the tile with even padding on every side.
  let inner = $derived(Math.round(size * 0.68));
</script>

<span
  class="dns-logo"
  class:neutral={!mark}
  style:--size={`${size}px`}
  aria-hidden="true"
  data-logo={id}
  data-kind={mark ? "brand" : "neutral"}
>
  {#if mark}
    <BrandMark {mark} size={inner} />
  {:else}
    <Icon {icon} size={Math.round(size * 0.58)} />
  {/if}
</span>

<style>
  /* One neutral tile for every provider: a brand's own colours stay legible
     on it in both themes, and rows line up whatever each mark's shape. */
  .dns-logo {
    display: grid;
    flex-shrink: 0;
    place-items: center;
    inline-size: var(--size);
    block-size: var(--size);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-control);
    background: var(--color-surface);
  }

  .neutral {
    background: var(--color-fill);
    color: var(--color-muted);
  }
</style>
