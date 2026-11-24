<script lang="ts">
  import { getContext } from "svelte";
  import { focusStop } from "$shared/canvas";
  import AgentMark from "$shared/ui/AgentMark";
  import { Shimmer } from "$shared/ui/presence";
  import * as m from "$shared/i18n/messages";
  import { live } from "$domain/desk-agents";
  import { homeTop, type HomeTop } from "../../lib/context";
  import { SIZE, type HomeNode } from "../../lib/layout";
  import { localDay } from "../../lib/desk-days";
  import { requestSaid } from "../../lib/agent";
  import { clockOf } from "../../lib/time";
  import MadeGlyph from "./MadeGlyph.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "agentFolded" }> } } =
    $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  let request = $derived(data.item.request);
  let working = $derived(live(request.state));
  let said = $derived(requestSaid(request));
  // What it made, one mark per kind, in the order it made them.
  let kinds = $derived([...new Set(request.made.map((one) => one.kind))].slice(0, 4));
  let settling = $derived(top.settling(request.id));
  function keys(event: KeyboardEvent) {
    if (event.key === " ") event.preventDefault();
    if (event.key !== "Delete" && event.key !== "Backspace") return;
    event.preventDefault();
    event.stopPropagation();
    top.intent(
      working
        ? { kind: "stop", request: request.id }
        : { kind: "forgetAgent", request: request.id },
    );
  }
</script>

<!-- A request to the agent that is not the one open: its words where a
     request's words stand, then the agent's mark and how it stands, or what it made. -->
<div
  role="button"
  tabindex="-1"
  class="folded"
  class:arrive={top.arrived(id)}
  aria-expanded="false"
  aria-label={`${m.agent_request({ text: request.text })}. ${said.text}`}
  aria-busy={working}
  style:inline-size={`${data.item.box.width}px`}
  style:block-size={`${data.item.box.height}px`}
  {@attach at(`g:${request.id}`)}
  onclick={() => top.activate(`g:${request.id}`)}
  onkeydown={keys}
  onkeyup={(event) => {
    if (event.key === " ") top.activate(`g:${request.id}`);
  }}
>
  <span class="text" dir="auto" style:inline-size={`${SIZE.request.width}px`}>{request.text}</span>
  <span class="trail">
    <span class="time">{request.at === null ? "" : clockOf(localDay(request.at).minutes)}</span>
    <AgentMark size={14} />
    {#if working}
      <span class="said" data-tone={said.tone}
        >{#if said.tone === "work" && !settling}<Shimmer
            text={said.text}
          />{:else}{said.text}{/if}</span
      >
    {:else}
      {#each kinds as kind (kind)}<span class="kind"><MadeGlyph {kind} size={13} /></span>{/each}
      <span class="said" data-tone="quiet" dir="auto">{request.reply?.headline ?? said.text}</span>
    {/if}
  </span>
</div>

<style>
  .folded {
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 28px;
    padding: 0;
    border: 0;
    border-radius: var(--home-node-radius);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    cursor: default;
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      color var(--motion-instant) var(--ease-smooth);
  }

  .folded:hover {
    background: var(--home-object-soft);
    color: var(--color-text);
  }

  .text {
    box-sizing: border-box;
    flex: none;
    overflow: hidden;
    padding-inline: 28px 12px;
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.01em;
    text-align: end;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .trail {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 6px;
    min-inline-size: 0;
    padding-inline-end: 12px;
  }

  .time {
    min-inline-size: 58px;
    margin-inline-end: 1px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
    text-align: end;
  }

  .kind {
    display: grid;
    flex: none;
    place-items: center;
    color: var(--color-muted);
  }

  .said {
    overflow: hidden;
    min-inline-size: 0;
    margin-inline-start: 2px;
    color: var(--color-muted);
    font-size: var(--text-label);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .said[data-tone="ask"] {
    color: var(--color-accent);
    font-weight: 600;
  }

  .said[data-tone="quiet"] {
    color: var(--color-faint);
  }

  @media (prefers-reduced-motion: reduce) {
    .folded {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .folded {
    transition: none;
  }
</style>
