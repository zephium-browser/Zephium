<script lang="ts">
  import { getContext } from "svelte";
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import { canvasFar, focusStop } from "$shared/canvas";
  import EngineMark from "$shared/ui/EngineMark";
  import Button from "$shared/ui/Button";
  import IconButton from "$shared/ui/IconButton";
  import * as m from "$shared/i18n/messages";
  import type { LedgerEntry } from "$domain/home";
  import { desks } from "$domain/desks";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import { TRAIL } from "../../lib/spine";
  import Mark from "./Mark.svelte";
  import Sheet from "./Sheet.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "trail" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let thread = $derived(data.item.thread);
  let newest = $derived(thread.moments.at(-1)!);
  let pages = $derived(
    thread.moments
      .flatMap((moment) => moment.pages)
      .toSorted((a, b) => Number(!a.frame) - Number(!b.frame))
      .slice(0, 4),
  );
  let results = $derived(thread.moments.findLast((moment) => moment.results)?.results ?? null);
  let reading = $derived(newest.state === "reading" && pages.length === 0);
  let finding = $derived(thread.moments.findLast((moment) => moment.finding)?.finding ?? null);
  let contacted = $derived(thread.moments.reduce((sum, moment) => sum + moment.contacted, 0));
  const WELL = TRAIL.width - 24;
  const GAP = 4;
  const half = (WELL - GAP) / 2;
  const short = (TRAIL.frames - GAP) / 2;
  /** Where each frame stands in the well, by how many there are. */
  let slots = $derived(
    [
      [],
      [[0, 0, WELL, TRAIL.frames]],
      [
        [0, 0, half, TRAIL.frames],
        [half + GAP, 0, half, TRAIL.frames],
      ],
      [
        [0, 0, half, TRAIL.frames],
        [half + GAP, 0, half, short],
        [half + GAP, short + GAP, half, short],
      ],
      [
        [0, 0, half, short],
        [half + GAP, 0, half, short],
        [0, short + GAP, half, short],
        [half + GAP, short + GAP, half, short],
      ],
    ][pages.length]!,
  );
  const clock = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
  const day = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });
  let when = $derived.by(() => {
    const asked = new Date(thread.updated);
    const same = asked.toDateString() === new Date().toDateString();
    return same ? clock.format(asked) : `${day.format(asked)}, ${clock.format(asked)}`;
  });

  let ledger = $state<readonly LedgerEntry[] | "reading" | "unavailable" | null>(null);
  const KIND: Record<LedgerEntry["kind"], () => string> = {
    engine: m.spine_ledger_engine,
    cookieless_read: m.spine_ledger_cookieless,
    engine_icon: m.spine_ledger_engine_icon,
    fallback_icon: m.spine_ledger_fallback_icon,
  };
  async function showLedger() {
    if (ledger) {
      ledger = null;
      return;
    }
    ledger = "reading";
    const answers = await Promise.all(
      thread.moments.map((moment) => top.ledger?.(moment.id) ?? Promise.resolve(null)),
    );
    if (ledger !== "reading") return;
    const all = answers.flatMap((answer) => answer ?? []);
    const rows = all.filter(
      (row, index) =>
        all.findIndex((other) => other.kind === row.kind && other.host === row.host) === index,
    );
    ledger = rows.length ? rows : "unavailable";
  }
  function keys(event: KeyboardEvent) {
    if (event.key === " ") event.preventDefault();
    if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
      event.preventDefault();
      const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
      askMove(box.left + 16, box.top + 16);
    }
  }
  /** A thread native keeps moves whole; one the desk drew alone moves by its moments. */
  function askMove(x: number, y: number) {
    const from = desks.current?.id;
    if (!from) return;
    desks.askMove({
      from,
      items: thread.id.startsWith("t:")
        ? thread.moments.map((moment) => ({ kind: "moment" as const, moment: moment.id }))
        : [{ kind: "thread", thread: thread.id }],
      label: thread.title,
      at: { x, y },
    });
  }
  $effect(() => {
    if (!ledger) return;
    const close = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      ledger = null;
    };
    window.addEventListener("keydown", close, true);
    return () => window.removeEventListener("keydown", close, true);
  });
</script>

<div
  class="trail"
  class:current={data.item.current}
  style:inline-size={`${data.item.box.width}px`}
  style:block-size={`${data.item.box.height}px`}
>
  <div
    class="open"
    role="button"
    tabindex="-1"
    aria-label={data.item.current
      ? m.spine_trail_current({ text: thread.title })
      : m.spine_trail_name({ text: thread.title })}
    aria-current={data.item.current ? "true" : undefined}
    aria-busy={reading}
    {@attach at(id)}
    onclick={() => top.activate(id)}
    oncontextmenu={(event) => {
      event.preventDefault();
      askMove(event.clientX, event.clientY);
    }}
    onkeydown={keys}
    onkeyup={(event) => {
      if (event.key === " ") top.activate(id);
    }}
  >
    <span class="well" style:block-size={`${TRAIL.frames}px`}>
      {#if reading}
        <span class="loading" aria-hidden="true"><span></span><span></span><span></span></span>
      {:else if pages.length === 0}
        <span class="results">
          <Sheet picture={results} width={WELL} height={TRAIL.frames}>
            <span class="face empty">
              {#if newest.engine}<EngineMark engine={newest.engine} size={20} />{/if}
              <span>{newest.state === "failed" ? m.home_open_failed() : m.spine_no_pages()}</span>
            </span>
          </Sheet>
          {#if results && newest.engine}<span class="badge"
              ><EngineMark engine={newest.engine} size={14} /></span
            >{/if}
        </span>
      {:else if !far?.far}
        {#each pages as page, index (`${page.moment}/${page.id}`)}
          {@const [x, y, width, height] = slots[index]!}
          <span
            class="frame"
            style:inset-inline-start={`${x}px`}
            style:inset-block-start={`${y}px`}
          >
            <Sheet picture={page.frame} width={width!} height={height!}>
              <span class="face"
                ><Mark
                  image={top.icon(page.icon)}
                  name={page.host}
                  host={page.host}
                  size={height! > 60 ? 28 : 20}
                /></span
              >
            </Sheet>
          </span>
        {/each}
      {/if}
    </span>
    <span class="question" dir="auto">{thread.title}</span>
    {#if reading}
      <span class="finding">{m.spine_reading()}</span>
    {:else if finding}
      <span class="finding" dir="auto">{finding}</span>
    {/if}
    <span class="foot">
      {#if newest.engine}<EngineMark engine={newest.engine} size={12} />{/if}
      <span class="time">{when}</span>
      {#if thread.moments.length > 1}<span class="count"
          >· {m.spine_moments({ count: thread.moments.length })}</span
        >{/if}
    </span>
  </div>
  {#if contacted > 0 && !far?.far}
    <span class="contacted">
      <Button variant="link" tabindex={-1} aria-expanded={!!ledger} onclick={showLedger}
        >{contacted === 1
          ? m.spine_contacted_one()
          : m.spine_contacted({ count: contacted })}</Button
      >
    </span>
  {/if}
  {#if ledger}
    <div class="ledger" role="group" aria-label={m.spine_ledger_title()}>
      <span class="ledger-head">
        <span>{m.spine_ledger_title()}</span>
        <IconButton
          icon={Cancel01Icon}
          size={12}
          buttonSize={22}
          shape="circle"
          label={m.spine_ledger_close()}
          onclick={() => (ledger = null)}
        />
      </span>
      {#if ledger === "reading"}
        <span class="ledger-note">{m.spine_reading()}</span>
      {:else if ledger === "unavailable"}
        <span class="ledger-note">{m.spine_ledger_unavailable()}</span>
      {:else}
        <span class="rows">
          {#each ledger as row (`${row.kind}/${row.host}`)}
            <span class="row"
              ><span class="host">{row.host}</span><span class="kind">{KIND[row.kind]()}</span
              ></span
            >
          {/each}
        </span>
      {/if}
    </div>
  {/if}
</div>

<style>
  .trail {
    position: relative;
    border-radius: var(--radius-card);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-text);
    cursor: default;
    transition:
      scale var(--motion-instant) var(--ease-press),
      translate var(--motion-fast) var(--ease-out),
      background var(--motion-fast) var(--ease-out),
      box-shadow var(--motion-fast) var(--ease-out);
    animation: settle var(--motion-slow) var(--ease-emphasized) both;
  }

  .open {
    position: absolute;
    inset: 0;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    padding: 12px 12px 34px;
    border-radius: inherit;
  }

  .open:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 3px;
  }

  .well {
    position: relative;
    display: block;
    flex: none;
    overflow: hidden;
    border-radius: var(--home-sheet-radius);
    background: var(--color-fill);
  }

  .frame {
    position: absolute;
  }

  .face {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .results {
    display: block;
  }

  .empty {
    gap: 8px;
    background: var(--color-fill);
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .badge {
    position: absolute;
    inset-block-start: 6px;
    inset-inline-start: 6px;
    display: grid;
    place-items: center;
    inline-size: 22px;
    block-size: 22px;
    border-radius: var(--radius-capsule);
    background: var(--home-object);
    box-shadow: var(--shadow-raised);
  }

  .loading {
    position: absolute;
    inset: 0;
    display: grid;
    grid-template-columns: 1fr 1fr;
    grid-template-rows: 1fr 1fr;
    gap: 4px;
  }

  .loading span {
    border-radius: var(--home-sheet-radius);
    background: var(--color-fill-hover);
    animation: breathe 1.6s var(--ease-in-out) infinite alternate;
  }

  .loading span:first-child {
    grid-row: span 2;
  }

  .loading span:nth-child(2) {
    animation-delay: 0.2s;
  }

  .loading span:nth-child(3) {
    animation-delay: 0.4s;
  }

  .question {
    display: -webkit-box;
    margin-block-start: 10px;
    overflow: hidden;
    font-size: var(--text-body);
    font-weight: 600;
    line-height: 18px;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .finding {
    margin-block-start: 4px;
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .foot {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-block-start: auto;
    padding-block-start: 6px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 16px;
    white-space: nowrap;
  }

  .contacted {
    position: absolute;
    inset-block-end: 12px;
    inset-inline-start: 12px;
    max-inline-size: calc(100% - 24px);
    overflow: hidden;
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 16px;
    white-space: nowrap;
  }

  .ledger {
    position: absolute;
    inset: 0;
    z-index: 1;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 8px 10px 12px;
    border-radius: inherit;
    background: var(--home-object);
  }

  .ledger-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    color: var(--color-text);
    font-size: var(--text-label);
    font-weight: 600;
  }

  .ledger-note {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .rows {
    display: grid;
    gap: 2px;
    overflow: auto;
    padding-inline-end: 4px;
  }

  .row {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    font-size: var(--text-caption);
    line-height: 18px;
  }

  .host {
    overflow: hidden;
    color: var(--color-label-secondary);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .kind {
    flex: none;
    color: var(--color-faint);
  }

  .trail:not(.current) {
    background: var(--home-object-soft);
  }

  .trail:not(.current) .open,
  .trail:not(.current) .contacted {
    opacity: 0.72;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .trail:not(.current):hover .open,
  .trail:not(.current):hover .contacted,
  .trail:not(.current):focus-within .open {
    opacity: 1;
  }

  .trail.current {
    translate: 0 -3px;
    box-shadow: var(--shadow-float);
  }

  .trail:has(.open:active) {
    scale: 0.99;
  }

  @keyframes settle {
    from {
      opacity: 0;
      translate: 0 6px;
    }
  }

  @keyframes breathe {
    to {
      opacity: 0.45;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .trail {
      transition: none;
      animation: none;
    }

    .trail:has(.open:active) {
      scale: none;
    }

    .loading span {
      animation: none;
    }
  }
</style>
