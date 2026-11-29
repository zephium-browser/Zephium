<script lang="ts">
  import type { DeskAgentMadeV1_Serialize as AgentMade } from "$shared/ipc/bindings";
  import { deskView } from "../../lib/desk";

  let { made }: { made: AgentMade } = $props();
  let view = $derived(deskView(made));
  // A plot's first series as bars or a line across the face: its shape, not its numbers.
  let shape = $derived.by(() => {
    if (view?.kind !== "plot") return null;
    const values = (view.spec.series[0]?.points ?? []).map((point) => point.y ?? 0).slice(0, 12);
    const top = Math.max(1, ...values);
    return { bars: view.spec.kind === "bars", values: values.map((value) => value / top) };
  });
  const W = 216;
  const H = 76;
</script>

<!-- What a made thing holds, small: its own shape at a glance, never its whole reading. -->
<span class="face" aria-hidden="true" data-kind={view?.kind ?? "none"}>
  {#if view?.kind === "sheet"}
    {@const columns = view.columns.slice(0, 3)}
    <span class="grid" style:grid-template-columns={`1.4fr repeat(${columns.length - 1}, 1fr)`}>
      {#each columns as column, n (n)}<span class="head">{column.label}</span>{/each}
      {#each view.rows.slice(0, 4) as row, r (r)}
        {#each columns as _, n (n)}<span class="cell" class:lead={n === 0}
            >{row.cells[n] ?? ""}</span
          >{/each}
      {/each}
    </span>
  {:else if view?.kind === "plot" && shape}
    <svg class="plot" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none">
      {#if shape.bars}
        {@const step = W / Math.max(1, shape.values.length)}
        {#each shape.values as value, n (n)}<rect
            x={n * step + step * 0.22}
            y={H - Math.max(3, value * (H - 6))}
            width={step * 0.56}
            height={Math.max(3, value * (H - 6))}
            rx="3"
          />{/each}
      {:else}
        {@const step = W / Math.max(1, shape.values.length - 1)}
        <polyline
          points={shape.values
            .map((value, n) => `${n * step},${H - 4 - value * (H - 10)}`)
            .join(" ")}
        />
      {/if}
    </svg>
  {:else if view?.kind === "plan"}
    <span class="steps">
      {#each view.steps.slice(0, 4) as step, n (n)}<span class="step"
          ><span class="when">{step.when ?? ""}</span><span class="dot"></span><span class="what"
            >{step.title}</span
          ></span
        >{/each}
    </span>
  {:else if view?.kind === "list"}
    <span class="items">
      {#each view.items.slice(0, 4) as item, n (n)}<span class="item" class:done={item.done}
          ><span class="box"></span><span class="what">{item.title}</span></span
        >{/each}
    </span>
  {:else if view?.kind === "picks"}
    <span class="picks">
      {#each view.items.slice(0, 3) as pick, n (n)}<span class="pick" class:best={pick.recommended}
          ><span class="name">{pick.name}</span>{#if pick.price}<span class="price"
              >{pick.price.display}</span
            >{/if}{#if pick.rating}<span class="rate">★ {pick.rating.value}</span>{/if}</span
        >{/each}
    </span>
  {:else if view?.kind === "document"}
    <span class="prose">{view.content.paragraphs.join(" ")}</span>
  {:else if view?.kind === "code"}
    <span class="code">{view.text.split("\n").slice(0, 6).join("\n")}</span>
  {:else}<span class="prose" dir="auto">{made.summary || made.title}</span>{/if}
</span>

<style>
  .face {
    position: absolute;
    inset: 0;
    display: block;
    overflow: hidden;
    padding: 12px 12px 10px;
    color: var(--color-label-secondary);
    font-size: 10px;
    line-height: 14px;
    text-align: start;
  }

  .grid {
    display: grid;
    gap: 3px 10px;
  }

  .head {
    overflow: hidden;
    color: var(--color-faint);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .cell {
    overflow: hidden;
    font-variant-numeric: tabular-nums;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .cell.lead {
    color: var(--color-text);
    font-weight: 600;
  }

  .plot {
    display: block;
    inline-size: 100%;
    block-size: 100%;
    overflow: visible;
  }

  .plot rect {
    fill: var(--chart-1);
    opacity: 0.85;
  }

  .plot polyline {
    fill: none;
    stroke: var(--chart-1);
    stroke-width: 2;
    stroke-linejoin: round;
    vector-effect: non-scaling-stroke;
  }

  .steps,
  .items,
  .picks {
    display: grid;
    gap: 5px;
  }

  .step,
  .item {
    display: flex;
    align-items: center;
    gap: 7px;
    min-inline-size: 0;
  }

  .when {
    flex: none;
    inline-size: 24px;
    color: var(--color-faint);
    font-weight: 600;
  }

  .dot {
    flex: none;
    inline-size: 5px;
    block-size: 5px;
    border-radius: 50%;
    background: var(--color-agent-mark-deep);
  }

  .what,
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .box {
    flex: none;
    inline-size: 9px;
    block-size: 9px;
    border: 1px solid var(--color-border-strong);
    border-radius: 3px;
  }

  .item.done .box {
    border-color: transparent;
    background: var(--color-agent-mark-deep);
  }

  .item.done .what {
    color: var(--color-faint);
    text-decoration: line-through;
  }

  .picks {
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 8px;
    block-size: 100%;
  }

  .pick {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-inline-size: 0;
    padding: 7px 8px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }

  /* The one it recommends is tinted, never rimmed. */
  .pick.best {
    background: color-mix(in oklab, var(--color-agent-mark-deep) 30%, var(--color-fill));
  }

  .name {
    color: var(--color-text);
    font-weight: 600;
    white-space: normal;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .price {
    font-variant-numeric: tabular-nums;
  }

  .rate {
    color: var(--color-faint);
  }

  .prose {
    display: -webkit-box;
    overflow: hidden;
    font-size: 10.5px;
    line-height: 15px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 6;
    line-clamp: 6;
  }

  .code {
    display: block;
    overflow: hidden;
    font-family: var(--font-mono);
    font-size: 9.5px;
    line-height: 14px;
    white-space: pre;
  }
</style>
