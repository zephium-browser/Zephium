<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { tabs } from "$domain/tabs";
  import { deskLabel, desks } from "$domain/desks";
  import type { Snippet } from "svelte";
  import TabRow from "./TabRow.svelte";

  let {
    onSelect,
    pages,
    count,
  }: {
    onSelect: (id: string) => void;
    pages?: Snippet<[desk: string, open: boolean]>;
    count?: (desk: string) => number;
  } = $props();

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
        name={deskLabel(kept ? current : null)}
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
    <!-- Its pages too, so the page in front has its row before the list draws. -->
    {#if current && pages && (count?.(current.id) ?? 0) > 0}<li class="pages">
        {@render pages(current.id, true)}
      </li>{/if}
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

  .pages {
    margin-inline: calc(var(--sidebar-inset) * -1);
  }
</style>
