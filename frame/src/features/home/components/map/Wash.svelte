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
    background: linear-gradient(
      160deg,
      color-mix(in oklab, var(--color-text) 6%, var(--home-object)),
      color-mix(in oklab, var(--color-text) 2%, var(--home-object))
    );
  }

  .wash.tinted {
    background: linear-gradient(
      160deg,
      color-mix(in oklab, var(--tint) 18%, var(--home-object)),
      color-mix(in oklab, var(--tint) 6%, var(--home-object))
    );
  }
</style>
