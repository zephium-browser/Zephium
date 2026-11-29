<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import type { Capabilities } from "$shared/ipc/bindings";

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
</script>

{#if capabilities.models.length}
  <select
    aria-label={m.agent_model()}
    value={model ?? ""}
    {disabled}
    onchange={(event) => onchange("model", event.currentTarget.value)}
  >
    <option value="" disabled>{model || m.agent_model()}</option>
    {#if model && !capabilities.models.some((choice) => choice.id === model)}
      <option value={model} disabled>{model}</option>
    {/if}
    {#each capabilities.models as choice (choice.id)}<option value={choice.id}
        >{choice.label}</option
      >{/each}
  </select>
{/if}
{#if capabilities.efforts.length}
  <select
    aria-label={m.agent_effort()}
    value={effort ?? ""}
    {disabled}
    onchange={(event) => onchange("effort", event.currentTarget.value)}
  >
    <option value="" disabled>{m.agent_effort()}</option>
    {#each capabilities.efforts as choice (choice)}<option value={choice}>{choice}</option>{/each}
  </select>
{/if}
{#if capabilities.modes.length}
  <select
    aria-label={m.agent_mode()}
    value={mode}
    {disabled}
    onchange={(event) => {
      const value = event.currentTarget.value;
      event.currentTarget.value = mode;
      onchange("mode", value);
    }}
  >
    {#if !capabilities.modes.some((choice) => choice.id === mode)}<option value={mode} disabled
        >{mode || m.agent_mode()}</option
      >{/if}
    {#each capabilities.modes as choice (choice.id)}<option value={choice.id}>{choice.label}</option
      >{/each}
  </select>
{/if}

<style>
  select {
    min-inline-size: 0;
    max-inline-size: 160px;
    min-block-size: 28px;
    padding-inline: 8px 4px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-control-compact);
    background: var(--color-fill);
    color: var(--color-text);
    font-size: var(--text-label);
  }
</style>
