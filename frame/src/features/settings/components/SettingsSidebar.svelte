<script lang="ts">
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import { surface as browser } from "$domain/surface";
  import * as m from "$shared/i18n/messages";
  import { fullscreen } from "$shared/lib/fullscreen.svelte";
  import { IS_MAC } from "$shared/platform";
  import IconButton from "$shared/ui/IconButton";
  import LazyView from "$shared/ui/LazyView";

  const loadNavigation = () => import("./SettingsNavigation.svelte");
</script>

<!-- The way back to browsing must work even when navigation fails to load. -->
<header class="settings-panel-header" data-lights={(IS_MAC && !fullscreen()) || undefined}>
  <h2>{m.settings_title()}</h2>
  <IconButton icon={Cancel01Icon} label={m.settings_back()} onclick={() => void browser.close()} />
</header>
<LazyView
  loader={loadNavigation}
  loadingLabel={m.surface_loading()}
  failureLabel={m.surface_render_failed()}
  retryLabel={m.surface_retry()}
>
  {#snippet children(View)}<View />{/snippet}
</LazyView>
