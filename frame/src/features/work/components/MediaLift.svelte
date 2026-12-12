<script lang="ts">
  import { mediaUrl } from "$domain/resources";
  import { commands } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import type { CanvasItem } from "../lib/canvas-model";
  import { File01Icon, Image01Icon, Pdf01Icon } from "../lib/icons";
  import LiftHeader from "./LiftHeader.svelte";

  let {
    profile,
    resource,
    item,
    meta,
  }: {
    profile: string;
    resource: string;
    item: CanvasItem;
    meta: string;
  } = $props();

  const asset = $derived(item.media?.profile === profile ? item.media.asset : null);
  const image = $derived(asset?.kind === "image" ? mediaUrl(profile, asset.digest, 1600) : null);
  let opening = $state(false);
  let failed = $state(false);

  async function openFile() {
    if (opening || !asset || asset.kind === "image" || !resource) return;
    opening = true;
    failed = false;
    try {
      const result = await commands.mediaOpen(profile, resource);
      failed = result.status !== "ok" || !result.data;
    } catch {
      failed = true;
    } finally {
      opening = false;
    }
  }
</script>

<div class="lift-media">
  <LiftHeader
    kind={item.kind}
    title={item.title}
    {meta}
    icon={asset?.kind === "image" ? Image01Icon : asset?.kind === "pdf" ? Pdf01Icon : File01Icon}
  >
    {#snippet actions()}
      {#if asset && asset.kind !== "image" && resource}
        <Button size="compact" disabled={opening} onclick={openFile}
          >{m.work_media_open_file()}</Button
        >
      {/if}
    {/snippet}
  </LiftHeader>
  {#if failed || !asset || !resource || (asset.kind === "image" && !image)}
    <p role="alert">{m.work_media_open_failed()}</p>
  {:else if image}
    <div class="lift-picture">
      <img src={image} alt={item.title} onerror={() => (failed = true)} />
    </div>
  {/if}
</div>

<style>
  .lift-media {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-block-size: 0;
    block-size: 100%;
  }

  p {
    margin: 0;
    color: var(--color-warning);
  }

  .lift-picture {
    display: grid;
    flex: 1;
    place-items: center;
    min-block-size: 0;
  }

  .lift-picture img {
    max-inline-size: 100%;
    max-block-size: 100%;
    object-fit: contain;
    border-radius: var(--radius-row);
  }
</style>
