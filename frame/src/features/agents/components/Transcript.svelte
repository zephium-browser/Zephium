<script lang="ts">
  import { tick, untrack } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import type { openAgentTranscript } from "$domain/agent-sessions";
  import * as m from "$shared/i18n/messages";
  import { offsetsOf, rowAt, totalHeight } from "$shared/lib/virtual-window.svelte";
  import { transcriptWindow } from "../lib/content";
  import { writeResult } from "../lib/handoff";
  import Diff from "./Diff.svelte";
  import TranscriptItem from "./TranscriptItem.svelte";

  let {
    focus,
    session,
    provider,
  }: {
    focus: ReturnType<typeof openAgentTranscript>;
    session: string;
    provider: string;
  } = $props();

  const ESTIMATE = 56;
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
  const offsets = $derived(offsetsOf(ids.map((id) => measurements.get(id) ?? ESTIMATE)));
  const total = $derived(totalHeight(offsets));
  const slice = $derived(transcriptWindow(offsets, scrollTop, viewport, pinned));
  const visible = $derived(ids.slice(slice.first, slice.last));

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
      const id = targets.get(entry.target);
      if (!id) continue;
      const height = Math.max(1, entry.borderBoxSize[0]?.blockSize ?? entry.contentRect.height);
      const previous = (next ?? measurements).get(id) ?? ESTIMATE;
      if (Math.abs(previous - height) < 0.5) continue;
      next ??= new SvelteMap(measurements);
      next.set(id, height);
      const index = ids.indexOf(id);
      if (index >= 0 && index < first) adjustment += height - previous;
    }
    if (next?.size && next.size > 2500) {
      const current = new Set(ids);
      for (const id of next.keys()) if (!current.has(id)) next.delete(id);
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

  function observe(element: HTMLElement, id: string) {
    targets.set(element, id);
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
    const anchor = ids[first];
    const inset = scrollTop - (offsets[first] ?? 0);
    refreshing = true;
    pinned = false;
    await focus.older();
    if (!scroller?.isConnected) return;
    const index = anchor === undefined ? -1 : ids.indexOf(anchor);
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
    {:else if !ids.length && !transcript.error}
      <p class="empty">{m.agent_no_messages()}</p>
    {/if}
    {#if ids.length && (transcript.cursor || transcript.hasEarlierHistory)}
      <div class="history">
        {#if transcript.cursor}
          <button type="button" disabled={transcript.paging} onclick={() => void older()}>
            {transcript.paging ? m.agent_loading() : m.agent_earlier()}
          </button>
        {:else}
          <span>{m.agent_history({ provider })}</span>
        {/if}
      </div>
    {/if}
    {#if ids.length}
      <div class="rows">
        <div style:block-size={`${slice.before}px`} aria-hidden="true"></div>
        {#each visible as id, index (id)}
          {@const item = transcript.items.get(id)}
          {#if item}
            {@const nextId = ids[slice.first + index + 1]}
            {@const diff =
              nextId && transcript.items.get(nextId)?.turn === item.turn
                ? null
                : transcript.diffs.get(item.turn)}
            <div class="row" use:observe={id}>
              <TranscriptItem {item} {session} />
              {#if diff}
                <div class="turn-diff">
                  <Diff {diff}>
                    {#snippet summary()}
                      {m.agent_turn_diff()}
                      <span
                        class="drag-turn"
                        draggable="true"
                        aria-hidden="true"
                        title={m.agent_drag_turn()}
                        ondragstart={(event) =>
                          writeResult(event.dataTransfer, {
                            session,
                            source: { kind: "turn", turn: item.turn },
                          })}>⠿</span
                      >
                    {/snippet}
                  </Diff>
                </div>
              {/if}
            </div>
          {/if}
        {/each}
        <div style:block-size={`${slice.after}px`} aria-hidden="true"></div>
      </div>
    {/if}
  </div>
</div>

<style>
  .transcript {
    flex: 1;
    min-block-size: 0;
    overflow: auto;
    overflow-anchor: none;
    overscroll-behavior: contain;
    scrollbar-gutter: stable;
  }

  .thread {
    max-inline-size: 760px;
    margin-inline: auto;
    padding: 0 16px 12px;
  }

  .history,
  .empty {
    margin: 0;
    padding-block: 12px;
    color: var(--color-muted);
    text-align: center;
    font-size: var(--text-label);
  }

  .history button {
    padding: 4px 8px;
    color: var(--color-accent);
  }

  .row {
    display: flow-root;
    padding-block-end: 8px;
  }

  .turn-diff {
    margin: 4px 20px;
    padding: 8px 12px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-inset);
  }

  .drag-turn {
    margin-inline-start: 8px;
    cursor: grab;
  }
</style>
