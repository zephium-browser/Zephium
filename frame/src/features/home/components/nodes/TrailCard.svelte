<script lang="ts">
  import { getContext } from "svelte";
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import { canvasFar, focusStop } from "$shared/canvas";
  import Button from "$shared/ui/Button";
  import IconButton from "$shared/ui/IconButton";
  import * as m from "$shared/i18n/messages";
  import type { LedgerEntry } from "$domain/home";
  import { desks } from "$domain/desks";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import Mark from "./Mark.svelte";
  import Sheet from "./Sheet.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "trail" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let thread = $derived(data.item.thread);
  let newest = $derived(thread.moments.at(-1)!);
  let pages = $derived(thread.moments.flatMap((moment) => moment.pages));
  /** Where the work ended: the last page it opened, else the results it stopped at. */
  let ended = $derived(pages.findLast((page) => page.frame) ?? pages.at(-1) ?? null);
  let picture = $derived(ended?.frame ?? newest.results);
  /** Without a picture the stack is its words: where its first results were stands in the foot. */
  let hits = $derived(picture ? [] : newest.hits);
  let reading = $derived(newest.state === "reading" && pages.length === 0);
  /** Pointed at for a moment, the stack spreads its pages beside it. */
  let peek = $state(false);
  let peekTimer: ReturnType<typeof setTimeout> | undefined;
  const PEEK_AFTER = 320;
  function rest(on: boolean) {
    clearTimeout(peekTimer);
    if (!on) peek = false;
    else if (pages.length && !far?.far) peekTimer = setTimeout(() => (peek = true), PEEK_AFTER);
  }
  $effect(() => () => clearTimeout(peekTimer));
  let finding = $derived(thread.moments.findLast((moment) => moment.finding)?.finding ?? null);
  let contacted = $derived(thread.moments.reduce((sum, moment) => sum + moment.contacted, 0));
  const clock = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });
  const day = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" });
  let when = $derived.by(() => {
    const asked = new Date(thread.updated);
    const same = asked.toDateString() === new Date().toDateString();
    return same ? clock.format(asked) : `${day.format(asked)}, ${clock.format(asked)}`;
  });

  const STACK_PICTURE = { width: 84, height: 64 } as const;
  const PEEK = { width: 136, height: 86 } as const;
  const PEEK_PAGES = 4;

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
  /** The run moves whole: its search, or the work its request belongs to. */
  function askMove(x: number, y: number) {
    const from = desks.current?.id;
    if (!from) return;
    const items = [
      ...new Map(
        thread.moments.map((moment) => [
          moment.id,
          moment.kind === "agent"
            ? { kind: "element" as const, element: moment.id }
            : { kind: "moment" as const, moment: moment.id },
        ]),
      ).values(),
    ];
    desks.askMove({
      from,
      items,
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
  role="presentation"
  style:inline-size={`${data.item.box.width}px`}
  style:block-size={`${data.item.box.height}px`}
  onpointerenter={() => rest(true)}
  onpointerleave={() => rest(false)}
>
  <span class="edge far" aria-hidden="true"></span>
  <span class="edge near" aria-hidden="true"></span>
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
    onfocus={(event) => rest((event.currentTarget as HTMLElement).matches(":focus-visible"))}
    onblur={() => rest(false)}
  >
    <span class="words">
      <span class="question" dir="auto">{thread.title}</span>
      <span class="foot">
        {#if reading}<span>{m.spine_reading()}</span>
        {:else if ended}
          <Mark image={top.icon(ended.icon)} size={12} />
          <span class="site" dir="auto">{ended.host}</span>
          <span class="count"
            >· {pages.length === 1
              ? m.spine_stack_pages_one()
              : m.spine_stack_pages({ count: pages.length })}</span
          >
        {:else if finding}
          {#if hits.length}<span class="hits"
              >{#each hits as hit (hit.host)}<Mark
                  image={top.icon(hit.icon)}
                  size={12}
                />{/each}</span
            >{/if}
          <span class="site" dir="auto">{finding}</span>
        {:else}
          <span class="time">{when}</span>
          {#if thread.moments.length > 1}<span class="count"
              >· {m.spine_moments({ count: thread.moments.length })}</span
            >{/if}
        {/if}
      </span>
    </span>
    {#if picture && !far?.far}
      <Sheet {picture} width={STACK_PICTURE.width} height={STACK_PICTURE.height}>
        <span class="face"></span>
      </Sheet>
    {/if}
  </div>
  {#if peek && !ledger}
    <div class="peek" role="group" aria-label={m.spine_stack_preview({ text: thread.title })}>
      {#each pages.slice(-PEEK_PAGES) as page (`${page.moment}/${page.id}`)}
        <span class="peeked">
          {#if page.frame}<Sheet picture={page.frame} width={PEEK.width} height={PEEK.height}>
              <span class="face"></span>
            </Sheet>{/if}
          <span class="peek-title" dir="auto"
            >{#if !page.frame}<Mark image={top.icon(page.icon)} size={12} />{/if}<span
              class="peek-name">{page.title || page.host}</span
            ></span
          >
        </span>
      {/each}
    </div>
  {/if}
  {#if contacted > 0 && data.item.current && !far?.far}
    <span class="contacted" class:held={!!ledger}>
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
  /* Finished work folded into a stack: its question and where it ended, a
     picture of that page, and the edges of the pages under it. */
  .trail {
    position: relative;
    border-radius: var(--radius-card);
    color: var(--color-text);
    cursor: default;
    transition:
      translate var(--motion-fast) var(--ease-out),
      scale var(--motion-instant) var(--ease-press);
    animation: settle var(--motion-slow) var(--ease-emphasized) both;
  }

  .trail:hover {
    translate: 0 -2px;
  }

  .edge {
    position: absolute;
    inset-inline: 8px;
    inset-block-end: -4px;
    block-size: 24px;
    border-radius: var(--radius-card);
    background: var(--home-object-soft);
    box-shadow: var(--shadow-raised);
  }

  .edge.far {
    inset-inline: 16px;
    inset-block-end: -8px;
    opacity: 0.7;
  }

  .open {
    position: absolute;
    inset: 0;
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px;
    border-radius: inherit;
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
  }

  .open:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 3px;
  }

  .face {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .words {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 4px;
    min-inline-size: 0;
  }

  .question {
    display: -webkit-box;
    overflow: hidden;
    font-size: var(--text-body);
    font-weight: 600;
    line-height: 18px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .foot {
    display: flex;
    align-items: center;
    gap: 5px;
    min-inline-size: 0;
    overflow: hidden;
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 15px;
    white-space: nowrap;
  }

  .site {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .count {
    flex: none;
  }

  .hits {
    display: inline-flex;
    flex: none;
    gap: 3px;
    margin-inline-end: 1px;
  }

  .peek {
    position: absolute;
    inset-block-start: 0;
    inset-inline-start: calc(100% + 12px);
    z-index: 2;
    display: flex;
    gap: 10px;
    padding: 10px;
    border-radius: var(--radius-card);
    background: var(--home-object);
    box-shadow: var(--shadow-menu);
    pointer-events: none;
    animation: peek var(--motion-base) var(--ease-out) both;
  }

  .peeked {
    display: grid;
    gap: 6px;
    inline-size: 136px;
  }

  .peek-title {
    display: flex;
    align-items: center;
    gap: 6px;
    min-inline-size: 0;
    color: var(--color-label-secondary);
    font-size: var(--text-caption);
    line-height: 15px;
  }

  .peek-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Said over the card's own foot while the pointer or focus is on it, never below it. */
  .contacted {
    position: absolute;
    inset-block-end: 12px;
    inset-inline-start: 12px;
    z-index: 1;
    max-inline-size: calc(100% - 120px);
    overflow: hidden;
    background: var(--home-object);
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 16px;
    white-space: nowrap;
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .trail:hover .contacted,
  .trail:focus-within .contacted,
  .contacted.held {
    opacity: 1;
    pointer-events: auto;
  }

  .ledger {
    position: absolute;
    inset-block-start: calc(100% + 12px);
    inset-inline-start: 0;
    z-index: 2;
    display: flex;
    flex-direction: column;
    gap: 6px;
    box-sizing: border-box;
    inline-size: max(100%, 280px);
    max-block-size: 240px;
    padding: 10px 8px 10px 12px;
    border-radius: var(--radius-card);
    background: var(--home-object);
    box-shadow: var(--shadow-menu);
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

  .trail.current .open {
    outline: 1.5px solid var(--color-muted);
    outline-offset: 2px;
  }

  .trail:has(.open:active) {
    scale: 0.985;
  }

  @keyframes settle {
    from {
      opacity: 0;
      translate: 0 4px;
    }
  }

  @keyframes peek {
    from {
      opacity: 0;
      transform: translateX(-4px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .trail {
      transition: none;
      animation: none;
    }

    .peek {
      animation-name: fade;
    }

    .trail:has(.open:active) {
      scale: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .peek {
    animation-name: fade;
  }

  @keyframes fade {
    from {
      opacity: 0;
    }
  }
</style>
