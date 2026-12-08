<script lang="ts">
  import { Settings01Icon } from "@hugeicons/core-free-icons";
  import type { PanelHostProps } from "../tool-views";
  import { commands } from "$shared/ipc/bindings";
  import { tabs } from "$domain/tabs";
  import * as tools from "$session/tools.svelte";
  import { loadTimePage, loadTimePanel } from "$features/time";
  import LazyView from "$shared/ui/LazyView";
  import * as m from "$shared/i18n/messages";
  import ToolFrame from "../ToolFrame.svelte";
  let props: PanelHostProps = $props();

  const expanded = $derived(tools.isExpanded());
  const settings = {
    icon: Settings01Icon,
    label: m.time_settings(),
    onclick: () => {
      void commands.runCommand("settings.focus");
      props.onclose();
    },
  };
  const toggle = () => (expanded ? tools.fold() : tools.expand());
</script>

<!-- The day at a glance in the panel; Show all grows it into the week in depth. -->
<ToolFrame
  {...props}
  caption={false}
  primary={settings}
  sheet={{ expanded, toggle }}
  scrolls={!expanded}
  filters={expanded
    ? undefined
    : [
        { value: "today", label: m.tool_today() },
        { value: "week", label: m.tool_time_week() },
      ]}
>
  {#if expanded}<LazyView
      loader={loadTimePage}
      loadingLabel={m.panel_loading()}
      failureLabel={m.panel_load_failed()}
      retryLabel={m.panel_retry()}>{#snippet children(Page)}<Page hosted />{/snippet}</LazyView
    >{:else}<LazyView
      loader={loadTimePanel}
      loadingLabel={m.panel_loading()}
      failureLabel={m.panel_load_failed()}
      retryLabel={m.panel_retry()}
      >{#snippet children(Panel)}<Panel
          profile={props.profile}
          span={props.state.filter === "week" ? "week" : "day"}
          privateWindow={tabs.profile()?.kind === "incognito"}
          onopen={toggle}
        />{/snippet}</LazyView
    >{/if}
</ToolFrame>
