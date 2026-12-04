<script lang="ts">
  import type { PanelHostProps } from "../tool-views";
  import { commands } from "$shared/ipc/bindings";
  import { surface } from "$domain/surface";
  import { tabs } from "$domain/tabs";
  import { desks, deskLabel } from "$domain/desks";
  import * as tools from "$session/tools.svelte";
  import { loadAutomationsPage } from "$features/automations";
  import LazyView from "$shared/ui/LazyView";
  import * as m from "$shared/i18n/messages";
  import ToolFrame from "../ToolFrame.svelte";

  let props: PanelHostProps = $props();
  const expanded = $derived(tools.isExpanded());
  const toggle = () => (expanded ? tools.fold() : tools.expand());
  const incognito = $derived(tabs.profile()?.kind === "incognito");

  async function aiSettings() {
    const opened = await commands.openSettingsSection(props.profile, "ai").catch(() => null);
    if (opened?.status !== "ok") await surface.open("settings");
  }
</script>

<!-- The same list in the panel and grown to full size: only the column's width changes. -->
<ToolFrame {...props} caption={false} scrolls={false} sheet={{ expanded, toggle }}>
  <LazyView
    loader={loadAutomationsPage}
    loadingLabel={m.panel_loading()}
    failureLabel={m.panel_load_failed()}
    retryLabel={m.panel_retry()}
    >{#snippet children(Page)}<Page
        framed
        panel={!expanded}
        profile={incognito || props.profile === "unbound" ? null : props.profile}
        area={tabs.activeSpaceId() ?? null}
        desks={desks.all.map((one) => ({ id: one.id, label: deskLabel(one) }))}
        desk={desks.current?.id ?? null}
        onback={props.onclose}
        onwaiting={() => tools.open("inbox")}
        onsettings={() => void aiSettings()}
      />{/snippet}</LazyView
  >
</ToolFrame>
