<script lang="ts">
  /** One bar per thing compared on one number: names aligned, values at the bar's end, the pick lit. */
  type Bar = { name: string; value: number; display: string; pick: boolean };
  let { label, bars }: { label: string; bars: readonly Bar[] } = $props();
  const top = $derived(Math.max(0, ...bars.map((bar) => bar.value)));
</script>

<figure class="bars" aria-label={label}>
  <figcaption>{label}</figcaption>
  <ul>
    {#each bars as bar, index (index)}
      <li class:pick={bar.pick}>
        <span class="name">{bar.name}</span>
        <span class="track" aria-hidden="true"
          ><span
            class="fill"
            style:inline-size="{top ? Math.max(1.5, (bar.value / top) * 100) : 0}%"
          ></span></span
        >
        <span class="value" title={bar.display}>{bar.display}</span>
      </li>
    {/each}
  </ul>
</figure>

<style>
  .bars {
    display: flex;
    flex-direction: column;
    gap: 12px;
    margin: 0;
  }

  figcaption {
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 500;
  }

  ul {
    display: grid;
    grid-template-columns: minmax(96px, max-content) minmax(120px, 1fr) max-content;
    gap: 10px 14px;
    align-items: center;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: contents;
  }

  .name {
    max-inline-size: 200px;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 16px;
    text-wrap: balance;
  }

  .track {
    display: block;
    block-size: 10px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }

  .fill {
    display: block;
    block-size: 100%;
    border-radius: inherit;
    background: var(--color-fill-strong);
  }

  .value {
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .pick .name,
  .pick .value {
    color: var(--color-text);
    font-weight: 600;
  }

  .pick .fill {
    background: var(--color-term);
  }
</style>
