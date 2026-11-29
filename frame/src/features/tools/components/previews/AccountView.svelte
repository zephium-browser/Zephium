<script lang="ts">
  import type { PanelHostProps } from "../tool-views";
  import { loadAccountPanel } from "$features/account";
  import LazyView from "$shared/ui/LazyView";
  import * as m from "$shared/i18n/messages";
  import ToolFrame from "../ToolFrame.svelte";
  let props: PanelHostProps = $props();
</script>

<ToolFrame {...props} caption={false}>
  <LazyView
    loader={loadAccountPanel}
    loadingLabel={m.panel_loading()}
    failureLabel={m.panel_load_failed()}
    retryLabel={m.panel_retry()}>{#snippet children(Panel)}<Panel />{/snippet}</LazyView
  >
</ToolFrame>
