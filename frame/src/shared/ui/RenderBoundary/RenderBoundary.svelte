<script lang="ts">
  import type { Snippet } from "svelte";
  let {
    children,
    title,
    retryLabel,
    onFailure,
    fill = false,
  }: {
    children: Snippet;
    title: string;
    retryLabel: string;
    onFailure?: () => void;
    /** Stand the failure in the middle of the area it fills, clear of anything over its edges. */
    fill?: boolean;
  } = $props();
</script>

<svelte:boundary onerror={() => onFailure?.()}>
  {@render children()}
  {#snippet failed(_error, reset)}
    <div class="failure" class:fill role="alert">
      <p>{title}</p>
      <button type="button" onclick={reset}>{retryLabel}</button>
    </div>
  {/snippet}
</svelte:boundary>

<style>
  .failure {
    display: grid;
    justify-items: start;
    gap: 12px;
    padding: 16px;
    color: var(--color-text);
  }

  .fill {
    position: absolute;
    inset: 0;
    z-index: 1;
    place-content: center;
    justify-items: center;
    text-align: center;
  }

  p {
    margin: 0;
  }

  button {
    border: 1px solid var(--color-border);
    border-radius: var(--radius-row);
    padding: 6px 12px;
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
  }

  button:focus-visible {
    outline: 2px solid var(--color-accent);
    outline-offset: 2px;
  }
</style>
