<script lang="ts">
  import {
    Add01Icon,
    ArrowDown01Icon,
    Folder01Icon,
    Globe02Icon,
    Search01Icon,
    SidebarLeftIcon,
    UserIcon,
  } from "@hugeicons/core-free-icons";
  import { fade } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { reducedMotion } from "$shared/lib/motion";
  import * as m from "$shared/i18n/messages";
  import { IS_MAC } from "$shared/platform";
  import { WORDMARK } from "$shared/lib/wordmark";
  import AgentStack from "$shared/ui/AgentStack";
  import DotGround from "$shared/ui/DotGround";
  import Icon from "$shared/ui/Icon";
  import TaskState from "$shared/ui/TaskState";
  import { NEWTAB, PAGE } from "../lib/camera";
  import type { SceneFrame } from "../lib/scene";
  import DeskScene from "./DeskScene.svelte";

  let {
    imported,
    space,
    named,
    covered,
    scene,
    moving,
  }: {
    imported: { from: string; bookmarks: number } | null;
    space: string;
    named: boolean;
    covered: boolean;
    scene: SceneFrame | null;
    moving: boolean;
  } = $props();

  const date = new Date();
  const day = new Intl.DateTimeFormat(undefined, { day: "numeric" }).format(date);
  const query = Array.from(m.onb_scene_query());
  const letters =
    `scale(${NEWTAB.name.w / WORDMARK.width}) translate(${-WORDMARK.x} ${-WORDMARK.y}) ` +
    `scale(${WORDMARK.scaleX} ${WORDMARK.scaleY})`;
  const focus = { x: 0.5, y: 0.5, rx: 0.5, ry: 0.5 };
  const clear = [
    { x: (PAGE.width - NEWTAB.notch.width) / 2, y: 0, width: NEWTAB.notch.width, height: 66 },
    { x: NEWTAB.name.x, y: NEWTAB.name.y, width: NEWTAB.name.w, height: NEWTAB.name.h },
  ];
  const agents = $derived(
    scene && scene.beat >= 2
      ? ([
          {
            id: "codex",
            agent: "codex",
            lit: moving && scene.task === "running",
            asking: scene.task === "needs_you",
          },
          { id: "claude", agent: "claude_code", lit: scene.reviewer, asking: false },
        ] as const)
      : [],
  );
</script>

<div class="window" data-moving={moving} aria-hidden="true">
  <aside class="side">
    <div class="top">
      {#if IS_MAC}<span class="lights"><i></i><i></i><i></i></span>{/if}
      <Icon icon={SidebarLeftIcon} size={14} />
      <span class="spacer"></span>
      <Icon icon={Search01Icon} size={14} />
    </div>
    <div class="row today" class:current={!scene || scene.beat === 3}>
      <span class="day">{day}</span>{m.desk_today()}
      {#if scene?.task === "needs_you"}<span class="count">1</span>{/if}
    </div>
    <div class="section-label">{m.desk_tasks()}<Icon icon={Add01Icon} size={14} /></div>
    {#if scene && scene.beat > 0}
      <div class="row task" class:current={scene.beat !== 3}>
        <TaskState state={scene.beat === 3 ? "running" : scene.task} />
        <span class="spacer">{m.onb_scene_task()}</span>
        <AgentStack {agents} />
      </div>
    {:else}
      <div class="row ghost"><Icon icon={Add01Icon} size={14} />{m.desk_task_new()}</div>
    {/if}
    <div class="section-label">{m.desk_tabs()}<Icon icon={Add01Icon} size={14} /></div>
    {#if imported}
      <div class="row folder" data-imported>
        <Icon icon={Folder01Icon} size={14} />{m.onb_window_from({ browser: imported.from })}
      </div>
      <div class="row bookmarks">{m.onb_window_bookmarks({ count: imported.bookmarks })}</div>
    {/if}
    <div class="row current"><Icon icon={Globe02Icon} size={14} />{m.new_tab()}</div>
    <div class="dock">
      <span class="avatar"><Icon icon={UserIcon} size={15} /></span>
      <div class="space">
        <span class="space-glyph">{space.slice(0, 1)}</span>
        <span class="spacer">{space}</span>
        <Icon icon={ArrowDown01Icon} size={12} />
      </div>
    </div>
  </aside>

  <div class="pane">
    {#if !covered}
      <div class="dots" transition:fade={{ duration: reducedMotion() ? 0 : 900, easing: cubicOut }}>
        <DotGround {focus} {clear} />
      </div>
    {/if}
    <div class="notch">
      <Icon icon={Add01Icon} size={13} />
      <span class:typing={scene?.typing}>
        {#if scene?.typing}{query.slice(0, scene.letters).join("")}
        {:else}{m.search_web_short()}{/if}
      </span>
    </div>
    <div class="switch">
      <span>{m.desk_field_search()}</span><span>{m.desk_field_agent()}</span>
    </div>
    {#if scene}
      <DeskScene frame={scene} {moving} {date} />
    {:else if named}
      <svg
        class="name"
        width={NEWTAB.name.w}
        height={NEWTAB.name.h}
        viewBox={`0 0 ${NEWTAB.name.w} ${NEWTAB.name.h}`}
      >
        <path d={WORDMARK.d} transform={letters} />
      </svg>
    {/if}
  </div>
</div>

<style>
  .window {
    display: grid;
    grid-template-columns: 232px 1fr;
    gap: 8px;
    box-sizing: border-box;
    inline-size: 100%;
    block-size: 100%;
    padding: 8px;
    border-radius: var(--radius-card);
    background: var(--color-chrome);
    box-shadow:
      var(--shadow-overlay),
      0 0 0 0.5px var(--color-border-strong) inset;
  }

  .side {
    display: flex;
    flex-direction: column;
    min-inline-size: 0;
  }

  .row,
  .top,
  .section-label,
  .dock,
  .space {
    display: flex;
    align-items: center;
    gap: 8px;
    min-inline-size: 0;
    padding-inline: 8px;
  }

  .top,
  .row {
    block-size: 36px;
  }

  .top {
    color: var(--color-muted);
  }

  .lights {
    display: flex;
    gap: 6px;
    margin-inline-end: 5px;
  }

  .lights i {
    inline-size: 10px;
    block-size: 10px;
    border-radius: 50%;
    background: var(--color-fill-strong);
  }

  .spacer {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row {
    border-radius: var(--radius-row);
    font-size: 13px;
  }

  .day,
  .avatar,
  .space-glyph,
  .count {
    display: grid;
    flex: none;
    place-items: center;
  }

  .day {
    inline-size: 16px;
    block-size: 16px;
    border: 1px solid var(--color-border);
    border-radius: 4px;
    font-size: 10px;
    font-weight: 650;
  }

  .count {
    margin-inline-start: auto;
    min-inline-size: 18px;
    block-size: 18px;
    border-radius: var(--radius-capsule);
    background: var(--color-state-needs-soft);
    color: var(--color-state-needs);
    font-size: 10px;
    font-weight: 650;
  }

  .section-label {
    justify-content: space-between;
    block-size: 28px;
    color: var(--color-muted);
    font-size: 11px;
    font-weight: 600;
  }

  .current {
    background: var(--row-active);
    font-weight: 600;
  }

  .ghost,
  .bookmarks {
    color: var(--color-faint);
  }

  .task {
    animation: add var(--motion-base) var(--ease-emphasized) backwards;
  }

  .bookmarks {
    padding-inline-start: 30px;
  }

  .dock {
    block-size: 48px;
    margin-block-start: auto;
  }

  .avatar,
  .space-glyph {
    border-radius: 50%;
    background: var(--color-fill-strong);
  }

  .avatar {
    inline-size: 32px;
    block-size: 32px;
  }

  .space {
    flex: 1;
    block-size: 32px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    font-size: 13px;
    font-weight: 600;
  }

  .space-glyph {
    inline-size: 18px;
    block-size: 18px;
    font-size: 10px;
  }

  .pane {
    position: relative;
    overflow: hidden;
    border-radius: calc(var(--radius-card) - 2px);
    background: var(--color-canvas);
  }

  .dots {
    position: absolute;
    inset: 0;
  }

  .notch,
  .switch,
  .name {
    position: absolute;
    inset-inline-start: 50%;
    translate: -50% 0;
  }

  .notch {
    display: flex;
    align-items: center;
    gap: 10px;
    box-sizing: border-box;
    inline-size: 380px;
    block-size: 38px;
    padding-inline: 14px;
    border-end-start-radius: 14px;
    border-end-end-radius: 14px;
    background: var(--color-chrome);
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .typing {
    color: var(--color-text);
  }

  .typing::after {
    display: inline-block;
    inline-size: 1px;
    block-size: 1em;
    margin-inline-start: 1px;
    background: currentcolor;
    vertical-align: middle;
    animation: blink var(--motion-slow) step-end infinite;
    content: "";
  }

  .switch {
    inset-block-start: 44px;
    display: grid;
    grid-template-columns: 1fr 1fr;
    align-items: center;
    box-sizing: border-box;
    inline-size: 112px;
    block-size: 22px;
    padding: 2px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-muted);
    font-size: 11px;
    font-weight: 600;
    text-align: center;
  }

  .switch span:first-child {
    border-radius: var(--radius-capsule);
    background: var(--row-active);
    color: var(--color-text);
  }

  .name {
    inset-block-start: 185px;
    fill: var(--color-text);
    opacity: 0.94;
  }

  [data-moving="false"] :is(.task, .typing::after),
  [data-moving="false"] :global(.glyph .turn) {
    animation: none;
  }

  @keyframes add {
    from {
      opacity: 0;
      transform: translateX(-8px);
    }
  }

  @keyframes blink {
    50% {
      opacity: 0;
    }
  }
</style>
