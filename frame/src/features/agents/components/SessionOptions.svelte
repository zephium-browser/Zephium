<script lang="ts">
  import { ArrowDown01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { Capabilities } from "$shared/ipc/bindings";
  import Icon from "$shared/ui/Icon";
  import Menu from "$shared/ui/Menu";
  import { effortLabel, fullAccess } from "../lib/words";

  let {
    capabilities,
    model,
    mode,
    effort,
    disabled = false,
    onchange,
  }: {
    capabilities: Capabilities;
    model: string | null;
    mode: string;
    effort: string | null;
    disabled?: boolean;
    onchange: (key: "model" | "mode" | "effort", value: string) => void;
  } = $props();
  const modelName = $derived(
    capabilities.models.find((choice) => choice.id === model || choice.label === model)?.label ??
      model ??
      capabilities.models[0]?.label ??
      m.agent_model(),
  );
  const modeName = $derived(
    capabilities.modes.find((choice) => choice.id === mode)?.label ?? m.agent_mode(),
  );
</script>

{#snippet chip(text: string)}<span class="text">{text}</span><span class="chevron"
    ><Icon icon={ArrowDown01Icon} size={11} strokeWidth={2} /></span
  >{/snippet}

<div class="options">
  {#if capabilities.models.length}
    {#snippet modelChip()}{@render chip(modelName)}{/snippet}
    <Menu
      label={m.agent_model()}
      trigger={modelChip}
      triggerClass="option-chip"
      side="top"
      {disabled}
      entries={capabilities.models.map((choice) => ({
        kind: "item",
        id: choice.id,
        label: choice.label,
        checked: choice.id === model || choice.label === model,
      }))}
      onselect={(id) => !disabled && onchange("model", id)}
    />
  {/if}
  {#if capabilities.efforts.length}
    {#snippet effortChip()}{@render chip(
        effort ? effortLabel(effort) : m.agent_effort_default(),
      )}{/snippet}
    <Menu
      label={m.agent_effort()}
      trigger={effortChip}
      triggerClass="option-chip"
      side="top"
      {disabled}
      entries={capabilities.efforts.map((choice) => ({
        kind: "item",
        id: choice,
        label: effortLabel(choice),
        checked: choice === effort,
      }))}
      onselect={(id) => !disabled && onchange("effort", id)}
    />
  {/if}
  {#if capabilities.modes.length}
    {#snippet modeChip()}{@render chip(modeName)}{/snippet}
    <Menu
      label={m.agent_mode()}
      trigger={modeChip}
      triggerClass="option-chip"
      side="top"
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
    flex-wrap: wrap;
    align-items: center;
    gap: 2px;
    min-inline-size: 0;
  }

  .options :global(.option-chip:disabled) {
    opacity: 0.5;
  }

  .options :global(.option-chip) {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-inline-size: 180px;
    block-size: 28px;
    padding-inline: 8px 6px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    font-size: var(--text-label);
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

  .text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .chevron {
    display: grid;
    color: var(--color-faint);
    place-items: center;
  }

  @media (prefers-reduced-motion: reduce) {
    .options :global(.option-chip) {
      transition: none;
    }
  }
</style>
