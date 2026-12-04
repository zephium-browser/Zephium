<script lang="ts">
  import { onMount } from "svelte";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import Icon from "$shared/ui/Icon";
  import ListRow from "$shared/ui/ListRow";
  import * as m from "$shared/i18n/messages";
  import {
    ArrowReloadHorizontalIcon,
    CheckListIcon,
    File01Icon,
    Image01Icon,
    Link01Icon,
    StickyNote03Icon,
    Table01Icon,
  } from "../../lib/icons";

  /** A card the person puts down themselves, empty and ready to fill. */
  export type BlockKind = "note" | "checklist" | "table" | "calendar";
  export type AddKind = Exclude<BlockKind, "calendar"> | "link" | "image" | "file";
  let {
    busy = false,
    onpick,
    onresume,
  }: {
    busy?: boolean;
    onpick: (kind: AddKind) => void;
    /** Brings a coding session already running on this computer onto the desk. */
    onresume?: () => void;
  } = $props();
  const KINDS: { kind: AddKind; icon: IconSvgElement; name: () => string }[] = [
    { kind: "note", icon: StickyNote03Icon, name: m.work_block_note },
    { kind: "checklist", icon: CheckListIcon, name: m.work_block_checklist },
    { kind: "table", icon: Table01Icon, name: m.work_block_table },
    { kind: "image", icon: Image01Icon, name: m.work_add_image },
    { kind: "link", icon: Link01Icon, name: m.work_add_link },
    { kind: "file", icon: File01Icon, name: m.work_add_file },
  ];
  let list = $state<HTMLElement>();
  onMount(() => list?.querySelector<HTMLButtonElement>("button")?.focus({ preventScroll: true }));
  function keys(event: KeyboardEvent) {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const rows = [...(list?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
    const at = rows.indexOf(document.activeElement as HTMLButtonElement);
    event.preventDefault();
    const step = event.key === "ArrowDown" ? 1 : -1;
    rows[(at + step + rows.length) % rows.length]?.focus();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<ul class="add" aria-label={m.work_tool_add()} bind:this={list} onkeydown={keys}>
  {#each KINDS as one (one.kind)}<li>
      <ListRow label={one.name()} disabled={busy} onclick={() => onpick(one.kind)}>
        {#snippet leading()}<Icon icon={one.icon} size={16} strokeWidth={1.6} />{/snippet}
      </ListRow>
    </li>{/each}
  {#if onresume}
    <li class="rule" role="separator"></li>
    <li>
      <ListRow label={m.desk_agent_continue()} onclick={onresume}>
        {#snippet leading()}<Icon
            icon={ArrowReloadHorizontalIcon}
            size={16}
            strokeWidth={1.6}
          />{/snippet}
      </ListRow>
    </li>
  {/if}
</ul>

<style>
  .add {
    display: grid;
    gap: 1px;
    min-inline-size: 188px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .rule {
    block-size: 1px;
    margin: 4px 8px;
    background: var(--color-border);
  }
</style>
