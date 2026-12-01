<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import type { AgentFolderV1 } from "$shared/ipc/bindings";
  import Button from "$shared/ui/Button";
  let {
    folder,
    pending,
    ontrust,
  }: { folder: AgentFolderV1; pending: boolean; ontrust: () => void } = $props();
</script>

<div class="trust">
  <strong>{m.agent_trust_title()}</strong>
  <p>{m.agent_trust_note()}</p>
  {#if folder.settings_files.length}
    <ul>
      {#each folder.settings_files as file, index (index)}<li>{file}</li>{/each}
    </ul>
  {/if}
  <Button variant="secondary" disabled={pending} onclick={ontrust}>{m.agent_trust_folder()}</Button>
</div>

<style>
  .trust {
    display: grid;
    justify-items: start;
    gap: 8px;
    padding: 12px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-row);
    background: var(--color-fill);
  }

  p,
  ul {
    margin: 0;
  }

  ul {
    padding-inline-start: 16px;
    font: var(--text-label) var(--font-mono);
  }
</style>
