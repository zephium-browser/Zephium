<script lang="ts">
  import { getContext, untrack } from "svelte";
  import Icon from "$shared/ui/Icon";
  import type { CanvasItem } from "../../lib/canvas-model";
  import { canvasBoard, type BoardActions } from "../../lib/canvas-context";
  import { RUN } from "../../lib/run/layout";
  import {
    CommandLineIcon,
    File01Icon,
    FileEditIcon,
    Folder01Icon,
    Search01Icon,
  } from "../../lib/icons";
  import Remembered from "../asks/Remembered.svelte";
  import HostGlyph from "./HostGlyph.svelte";
  import { Character } from "$shared/ui/presence";
  import * as m from "$shared/i18n/messages";

  let {
    item,
    selected,
    ontoggle,
    onaction,
    onfold,
  }: {
    item: CanvasItem;
    selected: boolean;
    ontoggle: () => void;
    /** Folds a finished run back to its request, or opens it again. */
    onfold?: () => void;
    /** The request's one action, when it has one, such as showing its plan. */
    onaction?: () => void;
  } = $props();

  let words = $state<HTMLElement>();
  let clipped = $state(false);
  $effect(() => {
    void item.title;
    void item.expanded;
    const element = words;
    if (!element) return;
    void item.turns;
    const cut = (node: Element) => node.scrollHeight > node.clientHeight + 1;
    const measure = () =>
      (clipped = cut(element) || [...(body?.querySelectorAll(".asked, .said") ?? [])].some(cut));
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  });
  const LOCAL = {
    folder: Folder01Icon,
    file: File01Icon,
    search: Search01Icon,
    command: CommandLineIcon,
    change: FileEditIcon,
  } as const;
  const local = $derived(item.turns?.local ?? []);
  /** Pasted links stand under the words as the listings they are, never as raw addresses. */
  const links = $derived(item.pasted?.links ?? []);
  const said = $derived(item.pasted ? item.pasted.words : item.title);
  const exchange = $derived(item.turns?.exchange ?? []);
  // The run lays its request out at the height its words and turns really take.
  const board = getContext<BoardActions | undefined>(canvasBoard);
  let body = $state<HTMLElement>();
  $effect(() => {
    const element = body;
    const open = !!item.expanded;
    if (!element || !board) return;
    let reported = 0;
    const report = () => {
      const height = Math.max(80, Math.ceil(element.offsetHeight));
      if (height === reported) return;
      reported = height;
      untrack(() => board.measure(item.id, RUN.request, open, height));
    };
    report();
    const observer = new ResizeObserver(() => requestAnimationFrame(report));
    observer.observe(element);
    return () => observer.disconnect();
  });
</script>

<!--
  The person's words, as words: no card around them. Who and when above; two
  lines at rest, and a click opens every line where they stand.
-->
<div
  class="request work-drag-handle"
  class:selected
  data-work-request={item.id}
  data-card-id={item.id}
>
  <div class="body" bind:this={body}>
    <p class="meta">
      <span>{m.work_request_you()}</span>{#if item.when}<span class="dot" aria-hidden="true">·</span
        ><time>{item.when}</time>{/if}
    </p>
    {#if said}<p class="words" class:open={item.expanded} bind:this={words}>{said}</p>{/if}
    {#if links.length}<ul class="links">
        {#each links as link (link.url)}<li>
            <button
              type="button"
              class="listing nodrag nopan"
              title={link.title}
              onclick={(event) => {
                event.stopPropagation();
                board?.page(link.url);
              }}
            >
              {#if link.picture}<img
                  class="thumb"
                  src={link.picture}
                  alt=""
                  loading="lazy"
                  decoding="async"
                  draggable="false"
                />{/if}
              <span class="about">
                <span class="title">{link.title}</span>
                <span class="where"
                  >{#if link.price}<span class="price">{link.price}</span>{/if}<span class="site"
                    ><HostGlyph host={link.host} size={12} />{link.host}</span
                  ></span
                >
              </span>
            </button>
          </li>{/each}
      </ul>{/if}
    {#if clipped || item.expanded || (item.actionLabel && onaction) || (item.foldable && onfold)}<p
        class="actions"
      >
        {#if clipped || item.expanded}<button
            type="button"
            class="more nodrag nopan"
            aria-expanded={!!item.expanded}
            onclick={(event) => {
              event.stopPropagation();
              ontoggle();
            }}>{item.expanded ? m.work_request_less() : m.work_request_more()}</button
          >{/if}
        {#if item.actionLabel && onaction}<button
            type="button"
            class="more nodrag nopan"
            onclick={(event) => {
              event.stopPropagation();
              onaction();
            }}>{item.actionLabel}</button
          >{/if}
        {#if item.foldable && onfold}<button
            type="button"
            class="more nodrag nopan"
            aria-expanded="true"
            onclick={(event) => {
              event.stopPropagation();
              onfold();
            }}>{m.work_run_fold()}</button
          >{/if}
      </p>{/if}
    {#if item.light}<!-- A folded run: its answer in a line, one picture, what it read. -->
      <div class="light">
        <div class="told">
          {#if item.light.headline}<p class="headline">{item.light.headline}</p>{/if}
          <p class="foot">
            {#if item.light.sources}<span
                >{m.work_env_sources_count({ count: item.light.sources })}</span
              >{/if}
            {#if onfold}<button
                type="button"
                class="more nodrag nopan"
                aria-expanded="false"
                onclick={(event) => {
                  event.stopPropagation();
                  onfold();
                }}>{m.work_run_unfold()}</button
              >{/if}
          </p>
        </div>
        {#if item.light.picture}<img
            class="picture"
            src={item.light.picture}
            alt=""
            loading="lazy"
            decoding="async"
            draggable="false"
          />{/if}
      </div>{/if}
    {#if local.length}<ul class="local">
        {#each local as line, index (index)}<li>
            <Icon icon={LOCAL[line.kind]} size={13} /><span>{line.text}</span>
          </li>{/each}
      </ul>{/if}
    {#if exchange.length}<!-- The run's questions and the person's answers: a small conversation, read down. -->
      <ol class="exchange" class:open={item.expanded}>
        {#each exchange as turn, index (index)}
          {#if turn.kind === "ask"}<li class="turn">
              <span class="speaker" aria-hidden="true"
                ><Character kind="lead" mood={turn.answer ? "done" : "waiting"} size={20} /></span
              >
              <p class="asked"><span class="who">{m.work_turn_agent()}</span>{turn.question}</p>
              <p class="said" class:pending={!turn.answer}>
                <span class="who">{m.work_request_you()}</span>{turn.answer ??
                  m.work_turn_waiting()}
              </p>
            </li>{:else}<li class="turn steer">
              <p class="said"><span class="who">{m.work_request_you()}</span>{turn.text}</p>
            </li>{/if}
        {/each}
      </ol>{/if}
  </div>
  {#if item.remember}<div class="remembered">
      <Remembered {...item.remember} />
    </div>{/if}
</div>

<style>
  .request {
    position: relative;
    box-sizing: border-box;
    inline-size: 100%;
    block-size: 100%;
    padding: 0 4px;
    border-radius: var(--radius-control);
    transition: box-shadow var(--motion-fast) var(--ease-out);
  }

  .request.selected {
    box-shadow: 0 0 0 1.5px var(--color-ring);
  }

  /* What the run remembered hangs under the words, clear of the thread. */
  .remembered {
    position: absolute;
    inset-block-start: calc(100% + 4px);
    inset-inline: 4px 0;
  }

  .meta {
    display: flex;
    align-items: center;
    gap: 5px;
    margin: 0 0 4px;
    color: var(--color-faint);
    font-size: var(--text-label);
    font-weight: 500;
    line-height: 16px;
  }

  .dot {
    opacity: 0.7;
  }

  time {
    font-variant-numeric: tabular-nums;
  }

  .words {
    display: -webkit-box;
    margin: 0;
    overflow: hidden;
    color: var(--color-text);
    font-size: 17px;
    font-weight: 500;
    letter-spacing: -0.012em;
    line-height: 24px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow-wrap: anywhere;
  }

  .links {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 10px 0 0;
    padding: 0;
    list-style: none;
  }

  /* A pasted link as its listing: the page's picture, its title, its price and site. */
  .listing {
    display: flex;
    align-items: center;
    gap: 10px;
    inline-size: 100%;
    padding: 6px 10px 6px 6px;
    border: 0;
    border-radius: var(--radius-row);
    background: var(--color-fill);
    color: inherit;
    font: inherit;
    text-align: start;
    cursor: default;
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  .listing:hover {
    background: var(--color-fill-strong);
  }

  .listing:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .thumb {
    flex: none;
    inline-size: 44px;
    block-size: 44px;
    border-radius: var(--radius-inset);
    background: var(--color-surface);
    object-fit: cover;
    object-position: top;
  }

  .about {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-inline-size: 0;
  }

  .title {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    color: var(--color-text);
    font-size: var(--text-label);
    font-weight: 550;
    line-height: 16px;
  }

  .where {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .price {
    color: var(--color-text);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .site {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .words.open {
    display: block;
    overflow: visible;
    -webkit-line-clamp: unset;
    line-clamp: unset;
  }

  .actions {
    display: flex;
    gap: 14px;
    margin: 4px 0 0;
  }

  .more {
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    font-weight: 500;
    cursor: default;
  }

  .more:hover {
    color: var(--color-text);
  }

  .light {
    display: flex;
    gap: 12px;
    align-items: flex-start;
    margin: 10px 0 0;
  }

  .told {
    flex: 1;
    min-inline-size: 0;
  }

  .headline {
    display: -webkit-box;
    margin: 0;
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-body);
    line-height: 18px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow-wrap: anywhere;
    text-wrap: pretty;
  }

  .foot {
    display: flex;
    gap: 12px;
    align-items: center;
    margin: 6px 0 0;
    color: var(--color-faint);
    font-size: var(--text-label);
    font-weight: 500;
    line-height: 16px;
  }

  .picture {
    flex: none;
    inline-size: 64px;
    block-size: 48px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    object-fit: cover;
  }

  .local {
    display: flex;
    flex-direction: column;
    margin: 6px 0 0;
    padding: 0;
    list-style: none;
  }

  .local li {
    display: flex;
    align-items: center;
    gap: 7px;
    min-inline-size: 0;
    block-size: 20px;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .local li :global(svg) {
    flex: none;
    color: var(--color-faint);
  }

  .local span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /*
   * A calm turn of conversation under the words: the agent's mark and its
   * question in the quiet voice, the person's answer beneath it on a soft
   * ground, joined by a hairline elbow. No cards, no bubbles with tails.
   */
  .exchange {
    display: flex;
    flex-direction: column;
    gap: 12px;
    margin: 14px 0 0;
    padding: 0;
    list-style: none;
  }

  .turn {
    position: relative;
    display: grid;
    grid-template-columns: 26px minmax(0, 1fr);
    row-gap: 6px;
  }

  .turn.steer {
    grid-template-columns: minmax(0, 1fr);
  }

  .speaker {
    display: grid;
    place-items: center;
    block-size: 18px;
    margin-inline-start: -2px;
  }

  /* The hairline from the question down into the answer. */
  .turn:not(.steer)::before {
    position: absolute;
    inset-block: 24px 11px;
    inset-inline-start: 9px;
    inline-size: 10px;
    border-block-end: 1px solid var(--color-border-strong);
    border-inline-start: 1px solid var(--color-border-strong);
    border-end-start-radius: var(--radius-inset);
    content: "";
  }

  .asked,
  .said {
    display: -webkit-box;
    margin: 0;
    overflow: hidden;
    font-size: var(--text-body);
    line-height: 18px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    overflow-wrap: anywhere;
    text-wrap: pretty;
  }

  .asked {
    color: var(--color-muted);
  }

  .said {
    grid-column: 2;
    justify-self: start;
    padding: 5px 10px;
    border-radius: var(--radius-row);
    background: var(--color-fill);
    color: var(--color-text);
    font-weight: 500;
  }

  .steer .said {
    grid-column: 1;
  }

  .exchange.open .asked,
  .exchange.open .said {
    display: block;
    -webkit-line-clamp: unset;
    line-clamp: unset;
  }

  .said.pending {
    background: transparent;
    box-shadow: inset 0 0 0 1px var(--color-border);
    color: var(--color-faint);
    font-weight: 400;
  }

  .who {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .more:focus-visible {
    border-radius: var(--radius-inset);
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }
</style>
