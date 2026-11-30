<script lang="ts">
  import { untrack } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { DeskIcon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import { tabs } from "$domain/tabs";
  import { deskLabel, desks, type DeskNotice } from "$domain/desks";
  import { deskAgents } from "$domain/desk-agents";

  let { onSelect }: { onSelect: (id: string) => void } = $props();
  const home = $derived(tabs.tabs().find((tab) => tab.home) ?? null);
  const kept = $derived(desks.available && tabs.profile()?.kind !== "incognito");
  const name = $derived(
    kept
      ? deskLabel(
          desks.frontCard(tabs.profile()?.id, tabs.activeSpaceId(), tabs.selectedDeskId()),
          tabs.activeSpace()?.name,
        )
      : m.desk_name(),
  );

  const NOTE_READ = 9000;
  const wording: Record<DeskNotice, () => string> = {
    capacity: m.desk_not_kept,
    unavailable: m.desk_not_kept_unavailable,
    conflict: m.desk_not_kept_conflict,
    corrupt: m.desk_not_kept_corrupt,
    outcome_unknown: m.desk_outcome_unknown,
  };
  let said = $state<number>();
  const note = $derived(
    kept && desks.notice && desks.notice.serial !== said ? desks.notice.kind : null,
  );
  $effect(() => {
    const serial = desks.notice?.serial;
    if (serial === undefined || serial === untrack(() => said)) return;
    const timer = setTimeout(() => (said = serial), NOTE_READ);
    return () => clearTimeout(timer);
  });
  // The agent at work on another desk of this Space, fetched only while it is.
  const agents = $derived(kept ? deskAgents.current : null);
  const away = $derived(!!agents?.elsewhere.length);
  const loadAway = () => import("./AgentAway.svelte");
</script>

<!-- The desk in front, as the rail draws it: its glyph shows it. -->
<button
  type="button"
  class="rail-item"
  data-plate
  title={note ? wording[note]() : name}
  aria-label={name}
  aria-current={home?.id === tabs.activeId() ? "page" : undefined}
  onclick={() => (home ? onSelect(home.id) : tabs.open())}
  ><Icon
    icon={DeskIcon}
    size={16}
  />{#if agents && away}{#await loadAway() then { default: AgentAway }}<AgentAway
        {agents}
        rail
        onopen={() => {}}
      />{/await}{/if}</button
>
{#if note}<span class="sr-only" role="status">{wording[note]()}</span>{/if}

<style>
  .rail-item {
    position: relative;
  }
</style>
