<script lang="ts">
  import { ArrowDown01Icon, Folder01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { Capabilities } from "$shared/ipc/bindings";
  import Icon from "$shared/ui/Icon";
  import Menu, { type MenuEntry } from "$shared/ui/Menu";
  import Tooltip from "$shared/ui/Tooltip";
  import { effortLabel, fullAccess, modelLabel } from "../lib/words";

  let {
    capabilities,
    model,
    mode,
    effort,
    folder = null,
    onfolder,
    disabled = false,
    onchange,
  }: {
    capabilities: Capabilities;
    /** The model the agent reported, or the one chosen for its next turn. */
    model: string | null;
    mode: string;
    effort: string | null;
    folder?: { name: string; path: string } | null;
    /** Offered while the agent has not started work in its folder. */
    onfolder?: () => void;
    disabled?: boolean;
    onchange: (key: "model" | "mode" | "effort", value: string) => void;
  } = $props();
  const current = $derived(model || capabilities.models[0]?.id || null);
  const modelName = $derived(current ? modelLabel(current, capabilities.models) : m.agent_model());
  const thinking = $derived(
    [modelName, effort ? effortLabel(effort) : ""].filter(Boolean).join(" · "),
  );
  const modeName = $derived(
    capabilities.modes.find((choice) => choice.id === mode)?.label ?? m.agent_mode(),
  );
  const modelEntries = $derived.by((): MenuEntry[] => {
    const entries: MenuEntry[] = capabilities.models.map((choice) => ({
      kind: "item",
      id: `model:${choice.id}`,
      label: modelLabel(choice.id, [choice]),
      checked: choice.id === current || choice.label === current,
    }));
    if (capabilities.efforts.length) {
      if (entries.length) entries.push({ kind: "separator" });
      entries.push(
        { kind: "heading", label: m.agent_effort() },
        ...capabilities.efforts.map((choice): MenuEntry => ({
          kind: "item",
          id: `effort:${choice}`,
          label: effortLabel(choice),
          checked: choice === effort,
        })),
      );
    }
    return entries;
  });

  function chooseThinking(id: string) {
    if (disabled) return;
    if (id.startsWith("effort:")) onchange("effort", id.slice(7));
    else if (id.startsWith("model:")) onchange("model", id.slice(6));
  }
</script>

{#snippet chip(text: string, folderIcon = false)}{#if folderIcon}<span class="lead"
      ><Icon icon={Folder01Icon} size={13} /></span
    >{/if}<span class="text">{text}</span><span class="chevron"
    ><Icon icon={ArrowDown01Icon} size={11} strokeWidth={2} /></span
  >{/snippet}

<div class="options">
  {#if modelEntries.length}
    {#snippet modelChip()}{@render chip(thinking)}{/snippet}
    <Menu
      label={m.agent_model()}
      trigger={modelChip}
      triggerClass="option-chip"
      {disabled}
      entries={modelEntries}
      onselect={chooseThinking}
    />
  {:else if current}
    <span class="option-fact"><span class="text">{thinking}</span></span>
  {/if}
  {#if folder}
    {#if onfolder}
      {#snippet folderChip()}{@render chip(folder.name || folder.path, true)}{/snippet}
      <Menu
        label={m.agent_folder()}
        trigger={folderChip}
        triggerClass="option-chip"
        {disabled}
        entries={[
          { kind: "heading", label: folder.path },
          { kind: "item", id: "pick", label: m.agent_pick_folder() },
        ]}
        onselect={() => !disabled && onfolder()}
      />
    {:else}
      <Tooltip label={folder.path}>
        {#snippet child({ props })}<span {...props} class="option-fact"
            ><span class="lead"><Icon icon={Folder01Icon} size={13} /></span><span class="text"
              >{folder.name || folder.path}</span
            ></span
          >{/snippet}
      </Tooltip>
    {/if}
  {/if}
  {#if capabilities.modes.length}
    {#snippet modeChip()}{@render chip(modeName)}{/snippet}
    <Menu
      label={m.agent_mode()}
      trigger={modeChip}
      triggerClass="option-chip"
      {disabled}
      entries={capabilities.modes.map((choice) => ({
        kind: "item",
        id: choice.id,
        label: choice.label,
        checked: choice.id === mode,
        danger: fullAccess(choice.id),
      }))}
      onselect={(id) => !disabled && onchange("mode", id)}
    />
  {/if}
</div>

<style>
  .options {
    display: flex;
    align-items: center;
    gap: 2px;
    min-inline-size: 0;
    margin-inline-start: -8px;
    overflow: hidden;
  }

  .options :global(.option-chip:disabled) {
    opacity: 0.5;
  }

  .options :global(.option-chip),
  .option-fact {
    display: inline-flex;
    flex: 0 1 auto;
    align-items: center;
    gap: 4px;
    min-inline-size: 0;
    max-inline-size: 220px;
    block-size: 24px;
    padding-inline: 8px 6px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .option-fact {
    padding-inline-end: 8px;
  }

  .options :global(.option-chip) {
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  .options :global(.option-chip:not(:disabled):hover),
  .options :global(.option-chip[data-state="open"]) {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .options :global(.option-chip:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: 0;
  }

  .lead,
  .chevron {
    display: grid;
    flex: none;
    color: var(--color-faint);
    place-items: center;
  }

  .text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @media (prefers-reduced-motion: reduce) {
    .options :global(.option-chip) {
      transition: none;
    }
  }
</style>
