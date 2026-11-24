<script lang="ts">
  import { getContext } from "svelte";
  import { focusStop } from "$shared/canvas";
  import * as m from "$shared/i18n/messages";
  import type { AskChoice } from "$domain/desk-agents";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import Mark from "./Mark.svelte";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "ask" }> } } = $props();
  const top = getContext<HomeTop>(homeTop);
  const at = focusStop();
  let ask = $derived(data.item.ask);
  let request = $derived(data.item.request);
  let settling = $derived(top.settling(request.id));
  const answer = (choice: AskChoice) =>
    top.intent({ kind: "answer", request: request.id, ask: ask.id, choice });
  const WORD: Record<AskChoice, () => string> = {
    deny: m.agent_ask_deny,
    allow: m.agent_ask_allow,
    allow_site: () => m.agent_ask_allow_site({ host: ask.host }),
  };
  const SETTLED = {
    allowed: m.agent_ask_allowed,
    denied: m.agent_ask_denied,
    expired: m.agent_ask_expired,
  };
</script>

{#if ask.state === "waiting"}
  <!-- The one sheet the agent asks the person in, before a step that can't be
       taken back or that leaves their hands. It hangs from the request that asks. -->
  <div
    class="ask"
    class:arrive={top.arrived(id)}
    role="group"
    aria-label={m.agent_ask_label({ headline: ask.headline })}
    aria-busy={settling}
    style:inline-size={`${data.item.box.width}px`}
    style:block-size={`${data.item.box.height}px`}
  >
    <!-- The request above already says it needs the person; the sheet says only which ask this is. -->
    {#if ask.of > 1}<p class="count">{m.agent_ask_count({ at: ask.at, of: ask.of })}</p>{/if}
    <p class="headline" dir="auto">{ask.headline}</p>
    {#if ask.exact}
      <div class="exact">
        <span class="label">{m.agent_ask_exact()}</span>
        <p dir="auto">{ask.exact}</p>
      </div>
    {/if}
    {#if ask.facts.length}
      <dl class="facts">
        {#each ask.facts as fact, n (n)}
          <div>
            <dt>{fact.label}</dt>
            <dd dir="auto">{fact.value}</dd>
          </div>
        {/each}
      </dl>
    {/if}
    <div class="foot">
      <span class="host"
        ><Mark image={null} name={ask.host} host={ask.host} size={14} />{ask.host}</span
      >
    </div>
    <div class="choices">
      {#each ask.choices as choice (choice)}
        <button
          type="button"
          class={choice.replace("_", "-")}
          disabled={settling}
          {@attach at(`gk:${request.id}/${choice}`)}
          onclick={() => answer(choice)}>{WORD[choice]()}</button
        >
      {/each}
    </div>
  </div>
{:else}
  <p
    class="settled"
    class:arrive={top.arrived(id)}
    role="status"
    style:inline-size={`${data.item.box.width}px`}
    style:block-size={`${data.item.box.height}px`}
  >
    <span class="said">{SETTLED[ask.state]()}</span>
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
    display: -webkit-box;
    overflow: hidden;
    font-size: var(--text-body);
    font-weight: 600;
    line-height: 18px;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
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

  .exact p {
    display: -webkit-box;
    overflow: hidden;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 18px;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 4;
    line-clamp: 4;
  }

  .facts {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px 12px;
    margin: 0;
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
    overflow: hidden;
    margin: 0;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    font-weight: 550;
    line-height: 16px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .foot {
    display: flex;
    align-items: center;
    margin-block-start: auto;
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
    block-size: 28px;
    padding-inline: 14px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    font-weight: 600;
    cursor: default;
  }

  /* Allowing is the one strong word on the sheet. */
  button.allow {
    background: var(--color-text);
    color: var(--color-page);
  }

  button.allow:hover:not(:disabled) {
    background: var(--color-label-secondary);
  }

  button.allow-site {
    background: transparent;
    color: var(--color-muted);
    padding-inline: 4px;
  }

  button:disabled {
    opacity: 0.5;
  }

  button:not(.allow):hover:not(:disabled) {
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
