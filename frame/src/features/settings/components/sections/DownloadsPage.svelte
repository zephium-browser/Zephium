<script lang="ts">
  import { tabs } from "$domain/tabs";
  import { loadPrismDownloadSettings } from "$features/downloads";
  import * as m from "$shared/i18n/messages";
  import LazyView from "$shared/ui/LazyView";
  import DownloadPreferences from "../DownloadPreferences.svelte";
</script>

<DownloadPreferences />
{#if tabs.profile()?.id}{#key tabs.profile()?.id}<LazyView
      loader={loadPrismDownloadSettings}
      loadingLabel={m.download_loading()}
      failureLabel={m.surface_render_failed()}
      retryLabel={m.surface_retry()}
      >{#snippet children(PrismDownloadSettings)}<PrismDownloadSettings
          profile={tabs.profile()!.id}
        />{/snippet}</LazyView
    >{/key}{/if}
