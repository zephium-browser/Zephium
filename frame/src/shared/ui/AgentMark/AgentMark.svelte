<script lang="ts">
  /**
   * The agent's one mark, wherever it acts: a disc of two halves set a hair
   * apart, the request and the work it splits into. It never moves; the
   * shimmer on words is the only sign of work.
   */
  let { size = 14, quiet = false }: { size?: number; quiet?: boolean } = $props();
</script>

<svg
  class="agent-mark"
  class:quiet
  width={size}
  height={size}
  viewBox="0 0 16 16"
  aria-hidden="true"
  focusable="false"
>
  <path class="near" d="M12.24 3.06A6.5 6.5 0 0 0 3.06 12.24Z" />
  <path class="far" d="M3.76 12.94A6.5 6.5 0 0 0 12.94 3.76Z" />
</svg>

<style>
  .agent-mark {
    display: block;
    flex: none;
  }

  .near {
    fill: var(--color-agent-mark);
  }

  .far {
    fill: var(--color-agent-mark-deep);
  }

  .quiet .near {
    fill: currentcolor;
  }

  .quiet .far {
    fill: currentcolor;
    opacity: 0.5;
  }

  @media (forced-colors: active) {
    .near,
    .far {
      fill: CanvasText;
    }

    .far {
      opacity: 0.5;
    }
  }
</style>
