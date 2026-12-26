<script lang="ts" generics="P extends Record<string, unknown>">
  import type { Component, Snippet } from "svelte";
  import RenderBoundary from "../RenderBoundary";
  import { loadView } from "./load";
  let {
    loader,
    loaderKey,
    children,
    loadingLabel,
    failureLabel,
    retryLabel,
    inline = false,
    onretry,
  }: {
    loader: () => Promise<{ default: Component<P> }>;
    loaderKey?: object;
    children: Snippet<[Component<P>]>;
    loadingLabel: string;
    failureLabel: string;
    retryLabel: string;
    inline?: boolean;
    onretry?: () => void;
  } = $props();
  let component = $state.raw<Component<P> | null>(null);
  let failed = $state(false);
  let attempt = $state(0);
  function retry() {
    onretry?.();
    attempt++;
  }
  $effect(() => {
    const load = loader;
    const key = loaderKey ?? load;
    void attempt;
    let current = true;
    component = null;
    failed = false;
    void Promise.resolve()
      .then(() => (current ? loadView(load, key) : null))
      .then(
        (module) => {
          if (current && module) component = module.default;
        },
        () => {
          if (current) failed = true;
        },
      );
    return () => {
      current = false;
    };
  });
</script>

{#if failed && inline}
  <button class="inline" type="button" aria-label={`${failureLabel} ${retryLabel}`} onclick={retry}
    >{retryLabel}</button
  >
{:else if failed}
  <div class="load-state" role="alert">
    <p>{failureLabel}</p>
    <button type="button" onclick={retry}>{retryLabel}</button>
  </div>
{:else if component}
  <RenderBoundary title={failureLabel} {retryLabel}>
    {@render children(component)}
  </RenderBoundary>
{:else if !inline}
  <div class="load-state" role="status">{loadingLabel}</div>
{/if}

<style>
  .load-state {
    display: grid;
    justify-items: start;
    gap: 12px;
    padding: 16px;
    color: var(--color-text);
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

  .inline {
    max-inline-size: 100%;
    overflow: hidden;
    border: 0;
    padding: 4px 8px;
    background: transparent;
    color: var(--color-label-secondary);
    font-size: var(--text-caption);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .inline:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  button:focus-visible {
    outline: 2px solid var(--color-accent);
    outline-offset: 2px;
  }
</style>
