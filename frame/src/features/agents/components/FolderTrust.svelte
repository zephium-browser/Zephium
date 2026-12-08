<script lang="ts">
  import type { Snippet } from "svelte";
  import * as m from "$shared/i18n/messages";
  import type { AgentFolderV1 } from "$shared/ipc/bindings";
  import Button from "$shared/ui/Button";
  let {
    folder,
    pending,
    ontrust,
    more,
  }: {
    folder: AgentFolderV1;
    pending: boolean;
    ontrust: () => void;
    /** Other ways on, beside Trust, such as another folder. */
    more?: Snippet;
  } = $props();
</script>

<div class="trust">
  <strong>{m.agent_trust_title()}</strong>
  <p>{m.agent_trust_note()}</p>
  {#if folder.settings_files.length}
    <ul>
      {#each folder.settings_files as file, index (index)}<li>{file}</li>{/each}
    </ul>
  {/if}
  <div class="actions">
    <Button variant="secondary" disabled={pending} onclick={ontrust}
      >{m.agent_trust_folder()}</Button
    >{@render more?.()}
  </div>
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

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  ul {
    padding-inline-start: 16px;
    font: var(--text-label) var(--font-mono);
  }
</style>
