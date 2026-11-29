<script lang="ts">
  import type { ToolHostProps } from "$session/tool-drafts.svelte";
  import * as tools from "$session/tools.svelte";
  import { loadHistoryPage, loadHistoryPanel } from "$features/history";
  import LazyView from "$shared/ui/LazyView";
  import ToolFrame from "../ToolFrame.svelte";
  import * as m from "$shared/i18n/messages";
  let props: ToolHostProps = $props();

  const expanded = $derived(tools.isExpanded());
  const toggle = () => (expanded ? tools.fold() : tools.expand());
</script>

<!-- All history grows from the panel into the sheet, where the column stays. -->
<ToolFrame
  {...props}
  caption={false}
  sheet={{ expanded, toggle }}
  searchLabel={expanded ? undefined : m.history_search()}
  scrolls={false}
>
  {#if expanded}<LazyView
      loader={loadHistoryPage}
      loadingLabel={m.panel_loading()}
      failureLabel={m.panel_load_failed()}
      retryLabel={m.panel_retry()}>{#snippet children(Page)}<Page hosted />{/snippet}</LazyView
    >{:else}<LazyView
      loader={loadHistoryPanel}
      loadingLabel={m.panel_loading()}
      failureLabel={m.panel_load_failed()}
      retryLabel={m.panel_retry()}
      >{#snippet children(Panel)}<Panel
          profile={props.profile}
          query={props.state.query}
        />{/snippet}</LazyView
    >{/if}
</ToolFrame>
