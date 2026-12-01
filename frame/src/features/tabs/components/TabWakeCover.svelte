<script lang="ts">
  import { Globe02Icon } from "@hugeicons/core-free-icons";
  import type { TabView } from "$shared/ipc/bindings";
  import { favicons } from "$domain/favicons";
  import FavIcon from "$shared/ui/FavIcon";
  let { tab }: { tab: TabView } = $props();
  const preview = $derived(
    tab.availability?.state === "restoring" ? tab.availability.preview : null,
  );
</script>

<div class="wake" role="status">
  <FavIcon image={favicons.image(tab.icon)} size={32} fallback={Globe02Icon} lit />
  <span>{tab.title}</span>
  {#if preview}{#key preview}<img
        src={preview}
        alt=""
        onerror={(event) => event.currentTarget.setAttribute("hidden", "")}
      />{/key}{/if}
</div>

<style>
  .wake {
    position: relative;
    display: grid;
    block-size: 100%;
    align-content: center;
    justify-items: center;
    gap: 8px;
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-label);
    background: var(--color-page);
  }

  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
    background: var(--color-page);
  }
</style>
