<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import { ArrowLeft01Icon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import AgentMark from "$shared/ui/AgentMark";
  import * as m from "$shared/i18n/messages";
  import type { AgentMade, AgentRequest } from "$domain/desk-agents";
  import { MADE_WORD } from "../lib/agent";

  let {
    request,
    made,
    onclose,
    children,
  }: {
    /** The request it was made for. */
    request: AgentRequest;
    /** The thing shown, or null for the reply. */
    made: AgentMade | null;
    onclose: () => void;
    children: Snippet;
  } = $props();
  const title = $derived(made?.title ?? request.reply?.headline ?? "");
  const kind = $derived(made ? MADE_WORD[made.kind]() : m.agent_hover_reply());

  let back = $state<HTMLButtonElement>();
  onMount(() => {
    const before = document.activeElement;
    back?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  });
  function keys(event: KeyboardEvent) {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    onclose();
  }
</script>

<!-- What the agent made, full size over the desk, the way a page opens:
     the desk waits behind it, as it was. -->
<div class="over" role="dialog" aria-modal="true" aria-label={title} tabindex="-1" onkeydown={keys}>
  <header>
    <button type="button" class="back" bind:this={back} onclick={onclose}>
      <Icon icon={ArrowLeft01Icon} size={13} /><span>{m.agent_made_back()}</span>
    </button>
    <div class="what">
      <p class="title" dir="auto">{title}</p>
      <p class="kind">
        <AgentMark size={12} /><span>{kind}</span><span class="for" dir="auto">{request.text}</span>
      </p>
    </div>
  </header>
  <div class="body">{@render children()}</div>
</div>

<style>
  .over {
    position: absolute;
    z-index: 5;
    inset: calc(var(--home-top, 72px) + 4px) 24px 24px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    border-radius: var(--radius-panel);
    background: var(--home-object);
    box-shadow: var(--shadow-float);
    color: var(--color-text);
    pointer-events: auto;
    animation: rise var(--motion-page) var(--ease-emphasized) backwards;
  }

  header {
    display: flex;
    flex: none;
    align-items: center;
    gap: 16px;
    padding: 12px 16px;
    border-block-end: 1px solid var(--color-border);
  }

  .back {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 6px;
    block-size: 28px;
    padding-inline: 10px 12px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-label-secondary);
    font: inherit;
    font-size: var(--text-label);
    font-weight: 600;
    cursor: default;
  }

  .back:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .what {
    min-inline-size: 0;
  }

  p {
    margin: 0;
  }

  .title {
    overflow: hidden;
    font-size: var(--text-body);
    font-weight: 600;
    line-height: 18px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .kind {
    display: flex;
    align-items: center;
    gap: 5px;
    min-inline-size: 0;
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 15px;
  }

  .for {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .for::before {
    content: "·";
    margin-inline-end: 5px;
  }

  .body {
    flex: 1;
    min-block-size: 0;
    overflow: auto;
    overscroll-behavior: contain;
  }

  @keyframes rise {
    from {
      opacity: 0;
      translate: 0 12px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .over {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .over {
    animation: none;
  }

  @media (forced-colors: active) {
    .over {
      border: 1px solid CanvasText;
    }
  }
</style>
