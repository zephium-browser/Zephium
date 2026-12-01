<script lang="ts">
  import { onMount } from "svelte";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import Icon from "$shared/ui/Icon";
  import KeyHint from "$shared/ui/KeyHint";
  import ListRow from "$shared/ui/ListRow";
  import * as m from "$shared/i18n/messages";
  import {
    CheckListIcon,
    Image01Icon,
    Link01Icon,
    StickyNote03Icon,
    Table01Icon,
  } from "../../lib/icons";

  /** A card the person puts down themselves, empty and ready to fill. */
  export type BlockKind = "note" | "checklist" | "table" | "calendar";
  export type AddKind = Exclude<BlockKind, "calendar"> | "link" | "image";
  let { busy = false, onpick }: { busy?: boolean; onpick: (kind: AddKind) => void } = $props();
  const KINDS: { kind: AddKind; icon: IconSvgElement; name: () => string; keys?: string[] }[] = [
    { kind: "note", icon: StickyNote03Icon, name: m.work_block_note, keys: ["N"] },
    { kind: "checklist", icon: CheckListIcon, name: m.work_block_checklist },
    { kind: "table", icon: Table01Icon, name: m.work_block_table },
    { kind: "link", icon: Link01Icon, name: m.work_add_link },
    { kind: "image", icon: Image01Icon, name: m.work_add_image },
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
      <ListRow
        label={one.name()}
        disabled={busy}
        aria-keyshortcuts={one.keys?.join("+")}
        onclick={() => onpick(one.kind)}
      >
        {#snippet leading()}<Icon icon={one.icon} size={16} strokeWidth={1.6} />{/snippet}
        {#snippet trailing()}{#if one.keys}<span aria-hidden="true"
              ><KeyHint keys={one.keys} /></span
            >{/if}{/snippet}
      </ListRow>
    </li>{/each}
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
</style>
