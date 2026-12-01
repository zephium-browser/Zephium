<script lang="ts">
  import { onMount } from "svelte";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import Icon from "$shared/ui/Icon";
  import KeyHint from "$shared/ui/KeyHint";
  import ListRow from "$shared/ui/ListRow";
  import ProviderMark from "$shared/ui/ProviderMark";
  import type { SessionAgent, SessionInstalled } from "$domain/sessions";
  import { agentProvider } from "../../lib/desk-agents";
  import * as m from "$shared/i18n/messages";
  import {
    ArrowReloadHorizontalIcon,
    CheckListIcon,
    Image01Icon,
    Link01Icon,
    StickyNote03Icon,
    Table01Icon,
  } from "../../lib/icons";

  /** A card the person puts down themselves, empty and ready to fill. */
  export type BlockKind = "note" | "checklist" | "table" | "calendar";
  export type AddKind = Exclude<BlockKind, "calendar"> | "link" | "image";
  let {
    busy = false,
    agents,
    onpick,
    onagent,
  }: {
    busy?: boolean;
    /** The coding agents installed here; null while they are being found, absent where none can start. */
    agents?: readonly SessionInstalled[] | null;
    onpick: (kind: AddKind) => void;
    /** An agent to start on the desk, or null to continue one already running. */
    onagent?: (agent: SessionAgent | null) => void;
  } = $props();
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
  {#if agents !== undefined && onagent}
    <li class="rule" role="separator"></li>
    <li class="heading" aria-hidden="true">{m.desk_agents_heading()}</li>
    {#each agents ?? [] as one (one.agent)}
      {@const provider = agentProvider(one.agent)}
      <li>
        <ListRow label={one.label} onclick={() => onagent(one.agent)}>
          {#snippet leading()}{#if provider}<ProviderMark {provider} size={16} />{/if}{/snippet}
        </ListRow>
      </li>
    {/each}
    {#if agents && !agents.length}<li class="none">{m.desk_agent_none()}</li>{/if}
    {#if agents?.length}<li>
        <ListRow label={m.desk_agent_continue()} onclick={() => onagent(null)}>
          {#snippet leading()}<Icon
              icon={ArrowReloadHorizontalIcon}
              size={16}
              strokeWidth={1.6}
            />{/snippet}
        </ListRow>
      </li>{/if}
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

  .heading {
    padding: 4px 8px 2px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 600;
  }

  .none {
    max-inline-size: 220px;
    padding: 4px 8px 6px;
    color: var(--color-muted);
    font-size: var(--text-label);
  }
</style>
