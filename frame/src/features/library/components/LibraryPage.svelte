<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { surface as browser } from "$domain/surface";
  import { tabs } from "$domain/tabs";
  import { loadDownloadsList, loadPrismDownloads } from "$features/downloads";
  import { handleNativeSection } from "$features/settings";
  import LazyView from "$shared/ui/LazyView";
  import IconButton from "$shared/ui/IconButton";
  import { ArrowLeft02Icon } from "@hugeicons/core-free-icons";
  let { kind }: { kind: "downloads" } = $props();
  function openDownloadSettings() {
    handleNativeSection("settings.section.downloads");
    void browser.open("settings");
  }
</script>

<section class="library-shell" data-library={kind}>
  <header class="internal-toolbar">
    <IconButton
      icon={ArrowLeft02Icon}
      label={m.settings_back()}
      onclick={() => void browser.close()}
    /><span>{m.browser_downloads_title()}</span>
  </header>
  <div class="library-content">
    <header class="settings-page-heading">
      <h1>{m.browser_downloads_title()}</h1>
      <p>{m.browser_downloads_description()}</p>
    </header>
    {#if tabs.profile()?.id}{#key tabs.profile()?.id}<LazyView
          loader={loadPrismDownloads}
          loadingLabel={m.download_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(PrismDownloads)}<PrismDownloads
              profile={tabs.profile()!.id}
              openSettings={openDownloadSettings}
            />{/snippet}</LazyView
        ><LazyView
          loader={loadDownloadsList}
          loadingLabel={m.download_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(DownloadsList)}<DownloadsList
              profile={tabs.profile()!.id}
            />{/snippet}</LazyView
        >{/key}{/if}
  </div>
</section>
