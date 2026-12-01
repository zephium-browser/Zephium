<script lang="ts">
  import { onMount, tick, untrack, type Snippet } from "svelte";
  import { fade } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import * as m from "$shared/i18n/messages";
  import { browserImport } from "$domain/browser-import";
  import { settle } from "$domain/operations";
  import { tabs } from "$domain/tabs";
  import { preferences } from "$domain/preferences";
  import {
    commands,
    type CliPathStatus,
    type InstalledAgentV1,
    type OnboardingAfterV1,
  } from "$shared/ipc/bindings";
  import Button from "$shared/ui/Button";
  import DotGround from "$shared/ui/DotGround";
  import KeyHint from "$shared/ui/KeyHint";
  import { IS_MAC, IS_WINDOWS } from "$shared/platform";
  import { reducedMotion } from "$shared/lib/motion";
  import { watchStill } from "$shared/lib/still";
  import { pause } from "$shared/lib/observe";
  import { WORDMARK } from "$shared/lib/wordmark";
  import * as motion from "$session/motion.svelte";
  import { SITE_URLS } from "../lib/catalog";
  import {
    cover,
    frame,
    land,
    FOOT_INSET,
    NEWTAB,
    PAGE,
    SHOTS,
    STAGE,
    type Shot,
  } from "../lib/camera";
  import { countedSteps, neighbour, position, type Step } from "../lib/flow";
  import { formName, type Box } from "../lib/formation";
  import { keptSites } from "../lib/kept";
  import { offered } from "../lib/agents";
  import { frameAt, type SceneFrame } from "../lib/scene";
  import Window from "./Window.svelte";
  import Import from "./steps/Import.svelte";
  import Essentials from "./steps/Essentials.svelte";
  import Basics from "./steps/Basics.svelte";
  import Desk from "./steps/Desk.svelte";
  import Agents from "./steps/Agents.svelte";
  import Ready from "./steps/Ready.svelte";

  let {
    onfinish,
    onpaint,
    windowControls,
  }: {
    onfinish: (after: OnboardingAfterV1 | null) => Promise<boolean>;
    onpaint: () => void;
    windowControls?: Snippet;
  } = $props();

  let step = $state<Step>("welcome");
  let phase = $state<"waiting" | "forming" | "formed" | "still">("waiting");
  let leaving = $state(false);
  let notice = $state<string | null>(null);
  let heading = $state<HTMLHeadingElement>();
  let reduced = $state(false);

  let width = $state(0);
  let height = $state(0);
  let fit = $derived(width && height ? Math.min(width / STAGE.width, height / STAGE.height) : 1);
  const sized = $derived(width > 0 && height > 0);
  let view = $derived({ width: width / fit, height: height / fit });
  let air = $state<HTMLCanvasElement>();
  let placed = $state(false);
  let welcomeHeight = $state(0);

  let detected = $state.raw<readonly InstalledAgentV1[]>([]);
  let frozen = $state.raw<readonly InstalledAgentV1[] | null>(null);
  let agents = $derived(offered(frozen ?? detected, preferences.aiEnabled()));
  let hasAgents = $derived(agents.length > 0);
  let chosen = $state<InstalledAgentV1 | null>(null);
  let selection = $derived(chosen && agents.includes(chosen) ? chosen : null);
  let cli = $state.raw<CliPathStatus | "pending" | "failed" | "conflict" | null>(null);

  let scene = $state.raw(frameAt(0));
  let moving = $state(false);
  let launcher = $state<string | null>(null);
  let kept = $derived(keptSites(tabs.sidebarNodes(), tabs.tabs(), SITE_URLS));
  let imported = $derived.by(() => {
    const job = browserImport.current();
    if (
      !job?.finished ||
      !job.kinds.some(
        (entry) => entry.state === "done" || (entry.state === "partial" && entry.done > 0),
      )
    )
      return null;
    const from = browserImport.found()?.find((source) => source.id === job.source)?.name ?? "";
    const bookmarks =
      job.kinds.find(
        (entry) =>
          entry.kind === "bookmarks" && (entry.state === "done" || entry.state === "partial"),
      )?.done ?? 0;
    return { from, bookmarks };
  });
  let covered = $derived(step === "welcome" || leaving);
  let close = $derived(cover(view));
  let shot = $derived<Shot>(step === "welcome" || leaving ? close : SHOTS[step]);
  let hero = $derived.by((): Box => {
    const [x, y] = land(close, [PAGE.x + NEWTAB.name.x, PAGE.y + NEWTAB.name.y]);
    return { x, y, w: NEWTAB.name.w * close.scale, h: NEWTAB.name.h * close.scale };
  });
  const focus = { x: 0.5, y: 0.5, rx: 0.5, ry: 0.5 };
  let clear = $derived([
    { x: hero.x, y: hero.y, width: hero.w, height: hero.h },
    { x: (STAGE.width - 310) / 2, y: hero.y + hero.h + 30, width: 310, height: welcomeHeight },
  ]);
  let place = $derived(position(step, hasAgents));
  const lifecycle = new AbortController();

  function measure(element: HTMLElement) {
    return watchStill(element, () => (reduced = reducedMotion()));
  }

  $effect(() => {
    if (motion.launchState() === "armed" || !sized || (!air && !reduced)) return;
    return untrack(() => {
      if (phase === "waiting") void commands.onboardingPlayIntro().catch(() => {});
      if (reducedMotion()) {
        phase = "still";
        return;
      }
      if (!air || phase !== "waiting") return;
      phase = "forming";
      const box = hero;
      const color = getComputedStyle(air).color;
      return formName(air, {
        stage: STAGE,
        box,
        path: new Path2D(WORDMARK.d),
        place: (context) => {
          context.scale(box.w / WORDMARK.width, box.h / WORDMARK.height);
          context.translate(-WORDMARK.x, -WORDMARK.y);
          context.scale(WORDMARK.scaleX, WORDMARK.scaleY);
        },
        density: Math.min(2, window.devicePixelRatio || 1) * Math.min(1.5, fit),
        color,
        onformed: () => (phase = "formed"),
        ondone: () => (phase = "still"),
      });
    });
  });

  function paint() {
    placed = true;
    onpaint();
  }

  function showFrame(next: SceneFrame, playing: boolean) {
    scene = next;
    moving = playing;
  }

  function go(next: Step | undefined) {
    if (!next || leaving) return;
    if (next === "desk" && frozen === null) frozen = detected;
    if (next === "desk") showFrame(frameAt(0), false);
    notice = null;
    step = next;
    void tick().then(() => heading?.focus());
  }

  function begin() {
    if (step === "welcome" && (phase === "formed" || phase === "still")) go("import");
  }

  async function finish(after: OnboardingAfterV1 | null) {
    if (leaving) return;
    leaving = true;
    const delay = reduced ? Promise.resolve() : pause(1400, lifecycle.signal);
    if (tabs.activeTab()?.url) {
      const result = await settle(commands.tabsOpen(), 5000, lifecycle.signal);
      if (result.outcome !== "applied") {
        leaving = false;
        notice = m.onb_finish_failed();
        return;
      }
    }
    await delay;
    if (lifecycle.signal.aborted || (await onfinish(after))) return;
    leaving = false;
    notice = m.onb_finish_failed();
    await tick();
    heading?.focus();
  }

  const primary = $derived(
    step === "ready"
      ? m.onb_start()
      : step === "import" && !imported
        ? m.onb_skip_step()
        : m.onb_continue(),
  );

  function advance() {
    if (step === "ready") void finish(selection ? { kind: "start_agent", agent: selection } : null);
    else go(neighbour(step, 1, hasAgents));
  }

  function keydown(event: KeyboardEvent) {
    if (event.key !== "Enter" || event.repeat || event.isComposing || leaving) return;
    if ((event.target as HTMLElement | null)?.closest("button, a, input, select, textarea")) return;
    event.preventDefault();
    if (step === "welcome") begin();
    else advance();
  }

  const headings = {
    import: { title: m.onb_import_title, body: m.onb_import_body },
    essentials: { title: m.onb_essentials_title, body: m.onb_essentials_body },
    basics: { title: m.onb_basics_title, body: m.onb_basics_body },
    desk: { title: m.onb_desk_title, body: m.onb_desk_body },
    agents: { title: m.onb_agents_title, body: m.onb_agents_body },
    ready: { title: m.onb_ready_title, body: null },
  };

  onMount(() => {
    void browserImport.detect();
    void commands
      .agentsInstalled()
      .then((found) => {
        if (!lifecycle.signal.aborted && frozen === null) detected = found;
      })
      .catch(() => {});
    void commands
      .launcherTrigger()
      .then((trigger) => {
        if (!lifecycle.signal.aborted && trigger?.registered) launcher = trigger.shortcut;
      })
      .catch(() => {});
    return () => lifecycle.abort();
  });
</script>

<svelte:window onkeydown={keydown} />

<div
  class="onboarding"
  role="dialog"
  aria-modal="true"
  aria-label={m.onb_label()}
  data-step={step}
  data-phase={phase}
  data-leaving={leaving}
  data-reduced={reduced}
  bind:clientWidth={width}
  bind:clientHeight={height}
  {@attach measure}
>
  <div class="ground" data-tauri-drag-region></div>

  <div class="stage" style:transform={`translate(-50%, -50%) scale(${fit})`}>
    <div
      class="rig-viewport"
      data-clipped={!covered || undefined}
      style:--foot-inset={`${FOOT_INSET}px`}
    >
      <div
        class="rig"
        style:transform={frame(shot)}
        style:--reach={`${shot.fade ?? 1200}px`}
        data-masked={step === "agents" || step === "ready" || undefined}
        data-placed={placed}
      >
        <Window
          {imported}
          {covered}
          scene={step === "desk" && !leaving ? scene : null}
          {moving}
          space={tabs.activeSpace()?.name ?? ""}
          named={step !== "welcome" || phase === "formed" || phase === "still"}
        />
      </div>
    </div>

    {#if covered}
      <div class="veil" transition:fade={{ duration: reduced ? 0 : 900, easing: cubicOut }}>
        <DotGround {focus} {clear} onpaint={paint} />
      </div>
    {/if}

    {#if step === "welcome" && phase !== "still" && !reduced}
      <canvas class="air" bind:this={air} aria-hidden="true"></canvas>
    {/if}

    {#if step === "welcome"}
      <div
        class="welcome"
        style:top={`${hero.y + hero.h + 30}px`}
        bind:clientHeight={welcomeHeight}
        inert={phase !== "formed" && phase !== "still"}
      >
        <p>{m.onb_tagline()}</p>
        <Button variant="primary" size="large" shape="capsule" onclick={begin}>
          {m.onb_begin()}<KeyHint keys={["↵"]} />
        </Button>
      </div>
    {:else}
      {#key step}
        {@const copy = headings[step]}
        <header class="head">
          <h1 tabindex="-1" bind:this={heading}>{copy.title()}</h1>
          {#if copy.body}<p>{copy.body()}</p>{/if}
        </header>
        <div class="scene" data-scene={step} inert={leaving}>
          {#if step === "import"}<Import />
          {:else if step === "essentials"}<Essentials
              {kept}
              onfailed={(message) => (notice = message)}
            />
          {:else if step === "basics"}<Basics />
          {:else if step === "desk" && !leaving}<Desk onframe={showFrame} />
          {:else if step === "agents"}<Agents
              {agents}
              chosen={selection}
              onchoose={(next) => (chosen = next)}
              install={cli}
              oninstall={(next) => (cli = next)}
            />
          {:else if step === "ready"}<Ready {imported} agent={selection} {launcher} />
          {/if}
        </div>
      {/key}

      <nav class="bar" aria-label={m.onb_label()} inert={leaving}>
        <span class="side">
          {#if step !== "essentials" && neighbour(step, -1, hasAgents)}
            <Button
              variant="ghost"
              size="large"
              shape="capsule"
              onclick={() => go(neighbour(step, -1, hasAgents))}>{m.onb_back()}</Button
            >
          {/if}
        </span>
        <span class="middle">
          {#if notice}<span class="notice" role="status">{notice}</span>{:else}
            <ol aria-label={m.onb_progress({ current: place.at, total: place.of })}>
              {#each countedSteps(hasAgents) as candidate, index (candidate)}
                <li
                  data-state={index + 1 < place.at ? "done" : index + 1 === place.at ? "now" : ""}
                ></li>
              {/each}
            </ol>
          {/if}
        </span>
        <span class="side end">
          <Button
            variant="primary"
            size="large"
            shape="capsule"
            onclick={advance}
            pending={leaving}
          >
            {primary}<KeyHint keys={["↵"]} />
          </Button>
        </span>
      </nav>
    {/if}
  </div>

  <div class="top" data-tauri-drag-region data-native-caption={IS_WINDOWS || undefined}>
    {#if step !== "welcome" && step !== "ready"}
      <button type="button" class="skip" disabled={leaving} onclick={() => void finish(null)}
        >{m.onb_skip()}</button
      >
    {/if}
    {#if !IS_MAC && windowControls}{@render windowControls()}{/if}
  </div>
</div>

<style>
  .onboarding {
    --camera: 1400ms cubic-bezier(0.7, 0, 0.12, 1);

    position: fixed;
    inset: 0;
    overflow: hidden;
    color: var(--color-text);
    font-family: var(--font-sans);
  }

  /* Nothing drawn: the window's material, or its canvas, is the ground. */
  .ground {
    position: absolute;
    inset: 0;
  }

  .stage {
    position: absolute;
    inset-block-start: 50%;
    inset-inline-start: 50%;
    inline-size: 1240px;
    block-size: 780px;
    transform-origin: center;
  }

  .air {
    position: absolute;
    inset: 0;
    inline-size: 1240px;
    block-size: 780px;
    pointer-events: none;
  }

  .welcome {
    position: absolute;
    inset-inline: 0;
    display: grid;
    justify-items: center;
    gap: 28px;
  }

  .rig-viewport,
  .veil {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  .rig-viewport[data-clipped] {
    clip-path: inset(-100% -100% var(--foot-inset));
  }

  .welcome p {
    max-inline-size: 30ch;
    margin: 0;
    color: var(--color-text);
    font-size: 17px;
    font-weight: 500;
    line-height: 1.5;
    text-align: center;
    text-wrap: balance;
  }

  .welcome > :global(*) {
    opacity: 0;
    transform: translateY(8px);
    transition:
      opacity 1000ms var(--ease-out),
      transform 1000ms var(--ease-emphasized);
  }

  .welcome > :global(:last-child) {
    transition-delay: 220ms;
  }

  .welcome :global(.ui-button) {
    gap: 12px;
    padding-inline: 20px 11px;
  }

  .onboarding[data-step="welcome"]:is([data-phase="formed"], [data-phase="still"]) .welcome {
    pointer-events: auto;
  }

  .onboarding[data-step="welcome"]:is([data-phase="formed"], [data-phase="still"])
    .welcome
    > :global(*) {
    opacity: 1;
    transform: none;
  }

  .onboarding:not([data-step="welcome"]) .welcome > :global(*) {
    transition-duration: 300ms;
    transition-delay: 0ms;
  }

  /* The window, framed for each scene by moving and scaling it, never by
     changing its layout. */
  .rig {
    position: absolute;
    inset-block-start: 0;
    inset-inline-start: 0;
    inline-size: 880px;
    block-size: 560px;
    transition:
      transform var(--camera),
      --reach var(--camera),
      opacity 900ms var(--ease-out);
  }

  /* While it waits below the opening scenes, it fades into the ground. */
  .rig[data-masked="true"] {
    mask-image: linear-gradient(
      to bottom,
      black calc(var(--reach) - 180px),
      transparent var(--reach)
    );
  }

  .rig[data-placed="false"] {
    transition: none;
  }

  @property --reach {
    syntax: "<length>";
    inherits: false;
    initial-value: 1200px;
  }

  .head {
    position: absolute;
    inset-block-start: 74px;
    inset-inline: 0;
    display: grid;
    justify-items: center;
    gap: 12px;
    text-align: center;
    pointer-events: none;
  }

  .head h1 {
    margin: 0;
    font-size: 40px;
    font-weight: 500;
    line-height: 1.1;
    letter-spacing: -0.032em;
  }

  .head p {
    max-inline-size: 52ch;
    margin: 0;
    color: var(--color-muted);
    font-size: 15px;
    line-height: 1.5;
    text-wrap: balance;
  }

  .head > * {
    animation: rise 900ms var(--ease-emphasized) 250ms backwards;
  }

  .head > p {
    animation-delay: 360ms;
  }

  .scene {
    position: absolute;
    inset-inline: 0;
    display: grid;
    justify-items: center;
    animation: rise 900ms var(--ease-emphasized) 420ms backwards;
  }

  .scene:is([data-scene="basics"], [data-scene="ready"]) {
    inset-block-start: 236px;
    inset-inline: 96px auto;
  }

  .scene[data-scene="desk"] {
    inset-block-start: 176px;
  }

  .scene[data-scene="agents"] {
    inset-block-start: 228px;
  }

  /* Beside the window, centred on it however many browsers were found. */
  .scene[data-scene="import"] {
    inset-block-start: 272px;
    inset-inline: 832px auto;
    block-size: 392px;
    align-content: center;
  }

  .scene[data-scene="essentials"] {
    inset-block-start: 236px;
    inset-inline: 142px auto;
  }

  /* One quiet row for the whole journey, at the foot of the stage: nothing
     floats over the scene it steers. */
  .bar {
    position: absolute;
    inset-block-end: 34px;
    inset-inline: 56px;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    block-size: 44px;
    transition: opacity 360ms var(--ease-exit);
  }

  .onboarding:is([data-step="welcome"], [data-leaving="true"]) .bar {
    opacity: 0;
    pointer-events: none;
    transform: translateY(12px);
  }

  .side {
    display: flex;
  }

  .side.end {
    justify-content: flex-end;
  }

  .side.end :global(.ui-button) {
    gap: 12px;
    min-inline-size: 132px;
    padding-inline: 20px 12px;
  }

  /* On the lit fill a control-grey key vanishes; it takes the label's ink. */
  .onboarding :global(.ui-button[data-variant="primary"] .ui-keys kbd) {
    background: color-mix(in srgb, var(--color-on-lit) 10%, transparent);
    color: color-mix(in srgb, var(--color-on-lit) 64%, transparent);
  }

  .middle ol {
    display: flex;
    gap: 5px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .middle li {
    inline-size: 18px;
    block-size: 3px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill-strong);
    transition:
      inline-size var(--motion-page) var(--ease-emphasized),
      background-color var(--motion-slow) var(--ease-out);
  }

  .middle li[data-state="done"] {
    background: var(--color-faint);
  }

  .middle li[data-state="now"] {
    inline-size: 34px;
    background: var(--color-text);
  }

  .notice {
    color: var(--color-danger);
    font-size: 12.5px;
  }

  .top {
    position: absolute;
    inset-block-start: 0;
    inset-inline: 0;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    block-size: 52px;
    padding-inline-end: 20px;
  }

  /* Windows keeps its own caption buttons in this corner, 3 x 44 + 2 x 3
     wide, and their input host takes every click over them. */
  .top[data-native-caption] {
    padding-inline-end: calc(3 * 44px + 2 * 3px + 12px);
  }

  .skip {
    padding: 6px 10px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-faint);
    font: inherit;
    font-size: var(--text-label);
    font-weight: 500;
    cursor: default;
    transition:
      color var(--motion-instant) var(--ease-smooth),
      background-color var(--motion-instant) var(--ease-smooth);
  }

  .skip:hover {
    background: var(--color-fill);
    color: var(--color-muted);
  }

  .onboarding[data-leaving="true"] :is(.head, .scene, .top) {
    opacity: 0;
    transition: opacity 360ms var(--ease-exit);
  }

  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(10px);
    }
  }

  .onboarding[data-reduced="true"]
    :is(.rig, .veil, .bar, .welcome > :global(*), .middle li, .scene, .head, .top) {
    transition: none;
  }

  .onboarding[data-reduced="true"] :is(.head > *, .scene) {
    animation: none;
  }
</style>
