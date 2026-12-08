<script lang="ts">
  import DataTable, {
    type TableColumn,
    type TableRow,
    type TableSort,
  } from "$shared/ui/data/DataTable";
  import EvidenceChips from "$shared/ui/data/Artifact/EvidenceChips.svelte";
  import * as m from "$shared/i18n/messages";
  import type { ObjectActions, SheetView } from "../../lib/types";
  import {
    bests,
    cellOrder,
    figure,
    filled,
    fitColumns,
    host,
    numeric,
    revisedCell,
    scales,
    yesNo,
  } from "../../lib/sheet";
  import { versus } from "../../lib/versus";
  import { knownMaker, vendorHost } from "../../lib/vendors";
  import { parseRating } from "../../lib/rating";
  import { sheetBars } from "../../lib/answer";
  import Title from "./Title.svelte";
  import Mark, { hasMark } from "./Mark.svelte";
  import ZephiumMark, { isZephium } from "./ZephiumMark.svelte";
  import YesNo from "./YesNo.svelte";
  import Rating from "./Rating.svelte";
  import CompareBars from "./CompareBars.svelte";
  let {
    object,
    actions = {},
    rows: shown = 8,
    centre = false,
  }: {
    object: SheetView;
    actions?: ObjectActions;
    /** Rows the canvas shows before the rest are read in the centre. */
    rows?: number;
    /** Opened in the centre: every row, every column. */
    centre?: boolean;
  } = $props();
  const first = $derived(object.columns[0]);
  /** A few named things compared: they stand as columns, the measures read down. */
  const facing = $derived(versus(object));
  /** The answer's one recommended row, as the run names it; the sheet never guesses one. */
  const pick = $derived(object.pick ?? null);
  /** The column three or more rows compare on, as bars: the pick lit. */
  const bars = $derived(sheetBars(object));
  const best = $derived(bests(object));
  /** Figures three or more things compare on read as bars too, to their column's largest; a chart says it once instead. */
  const scale = $derived(bars ? [] : scales(object));
  const share = (at: number, text: string) => {
    const top = scale[at];
    const value = top ? cellOrder(object.columns[at]!, text) : null;
    return top && typeof value === "number" ? value / top : null;
  };
  let width = $state(0);
  /** Every column once the person asks for them; they scroll inside the sheet. */
  let wide = $state(false);
  /** The columns that say something; one empty in every row is left out. */
  const said = $derived(
    object.columns.map((_, index) => index).filter((index) => index > 0 && filled(object, index)),
  );
  /** Those that carry most in the width the sheet stands at. */
  const fitted = $derived(width ? fitColumns(object, width - 44) : said);
  const kept = $derived(centre || wide ? said : fitted);
  const hidden = $derived(said.length - fitted.length);
  const columns = $derived<TableColumn[]>(
    kept.map((at) => {
      const column = object.columns[at]!;
      return {
        key: String(at),
        label:
          column.unit && column.kind !== "money"
            ? `${column.label} (${column.unit})`
            : column.label,
        numeric: numeric(column),
        centered: column.kind === "yes_no" || column.kind === "rating",
        sortable: object.rows.length > 2 && column.kind !== "link",
      };
    }),
  );
  const rows = $derived<TableRow[]>(
    object.rows.map((row, index) => ({
      key: String(index),
      label: row.cells[0] ?? "",
      cells: Object.fromEntries(row.cells.map((cell, at) => [String(at), cell])),
      sort: Object.fromEntries(
        object.columns.map((column, at) => [String(at), cellOrder(column, row.cells[at] ?? "")]),
      ),
    })),
  );
  let sort = $state<TableSort | null>(null);
  const labels = $derived({
    rowHeading: first?.label ?? "",
    actions: m.work_actions(),
    empty: m.work_empty_data(),
    missing: "",
    unavailable: m.work_artifact_unavailable(),
    previous: m.work_previous(),
    next: m.work_next(),
    range: (from: number, to: number, total: number) =>
      m.work_table_range({ first: from, last: to, total }),
  });
  /**
   * The maker's own logo: the row's when it names a known maker, else a known
   * product its name is. Never the icon of the site it was read from: a shop's
   * or a CMS's mark is not the product's.
   */
  function logo(index: number): string | null {
    const row = object.rows[index];
    const candidates = [
      knownMaker(row?.entity?.logo) ? row?.entity?.logo : null,
      ...(first?.kind === "entity" ? [vendorHost(undefined, row?.cells[0] ?? "")] : []),
    ].filter((entry): entry is string => !!entry);
    return candidates.find((entry) => hasMark(entry)) ?? candidates[0] ?? null;
  }
  const revised = (index: number, at: number) =>
    !!object.revisedCells?.includes(
      revisedCell(object.rows[index]?.cells[0] ?? "", object.columns[at]?.label ?? ""),
    );
  const limit = $derived(centre ? object.rows.length : shown);
  /** A dash stands in some shown cell: the sheet says once what it means, unless its note does. */
  const gaps = $derived(
    !object.note &&
      object.rows
        .slice(0, facing ? undefined : limit)
        .some((row) =>
          (facing ? said : kept).some(
            (at) => object.columns[at]?.kind !== "yes_no" && !(row.cells[at] ?? "").trim(),
          ),
        ),
  );
  /** Where the columns run on past the sheet's edge, each side. */
  let more = $state({ before: false, after: false });
  let table = $state<HTMLElement>();
  function measure(scroller: Element | null | undefined) {
    if (!(scroller instanceof HTMLElement)) return;
    const end = scroller.scrollWidth - scroller.clientWidth;
    more = { before: scroller.scrollLeft > 1, after: end - scroller.scrollLeft > 1 };
  }
  $effect(() => {
    void kept;
    void width;
    const scroller = table?.querySelector(".table-scroll");
    const frame = requestAnimationFrame(() => measure(scroller));
    return () => cancelAnimationFrame(frame);
  });
</script>

{#snippet citation(index: number)}
  {@const key = object.rows[index]?.sources?.[0]}
  {@const reference = key ? object.sources?.[key] : undefined}
  {#if reference}<EvidenceChips
      references={[reference]}
      compact
      onevidence={actions.evidence}
    />{/if}
{/snippet}

{#snippet subject(index: number, size: number)}
  {@const row = object.rows[index]}
  {#if row?.entity?.picture}<span class="picture"
      ><img
        src={row.entity.picture.src}
        alt=""
        decoding="async"
        loading="lazy"
        width={size + 8}
        height={size + 8}
      /></span
    >{:else if isZephium(row?.cells[0] ?? "")}<ZephiumMark {size} />{:else if logo(index)}<Mark
      address={logo(index)!}
      {size}
    />{/if}
{/snippet}

{#snippet value(index: number, at: number)}
  {@const column = object.columns[at]!}
  {@const text = object.rows[index]?.cells[at] ?? ""}
  {@const marked = best[at]?.has(String(index))}
  {#if !text.trim() && column.kind !== "yes_no"}<span class="none" title={m.work_object_unknown()}
      >–</span
    >
  {:else if column.kind === "yes_no"}<YesNo value={yesNo(text)} size={16} />
  {:else if column.kind === "rating"}
    {@const score = parseRating(text)}
    {#if score}<Rating rating={score} />{:else}<span class="text" title={text}>{text}</span>{/if}
  {:else if column.kind === "entity"}
    {@const known = vendorHost(undefined, text)}
    <span class="subject"
      >{#if isZephium(text)}<ZephiumMark size={16} />{:else if known}<Mark
          address={known}
          size={16}
        />{/if}<span class="name">{text}</span></span
    >
  {:else if column.kind === "tag"}{#if text.trim()}<span class="tag">{text}</span>{/if}
  {:else if column.kind === "link"}
    <a
      class="link nodrag"
      href={text}
      onclick={(event) => {
        if (!actions.link) return;
        event.preventDefault();
        actions.link(text);
      }}><Mark address={text} size={14} /><span>{host(text)}</span></a
    >
  {:else if numeric(column)}
    {@const part = share(at, text)}
    <span class="figure" class:best={marked}>{figure(column, text)}</span>{#if part !== null}<span
        class="bar"
        class:best={marked}
        aria-hidden="true"><span style:inline-size="{Math.max(2, part * 100)}%"></span></span
      >{/if}
  {:else}<span class="text" title={text}>{text}</span>{/if}
{/snippet}

{#if facing}
  <section class="sheet versus" class:centre aria-label={object.title}>
    {#if object.title}<Title text={object.title} />{/if}
    <div class="grid" role="table" aria-label={object.title} style:--columns={object.rows.length}>
      <div class="line contenders" role="row">
        <span class="measure" role="columnheader"></span>
        {#each object.rows as row, index (index)}<div
            class="contender"
            class:added={object.addedRows?.includes(row.cells[0] ?? "")}
            class:pick={pick === index}
            role="columnheader"
          >
            <span class="face">{@render subject(index, 28)}</span>
            <span class="who">{row.cells[0] ?? ""}</span>
            {@render citation(index)}
            {#if pick === index}<span class="pick-tag">{m.work_pick_top()}</span>{/if}
          </div>{/each}
      </div>
      {#each said as at (at)}{@const column = object.columns[at]!}
        <div class="line" role="row">
          <span
            class="measure"
            class:added={object.addedColumns?.includes(column.label)}
            role="rowheader"
            >{column.unit && column.kind !== "money"
              ? `${column.label} (${column.unit})`
              : column.label}</span
          >
          {#each object.rows as _, index (index)}<span
              class="value"
              class:added={object.addedRows?.includes(object.rows[index]?.cells[0] ?? "") ||
                object.addedColumns?.includes(column.label) ||
                revised(index, at)}
              class:pick={pick === index}
              class:centred={column.kind === "yes_no" || column.kind === "rating"}
              role="cell">{@render value(index, at)}</span
            >{/each}
        </div>{/each}
    </div>
    {#if bars}<div class="chart"><CompareBars label={bars.label} bars={bars.entries} /></div>{/if}
    {#if object.note || gaps}<footer>
        <p class="note">{object.note || m.work_sheet_unknown_note()}</p>
      </footer>{/if}
  </section>
{:else}
  <section class="sheet" class:centre aria-label={object.title} bind:clientWidth={width}>
    {#if object.title}<Title text={object.title} />{/if}
    <div
      class="nodrag table"
      class:before={more.before}
      class:after={more.after}
      class:nowheel={more.before || more.after}
      bind:this={table}
      onscrollcapture={(event) => measure(event.target as Element)}
    >
      <DataTable
        caption={object.title ?? ""}
        showCaption={false}
        {columns}
        {rows}
        {labels}
        plain
        headSortable={object.rows.length > 2}
        bind:sort
        {limit}
      >
        {#snippet head(row)}
          <span class="subject" class:added={object.addedRows?.includes(row.label)}
            >{@render subject(Number(row.key), 18)}<span class="name">{row.label}</span
            >{#if pick === Number(row.key)}<span class="pick-tag">{m.work_pick_top()}</span
              >{/if}</span
          >
          {@render citation(Number(row.key))}
        {/snippet}
        {#snippet cell(row, column)}
          {#if object.addedRows?.includes(row.label) || object.addedColumns?.includes(object.columns[Number(column.key)]!.label) || revised(Number(row.key), Number(column.key))}
            <span class="added">{@render value(Number(row.key), Number(column.key))}</span>
          {:else}{@render value(Number(row.key), Number(column.key))}{/if}
        {/snippet}
      </DataTable>
    </div>
    {#if bars}<div class="chart"><CompareBars label={bars.label} bars={bars.entries} /></div>{/if}
    {#if object.rows.length > limit || object.note || gaps || (hidden > 0 && !centre)}
      <footer>
        {#if object.note || gaps}<p class="note">
            {object.note || m.work_sheet_unknown_note()}
          </p>{/if}
        <span class="more">
          {#if hidden > 0 && !centre}<button
              type="button"
              class="all nodrag nopan"
              aria-expanded={wide}
              onclick={() => (wide = !wide)}
              >{wide
                ? m.work_sheet_fewer_columns()
                : hidden === 1
                  ? m.work_sheet_more_column()
                  : m.work_sheet_more_columns({ count: hidden })}</button
            >{/if}
          {#if object.rows.length > limit}<button
              type="button"
              class="all nodrag nopan"
              onclick={() => actions.open?.(object.id)}
              >{m.work_object_show_all({ count: object.rows.length })}</button
            >{/if}
        </span>
      </footer>
    {/if}
  </section>
{/if}

<style>
  .sheet {
    display: flex;
    flex-direction: column;
    gap: 14px;
    box-sizing: border-box;
    inline-size: 100%;
    padding: 20px 22px 16px;
    border-radius: var(--radius-card);
    background: var(--color-surface);
    box-shadow: var(--shadow-raised);
    color: var(--color-text);
    font-size: var(--text-body);
  }

  .subject {
    display: inline-flex;
    align-items: center;
    gap: 10px;
  }

  /* A name wraps between its words, never inside one. */
  .name {
    overflow-wrap: normal;
    text-wrap: pretty;
  }

  .picture {
    display: inline-flex;
    flex: none;
    overflow: hidden;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }

  /* A row thumbnail is a few dozen pixels: a photo fills its square, whatever it shows. */
  .picture img {
    display: block;
    object-fit: cover;
  }

  .text {
    min-inline-size: 12ch;
    max-inline-size: 34ch;
    color: var(--color-label-secondary);
    overflow-wrap: break-word;
    text-wrap: pretty;
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 4;
    line-clamp: 4;
  }

  /* Columns that run on past the edge fade into it; the subject column stays. */
  .table.after :global(.table-scroll) {
    mask-image: linear-gradient(to left, transparent, black 48px);
  }

  .table.before :global(tbody th),
  .table.before :global(thead th:first-child) {
    box-shadow: 1px 0 0 var(--color-border);
  }

  .table :global(thead th:first-child) {
    position: sticky;
    inset-inline-start: 0;
    z-index: 1;
    background: var(--color-surface);
  }

  .figure {
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  /* The best figure is set heavier, in place: every figure keeps one shape. */
  .figure.best {
    font-weight: 650;
  }

  /* A figure's share of its column's largest, under it: the comparison read at a glance. */
  .bar {
    display: block;
    inline-size: min(100%, 120px);
    block-size: 3px;
    margin-block-start: 6px;
  }

  .bar > span {
    display: block;
    block-size: 100%;
    border-radius: 2px;
    background: var(--color-fill-strong);
  }

  .bar.best > span {
    background: var(--color-term);
  }

  /* Right-aligned figures: the bar stands and grows from the same edge. */
  .table .bar,
  .table .bar > span {
    margin-inline-start: auto;
  }

  /* Nothing comparable to say: a quiet dash, never a blank a reader takes for a gap. */
  .none {
    color: var(--color-faint);
  }

  .tag {
    display: inline-block;
    padding: 2px 8px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    white-space: nowrap;
  }

  .link {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--color-label-secondary);
    text-decoration: none;
  }

  .link:hover span {
    color: var(--color-text);
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  footer {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 16px;
  }

  .more {
    display: flex;
    flex: none;
    gap: 16px;
    margin-inline-start: auto;
  }

  .note {
    margin: 0;
    color: var(--color-faint);
    font-size: var(--text-caption);
  }

  .all {
    flex: none;
    padding: 0;
    border: 0;
    background: none;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    font-weight: 500;
    cursor: default;
  }

  .all:hover {
    color: var(--color-text);
  }

  /* Contenders as columns under their marks, the measures read down, the pick on a soft ground. */
  .grid {
    display: flex;
    flex-direction: column;
  }

  .line {
    display: grid;
    grid-template-columns: 144px repeat(var(--columns), minmax(0, 1fr));
    column-gap: 4px;
  }

  .contenders {
    align-items: end;
  }

  .contender {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    padding: 12px 12px 14px;
    border-start-start-radius: var(--radius-row);
    border-start-end-radius: var(--radius-row);
  }

  .face {
    display: flex;
    align-items: center;
    min-block-size: 28px;
  }

  .face :global(.picture) {
    border-radius: var(--radius-inset);
  }

  .who {
    font-size: var(--text-reading);
    font-weight: 650;
    line-height: 1.25;
    letter-spacing: -0.01em;
    text-wrap: balance;
  }

  .pick-tag {
    color: var(--color-term);
    font-size: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }

  .measure {
    padding: 12px 12px 12px 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 500;
    line-height: 18px;
  }

  .value {
    min-inline-size: 0;
    padding: 12px;
    color: var(--color-label-secondary);
    line-height: 18px;
    overflow-wrap: break-word;
    text-wrap: pretty;
  }

  /* The comparison's number as bars, under the table it is read from. */
  .chart {
    padding-block-start: 16px;
    border-block-start: 1px solid var(--color-border);
  }

  .line + .line .measure,
  .line + .line .value {
    border-block-start: 1px solid var(--color-border);
  }

  .value.centred {
    display: flex;
    align-items: flex-start;
  }

  .pick {
    background: var(--color-term-wash);
  }

  .grid > .line:last-child .value.pick {
    border-end-start-radius: var(--radius-row);
    border-end-end-radius: var(--radius-row);
  }

  .versus footer {
    padding-block-start: 2px;
  }

  .sheet .added {
    background: var(--color-accent-soft);
    box-shadow: inset 0 -2px var(--color-accent);
  }
</style>
