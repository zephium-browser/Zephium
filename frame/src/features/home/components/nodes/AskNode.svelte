<script lang="ts">
  import { getContext } from "svelte";
  import { focusStop } from "$shared/canvas";
  import * as m from "$shared/i18n/messages";
  import { activeAsk, answerChoices, type AskSelection } from "$domain/desk-agents";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import Mark from "./Mark.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "ask" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  const ask = $derived(data.item.ask);
  const request = $derived(data.item.request);
  const settling = $derived(top.settling(request.id));
  let content = $state<HTMLDivElement>();
  function revealOption(event: FocusEvent) {
    const option = event.currentTarget;
    if (!content || !(option instanceof HTMLElement)) return;
    if (option.offsetTop < content.scrollTop) content.scrollTop = option.offsetTop;
    else if (option.offsetTop + option.offsetHeight > content.scrollTop + content.clientHeight)
      content.scrollTop = option.offsetTop + option.offsetHeight - content.clientHeight;
  }
  const choices = $derived(answerChoices(ask));
  const answer = (choice: AskSelection) =>
    top.intent({ kind: "answer", request: request.id, ask: ask.id, choice });
  const SETTLED = {
    allowed: m.agent_ask_allowed,
    denied: m.agent_ask_denied,
    expired: m.agent_ask_expired,
  };
  const history = $derived(
    ask.state === "allowed" || ask.state === "denied" || ask.state === "expired"
      ? SETTLED[ask.state]()
      : null,
  );
</script>

{#if activeAsk(ask)}
  <div
    class="ask"
    class:arrive={top.arrived(id)}
    role="group"
    aria-label={m.agent_ask_label({ headline: ask.headline })}
    aria-busy={settling}
    style:inline-size={`${data.item.box.width}px`}
    style:block-size={`${data.item.box.height}px`}
  >
    {#if ask.of > 1}<p class="count">{m.agent_ask_count({ at: ask.at, of: ask.of })}</p>{/if}
    <div
      class="content nowheel nopan"
      bind:this={content}
      role="region"
      aria-label={m.agent_ask_details()}
      tabindex="-1"
      {@attach at(`${id}/read`)}
    >
      {#if ask.state === "decide_elsewhere"}<p class="note" dir="auto">{ask.asked_by}</p>{/if}
      <p class="headline" dir="auto">{ask.headline}</p>
      {#if ask.state === "decide_elsewhere"}
        <p class="note">{m.agent_ask_closer()}</p>
        {#if !data.item.review}<p class="note">{m.agent_ask_deny_only()}</p>{/if}
      {:else}
        {#if ask.exact !== null}
          <div class="exact">
            <span class="label">{m.agent_ask_exact()}</span>
            <pre dir="auto">{ask.exact}</pre>
          </div>
        {/if}
        {#if ask.facts.length}
          <dl class="facts">
            {#each ask.facts as fact, n (n)}
              <div>
                <dt dir="auto">{fact.label}</dt>
                <dd dir="auto">{fact.value}</dd>
              </div>
            {/each}
          </dl>
        {/if}
        {#if ask.options.length}<div class="options">
            {#each ask.options as option (option.index)}
              <button
                type="button"
                dir="auto"
                disabled={settling}
                onfocus={revealOption}
                {@attach at(`${id}/${option.index}`)}
                onclick={() => answer(option.index)}>{option.label}</button
              >
            {/each}
          </div>{/if}
        {#if ask.host}<p class="host">
            <Mark image={null} name={ask.host} host={ask.host} size={14} />{ask.host}
          </p>{/if}
      {/if}
    </div>
    <div class="choices">
      {#if data.item.review}
        <button
          type="button"
          class="primary"
          disabled={settling}
          {@attach at(`${id}/review`)}
          onclick={() => top.intent({ kind: "review", request: request.id, ask: ask.id })}
          >{m.agent_ask_review()}</button
        >
      {/if}
      {#each choices as choice (choice)}
        {#if typeof choice === "string"}
          <button
            type="button"
            class:primary={choice === "allow"}
            disabled={settling}
            {@attach at(`${id}/${choice}`)}
            onclick={() => answer(choice)}
            >{choice === "allow" ? m.agent_ask_allow() : m.agent_ask_deny()}</button
          >
        {/if}
      {/each}
    </div>
  </div>
{:else if history}
  <p
    class="settled"
    class:arrive={top.arrived(id)}
    role="status"
    style:inline-size={`${data.item.box.width}px`}
    style:block-size={`${data.item.box.height}px`}
  >
    <span class="said">{history}</span>
    <span class="what" dir="auto">{ask.headline}</span>
  </p>
{/if}

<style>
  .ask {
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    border-radius: var(--radius-card);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-text);
    text-align: start;
  }

  p {
    margin: 0;
  }

  .count {
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
    line-height: 14px;
  }

  .headline {
    font-size: var(--text-body);
    font-weight: 600;
    line-height: 18px;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }

  .exact {
    padding: 7px 9px 8px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }

  .exact .label {
    display: block;
    margin-block-end: 2px;
    color: var(--color-faint);
    font-size: var(--text-caption);
  }

  .content {
    position: relative;
    min-block-size: 0;
    overflow: auto;
    overscroll-behavior: contain;
  }

  .content > * + * {
    margin-block-start: 8px;
  }

  .exact pre {
    margin: 0;
    min-block-size: 18px;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 18px;
    overflow-wrap: anywhere;
    white-space: break-spaces;
  }

  .note {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .facts {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px 12px;
    margin: 8px 0 0;
  }

  .facts div {
    min-inline-size: 0;
  }

  dt {
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 14px;
  }

  dd {
    margin: 0;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    font-weight: 550;
    line-height: 16px;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }

  .host {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--color-faint);
    font-size: var(--text-caption);
  }

  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  button {
    min-block-size: 28px;
    min-inline-size: 0;
    padding-inline: 14px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    font-weight: 600;
    cursor: default;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }

  button.primary {
    background: var(--color-text);
    color: var(--color-page);
  }

  button.primary:hover:not(:disabled) {
    background: var(--color-label-secondary);
  }

  .options {
    display: grid;
    gap: 6px;
  }

  button:disabled {
    opacity: 0.5;
  }

  button:not(.primary):hover:not(:disabled) {
    background: var(--color-fill-hover);
  }

  /* Answered, refused or past its time: one quiet record under the request. */
  .settled {
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 1px;
    padding-inline: 12px;
    text-align: end;
  }

  .said {
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 600;
    line-height: 16px;
  }

  .what {
    overflow: hidden;
    max-inline-size: 100%;
    color: var(--color-faint);
    font-size: var(--text-caption);
    line-height: 15px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @media (forced-colors: active) {
    .ask {
      border: 1px solid CanvasText;
    }
  }
</style>
