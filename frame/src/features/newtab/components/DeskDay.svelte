<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { dayParts, type DayFact, type DayFacts } from "../lib/day";

  let {
    facts = null,
    onfact,
    agent = false,
  }: {
    /** What waits for the person, when something truly does; it takes the line's place. */
    facts?: Readonly<DayFacts> | null;
    /** Opens what a part of the line names: the Inbox, the results. */
    onfact?: (fact: DayFact) => void;
    /** An agent can take a request here. */
    agent?: boolean;
  } = $props();

  const list = new Intl.ListFormat(undefined, { type: "unit" });
  let line = $derived.by(() => {
    const parts = dayParts(facts);
    let at = 0;
    let joint = "";
    const out: { fact: DayFact; text: string; joint: string }[] = [];
    for (const piece of list.formatToParts(parts.map(({ text }) => text))) {
      if (piece.type === "literal") joint = piece.value;
      else {
        out.push({ ...parts[at++]!, joint });
        joint = "";
      }
    }
    return out;
  });
</script>

<!-- An empty desk says one thing under the field: what waits for the person when something
     does, else what can be done here. Nothing else stands on it. -->
{#if line.length}<p class="line" aria-label={m.newtab_day()}>
    {#each line as { fact, text, joint } (fact)}{joint}<button
        type="button"
        class="fact"
        onclick={() => onfact?.(fact)}>{text}</button
      >{/each}
  </p>{:else}<p class="line">{agent ? m.desk_empty_agent() : m.desk_empty_search()}</p>{/if}

<style>
  /* Under the notch and its dock. */
  .line {
    position: absolute;
    inset-block-start: 112px;
    inset-inline: 0;
    inline-size: fit-content;
    max-inline-size: calc(100% - 48px);
    margin: 0 auto;
    color: var(--color-faint);
    font-size: 13px;
    line-height: 18px;
    text-align: center;
    animation: line-in var(--motion-slow) var(--ease-out) backwards;
  }

  .fact {
    padding: 0;
    border: 0;
    border-radius: var(--radius-swatch);
    background: none;
    color: var(--color-muted);
    font: inherit;
    cursor: default;
    outline: none;
    transition: color var(--motion-instant) var(--ease-smooth);
  }

  .fact:hover {
    color: var(--color-text);
  }

  .fact:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  @keyframes line-in {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .line {
      animation: none;
    }
  }
</style>
