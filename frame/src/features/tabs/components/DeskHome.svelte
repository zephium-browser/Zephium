<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { tabs } from "$domain/tabs";
  import { deskLabel, desks } from "$domain/desks";
  import TabRow from "./TabRow.svelte";

  let { onSelect }: { onSelect: (id: string) => void } = $props();

  const none = () => {};
  const home = $derived(tabs.tabs().find((tab) => tab.home) ?? null);
  const kept = $derived(desks.available && tabs.profile()?.kind !== "incognito");
  const current = $derived(
    kept ? desks.frontCard(tabs.profile()?.id, tabs.activeSpaceId(), tabs.selectedDeskId()) : null,
  );
</script>

<!-- The desk in front while the list of desks loads: the home row carries
     its presentation sentinel from the first paint. -->
<section class="desks" aria-labelledby="left-desks-title">
  <div class="head"><h2 id="left-desks-title">{m.left_desks()}</h2></div>
  <ul class="rows" role="list">
    {#if home}<TabRow
        tab={home}
        home
        name={kept ? deskLabel(current, tabs.activeSpace()?.name) : m.desk_name()}
        drop={current?.id}
        active={home.id === tabs.activeId()}
        closable={false}
        splitCandidate={false}
        {onSelect}
        onClose={none}
        onContextMenu={(event) => event.preventDefault()}
        onPointerDown={none}
        onPointerMove={none}
        onPointerUp={none}
        onPointerCancel={none}
      />{/if}
  </ul>
</section>

<style>
  .desks {
    --row-sidebar: 32px;

    display: flex;
    flex-direction: column;
    padding-inline: var(--sidebar-inset);
    padding-block: 6px 4px;
  }

  .head {
    display: flex;
    align-items: center;
    block-size: 24px;
    padding-inline: 9px 4px;
  }

  h2 {
    margin: 0;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 600;
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--sidebar-row-gap);
    margin: 0;
    padding: 0;
    list-style: none;
  }
</style>
