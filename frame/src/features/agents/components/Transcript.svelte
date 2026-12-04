<script lang="ts">
  import { tick, untrack } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import type { openAgentTranscript } from "$domain/agent-sessions";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import { Shimmer } from "$shared/ui/presence";
  import { offsetsOf, rowAt, totalHeight } from "$shared/lib/virtual-window.svelte";
  import { transcriptWindow } from "../lib/content";
  import { transcriptRows, turnFiles } from "../lib/turns";
  import TranscriptItem from "./TranscriptItem.svelte";
  import TurnChanges from "./TurnChanges.svelte";
  import WorkRun from "./WorkRun.svelte";

  let {
    focus,
    session,
    provider,
    working = false,
  }: {
    focus: ReturnType<typeof openAgentTranscript>;
    session: string;
    provider: string;
    /** The agent is on a turn now; its newest work stays open and moving. */
    working?: boolean;
  } = $props();

  const ESTIMATE = 44;
  const transcript = $derived(focus.transcript);
  let scroller: HTMLDivElement;
  let measurements = $state.raw<ReadonlyMap<string, number>>(new Map());
  let observer: ResizeObserver | undefined;
  const targets = new SvelteMap<Element, string>();
  let scrollTop = $state(0);
  let viewport = $state(0);
  let pinned = $state(true);
  let refreshing = $state(false);
  const ids = $derived(transcript.ids);
  const item = (id: string) => transcript.items.get(id);
  const openTurn = $derived(
    working && ids.length ? (item(ids[ids.length - 1]!)?.turn ?? null) : null,
  );
  const rows = $derived(transcriptRows(ids, item, transcript.diffs, openTurn));
  const keys = $derived(rows.map((row) => row.key));
  const offsets = $derived(offsetsOf(keys.map((key) => measurements.get(key) ?? ESTIMATE)));
  const total = $derived(totalHeight(offsets));
  const slice = $derived(transcriptWindow(offsets, scrollTop, viewport, pinned));
  const visible = $derived(rows.slice(slice.first, slice.last));
  const lastRow = $derived(rows.at(-1));
  const lastItem = $derived(ids.length ? item(ids[ids.length - 1]!) : undefined);
  const thinking = $derived(
    working &&
      !transcript.loading &&
      (lastRow?.kind !== "work" || lastItem?.status !== "running") &&
      !(lastItem?.body.kind === "agent" && lastItem.status === "running"),
  );

  function trackScroll() {
    scrollTop = scroller.scrollTop;
    if (!refreshing) pinned = scroller.scrollHeight - scrollTop - scroller.clientHeight < 48;
  }

  function atBottom() {
    if (pinned && scroller) {
      scroller.scrollTop = scroller.scrollHeight;
      scrollTop = scroller.scrollTop;
    }
  }

  function measure(entries: ResizeObserverEntry[]) {
    const first = rowAt(offsets, scrollTop);
    let adjustment = 0;
    let resized = false;
    let next: SvelteMap<string, number> | undefined;
    for (const entry of entries) {
      if (entry.target === scroller) {
        const height = scroller.clientHeight;
        if (viewport !== height) {
          viewport = height;
          resized = true;
        }
        continue;
      }
      const key = targets.get(entry.target);
      if (!key) continue;
      const height = Math.max(1, entry.borderBoxSize[0]?.blockSize ?? entry.contentRect.height);
      const previous = (next ?? measurements).get(key) ?? ESTIMATE;
      if (Math.abs(previous - height) < 0.5) continue;
      next ??= new SvelteMap(measurements);
      next.set(key, height);
      const index = keys.indexOf(key);
      if (index >= 0 && index < first) adjustment += height - previous;
    }
    if (next?.size && next.size > 2500) {
      const current = new Set(keys);
      for (const key of next.keys()) if (!current.has(key)) next.delete(key);
    }
    if (!next && !resized) return;
    if (next) measurements = next;
    void tick().then(() => {
      if (!scroller?.isConnected) return;
      if (pinned) atBottom();
      else if (adjustment) {
        scroller.scrollTop += adjustment;
        scrollTop = scroller.scrollTop;
      }
    });
  }

  function scrollHost(element: HTMLDivElement) {
    scroller = element;
    viewport = element.clientHeight;
    const resize = new ResizeObserver(measure);
    observer = resize;
    resize.observe(element);
    for (const target of targets.keys()) resize.observe(target);
    return {
      destroy() {
        observer = undefined;
        resize.disconnect();
      },
    };
  }

  function observe(element: HTMLElement, key: string) {
    targets.set(element, key);
    observer?.observe(element);
    return {
      destroy() {
        observer?.unobserve(element);
        targets.delete(element);
      },
    };
  }

  async function older() {
    const first = rowAt(offsets, scrollTop);
    const anchor = keys[first];
    const inset = scrollTop - (offsets[first] ?? 0);
    refreshing = true;
    pinned = false;
    await focus.older();
    if (!scroller?.isConnected) return;
    const index = anchor === undefined ? -1 : keys.indexOf(anchor);
    if (index >= 0) {
      scrollTop = (offsets[index] ?? 0) + inset;
      await tick();
      scroller.scrollTop = scrollTop;
    }
    refreshing = false;
  }

  $effect(() => {
    void total;
    void viewport;
    untrack(() => void tick().then(atBottom));
  });
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard access to a scroll region.) -->
<div
  class="transcript"
  role="region"
  aria-label={m.agent_transcript()}
  tabindex="0"
  use:scrollHost
  onscroll={trackScroll}
>
  <div class="thread">
    {#if transcript.loading}
      <p class="empty" role="status">{m.agent_loading()}</p>
    {:else if !ids.length && !transcript.error && !working}
      <p class="empty">{m.agent_no_messages()}</p>
    {/if}
    {#if ids.length && (transcript.cursor || transcript.hasEarlierHistory)}
      <div class="history">
        {#if transcript.cursor}
          <Button
            variant="ghost"
            size="compact"
            disabled={transcript.paging}
            onclick={() => void older()}
          >
            {transcript.paging ? m.agent_loading() : m.agent_earlier()}
          </Button>
        {:else}
          <span>{m.agent_history({ provider })}</span>
        {/if}
      </div>
    {/if}
    {#if rows.length}
      <div class="rows">
        <div style:block-size={`${slice.before}px`} aria-hidden="true"></div>
        {#each visible as row (row.key)}
          <div class="row" data-row={row.kind} use:observe={row.key}>
            {#if row.kind === "item"}
              {@const current = item(row.id)}
              {#if current}<TranscriptItem item={current} {session} />{/if}
            {:else if row.kind === "work"}
              <WorkRun
                items={row.ids.flatMap((id) => item(id) ?? [])}
                live={working && row === lastRow}
              />
            {:else}
              <TurnChanges
                files={turnFiles(ids, item, row.turn)}
                diff={transcript.diffs.get(row.turn) ?? null}
                {session}
                turn={row.turn}
              />
            {/if}
          </div>
        {/each}
        <div style:block-size={`${slice.after}px`} aria-hidden="true"></div>
      </div>
    {/if}
    {#if thinking}<p class="thinking" role="status"><Shimmer text={m.agent_thinking()} /></p>{/if}
  </div>
</div>

<style>
  .transcript {
    flex: 1;
    min-block-size: 0;
    overflow: auto;
    overflow-anchor: none;
    overscroll-behavior: contain;
    scrollbar-gutter: stable both-edges;
  }

  .thread {
    max-inline-size: 760px;
    margin-inline: auto;
    padding: 24px 24px 16px;
  }

  .history,
  .empty {
    margin: 0;
    padding-block: 12px;
    color: var(--color-muted);
    text-align: center;
    font-size: var(--text-label);
  }

  .row {
    display: flow-root;
    padding-block-end: 12px;
  }

  .row[data-row="work"] {
    padding-block-end: 8px;
  }

  .row[data-row="work"] + .row[data-row="item"] {
    padding-block-start: 4px;
  }

  .thinking {
    margin: 0;
    padding: 4px 8px;
    color: var(--color-muted);
    font-size: var(--text-label);
  }
</style>
