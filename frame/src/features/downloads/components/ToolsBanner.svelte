<script lang="ts">
  import Button from "$shared/ui/Button";
  import * as m from "$shared/i18n/messages";
  import { prism } from "../lib/prism.svelte";

  let installing = $derived(prism.toolsInstalling());
  let progress = $derived(prism.toolsProgress());
  let share = $derived(
    progress?.total_bytes && progress.total_bytes > 0
      ? Math.min(1, (progress.bytes_done ?? 0) / progress.total_bytes)
      : undefined,
  );
</script>

<div class="tools-banner" data-failed={prism.toolsFailed()}>
  <div class="copy">
    <strong>{m.prism_picker_tools_title()}</strong>
    <span
      >{prism.toolsFailed()
        ? m.prism_tools_failed()
        : installing && progress
          ? m.prism_tools_installing({ tool: progress.tool })
          : m.prism_picker_tools_body()}</span
    >
  </div>
  {#if installing}
    <span
      class="track"
      role="progressbar"
      aria-label={m.prism_tools_install()}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={share === undefined ? undefined : Math.round(share * 100)}
      data-indeterminate={share === undefined}
      ><i style:transform={share === undefined ? undefined : `scaleX(${share})`}></i></span
    >
  {:else}
    <Button size="compact" variant="primary" onclick={() => void prism.installTools()}
      >{m.prism_tools_install()}</Button
    >
  {/if}
</div>

<style>
  .tools-banner {
    display: grid;
    gap: 8px;
    padding: 10px;
    border-radius: var(--radius-row);
    background: var(--color-fill);
  }

  .copy {
    display: grid;
    gap: 2px;
    font-size: var(--text-caption);
  }

  .copy strong {
    font-size: var(--text-label);
    font-weight: 600;
  }

  .copy span {
    color: var(--color-muted);
  }

  .tools-banner[data-failed="true"] strong {
    color: var(--color-danger);
  }

  .track {
    position: relative;
    height: 3px;
    overflow: hidden;
    border-radius: 2px;
    background: var(--color-fill-strong);
  }

  .track i {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: linear-gradient(90deg, var(--color-lead-prism), var(--color-lead-prism-to));
    transform-origin: left center;
    transition: transform var(--motion-base) var(--ease-smooth);
  }

  .track[data-indeterminate="true"] i {
    width: 35%;
    animation: sweep 1.2s var(--ease-smooth) infinite;
  }

  @keyframes sweep {
    from {
      translate: -100% 0;
    }

    to {
      translate: 300% 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .track i {
      transition: none;
    }

    .track[data-indeterminate="true"] i {
      animation: none;
    }
  }
</style>
