<script lang="ts">
  import { onMount, tick } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { cubicIn, cubicOut } from "svelte/easing";
  import { Globe02Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { duration, reducedMotion } from "$shared/lib/motion";
  import AgentStack from "$shared/ui/AgentStack";
  import Button from "$shared/ui/Button";
  import DotGround from "$shared/ui/DotGround";
  import Icon from "$shared/ui/Icon";
  import KeyHint from "$shared/ui/KeyHint";
  import TaskState from "$shared/ui/TaskState";
  import * as intro from "../lib/intro.svelte";

  let { top }: { top: number } = $props();
  const group = $props.id();
  const titles = [m.intro_browser_title, m.intro_desk_title, m.intro_choice_title];
  const descriptions = [m.intro_browser_body, m.intro_desk_body, m.intro_choice_body];
  const tabs = [m.intro_tab_inbox, m.intro_tab_design, m.intro_tab_docs, m.intro_tab_weather];
  const examples = [
    ["needs_you", m.desk_state_needs, m.intro_example_needs, m.intro_example_needs_line],
    ["running", m.desk_state_running, m.intro_example_running, m.intro_example_running_line],
    ["done", m.desk_done_today, m.intro_example_done, null],
  ] as const;
  const names = {
    claude_code: m.work_agent_claude,
    codex: m.work_agent_codex,
    gemini: m.work_agent_gemini,
  };
  const list = new Intl.ListFormat(undefined, { type: "conjunction" });
  const day = new Intl.DateTimeFormat(undefined, { day: "numeric" }).format(new Date());
  const focus = { x: 0.5, y: 0.5, rx: 0.5, ry: 0.5 };
  const choices = [
    ["home", m.intro_choice_desk],
    ["classic", m.intro_choice_plain],
  ] as const;
  const moment = $derived(intro.moment());
  const agents = $derived(intro.agents());
  let region: HTMLElement;
  let primary = $state<HTMLButtonElement>();
  let initial = true;

  onMount(() => {
    intro.prepareAgents();
    let scheduled = 0;
    let seen = false;
    function paint() {
      if (seen || document.visibilityState !== "visible") return;
      cancelAnimationFrame(scheduled);
      scheduled = requestAnimationFrame(() => {
        if (document.visibilityState !== "visible") return;
        seen = true;
        intro.visible();
        if (document.activeElement === document.body) primary?.focus();
      });
    }
    const host = region;
    host.addEventListener("keydown", keydown);
    document.addEventListener("visibilitychange", paint);
    paint();
    return () => {
      cancelAnimationFrame(scheduled);
      document.removeEventListener("visibilitychange", paint);
      host.removeEventListener("keydown", keydown);
    };
  });

  function arrival() {
    const still = reducedMotion();
    const delay = initial && !still ? 240 : 0;
    initial = false;
    return {
      y: still ? 0 : 8,
      duration: duration(still ? "fast" : "base"),
      delay,
      easing: cubicOut,
    };
  }

  async function move(by: 1 | -1) {
    if (intro.saving()) return;
    const previous = intro.moment();
    if (by === 1 && previous === 2) {
      await intro.finish();
      return;
    }
    const hadFocus = region.contains(document.activeElement);
    if (by === 1) intro.next();
    else intro.back();
    if (hadFocus && previous !== intro.moment()) {
      await tick();
      region?.querySelector<HTMLHeadingElement>(".moment:not([inert]) h1")?.focus({
        preventScroll: true,
      });
    }
  }

  function keydown(event: KeyboardEvent) {
    if (event.repeat || event.isComposing || event.defaultPrevented) return;
    const target = event.target instanceof HTMLElement ? event.target : null;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (!intro.saving()) intro.skip();
    } else if (
      (event.key === "Enter" && !target?.closest("button, input, a")) ||
      (event.key === "ArrowRight" && !target?.closest("input"))
    ) {
      event.preventDefault();
      event.stopPropagation();
      void move(1);
    } else if (event.key === "ArrowLeft" && !target?.closest("input")) {
      event.preventDefault();
      event.stopPropagation();
      void move(-1);
    }
  }
</script>

<section
  class="intro"
  aria-label={m.intro_label()}
  aria-live="off"
  tabindex="-1"
  bind:this={region}
  style:--top={`${top}px`}
  out:fade={{ duration: duration("fast") }}
>
  <div class="column">
    <div class="moments">
      {#key moment}
        <div
          class="moment"
          in:fly={arrival()}
          out:fly={{ y: reducedMotion() ? 0 : -8, duration: duration("fast"), easing: cubicIn }}
        >
          {#if moment === 0}
            <div class="illustration" aria-hidden="true">
              <div class="sidebar-sample">
                <div class="sample-row new">
                  <span class="date">{day}</span>{m.desk_today()}<em>{m.intro_new()}</em>
                </div>
                <div class="sample-heading new">{m.desk_tasks()}<em>{m.intro_new()}</em></div>
                <div class="sample-heading">{m.desk_tabs()}</div>
                {#each tabs as tab, index (tab)}
                  <div class="sample-row" class:current={index === 1}>
                    <Icon icon={Globe02Icon} size={14} />{tab()}
                  </div>
                {/each}
              </div>
            </div>
          {:else if moment === 1}
            <div class="illustration" aria-hidden="true">
              <div class="examples">
                <span class="example">{m.intro_example()}</span>
                <div class="strip">
                  {#each examples as [state, heading, sample, line], index (state)}
                    <div class="sample stagger" style:--delay={`${index * 40}ms`}>
                      <span>{heading()}</span>
                      <div class="sample-card" data-state={state}>
                        <strong><TaskState {state} size={12} />{sample()}</strong>
                        {#if line}<span>{line()}</span>{/if}
                      </div>
                    </div>
                  {/each}
                </div>
              </div>
            </div>
          {:else}
            <div class="illustration">
              <div class="choices" role="radiogroup" aria-label={m.intro_choice_title()}>
                {#each choices as [mode, label], index (mode)}
                  <label class="choice stagger" style:--delay={`${index * 40}ms`}>
                    <span class="miniature" aria-hidden="true">
                      {#if mode === "home"}<DotGround {focus} />{/if}
                      <span class="notch"></span>
                      {#if mode === "home"}<span class="mini-tasks"><i></i><i></i></span>{/if}
                    </span>
                    <span class="choice-label">
                      <input
                        type="radio"
                        name={group}
                        value={mode}
                        checked={intro.mode() === mode}
                        disabled={intro.saving()}
                        onchange={() => intro.choose(mode)}
                      />
                      {label()}
                    </span>
                  </label>
                {/each}
              </div>
            </div>
          {/if}
          {#if moment === 2 && intro.error()}<p class="failure" role="alert">
              {m.intro_failed()}
            </p>{/if}
          <h1 tabindex="-1">{titles[moment]!()}</h1>
          <p class="description">{descriptions[moment]!()}</p>
          {#if moment === 1 && agents.length}
            <p class="agents">
              <AgentStack
                agents={agents.map((agent) => ({ id: agent, agent, lit: false, asking: false }))}
              />
              {m.intro_agents({ agents: list.format(agents.map((agent) => names[agent]())) })}
            </p>
          {/if}
        </div>
      {/key}
    </div>
    <div class="controls">
      <Button variant="ghost" disabled={intro.saving()} onclick={intro.skip}
        >{m.intro_skip()}</Button
      >
      <ol aria-label={m.onb_progress({ current: moment + 1, total: 3 })}>
        {#each titles as title, index (title)}
          <li class:current={index === moment}></li>
        {/each}
      </ol>
      <div class="end">
        {#if moment > 0}
          <Button variant="ghost" disabled={intro.saving()} onclick={() => void move(-1)}
            >{m.intro_back()}</Button
          >
        {/if}
        <Button
          variant="primary"
          shape="capsule"
          bind:ref={primary}
          pending={intro.saving()}
          onclick={() => void move(1)}
        >
          {moment === 2 ? m.intro_done() : m.intro_next()}<KeyHint keys={["↵"]} />
        </Button>
      </div>
    </div>
  </div>
</section>

<style>
  .intro {
    position: absolute;
    inset: calc(var(--top) + 64px) 0 0;
    overflow: auto;
    padding-inline: 32px;
    padding-block-end: 24px;
    color: var(--color-text);
    outline: none;
    pointer-events: auto;
  }

  .column {
    max-inline-size: 560px;
    block-size: 100%;
    margin-inline: auto;
  }

  .moments {
    display: grid;
    block-size: clamp(160px, calc(100% - 72px), 360px);
    overflow: auto;
  }

  .moment {
    grid-area: 1 / 1;
    min-inline-size: 0;
    text-align: center;
  }

  .illustration {
    display: grid;
    align-items: center;
    min-block-size: 200px;
  }

  h1 {
    margin: 32px 0 0;
    font-size: 28px;
    font-weight: 650;
    line-height: 34px;
    letter-spacing: -0.02em;
    text-wrap: balance;
  }

  .description {
    max-inline-size: 46ch;
    margin: 10px auto 0;
    color: var(--color-muted);
    font-size: 15px;
    line-height: 22px;
    text-wrap: balance;
  }

  .agents {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    margin: 12px 0 0;
    color: var(--color-muted);
    font-size: 13px;
  }

  .sidebar-sample {
    inline-size: 240px;
    max-inline-size: 100%;
    margin-inline: auto;
    text-align: start;
  }

  .sample-row,
  .sample-heading {
    display: flex;
    align-items: center;
    gap: 8px;
    min-block-size: 28px;
    padding-inline: 8px;
    font-size: 13px;
  }

  .sample-heading {
    min-block-size: 22px;
    color: var(--color-muted);
    font-size: 11px;
    font-weight: 600;
  }

  .sample-row.current {
    border-radius: var(--radius-row);
    background: var(--row-active);
    font-weight: 600;
  }

  .date {
    display: grid;
    place-items: center;
    inline-size: 16px;
    block-size: 16px;
    border: 1px solid var(--color-border);
    border-radius: 4px;
    font-size: 10px;
    font-weight: 650;
  }

  .new {
    opacity: 0.45;
  }

  em {
    margin-inline-start: auto;
    color: var(--color-state-running);
    font-size: 11px;
    font-style: normal;
    font-weight: 600;
  }

  .examples {
    text-align: start;
  }

  .strip,
  .choices {
    display: grid;
    gap: 12px;
    grid-template-columns: repeat(3, minmax(0, 176px));
    justify-content: center;
  }

  .example,
  .sample > span {
    color: var(--color-muted);
    font-size: 11px;
    font-weight: 600;
  }

  .example {
    color: var(--color-faint);
  }

  .sample-card {
    display: grid;
    align-content: start;
    gap: 8px;
    min-block-size: 112px;
    margin-block-start: 6px;
    padding: 12px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-card);
    background: var(--color-card);
    color: var(--color-muted);
    font-size: 12px;
  }

  .sample-card strong {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--color-text);
    font-size: 13px;
  }

  .sample-card[data-state="needs_you"] {
    background: color-mix(in srgb, var(--color-state-needs-soft), var(--color-card));
  }

  .sample-card[data-state="done"] {
    opacity: 0.6;
  }

  .sample-card :global(.glyph .turn) {
    animation: none;
  }

  .choices {
    grid-template-columns: repeat(2, minmax(0, 264px));
    gap: 16px;
  }

  .choice {
    display: grid;
    grid-template-rows: 124px 36px;
    min-inline-size: 0;
    overflow: hidden;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-card);
    text-align: start;
    cursor: default;
  }

  .choice:has(:checked) {
    outline: 1.5px solid var(--color-ring);
  }

  .choice:has(:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .miniature {
    position: relative;
    display: block;
    overflow: hidden;
    background: var(--color-canvas);
  }

  .notch {
    position: absolute;
    inset-block-start: 0;
    inset-inline: 25%;
    block-size: 14px;
    border-end-start-radius: var(--radius-row);
    border-end-end-radius: var(--radius-row);
    background: var(--color-chrome);
  }

  .mini-tasks {
    position: absolute;
    inset: 38px 18% 36px;
    display: flex;
    gap: 8px;
  }

  .mini-tasks i {
    flex: 1;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-row);
    background: var(--color-tile);
  }

  .choice-label {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-inline: 12px;
    font-size: 13px;
    font-weight: 600;
  }

  .choice-label input {
    accent-color: var(--color-ring);
  }

  .failure {
    margin: 4px 0 -18px;
    color: var(--color-danger);
    font-size: 13px;
  }

  .controls {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    min-block-size: 40px;
    margin-block-start: 32px;
  }

  .controls > :global(button) {
    justify-self: start;
  }

  .end {
    display: flex;
    justify-content: end;
    gap: 4px;
  }

  .end :global(button[data-variant="primary"]) {
    gap: 8px;
    border-radius: var(--radius-capsule);
  }

  ol {
    display: flex;
    gap: 5px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    inline-size: 18px;
    block-size: 3px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill-strong);
  }

  li.current {
    inline-size: 34px;
    background: var(--color-text);
  }

  .stagger {
    animation: settle var(--motion-base) var(--ease-emphasized) var(--delay) backwards;
  }

  @keyframes settle {
    from {
      opacity: 0;
      transform: translateY(4px);
    }
  }

  :global([data-reduce-motion="true"]) .stagger {
    animation: none;
  }

  @media (width < 720px) {
    .intro {
      padding-inline: 16px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .stagger {
      animation: none;
    }
  }
</style>
