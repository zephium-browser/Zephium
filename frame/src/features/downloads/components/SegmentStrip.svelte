<script lang="ts">
  import type { PrismJobView } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import { jobProgress, segmentSlices } from "../lib/prism-format";

  /** The file split into its connections: one lane per range, filled as
   *  each connection's share arrives. Without ranges it is one bar. */
  let { job }: { job: PrismJobView } = $props();

  let slices = $derived(segmentSlices(job.segments, job.total_bytes));
  let progress = $derived(jobProgress(job));
</script>

<span
  class="strip"
  role="progressbar"
  aria-label={m.prism_segments_label({ name: job.file_name })}
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={progress === undefined ? undefined : Math.round(progress * 100)}
  data-status={job.status}
  data-indeterminate={progress === undefined && !slices.length}
>
  {#if slices.length > 1}
    {#each slices as slice, index (index)}
      <span
        class="lane"
        data-segment={slice.status}
        style:left={`${slice.left * 100}%`}
        style:width={`${slice.width * 100}%`}
        ><i style:transform={`scaleX(${slice.filled})`}></i></span
      >
    {/each}
  {:else}
    <span class="lane whole"
      ><i style:transform={progress === undefined ? undefined : `scaleX(${progress})`}></i></span
    >
  {/if}
</span>

<style>
  .strip {
    position: relative;
    display: block;
    height: 4px;
    overflow: hidden;
    border-radius: 2px;
    background: var(--color-fill);
  }

  .lane {
    position: absolute;
    inset-block: 0;
    overflow: hidden;
  }

  /* A hairline gap between lanes shows where one connection's range ends. */
  .lane + .lane {
    border-inline-start: 1px solid var(--color-surface);
  }

  .whole {
    inset-inline: 0;
  }

  .lane i {
    display: block;
    height: 100%;
    background: linear-gradient(90deg, var(--color-lead-prism), var(--color-lead-prism-to));
    transform-origin: left center;
    transition: transform var(--motion-base) var(--ease-smooth);
  }

  .strip:dir(rtl) i {
    transform-origin: right center;
  }

  .lane[data-segment="retrying"] i {
    background: var(--color-warning);
  }

  .lane[data-segment="failed"] i {
    background: var(--color-danger);
  }

  .strip[data-status="paused"] i {
    background: var(--color-muted);
  }

  .strip[data-status="failed"] i {
    background: var(--color-danger);
  }

  .strip[data-status="completed"] i {
    background: var(--color-success);
  }

  .strip[data-indeterminate="true"] .whole i {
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
    .lane i {
      transition: none;
    }

    .strip[data-indeterminate="true"] .whole i {
      animation: none;
    }
  }
</style>
