<script lang="ts">
  import { desks, deskLabel, deskRefusalText, since, type DeskCard } from "$domain/desks";
  import * as m from "$shared/i18n/messages";
  import { observeClock } from "../lib/clock";
  import { dayParts, type DayFact, type DayFacts } from "../lib/day";
  import { deskRow } from "../lib/layout";
  import DeskStack from "./DeskStack.svelte";

  let {
    facts = null,
    onfact,
    picture = () => null,
  }: {
    /** What the system can truly say about the day; nothing is said without it. */
    facts?: Readonly<DayFacts> | null;
    /** Opens what a part of the day's line names: the Inbox, the results. */
    onfact?: (fact: DayFact) => void;
    /** A desk's most recent page picture, where one is kept. */
    picture?: (desk: string) => string | null;
    ontasks?: () => void;
    ontime?: () => void;
  } = $props();

  let width = $state(0);
  let height = $state(0);
  let now = $state(Date.now());
  $effect(() => observeClock(false, (at) => (now = at.getTime())));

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

  // Only an empty desk offers others to continue: one with things on it
  // keeps its own trail where the stacks would stand.
  let others = $derived(
    desks.ready && (!desks.current || desks.current.empty)
      ? desks.all.filter((one) => !one.front && !one.empty && !one.archived)
      : [],
  );
  let row = $derived(deskRow(width, height, others.length));
  let shown = $derived(others.slice(0, row.count));

  const ago = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
  function when(desk: DeskCard): string {
    const { value, unit } = since(desk.used, now);
    if (unit !== "month" && unit !== "year") return ago.format(-Math.max(1, value), unit);
    const sameYear = new Date(desk.used).getFullYear() === new Date(now).getFullYear();
    return new Intl.DateTimeFormat(undefined, {
      day: "numeric",
      month: "short",
      year: sameYear ? undefined : "numeric",
    }).format(desk.used);
  }
  function meta(desk: DeskCard): string {
    const count =
      desk.pages > 0
        ? desk.pages === 1
          ? m.desk_pages_one()
          : m.desk_pages({ count: desk.pages })
        : desk.searches === 1
          ? m.desk_searches_one()
          : m.desk_searches({ count: desk.searches });
    return m.newtab_desk_meta({ count, when: when(desk) });
  }

  let opening = $state<string | null>(null);
  let refusal = $state<string | null>(null);
  async function open(id: string) {
    if (opening !== null) return;
    opening = id;
    refusal = null;
    const done = await desks.open(id);
    opening = null;
    if (!done.ok && "refusal" in done) refusal = deskRefusalText[done.refusal]();
  }

  let stacks = $state<HTMLElement>();
  /** ←/→ walk the stacks in the reading direction. */
  function walk(event: KeyboardEvent) {
    if (!stacks || (event.key !== "ArrowLeft" && event.key !== "ArrowRight")) return;
    const buttons = [...stacks.querySelectorAll<HTMLElement>(".stack")];
    const at = buttons.indexOf(document.activeElement as HTMLElement);
    const forward = (event.key === "ArrowRight") === (getComputedStyle(stacks).direction !== "rtl");
    const next = at < 0 ? undefined : buttons[at + (forward ? 1 : -1)];
    if (!next) return;
    event.preventDefault();
    next.focus();
  }
</script>

<!-- An empty desk: one line about the day when there is something true to
     say, and up to three desks to go back to. Nothing else. Each part stands
     only as large as itself, so the desk under them still takes the pointer. -->
<div class="measure" aria-hidden="true" bind:clientWidth={width} bind:clientHeight={height}></div>

{#if line.length}<p class="line" aria-label={m.newtab_day()}>
    {#each line as { fact, text, joint } (fact)}{joint}<button
        type="button"
        class="fact"
        onclick={() => onfact?.(fact)}>{text}</button
      >{/each}
  </p>{/if}

{#if shown.length}
  <div
    bind:this={stacks}
    class="stacks"
    role="group"
    aria-label={m.newtab_continue()}
    style:top={`${row.box.y}px`}
  >
    {#each shown as desk (desk.id)}
      <DeskStack
        name={deskLabel(desk)}
        meta={meta(desk)}
        picture={picture(desk.id)}
        onopen={() => void open(desk.id)}
        onkeydown={walk}
      />
    {/each}
  </div>
  {#if refusal}<p class="refusal" role="status" style:top={`${row.box.y + row.box.h + 16}px`}>
      {refusal}
    </p>{/if}
{/if}

<style>
  .measure {
    position: absolute;
    inset: 0;
    visibility: hidden;
    pointer-events: none;
  }

  .line,
  .stacks,
  .refusal {
    position: absolute;
    inset-inline: 0;
    inline-size: fit-content;
    max-inline-size: calc(100% - 48px);
    margin: 0 auto;
  }

  /* Under the notch and its dock. */
  .line {
    inset-block-start: 106px;
    color: var(--color-muted);
    font-size: 13px;
    line-height: 18px;
    text-align: center;
  }

  .fact {
    padding: 0;
    border: 0;
    border-radius: var(--radius-swatch);
    background: none;
    color: inherit;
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

  .stacks {
    display: flex;
    justify-content: center;
    gap: 24px;
    animation: stacks-in var(--motion-base) var(--ease-out) backwards;
  }

  .refusal {
    color: var(--color-muted);
    font-size: var(--text-label);
    text-align: center;
  }

  @keyframes stacks-in {
    from {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .stacks {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .stacks {
    animation: none;
  }
</style>
