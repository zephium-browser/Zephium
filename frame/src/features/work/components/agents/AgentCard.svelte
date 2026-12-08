<script lang="ts">
  import { focusStop } from "$shared/canvas";
  import type { SessionAgent, SessionTile } from "$domain/sessions";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import ProviderMark from "$shared/ui/ProviderMark";
  import { Character, Shimmer } from "$shared/ui/presence";
  import * as m from "$shared/i18n/messages";
  import {
    Alert02Icon,
    ArrowUpRight01Icon,
    FlowConnectionIcon,
    MinusSignIcon,
    MoreHorizontalIcon,
    Tick02Icon,
  } from "../../lib/icons";
  import {
    AGENT_CARD,
    agentName,
    agentProvider,
    cardParts,
    elapsed,
    liveLines,
  } from "../../lib/desk-agents";

  let {
    id,
    tile,
    now,
    round = null,
    connecting = false,
    source = false,
    target = false,
    onopen,
    onconnect,
    onjoin,
    onleave,
    onreview,
  }: {
    id: string;
    tile: SessionTile;
    now: number;
    round?: { round: number; limit: number } | null;
    /** Connect mode: a press starts a line rather than a move. */
    connecting?: boolean;
    /** A line is being drawn from this one. */
    source?: boolean;
    /** A line being drawn would land here. */
    target?: boolean;
    onopen: () => void;
    onconnect: (event: PointerEvent) => void;
    /** Starts a line from here with the keyboard: the next agent picked receives its work. */
    onjoin?: () => void;
    /** Takes it off this desk; the agent keeps working. */
    onleave: () => void;
    /** Starts the other coding agent on a review of this one's work. */
    onreview?: (agent: SessionAgent) => void;
  } = $props();
  const loadMenu = () => import("$shared/ui/Menu");
  let menu = $state(false);
  const at = focusStop();
  const provider = $derived(agentProvider(tile.agent));
  const name = $derived(agentName(tile.agent));
  const live = $derived(tile.state === "working" || tile.state === "starting");
  const step = $derived(liveLines(tile, 1)[0] ?? null);
  const parts = $derived(
    tile.ask || tile.state === "failed" ? [] : cardParts(tile, step?.id ?? null),
  );
  const reviewer = $derived(
    tile.agent === "codex"
      ? ({ agent: "claude_code", provider: "anthropic" } as const)
      : tile.agent === "claude_code"
        ? ({ agent: "codex", provider: "open_ai" } as const)
        : null,
  );
  const since = $derived(elapsed(tile.startedAt, now));
  const STATE = {
    starting: m.desk_agent_starting,
    working: m.agent_working,
    needs_you: m.agent_needs_you,
    waiting: m.desk_agent_ready,
    done: m.desk_agent_finished,
    failed: m.agent_failed,
    stopped: m.agent_stopped,
  } as const;
  const status = $derived(STATE[tile.state]());
  const facts = $derived(
    [
      tile.changedFiles
        ? tile.changedFiles === 1
          ? m.desk_agent_file()
          : m.desk_agent_files({ count: tile.changedFiles })
        : "",
      tile.plan && tile.plan.total > 0 ? m.desk_agent_plan(tile.plan) : "",
      round ? m.desk_link_round(round) : "",
    ].filter(Boolean),
  );
</script>

{#snippet reviewMark()}{#if reviewer}<ProviderMark
      provider={reviewer.provider}
      size={15}
    />{/if}{/snippet}

<div
  class="agent-card"
  class:work-drag-handle={!connecting}
  class:connecting
  class:source
  class:target
  class:menu
  data-card-id={id}
  data-agent-card={tile.id}
  data-state={tile.state}
  style:inline-size={`${AGENT_CARD.width}px`}
  style:block-size={`${AGENT_CARD.height}px`}
>
  <div
    class="face"
    role="button"
    tabindex="-1"
    aria-label={m.desk_agent_card({ agent: name, title: tile.title, state: status })}
    aria-busy={live}
    {@attach at(id)}
    onclick={() => {
      if (!connecting) onopen();
    }}
    onpointerdown={(event) => {
      if (connecting && event.button === 0) onconnect(event);
    }}
    oncontextmenu={(event) => {
      event.preventDefault();
      if (!connecting) menu = true;
    }}
    onkeydown={(event) => {
      if (event.key === " ") event.preventDefault();
      if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
        event.preventDefault();
        menu = true;
      }
    }}
    onkeyup={(event) => {
      if (event.key === " ") onopen();
    }}
  >
    <span class="head">
      <span class="mark"
        >{#if provider}<ProviderMark {provider} size={16} />{:else}<Character
            size={16}
          />{/if}</span
      >
      <span class="name">{name}</span>
      {#if since}<span class="since">· {since}</span>{/if}
      <span class="state" data-state={tile.state}>
        {#if live}{status}
        {:else if tile.state === "done"}<Icon icon={Tick02Icon} size={12} strokeWidth={2} />{status}
        {:else if tile.state === "failed"}<Icon
            icon={Alert02Icon}
            size={12}
            strokeWidth={1.8}
          />{status}
        {:else}{status}{/if}
      </span>
    </span>
    <span class="title" dir="auto">{tile.title || tile.request || name}</span>
    {#if parts.length}
      <span class="parts">
        {#each parts as part (part.id)}
          <span class="part" data-kind={part.kind} dir="auto">
            <span class="verb">
              {part.kind === "diff" ? m.agent_step_edited() : m.agent_step_ran()}
            </span>
            <span class="subject">{part.text}</span>
          </span>
        {/each}
      </span>
    {/if}
    {#if tile.ask}
      <span class="step ask" dir="auto">{tile.ask.text}</span>
    {:else if tile.state === "failed" && tile.reason}
      <span class="step failed" dir="auto">{tile.reason}</span>
    {:else if live && tile.reason}
      <span class="step" dir="auto"><Shimmer text={tile.reason} /></span>
    {:else if step}
      {@const verb =
        step.kind === "command"
          ? live
            ? m.agent_step_running()
            : m.agent_step_ran()
          : step.kind === "diff"
            ? m.agent_step_edited()
            : ""}
      <span class="step" data-kind={step.kind} dir="auto"
        >{#if verb}<span class="verb"
            >{#if live}<Shimmer text={verb} />{:else}{verb}{/if}</span
          ><span class="subject">{step.text}</span>{:else if live}<Shimmer
            text={step.text}
          />{:else}{step.text}{/if}</span
      >
    {:else}
      <span class="step quiet">{m.desk_agent_quiet()}</span>
    {/if}
    <span class="foot">{facts.join(" · ")}</span>
  </div>
  <span class="actions nodrag">
    <Button variant="quiet" size="compact" tabindex={-1} onclick={onopen}
      ><Icon icon={ArrowUpRight01Icon} size={14} />{m.desk_agent_open()}</Button
    >
    {#await loadMenu() then { default: Menu }}<Menu
        label={m.desk_agent_options({ name: tile.title || name })}
        triggerClass="agent-more"
        side="bottom"
        align="end"
        open={menu}
        onopenchange={(next) => (menu = next)}
        entries={[
          { kind: "item", id: "open", label: m.desk_agent_open(), icon: ArrowUpRight01Icon },
          ...(onreview && reviewer
            ? [
                {
                  kind: "item" as const,
                  id: "review",
                  label: m.agent_review_with({ agent: agentName(reviewer.agent) }),
                  mark: reviewMark,
                  disabled: live,
                },
              ]
            : []),
          ...(onjoin
            ? [
                {
                  kind: "item" as const,
                  id: "join",
                  label: m.desk_agent_connect(),
                  icon: FlowConnectionIcon,
                },
              ]
            : []),
          { kind: "separator" },
          { kind: "item", id: "leave", label: m.desk_agent_leave(), icon: MinusSignIcon },
        ]}
        onselect={(choice) =>
          choice === "open"
            ? onopen()
            : choice === "review" && reviewer
              ? onreview?.(reviewer.agent)
              : choice === "join"
                ? onjoin?.()
                : onleave()}
      >
        {#snippet trigger()}<Icon icon={MoreHorizontalIcon} size={16} />{/snippet}
      </Menu>{/await}
  </span>
  <span
    class="handle nodrag"
    aria-hidden="true"
    onpointerdown={(event) => {
      if (event.button !== 0) return;
      event.stopPropagation();
      onconnect(event);
    }}
  ></span>
</div>

<style>
  .agent-card {
    position: relative;
    box-sizing: border-box;
    border-radius: var(--radius-card);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-text);
    pointer-events: auto;
    transition:
      box-shadow var(--motion-fast) var(--ease-out),
      scale var(--motion-instant) var(--ease-press);
    animation: settle var(--motion-slow) var(--ease-emphasized) both;
  }

  /* stylelint-disable-next-line selector-class-pattern */
  :global(.svelte-flow__node.selected) .agent-card,
  .agent-card.source,
  .agent-card.target {
    box-shadow:
      0 0 0 5px var(--color-lit-soft),
      var(--shadow-home-object);
  }

  /* stylelint-disable-next-line selector-class-pattern */
  :global(.svelte-flow__node.dragging) .agent-card {
    box-shadow: var(--shadow-float);
  }

  .agent-card:has(.face:active):not(.connecting) {
    scale: 0.99;
  }

  .face {
    position: absolute;
    inset: 0;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    padding: 14px 16px 12px;
    border-radius: inherit;
    cursor: default;
  }

  .connecting .face {
    cursor: crosshair;
  }

  .face:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 3px;
  }

  .head {
    display: flex;
    align-items: center;
    gap: 6px;
    min-inline-size: 0;
    block-size: 20px;
    font-size: var(--text-label);
    line-height: 16px;
    white-space: nowrap;
  }

  .mark {
    display: grid;
    flex: none;
    place-items: center;
  }

  .name {
    color: var(--color-label-secondary);
    font-weight: 500;
  }

  .since {
    color: var(--color-faint);
  }

  .state {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-inline-size: 0;
    margin-inline-start: auto;
    padding-inline-start: 8px;
    color: var(--color-muted);
  }

  .state[data-state="needs_you"] {
    padding: 2px 8px;
    border-radius: var(--radius-capsule);
    background: var(--color-accent-soft);
    color: var(--color-accent);
    font-weight: 600;
  }

  .state[data-state="done"] {
    color: var(--color-success);
  }

  .state[data-state="failed"] {
    color: var(--color-danger);
  }

  .state[data-state="waiting"],
  .state[data-state="stopped"] {
    color: var(--color-faint);
  }

  .title {
    display: -webkit-box;
    margin-block-start: 10px;
    overflow: hidden;
    font-size: var(--text-reading);
    font-weight: 600;
    line-height: 20px;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .step {
    display: block;
    margin-block-start: auto;
    overflow: hidden;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 18px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .parts {
    display: grid;
    gap: 2px;
    margin-block-start: auto;
  }

  .parts + .step {
    margin-block-start: 4px;
  }

  .part {
    overflow: hidden;
    color: var(--color-muted);
    font-size: var(--text-caption);
    line-height: 16px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .step .verb {
    margin-inline-end: 0.35em;
  }

  .step .subject,
  .part .subject {
    font-family: var(--font-mono);
    font-size: var(--text-caption);
  }

  .step.ask {
    display: -webkit-box;
    color: var(--color-text);
    white-space: normal;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .step.failed {
    display: -webkit-box;
    color: var(--color-danger);
    white-space: normal;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .step.quiet {
    color: var(--color-faint);
  }

  .foot {
    min-block-size: 16px;
    padding-block-start: 6px;
    overflow: hidden;
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 16px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .actions {
    position: absolute;
    inset-block-end: 8px;
    inset-inline-end: 8px;
    display: flex;
    align-items: center;
    gap: 2px;
    opacity: 0;
    translate: 0 2px;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      translate var(--motion-fast) var(--ease-out);
  }

  .connecting .actions {
    display: none;
  }

  .agent-card:hover .actions,
  .agent-card:focus-within .actions,
  .agent-card.menu .actions {
    opacity: 1;
    translate: none;
  }

  /* stylelint-disable-next-line selector-class-pattern */
  :global(.svelte-flow__node.selected) .actions {
    opacity: 1;
    translate: none;
  }

  .actions :global(.agent-more) {
    display: grid;
    inline-size: 28px;
    block-size: 28px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    cursor: default;
    place-items: center;
  }

  .actions :global(.agent-more:hover),
  .actions :global(.agent-more[data-state="open"]) {
    background: var(--color-fill-active);
    color: var(--color-text);
  }

  .actions :global(.agent-more:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .handle {
    position: absolute;
    inset-block-start: 50%;
    inset-inline-end: -7px;
    inline-size: 14px;
    block-size: 14px;
    box-sizing: border-box;
    border: 1.5px solid var(--color-border-strong);
    border-radius: 50%;
    background: var(--home-object);
    opacity: 0;
    translate: 0 -50%;
    cursor: crosshair;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      border-color var(--motion-fast) var(--ease-out);
  }

  .handle:hover,
  .source .handle {
    border-color: var(--color-text);
  }

  .connecting .handle,
  .source .handle {
    opacity: 1;
  }

  .agent-card:hover .handle {
    opacity: 1;
  }

  @keyframes settle {
    from {
      opacity: 0;
      translate: 0 6px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .agent-card,
    .actions {
      transition: none;
      animation: none;
    }
  }
</style>
