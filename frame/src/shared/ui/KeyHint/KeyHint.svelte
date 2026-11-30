<script lang="ts">
  let {
    keys,
    label,
    tone = "control",
  }: {
    keys: string[];
    label?: string;
    /** Inherit draws the keys in the colour of what holds them, such as a filled button. */
    tone?: "control" | "inherit";
  } = $props();
</script>

<span class="ui-keys" data-tone={tone} aria-label={label}
  >{#each keys as key, i (i)}<kbd>{key}</kbd>{/each}</span
>

<style>
  .ui-keys {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }

  kbd {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    box-sizing: border-box;
    min-width: 18px;
    height: 18px;
    padding: 0 5px;
    border-radius: var(--radius-inset);
    background: var(--color-control);
    color: var(--color-muted);
    font-family: var(--font-mono);
    font-size: var(--text-caption);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  .ui-keys[data-tone="inherit"] kbd {
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    background: color-mix(in srgb, currentcolor 12%, transparent);
    color: inherit;
    opacity: 0.72;
  }

  @media (forced-colors: active) {
    kbd {
      border: 1px solid CanvasText;
    }
  }
</style>
