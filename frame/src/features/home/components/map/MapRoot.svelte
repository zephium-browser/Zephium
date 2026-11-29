<script lang="ts">
  import { getContext, onMount, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { focusStop } from "$shared/canvas";
  import EngineMark from "$shared/ui/EngineMark";
  import { duration, easing, reducedMotion } from "$shared/lib/motion";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import { mapKey } from "../../lib/map/keyboard";
  import { mapKeys } from "../../lib/map/keys";
  import type { Column, MapPiece } from "../../lib/map/layout";
  import { MAP } from "../../lib/map/size";
  import { engineName, failureAction, failureText } from "../../lib/map/words";
  import DestinationNode from "./DestinationNode.svelte";
  import StationLines from "./StationLines.svelte";
  import SubNode from "./SubNode.svelte";

  let { data }: { id?: string; data: { item: Extract<HomeNode, { kind: "map" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  // Maps are drawn only once their host is in: it comes with the code that admits them.
  const host = top.map!;
  let search = $derived(data.item.search);
  let laid = $derived(data.item.laid);
  let moves = $derived(mapKeys(laid));
  let root = $state<HTMLElement>();
  const head = $derived(laid.head);

  const offline = $derived(
    search.state === "failed" &&
      (search.failure === "offline" ||
        ((search.failure === "unavailable" || search.failure === "timeout") &&
          typeof navigator !== "undefined" &&
          navigator.onLine === false)),
  );
  const failure = $derived(
    search.state === "failed" ? (offline ? m.map_offline() : failureText(search)) : null,
  );
  const action = $derived(
    search.state !== "failed" ? null : offline ? "retry" : failureAction(search),
  );
  const status = $derived(
    search.state === "reading"
      ? m.map_reading({ engine: engineName(search.engine) })
      : search.more
        ? m.map_reading_more()
        : null,
  );
  const announced = $derived(
    search.state === "failed"
      ? (failure ?? "")
      : search.state === "settled"
        ? search.destinations.length === 1
          ? m.map_pages_count_one()
          : m.map_pages_count({ count: search.destinations.length })
        : "",
  );
  $effect(() => {
    if (!offline) return;
    const text = search.id;
    const again = () => top.intent({ kind: "again", search: text });
    window.addEventListener("online", again, { once: true });
    return () => window.removeEventListener("online", again);
  });

  function act(kind: NonNullable<typeof action>) {
    if (kind === "results") top.intent({ kind: "results", search: search.id });
    else if (kind === "engine") top.intent({ kind: "field" });
    else top.intent({ kind: "again", search: search.id });
  }

  // Pictures are drawn only near the view, and let go once it has moved on.
  const near = new SvelteSet<string>();
  let watch: IntersectionObserver | null = null;
  onMount(() => {
    if (typeof IntersectionObserver === "undefined") return;
    watch = new IntersectionObserver(
      (seen) => {
        for (const entry of seen) {
          const stop = (entry.target as HTMLElement).dataset.piece;
          if (!stop) continue;
          if (entry.isIntersecting) near.add(stop);
          else near.delete(stop);
        }
      },
      { rootMargin: "100% 100%" },
    );
    for (const element of root?.querySelectorAll<HTMLElement>("[data-piece]") ?? [])
      watch.observe(element);
    return () => {
      watch?.disconnect();
      watch = null;
    };
  });
  const observed = (element: HTMLElement) => {
    watch?.observe(element);
    return () => watch?.unobserve(element);
  };
  const isNear = (stop: string) => !watch || near.has(stop);

  // What was on the map as it was first drawn is simply there; what arrives after, arrives.
  const seen = untrack(
    () => new Set(search.state === "settled" ? search.destinations.map((one) => one.id) : []),
  );
  const STAGGER = 40;
  const STAGGER_MOST = 600;
  function arrive(element: HTMLElement, rank: number) {
    if (reducedMotion()) {
      element.animate([{ opacity: 0 }, { opacity: 1 }], duration("fast"));
      return;
    }
    element.animate(
      [
        { opacity: 0, transform: "translateY(6px)" },
        { opacity: 1, transform: "none" },
      ],
      {
        duration: duration("base"),
        delay: Math.min(rank * STAGGER, STAGGER_MOST),
        easing: easing("out"),
        fill: "backwards",
      },
    );
  }
  const arrival = (piece: MapPiece) => (element: HTMLElement) => {
    if (piece.kind !== "destination") return;
    const { id, rank } = piece.destination;
    if (seen.has(id) || untrack(() => host.unfolding.has(search.id))) return;
    seen.add(id);
    arrive(element, rank);
  };

  const pieces = () => [...(root?.querySelectorAll<HTMLElement>(".map-piece") ?? [])];
  const towardRoot = (element: HTMLElement) => {
    const box = byStop.get(element.dataset.piece ?? "")?.box;
    if (!box) return "scale(0.6)";
    return `translate(${laid.root.x - box.x}px, ${laid.root.y - box.y}px) scale(0.6)`;
  };
  // Folding: the lines go first, then each node draws in toward the chip's place, last first.
  $effect(() => {
    if (!host.folding.has(search.id)) return;
    untrack(() => {
      const id = search.id;
      const all = pieces();
      if (reducedMotion() || !all.length) {
        root
          ?.animate([{ opacity: 1 }, { opacity: 0 }], {
            duration: duration("fast"),
            fill: "forwards",
          })
          .finished.then(
            () => host.settleFold(id),
            () => host.settleFold(id),
          );
        return;
      }
      root?.querySelector(".lines")?.animate([{ opacity: 1 }, { opacity: 0 }], {
        duration: duration("fast"),
        fill: "forwards",
      });
      const ordered = all.sort((a, b) => Number(b.dataset.rank) - Number(a.dataset.rank));
      const runs = ordered.map((element, n) =>
        element.animate(
          [
            { transform: "none", opacity: 1 },
            { transform: towardRoot(element), opacity: 0 },
          ],
          {
            duration: duration("base"),
            delay: Math.min(n * 12, 160),
            easing: easing("exit"),
            fill: "forwards",
          },
        ),
      );
      void Promise.allSettled(runs.map((run) => run.finished)).then(() => host.settleFold(id));
    });
  });
  // Unfolding: the reverse, grown out of where the chip stood.
  onMount(() => {
    const id = untrack(() => search.id);
    if (!host.unfolding.has(id)) return;
    const all = pieces().sort((a, b) => Number(a.dataset.rank) - Number(b.dataset.rank));
    if (reducedMotion()) {
      root?.animate([{ opacity: 0 }, { opacity: 1 }], duration("fast"));
      host.unfolded(id);
      return;
    }
    root
      ?.querySelector(".lines")
      ?.animate([{ opacity: 0 }, { opacity: 0, offset: 0.5 }, { opacity: 1 }], {
        duration: duration("slow"),
      });
    const runs = all.map((element, n) =>
      element.animate(
        [
          { transform: towardRoot(element), opacity: 0 },
          { transform: "none", opacity: 1 },
        ],
        {
          duration: duration("slow"),
          delay: Math.min(n * 12, 160),
          easing: easing("emphasized"),
          fill: "backwards",
        },
      ),
    );
    void Promise.allSettled(runs.map((run) => run.finished)).then(() => host.unfolded(id));
  });

  // The page the person came back from: its node lights once.
  let pulsed = "";
  $effect(() => {
    const marked = host.marked;
    if (!marked || marked.search !== search.id || reducedMotion()) return;
    const key = `${marked.search}/${marked.entry}`;
    if (pulsed === key) return;
    const element = root?.querySelector<HTMLElement>(
      `[data-card-id="${CSS.escape(`map:${marked.search}/${marked.entry}`)}"]`,
    );
    if (!element) return;
    pulsed = key;
    element.animate(
      [{ filter: "brightness(1)" }, { filter: "brightness(1.18)" }, { filter: "brightness(1)" }],
      { duration: 600, easing: easing("out") },
    );
  });

  function columnName({ name }: Column) {
    if (name.kind === "subpages") return m.map_subpages_of({ title: name.of });
    if (name.kind === "results") return m.map_results_range({ from: name.from, to: name.to });
    return name.kind === "videos" ? m.map_videos() : m.map_discussions();
  }
  const byStop = $derived(new Map(laid.pieces.map((piece) => [piece.stop, piece])));
  const rankOf = (stop: string) => {
    const piece = byStop.get(stop);
    return piece?.kind === "destination" ? piece.destination.rank : search.destinations.length + 1;
  };
</script>

<div
  class="map"
  role="group"
  aria-label={m.map_name({ text: search.text })}
  bind:this={root}
  style:inline-size={`${laid.width}px`}
  style:block-size={`${laid.height}px`}
  onpointerenter={() => (host.pointer = search.id)}
  onpointerleave={() => {
    if (host.pointer === search.id) host.pointer = null;
    host.touch(search.id);
  }}
>
  <StationLines {laid} reading={search.state === "reading"} />
  <div
    class="root"
    style:left={`${laid.root.x}px`}
    style:top={`${laid.root.y}px`}
    style:inline-size={`${laid.root.width}px`}
    style:block-size={`${laid.root.height}px`}
  >
    <div
      class="plate work-drag-handle"
      role="button"
      tabindex="-1"
      aria-label={m.home_request({ text: search.text })}
      aria-busy={search.state === "reading" || undefined}
      style:min-block-size={`${MAP.root.minHeight}px`}
      {@attach at(head)}
      onclick={() => top.intent({ kind: "results", search: search.id })}
      onkeydown={(event) =>
        mapKey(event, {
          host,
          search: search.id,
          stop: head,
          moves: moves.get(head) ?? {},
          destination: null,
        })}
    >
      <span class="query">
        {#if search.engine}<span class="engine"
            ><EngineMark engine={search.engine} size={14} /></span
          >{/if}
        <span class="text" dir="auto">{search.text}</span>
      </span>
      {#if failure}<span class="state failure">{failure}</span>
      {:else if status}<span class="state">{status}</span>{/if}
    </div>
    {#if action}
      <button type="button" class="action" onclick={() => act(action)}
        >{action === "results"
          ? m.map_open_results()
          : action === "engine"
            ? m.map_try_engine()
            : m.map_retry()}</button
      >
    {/if}
  </div>
  {#each laid.columns as column (column.id)}
    <div
      class="column"
      role="group"
      aria-label={columnName(column)}
      style:left={`${column.box.x}px`}
      style:top={`${column.box.y}px`}
      style:inline-size={`${column.box.width}px`}
      style:block-size={`${column.box.height}px`}
    >
      {#if column.caption}<p class="caption" aria-hidden="true">
          {column.caption === "videos" ? m.map_videos() : m.map_discussions()}
        </p>{/if}
      {#each column.stops as stop (stop)}
        {@const piece = byStop.get(stop)}
        {#if piece}
          <div
            class="map-piece"
            data-piece={stop}
            data-rank={rankOf(stop)}
            style:left={`${piece.box.x - column.box.x}px`}
            style:top={`${piece.box.y - column.box.y}px`}
            style:inline-size={`${piece.box.width}px`}
            style:block-size={`${piece.box.height}px`}
            {@attach observed}
            {@attach arrival(piece)}
          >
            {#if piece.kind === "destination"}<DestinationNode
                {search}
                {piece}
                moves={moves.get(stop) ?? {}}
                near={isNear(stop)}
                {host}
              />
            {:else}<SubNode {search} {piece} moves={moves.get(stop) ?? {}} {host} />{/if}
          </div>
        {/if}
      {/each}
    </div>
  {/each}
  <p class="sr-only" aria-live="polite">{announced}</p>
</div>

<style>
  .map {
    position: relative;
    pointer-events: none;
  }

  .root,
  .column {
    position: absolute;
  }

  .column {
    pointer-events: none;
  }

  .map-piece {
    position: absolute;
    pointer-events: auto;
  }

  .root {
    display: flex;
    flex-direction: column;
    gap: 8px;
    pointer-events: auto;
  }

  .plate {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 3px;
    box-sizing: border-box;
    padding: 10px 14px;
    border-radius: var(--radius-card);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-text);
    cursor: default;
    animation: plate-in var(--motion-base) var(--ease-out) backwards;
  }

  .plate:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .query {
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }

  .engine {
    display: flex;
    flex: none;
    margin-block-start: 2px;
  }

  .text {
    display: -webkit-box;
    overflow: hidden;
    font-size: var(--text-body);
    font-weight: 600;
    line-height: 18px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .state {
    padding-inline-start: 22px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 15px;
  }

  .failure {
    padding-inline-start: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .action {
    align-self: flex-start;
    block-size: 28px;
    padding-inline: 12px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .action:hover {
    background: var(--color-fill-hover);
  }

  .action:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .caption {
    position: absolute;
    inset-block-start: -20px;
    inset-inline-start: 18px;
    margin: 0;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 600;
    line-height: 14px;
  }

  @keyframes plate-in {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .plate {
      animation-duration: var(--motion-fast);
    }
  }
</style>
