<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import type {
    ControlPairAnswerV1,
    ControlPairV1,
    ControlPresetV1,
    ControlUiErrorV1,
  } from "$shared/ipc/bindings";
  import Button from "$shared/ui/Button";
  import PromptCard from "./PromptCard.svelte";

  let {
    card,
    onanswer,
  }: {
    card: ControlPairV1;
    onanswer: (answer: ControlPairAnswerV1) => Promise<ControlUiErrorV1 | null>;
  } = $props();
  let busy = $state(false);
  let failed = $state(false);
  let browserAccess = $state(false);
  let askStartStop = $state(false);

  const isCli = $derived(card.kind === "cli");
  const titles = {
    command_line: m.control_allow,
    read: m.control_pair_read,
    read_and_change: m.control_pair_change,
  };

  async function answer(preset?: ControlPresetV1) {
    if (busy) return;
    busy = true;
    failed = false;
    const error = await onanswer(
      preset
        ? {
            kind: "allow",
            preset,
            browser_access: !isCli && browserAccess,
            ask_start_stop: !isCli && askStartStop,
          }
        : { kind: "deny" },
    );
    if (error) busy = false;
    failed = error !== null && error !== "expired" && error !== "not_found";
  }
</script>

<PromptCard
  title={isCli ? m.control_pair_command() : m.control_pair_app({ name: card.name })}
  detail={card.parent_process ?? undefined}
  {failed}
>
  {#snippet options()}
    {#if !isCli}
      <label>
        <input type="checkbox" bind:checked={browserAccess} disabled={busy} />
        {m.control_pair_browser()}
      </label>
      <label>
        <input type="checkbox" bind:checked={askStartStop} disabled={busy} />
        {m.control_pair_agents()}
      </label>
    {/if}
  {/snippet}
  <Button variant="ghost" size="compact" disabled={busy} onclick={() => void answer()}>
    {m.control_deny()}
  </Button>
  {#each card.presets as preset (preset)}
    <Button
      variant={preset === "read_and_change" ? "secondary" : "primary"}
      size="compact"
      disabled={busy}
      onclick={() => void answer(preset)}
    >
      {titles[preset]()}
    </Button>
  {/each}
</PromptCard>

<style>
  label {
    display: flex;
    align-items: center;
    gap: 8px;
    min-block-size: 26px;
    font-size: var(--text-label);
  }

  input {
    flex: none;
    accent-color: var(--color-lit);
  }
</style>
