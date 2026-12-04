<script lang="ts">
  /**
   * The ground a real picture fades in over while it loads: the site's own
   * colour, faint. Never a mark or a letter: where there is no picture there
   * is no slot at all.
   */
  let { colour }: { colour: string | null } = $props();
</script>

<span class="wash" class:tinted={!!colour} style:--tint={colour ?? undefined} aria-hidden="true"
></span>

<style>
  .wash {
    position: absolute;
    inset: 0;
    background: var(--color-fill);
  }

  .wash.tinted {
    background: color-mix(in oklab, var(--tint) 10%, var(--home-object));
  }
</style>
