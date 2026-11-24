<script lang="ts">
  import { getContext } from "svelte";
  import { Cancel01Icon, StopIcon } from "@hugeicons/core-free-icons";
  import { canvasFar } from "$shared/canvas";
  import AgentMark from "$shared/ui/AgentMark";
  import Icon from "$shared/ui/Icon";
  import { Shimmer } from "$shared/ui/presence";
  import * as m from "$shared/i18n/messages";
  import { live } from "$domain/desk-agents";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import { nodeStop } from "../../lib/node";
  import { localDay } from "../../lib/desk-days";
  import { requestSaid, wayOn } from "../../lib/agent";
  import { clockOf } from "../../lib/time";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "agent" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const stop = nodeStop();
  const far = getContext<{ far: boolean } | undefined>(canvasFar);
  let request = $derived(data.item.request);
  let working = $derived(live(request.state));
  let said = $derived(requestSaid(request));
  // How it ended is said in full beside its way on, under the words.
  let ended = $derived(!working && !!wayOn(request));
  let settling = $derived(top.settling(request.id));
  // Stopping stands just before the state line, wherever its words end.
  let textHeight = $state(20);
  let stateWidth = $state(0);
  const end = () =>
    top.intent(
      working
        ? { kind: "stop", request: request.id }
        : { kind: "forgetAgent", request: request.id },
    );
  function keys(event: KeyboardEvent) {
    if (event.key !== "Delete" && event.key !== "Backspace") return;
    event.preventDefault();
    event.stopPropagation();
    end();
  }
</script>

<div class="node" class:arrive={top.arrived(id)}>
  <div
    class="request"
    class:far={far?.far}
    class:selected={top.selected(id)}
    role="button"
    tabindex="-1"
    aria-label={`${m.agent_request({ text: request.text })}. ${said.text}`}
    aria-pressed={top.selected(id)}
    aria-busy={working}
    style:inline-size={`${data.item.box.width}px`}
    style:block-size={`${data.item.box.height}px`}
    {@attach stop(id)}
    onkeydown={keys}
  >
    <span class="text" dir="auto" bind:clientHeight={textHeight}>{request.text}</span>
    <span class="state" data-tone={said.tone} bind:clientWidth={stateWidth}>
      <AgentMark size={13} />
      {#if said.tone === "work" && !settling}<Shimmer text={said.text} />{:else if !ended}<span
          class="said">{said.text}</span
        >{/if}
      {#if !working}<span class="time" class:alone={ended}
          >{request.at === null ? "" : clockOf(localDay(request.at).minutes)}</span
        >{/if}
    </span>
  </div>
  {#if !far?.far}
    <button
      type="button"
      class="end"
      class:live={working}
      style:inset-inline-end={`${12 + stateWidth + 4}px`}
      style:inset-block-start={`${6 + textHeight + 5 - 3}px`}
      tabindex="-1"
      disabled={settling}
      aria-label={working
        ? m.agent_stop({ text: request.text })
        : m.agent_forget({ text: request.text })}
      title={working ? m.agent_stop({ text: request.text }) : undefined}
      onclick={(event) => {
        event.stopPropagation();
        end();
      }}><Icon icon={working ? StopIcon : Cancel01Icon} size={working ? 11 : 12} /></button
    >
  {/if}
</div>

<style>
  .node {
    --end: 0;

    position: relative;
  }

  .node:hover,
  .node:focus-within,
  .node:has(:global(.selected)) {
    --end: 1;
  }

  /* The person's words, the same heading a search is; under them the agent's
     mark and its one line of state, the only words that ever shimmer here. */
  .request {
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    justify-content: flex-start;
    gap: 5px;
    padding: 6px 12px 0 28px;
    border-radius: var(--home-node-radius);
    color: var(--color-text);
    text-align: end;
    cursor: default;
  }

  .request:global(.selected) {
    background: var(--home-object-soft);
  }

  .text {
    display: -webkit-box;
    overflow: hidden;
    font-size: 16px;
    font-weight: 650;
    letter-spacing: -0.015em;
    line-height: 20px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }

  .state {
    display: flex;
    align-items: center;
    gap: 6px;
    max-inline-size: 100%;
    min-inline-size: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .said {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .state[data-tone="ask"] .said {
    color: var(--color-accent);
    font-weight: 600;
  }

  .state[data-tone="quiet"] {
    color: var(--color-faint);
  }

  .time {
    flex: none;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
  }

  .time:not(.alone)::before {
    content: "·";
    margin-inline-end: 6px;
  }

  .far .text {
    font-size: 24px;
    line-height: 28px;
  }

  .far .state {
    display: none;
  }

  /* Stopping, or taking a finished request off the desk: there when the
     pointer or focus is on it. */
  .end {
    position: absolute;
    display: grid;
    place-items: center;
    inline-size: 22px;
    block-size: 22px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-faint);
    cursor: default;
    opacity: var(--end);
    transition: opacity var(--motion-fast) ease;
  }

  .end:disabled {
    opacity: calc(var(--end) * 0.4);
  }

  .end:hover:not(:disabled) {
    background: var(--color-fill);
    color: var(--color-text);
  }

  @media (prefers-reduced-motion: reduce) {
    .end {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .end {
    transition: none;
  }
</style>
