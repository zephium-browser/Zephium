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
  import Mark from "./Mark.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "trail" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let thread = $derived(data.item.thread);
  let newest = $derived(thread.moments.at(-1)!);
  /** The thread's best picks, one per site, drawn by their own marks. */
  let picks = $derived(
    thread.moments
      .flatMap((moment) => moment.pages)
      .filter((page, index, all) => all.findIndex((other) => other.host === page.host) === index)
      .slice(0, 3),
  );
  let reading = $derived(newest.state === "reading" && picks.length === 0);
  let finding = $derived(thread.moments.findLast((moment) => moment.finding)?.finding ?? null);
  let contacted = $derived(thread.moments.reduce((sum, moment) => sum + moment.contacted, 0));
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
    <span class="marks" aria-hidden="true">
      {#if picks.length && !far?.far}
        {#each picks as page (`${page.moment}/${page.id}`)}<span class="pick"
            ><Mark image={top.icon(page.icon)} size={16} /></span
          >{/each}
      {:else if newest.engine}<span class="pick"
          ><EngineMark engine={newest.engine} size={16} /></span
        >{/if}
    </span>
    <span class="words">
      <span class="question" dir="auto">{thread.title}</span>
      <span class="foot">
        {#if reading}<span>{m.spine_reading()}</span>
        {:else if finding}<span class="finding" dir="auto">{finding}</span>
        {:else}<span class="time">{when}</span>{#if thread.moments.length > 1}<span class="count"
              >· {m.spine_moments({ count: thread.moments.length })}</span
            >{/if}{/if}
      </span>
    </span>
  </div>
  {#if contacted > 0 && data.item.current && !far?.far}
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
  /* An earlier thread folded to one line: its sites' own marks, its question, when. The
     open thread's line stands a step forward, right above the thread drawn open under it. */
  .trail {
    position: relative;
    border-radius: var(--radius-row);
    background: var(--home-object-soft);
    box-shadow: var(--shadow-raised);
    color: var(--color-text);
    cursor: default;
    transition:
      scale var(--motion-instant) var(--ease-press),
      background var(--motion-fast) var(--ease-out),
      box-shadow var(--motion-fast) var(--ease-out);
    animation: settle var(--motion-slow) var(--ease-emphasized) both;
  }

  .open {
    position: absolute;
    inset: 0;
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 10px;
    padding-inline: 12px 14px;
    border-radius: inherit;
  }

  .open:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 3px;
  }

  .marks {
    display: flex;
    flex: none;
    align-items: center;
  }

  /* Each mark on its own small plate, overlapping the one before like cards in a hand. */
  .pick {
    display: grid;
    place-items: center;
    inline-size: 24px;
    block-size: 24px;
    border-radius: var(--radius-inset);
    background: var(--home-object);
    box-shadow:
      0 0 0 1.5px var(--home-object-soft),
      var(--shadow-raised);
  }

  .pick + .pick {
    margin-inline-start: -8px;
  }

  .words {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-inline-size: 0;
  }

  .question {
    overflow: hidden;
    font-size: var(--text-body);
    font-weight: 600;
    line-height: 18px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .foot {
    display: flex;
    align-items: center;
    gap: 4px;
    min-inline-size: 0;
    overflow: hidden;
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 15px;
    white-space: nowrap;
  }

  .finding {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .contacted {
    position: absolute;
    inset-block-start: calc(100% + 6px);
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
    inset-block-start: calc(100% + 8px);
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

  .trail:not(.current) .open {
    opacity: 0.78;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .trail:not(.current):hover .open,
  .trail:not(.current):focus-within .open {
    opacity: 1;
  }

  .trail:not(.current):hover {
    background: var(--home-object);
  }

  .trail.current {
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
  }

  .trail.current .pick {
    box-shadow:
      0 0 0 1.5px var(--home-object),
      var(--shadow-raised);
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

  @media (prefers-reduced-motion: reduce) {
    .trail {
      transition: none;
      animation: none;
    }

    .trail:has(.open:active) {
      scale: none;
    }
  }
</style>
