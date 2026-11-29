<script lang="ts">
  import { Tick02Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import AgentStack from "$shared/ui/AgentStack";
  import Icon from "$shared/ui/Icon";
  import ProviderMark from "$shared/ui/ProviderMark";
  import TaskState from "$shared/ui/TaskState";
  import Shimmer from "$shared/ui/presence/Shimmer.svelte";
  import type { SceneFrame } from "../lib/scene";

  let { frame, moving, date }: { frame: SceneFrame; moving: boolean; date: Date } = $props();
  const plan = [m.onb_scene_plan_tiers, m.onb_scene_plan_discount, m.onb_scene_plan_faq];
  const lines = [m.onb_scene_reading, m.onb_scene_editing, m.onb_scene_test];
  const states = {
    todo: m.desk_state_todo,
    running: m.desk_state_running,
    needs_you: m.desk_state_needs,
    done: m.desk_state_done,
  };
  const agents = [
    { id: "codex", agent: "codex", lit: false, asking: false },
    { id: "claude", agent: "claude_code", lit: true, asking: false },
  ] as const;
  const day = new Intl.DateTimeFormat(undefined, {
    weekday: "long",
    month: "long",
    day: "numeric",
  });
</script>

<div class="scene" data-still={!moving || undefined} aria-hidden="true">
  {#if frame.map}
    <div class="map">
      <header><strong>{m.onb_scene_query()}</strong><span>{m.onb_scene_results()}</span></header>
      <svg viewBox="0 0 624 544" class="branches">
        <path d="M56 120V262H96 M56 165H96 M56 121H300V124 M56 214H300V220" />
      </svg>
      <div class="pages">
        {#each [0, 1, 2, 3] as page (page)}
          <div class="page" style:--enter={`${page * 80}ms`}>
            <div class="picture"><i></i><i></i></div>
            <div class="page-label"><i></i><i></i></div>
          </div>
        {/each}
      </div>
    </div>
  {:else if frame.beat === 1 || frame.beat === 2}
    <div class="task">
      <header>
        <strong class="task-title">{m.onb_scene_task()}</strong>
        <span class="task-status"
          ><TaskState state={frame.task} size={12} />{states[frame.task]()}</span
        >
      </header>
      <div class="lane">
        <strong>{m.onb_scene_query()}</strong><span>{m.onb_scene_results()}</span>
      </div>
      <div class="plan">
        <strong>{m.onb_scene_plan()}</strong>
        {#each plan as item (item)}
          <span><i class="plan-box"></i>{item()}</span>
        {/each}
      </div>
      {#if frame.beat === 2}
        <svg viewBox="0 0 624 544" class="branches">
          <path d="M228 186H242V365H260 M242 186H260" />
          {#if frame.task === "running"}
            <path class="live" d="M228 186H260" />
          {/if}
        </svg>
        <div class="request">{m.onb_scene_request()}</div>
        <div class="tile builder" class:asking={frame.task === "needs_you"}>
          <div class="provider">
            <ProviderMark provider="open_ai" />{m.work_agent_codex()}<span
              >{m.onb_scene_builder()}</span
            >
          </div>
          {#if frame.task === "done"}
            <span class="finished"><Icon icon={Tick02Icon} size={12} />{m.desk_state_done()}</span>
          {/if}
          <div class="stream">
            {#each lines.slice(0, frame.lines) as line (line)}
              <span>{line()}</span>
            {/each}
            {#if frame.task === "needs_you"}
              <div class="ask">
                <span>{m.onb_scene_ask()}</span>
                <div>
                  <span class="allow" class:pressed={frame.allow}>{m.onb_scene_allow()}</span><span
                    >{m.onb_scene_deny()}</span
                  >
                </div>
              </div>
            {:else if frame.lines === 4}
              <span><b class="added">+142</b> <b class="removed">−8</b> {m.onb_scene_diff()}</span>
            {/if}
          </div>
        </div>
        <div class="tile reviewer">
          <div class="provider" class:lit={frame.reviewer}>
            <ProviderMark provider="anthropic" />{m.work_agent_claude()}<span
              >{m.onb_scene_reviewer()}</span
            >
          </div>
          <div class="stream">
            {frame.reviewer ? m.onb_scene_reviewing() : m.onb_scene_waiting()}
          </div>
        </div>
      {/if}
    </div>
  {:else if frame.beat === 3}
    <div class="today">
      <span class="date">{day.format(date)}</span>
      <div class="overview">
        <section>
          <span>{m.desk_state_running()}</span>
          <div class="today-card">
            <strong><TaskState state="running" size={12} />{m.onb_scene_task()}</strong>
            <Shimmer running={moving} text={m.onb_scene_reviewing()} />
            <AgentStack {agents} />
          </div>
        </section>
        <section class="past">
          <span>{m.desk_done_today()}</span>
          <div class="today-card">
            <strong><TaskState state="done" size={12} />{m.onb_scene_done_task()}</strong>
          </div>
        </section>
      </div>
    </div>
  {/if}
</div>

<style>
  .scene,
  .task,
  .map,
  .today,
  .branches {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  .branches {
    inline-size: 100%;
    block-size: 100%;
    fill: none;
    stroke: var(--color-line);
    stroke-width: 1.25;
  }

  .branches .live {
    stroke: var(--color-line-live);
    stroke-dasharray: 4 4;
    animation: dash var(--motion-slow) var(--ease-smooth) alternate infinite;
  }

  header {
    position: absolute;
    inset-block-start: 96px;
    inset-inline-start: 48px;
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
  }

  header span,
  .lane span,
  .provider span {
    color: var(--color-muted);
    font-size: 11px;
  }

  header strong,
  .lane strong {
    font-weight: 600;
  }

  .pages {
    position: absolute;
    inset-block-start: 124px;
    inset-inline-start: 96px;
    display: grid;
    grid-template-columns: repeat(2, 120px);
    gap: 12px;
  }

  .page,
  .lane,
  .plan,
  .request,
  .tile,
  .today-card {
    box-sizing: border-box;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-row);
    background: var(--color-card);
    animation: arrive var(--motion-base) var(--ease-emphasized) backwards;
  }

  .page {
    block-size: 84px;
    overflow: hidden;
    animation-delay: var(--enter);
  }

  .picture {
    display: flex;
    gap: 4px;
    block-size: 58px;
    padding: 6px;
    border-block-start: 6px solid var(--color-fill-strong);
  }

  .picture i,
  .page-label i {
    flex: 1;
    border-radius: var(--radius-inset);
    background: var(--color-tile);
  }

  .picture i:first-child {
    flex: 2;
  }

  .page-label {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 5px 6px;
  }

  .page-label i:first-child {
    flex: none;
    inline-size: 8px;
    block-size: 8px;
    border-radius: 50%;
  }

  .page-label i:last-child {
    max-inline-size: 50%;
    block-size: 4px;
  }

  .task header {
    inset-block-start: 64px;
    flex-direction: column;
    align-items: start;
    gap: 4px;
  }

  .task-title {
    font-size: 16px;
    font-weight: 650;
  }

  .task-status,
  .provider,
  .finished,
  .today-card strong {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .lane,
  .plan,
  .request,
  .tile {
    position: absolute;
    padding: 8px 10px;
  }

  .lane {
    inset-block-start: 120px;
    inset-inline-start: 48px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    inline-size: 300px;
    block-size: 28px;
    font-size: 12px;
    transform-origin: top left;
    animation: fold var(--motion-slow) var(--ease-emphasized) backwards;
  }

  .plan {
    inset-block-start: 120px;
    inset-inline-start: 380px;
    display: grid;
    gap: 6px;
    inline-size: 180px;
    min-block-size: 112px;
    padding: 10px 12px;
    font-size: 12px;
  }

  .plan span {
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--color-muted);
  }

  .plan-box {
    inline-size: 9px;
    block-size: 9px;
    border: 1px solid var(--color-line);
    border-radius: 3px;
  }

  .request {
    inset-block-start: 164px;
    inset-inline-start: 48px;
    display: grid;
    align-items: center;
    inline-size: 180px;
    block-size: 44px;
    font-size: 12px;
    font-weight: 600;
  }

  .tile {
    inset-inline-start: 260px;
    inline-size: 216px;
  }

  .builder {
    inset-block-start: 164px;
    block-size: 136px;
  }

  .reviewer {
    inset-block-start: 316px;
    block-size: 96px;
  }

  .asking {
    background: color-mix(in srgb, var(--color-state-needs-soft), var(--color-card));
  }

  .provider {
    position: relative;
    font-size: 12px;
    font-weight: 600;
  }

  .provider span {
    margin-inline-start: auto;
  }

  .provider.lit::before {
    position: absolute;
    inset-block-start: -1px;
    inset-inline-start: 12px;
    inline-size: 5px;
    block-size: 5px;
    border-radius: 50%;
    background: var(--color-state-running);
    content: "";
  }

  .stream {
    display: grid;
    gap: 2px;
    margin-block-start: 8px;
    color: var(--color-muted);
    font-family: var(--font-mono);
    font-size: 11px;
  }

  .added,
  .finished {
    color: var(--color-success);
  }

  .removed {
    color: var(--color-danger);
  }

  .finished {
    position: absolute;
    inset-block-end: 8px;
    inset-inline-end: 8px;
    padding: 2px 6px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    font-size: 11px;
  }

  .ask {
    display: grid;
    gap: 4px;
    color: var(--color-text);
    font: 500 13px/18px var(--font-sans);
  }

  .ask div {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11px;
  }

  .allow {
    padding: 1px 7px;
    border-radius: var(--radius-capsule);
    background: var(--color-lit);
    color: var(--color-on-lit);
  }

  .pressed {
    transform: scale(0.95);
    opacity: 0.8;
  }

  .today {
    animation: arrive var(--motion-base) var(--ease-emphasized) backwards;
  }

  .date,
  .overview {
    position: absolute;
    inset-inline-start: 48px;
  }

  .date {
    inset-block-start: 72px;
  }

  .overview {
    inset-block-start: 106px;
    display: flex;
    gap: 24px;
  }

  .date,
  .overview section {
    color: var(--color-muted);
    font-size: 11px;
    font-weight: 600;
  }

  .today-card {
    display: grid;
    align-content: start;
    justify-items: start;
    gap: 9px;
    inline-size: 240px;
    block-size: 120px;
    margin-block-start: 6px;
    padding: 12px;
  }

  .today-card strong {
    color: var(--color-text);
    font-size: 13px;
  }

  .past .today-card {
    opacity: 0.6;
  }

  [data-still] :is(.page, .lane, .plan, .request, .tile, .today, .today-card, .live),
  [data-still] :global(.glyph .turn) {
    animation: none;
  }

  @keyframes arrive {
    from {
      opacity: 0;
      transform: scale(0.96);
    }
  }

  @keyframes fold {
    from {
      opacity: 0;
      transform: scaleY(2.8);
    }
  }

  @keyframes dash {
    from {
      opacity: 0.5;
    }
  }
</style>
