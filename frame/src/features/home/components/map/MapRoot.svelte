<script lang="ts">
  import { getContext, onMount, untrack } from "svelte";
  import { ArrowDown01Icon, Link04Icon } from "@hugeicons/core-free-icons";
  import { SvelteSet } from "svelte/reactivity";
  import { focusStop } from "$shared/canvas";
  import Button from "$shared/ui/Button";
  import EngineMark from "$shared/ui/EngineMark";
  import Icon from "$shared/ui/Icon";
  import { duration, easing, reducedMotion } from "$shared/lib/motion";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { Destination } from "$domain/home";
  import type { HomeNode } from "../../lib/layout";
  import { mapKey } from "../../lib/map/keyboard";
  import { mapKeys } from "../../lib/map/keys";
  import type { MapPiece } from "../../lib/map/layout";
  import { needsPerson, restKey, rootFace } from "../../lib/map/root";
  import type { PathPiece } from "../../lib/map/path";
  import { MAP } from "../../lib/map/size";
  import { clockOf } from "../../lib/time";
  import {
    branchLabel,
    branchName,
    engineName,
    failureAction,
    failureText,
  } from "../../lib/map/words";
  import Mark from "../nodes/Mark.svelte";
  import Sheet from "../nodes/Sheet.svelte";
  import DestinationNode from "./DestinationNode.svelte";
  import PathPage from "./PathPage.svelte";
  import ResultsWell from "./ResultsWell.svelte";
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
  const well = $derived(laid.well && needsPerson(search) ? laid.well : null);
  const action = $derived(
    search.state !== "failed" || well || search.spread
      ? null
      : offline
        ? "retry"
        : failureAction(search),
  );
  const status = $derived(
    search.state === "reading"
      ? search.spread
        ? m.map_spread_reading()
        : m.map_reading({ engine: engineName(search.engine) })
      : search.more
        ? m.map_reading_more()
        : search.spread && search.destinations.length
          ? search.destinations.length === 1
            ? m.map_spread_links_one()
            : m.map_spread_links({ count: search.destinations.length })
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
    return () => {
      watch?.unobserve(element);
      if (element.dataset.piece) near.delete(element.dataset.piece);
    };
  };
  const isNear = (stop: string) => typeof IntersectionObserver === "undefined" || near.has(stop);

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
    const { id } = piece.destination;
    if (seen.has(id) || untrack(() => host.unfolding.has(search.id))) return;
    seen.add(id);
    arrive(
      element,
      untrack(() => orderOf(piece.stop)),
    );
  };

  const pieces = () => [...(root?.querySelectorAll<HTMLElement>(".map-piece") ?? [])];
  const towardRoot = (element: HTMLElement) => {
    const box = byStop.get(element.dataset.piece ?? "")?.box;
    if (!box) return "scale(0.6)";
    return `translate(${laid.root.x - box.x}px, ${laid.root.y - box.y}px) scale(0.6)`;
  };
  // Folding: the lines go first, then each node draws in toward the chip's place, last first.
  // A fold called off before it settles gives the map back whole.
  $effect(() => {
    if (!host.folding.has(search.id)) return;
    const id = untrack(() => search.id);
    const runs = untrack(() => {
      const all = pieces();
      if (reducedMotion() || !all.length) {
        const run = root?.animate([{ opacity: 1 }, { opacity: 0 }], {
          duration: duration("fast"),
          fill: "forwards",
        });
        run?.finished.then(
          () => host.settleFold(id),
          () => host.settleFold(id),
        );
        return run ? [run] : [];
      }
      const lines = root?.querySelector(".lines")?.animate([{ opacity: 1 }, { opacity: 0 }], {
        duration: duration("fast"),
        fill: "forwards",
      });
      const ordered = all.sort((a, b) => Number(b.dataset.rank) - Number(a.dataset.rank));
      const nodes = ordered.map((element, n) =>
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
      void Promise.allSettled(nodes.map((run) => run.finished)).then(() => host.settleFold(id));
      return lines ? [lines, ...nodes] : nodes;
    });
    return () => {
      if (!host.folded.has(id)) for (const run of runs) run.cancel();
    };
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

  const byStop = $derived(new Map(laid.pieces.map((piece) => [piece.stop, piece])));
  // Branch order is reading order: the stagger, the fold and the keys all follow it.
  const order = $derived(
    new Map(laid.branches.flatMap((branch) => branch.stops).map((stop, n) => [stop, n])),
  );
  const orderOf = (stop: string) => {
    const piece = byStop.get(stop);
    const own = piece && piece.kind !== "destination" ? piece.parent : stop;
    return order.get(own) ?? laid.pieces.length;
  };
  /** Shows the rest of the results, and goes to the first of them. */
  function showRest() {
    const first = search.destinations.find((one) => !byStop.has(`d:${search.id}/${one.id}`));
    host.expand(search.id, restKey(search.id).slice(search.id.length + 1), true);
    if (first) requestAnimationFrame(() => host.go(`d:${search.id}/${first.id}`));
  }
  type Branched = Exclude<MapPiece, PathPiece>;
  const branched = $derived(
    laid.pieces.filter((piece): piece is Branched => piece.kind !== "page"),
  );
  const piecesOf = $derived(
    laid.branches.map((_, branch) => branched.filter((piece) => piece.branch === branch)),
  );
  const path = $derived(laid.pieces.filter((piece): piece is PathPiece => piece.kind === "page"));
  const face = $derived(rootFace(search));
  const asPicture = $derived(face !== "plate");
  // Destinations stand in rank order.
  const firsts = $derived(face === "plate" ? [] : search.destinations.slice(0, 3));
  const titleOf = (one: Destination) =>
    (typeof one.glance === "object" && "title" in one.glance ? one.glance.title : null) ||
    one.title;
  const handleName = (count: number) =>
    count === 1 ? m.map_results_handle_one() : m.map_results_handle({ count });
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
    style:translate={`${laid.root.x}px ${laid.root.y}px`}
    style:inline-size={`${laid.root.width}px`}
    style:block-size={`${laid.root.height}px`}
  >
    <div
      class="plate work-drag-handle"
      role="button"
      tabindex="-1"
      aria-label={search.spread
        ? m.map_spread_name({ title: search.text })
        : m.home_request({ text: search.text })}
      aria-busy={search.state === "reading" || undefined}
      class:pictured={asPicture}
      style:min-block-size={asPicture ? undefined : `${MAP.root.minHeight}px`}
      {@attach at(head)}
      onclick={() => {
        if (!search.spread) top.intent({ kind: "results", search: search.id });
      }}
      onkeydown={(event) =>
        mapKey(event, {
          host,
          search: search.id,
          stop: head,
          moves: moves.get(head) ?? {},
          destination: null,
        })}
    >
      {#if asPicture}
        <Sheet
          picture={face === "picture" ? search.results.picture : null}
          width={MAP.root.width}
          height={MAP.root.picture}
        >
          <ol class="firsts" aria-hidden="true">
            {#each firsts as one (one.id)}<li>
                <Mark image={top.icon(one.icon)} size={16} />
                <span class="first">
                  <span class="first-title" dir="auto">{titleOf(one)}</span>
                  <span class="first-site" dir="auto">{one.host}</span>
                </span>
              </li>{:else}{#each [92, 74, 84] as width (width)}<li class="awaited">
                  <span class="dot"></span>
                  <span class="first">
                    <span class="bar" style:inline-size="{width}%"></span>
                    <span class="bar short"></span>
                  </span>
                </li>{/each}{/each}
          </ol>
        </Sheet>
        <span class="caption">
          <span class="text" dir="auto">{search.text}</span>
          <span class="meta">
            {#if status}<span class="state">{status}</span>
            {:else}
              {#if search.engine}<EngineMark engine={search.engine} size={12} />{/if}
              <span>{engineName(search.engine)}</span>
              <span aria-hidden="true">·</span>
              <time>{clockOf(search.at)}</time>
            {/if}
          </span>
        </span>
      {:else}
        <span class="query">
          {#if search.spread}<span class="engine spread"><Icon icon={Link04Icon} size={14} /></span>
          {:else if search.engine}<span class="engine"
              ><EngineMark engine={search.engine} size={14} /></span
            >{/if}
          <span class="text" dir="auto">{search.text}</span>
        </span>
        {#if failure}<span class="state failure">{failure}</span>
        {:else if status}<span class="state">{status}</span>{/if}
      {/if}
    </div>
    {#if action}
      <Button variant="quiet" class="action" onclick={() => act(action)}
        >{action === "results"
          ? m.map_open_results()
          : action === "engine"
            ? m.map_try_engine()
            : m.map_retry()}</Button
      >
      {#if search.failure === "challenge" || search.failure === "consent"}
        <button
          type="button"
          class="action"
          onclick={() => top.intent({ kind: "retryResults", search: search.id })}
          >{m.map_retry()}</button
        >
      {/if}
    {/if}
  </div>
  {#if well}
    <div
      class="well"
      style:translate={`${well.x}px ${well.y}px`}
      style:inline-size={`${well.width}px`}
      style:block-size={`${well.height}px`}
    >
      <ResultsWell
        {search}
        well={top.well ?? null}
        onopen={() => top.intent({ kind: "results", search: search.id })}
        onretry={() => top.intent({ kind: "retryResults", search: search.id })}
      />
    </div>
  {/if}
  {#each laid.branches as branch, n (branch.id)}
    <div class="branch" role="group" aria-label={branchName(branch)}>
      <p
        class="label"
        aria-hidden="true"
        style:translate={`${branch.label.x}px ${branch.label.y}px`}
        style:inline-size={`${branch.label.width}px`}
        style:block-size={`${branch.label.height}px`}
      >
        <span class="name">{branchLabel(branch)}</span>
        {#if branch.count > 1}<span class="count">{branch.count}</span>{/if}
      </p>
      {#each piecesOf[n] ?? [] as piece (piece.stop)}
        <div
          class="map-piece"
          data-piece={piece.stop}
          data-rank={orderOf(piece.stop)}
          style:translate={`${piece.box.x}px ${piece.box.y}px`}
          style:inline-size={`${piece.box.width}px`}
          style:block-size={`${piece.box.height}px`}
          {@attach observed}
          {@attach arrival(piece)}
        >
          {#if piece.kind === "destination"}<DestinationNode
              {search}
              {piece}
              moves={moves.get(piece.stop) ?? {}}
              near={isNear(piece.stop)}
              {host}
              social={piece.lead ? laid.social : []}
              movesOf={(stop) => moves.get(stop) ?? {}}
            />
          {:else}<SubNode {search} {piece} moves={moves.get(piece.stop) ?? {}} {host} />{/if}
        </div>
      {/each}
    </div>
  {/each}
  {#if laid.handle}
    {@const handle = laid.handle}
    <div
      class="map-piece handle"
      style:translate={`${handle.box.x}px ${handle.box.y}px`}
      style:inline-size={`${handle.box.width}px`}
      style:block-size={`${handle.box.height}px`}
    >
      <div
        class="more"
        role="button"
        tabindex="-1"
        aria-expanded={handle.shown}
        {@attach at(handle.stop)}
        onclick={() => top.intent({ kind: "pathResults", search: search.id })}
        onkeydown={(event) =>
          mapKey(event, {
            host,
            search: search.id,
            stop: handle.stop,
            moves: moves.get(handle.stop) ?? {},
            destination: null,
          })}
      >
        <span>{handleName(handle.count)}</span>
        <span class="chevron" class:shown={handle.shown} aria-hidden="true"
          ><Icon icon={ArrowDown01Icon} size={12} /></span
        >
      </div>
    </div>
  {/if}
  {#if path.length}
    <div class="branch" role="group" aria-label={m.map_path_name({ text: search.text })}>
      {#each path as piece (piece.stop)}
        <div
          class="map-piece"
          data-piece={piece.stop}
          data-rank={piece.depth}
          style:translate={`${piece.box.x}px ${piece.box.y}px`}
          style:inline-size={`${piece.box.width}px`}
          style:block-size={`${piece.box.height}px`}
          {@attach observed}
        >
          <PathPage
            {search}
            {piece}
            moves={moves.get(piece.stop) ?? {}}
            near={isNear(piece.stop)}
            {host}
          />
        </div>
      {/each}
    </div>
  {/if}
  {#if laid.rest}
    {@const rest = laid.rest}
    <div
      class="map-piece rest"
      data-piece={rest.stop}
      data-rank={laid.pieces.length}
      style:translate={`${rest.box.x}px ${rest.box.y}px`}
      style:inline-size={`${rest.box.width}px`}
      style:block-size={`${rest.box.height}px`}
    >
      <div
        class="more"
        role="button"
        tabindex="-1"
        {@attach at(rest.stop)}
        onclick={showRest}
        onkeydown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            event.stopPropagation();
            showRest();
            return;
          }
          mapKey(event, {
            host,
            search: search.id,
            stop: rest.stop,
            moves: moves.get(rest.stop) ?? {},
            destination: null,
          });
        }}
      >
        {rest.count === 1 ? m.map_more_results_one() : m.map_more_results({ count: rest.count })}
      </div>
    </div>
  {/if}
  <p class="sr-only" aria-live="polite">{announced}</p>
</div>

<style>
  .map {
    position: relative;
    pointer-events: none;
  }

  .branch {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  /* Placed by translate, so a branch that grows glides rather than jumps. */
  .root,
  .well,
  .map-piece,
  .label {
    position: absolute;
    inset-block-start: 0;
    inset-inline-start: 0;
    transition: translate var(--motion-base) var(--ease-out);
  }

  .map-piece {
    pointer-events: auto;
  }

  .root {
    display: flex;
    flex-direction: column;
    gap: 8px;
    pointer-events: auto;
  }

  .root > :global(.action) {
    align-self: flex-start;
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

  .plate.pictured {
    justify-content: flex-start;
    gap: 8px;
    padding: 0;
    border-radius: var(--home-sheet-radius);
    background: none;
    box-shadow: none;
  }

  /* Its first results, in its picture's place until there is one. */
  .firsts {
    display: grid;
    grid-auto-rows: 36px;
    gap: 6px;
    box-sizing: border-box;
    block-size: 100%;
    margin: 0;
    padding: 8px 12px;
    list-style: none;
  }

  .firsts li {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    min-inline-size: 0;
  }

  .firsts li > :global(.mark) {
    margin-block-start: 1px;
  }

  .first {
    display: grid;
    gap: 2px;
    min-inline-size: 0;
  }

  .first-title,
  .first-site {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .first-title {
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    font-weight: 600;
    line-height: 17px;
  }

  .first-site {
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 14px;
  }

  /* Results on their way: where they will stand, quiet. */
  .awaited .first {
    flex: 1;
    gap: 6px;
    padding-block-start: 3px;
  }

  .awaited .dot {
    flex: none;
    inline-size: 16px;
    block-size: 16px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }

  .bar {
    block-size: 9px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
  }

  .bar.short {
    inline-size: 40%;
  }

  .caption {
    display: grid;
    gap: 3px;
    min-inline-size: 0;
    padding-inline: 2px;
  }

  .meta {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 14px;
    font-variant-numeric: tabular-nums;
  }

  .chevron {
    display: flex;
    margin-inline-start: 6px;
    color: var(--color-faint);
    transition: rotate var(--motion-fast) var(--ease-out);
  }

  .chevron.shown {
    rotate: 180deg;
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

  .spread {
    color: var(--color-muted);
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

  .meta .state {
    padding-inline-start: 0;
  }

  .failure {
    padding-inline-start: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .label {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    box-sizing: border-box;
    margin: 0;
    padding-inline-start: 2px;
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-caption);
    font-weight: 600;
    line-height: 14px;
    white-space: nowrap;
    animation: plate-in var(--motion-base) var(--ease-out) backwards;
  }

  .more {
    display: flex;
    align-items: center;
    box-sizing: border-box;
    inline-size: fit-content;
    max-inline-size: 100%;
    block-size: 100%;
    padding-inline: 16px;
    border-radius: var(--radius-capsule);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-text);
    font-size: var(--text-label);
    font-weight: 600;
    white-space: nowrap;
    cursor: default;
    transition: translate var(--motion-fast) var(--ease-out);
  }

  .more:hover {
    translate: 0 -2px;
  }

  .more:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .count {
    color: var(--color-faint);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  @keyframes plate-in {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .plate,
    .label {
      animation-duration: var(--motion-fast);
    }

    .root,
    .map-piece,
    .label {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .root,
  :global(:root[data-reduce-motion="true"]) .map-piece,
  :global(:root[data-reduce-motion="true"]) .label {
    transition: none;
  }
</style>
