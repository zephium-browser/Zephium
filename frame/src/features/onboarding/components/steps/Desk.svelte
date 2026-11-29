<script lang="ts">
  import { watchStill } from "$shared/lib/still";
  import { reducedMotion } from "$shared/lib/motion";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import { BEATS, END, frameAt, timeline, type SceneFrame } from "../../lib/scene";

  let { onframe }: { onframe: (frame: SceneFrame, moving: boolean) => void } = $props();

  const chips = [
    m.onb_desk_beat_search,
    m.onb_desk_beat_tasks,
    m.onb_desk_beat_agents,
    m.onb_desk_beat_today,
  ];
  const lines = [
    m.onb_desk_line_search,
    m.onb_desk_line_tasks,
    m.onb_desk_line_agents,
    m.onb_desk_line_today,
  ];
  const events = timeline(Array.from(m.onb_scene_query()).length);
  let frame = $state.raw(frameAt(0));
  let elapsed = 0;
  let anchor = 0;
  let moving = false;
  let hidden = true;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function paint(time: number) {
    frame = frameAt(time);
    onframe(frame, moving && !frame.held);
  }

  function stop() {
    clearTimeout(timer);
    if (moving) elapsed = Math.min(END, performance.now() - anchor);
    moving = false;
  }

  function schedule() {
    const next = events.find((time) => time > elapsed);
    if (next === undefined) return;
    timer = setTimeout(
      () => {
        elapsed = next;
        paint(next);
        if (next < END) schedule();
        else moving = false;
      },
      Math.max(0, anchor + next - performance.now()),
    );
  }

  function seek(time: number) {
    stop();
    elapsed = time;
    moving = !hidden && !reducedMotion() && elapsed < END;
    paint(time);
    if (!moving) return;
    anchor = performance.now() - elapsed;
    schedule();
  }

  function jump(beat: number) {
    if (!reducedMotion()) seek(BEATS[beat]!);
    else seek((BEATS[beat + 1] ?? END + 1) - 1);
  }

  function watch(element: HTMLElement) {
    const dispose = watchStill(element, (still) => {
      hidden = still;
      if (reducedMotion()) {
        jump(frame.beat);
      } else if (still) {
        stop();
        onframe(frame, false);
      } else {
        seek(elapsed);
      }
    });
    return () => {
      stop();
      dispose();
    };
  }
</script>

<div class="beats" {@attach watch}>
  <div class="chips">
    {#each chips as chip, index (chip)}
      <Button
        variant="ghost"
        shape="capsule"
        aria-pressed={frame.beat === index}
        onclick={() => jump(index)}>{chip()}</Button
      >
    {/each}
  </div>
  <p aria-live="polite">{lines[frame.beat]!()}</p>
  {#if frame.held && !reducedMotion()}
    <Button variant="ghost" size="compact" onclick={() => seek(0)}>{m.onb_desk_replay()}</Button>
  {/if}
</div>

<style>
  .beats {
    display: grid;
    justify-items: center;
    gap: 8px;
  }

  .chips {
    display: flex;
    gap: 6px;
  }

  .chips :global(button) {
    block-size: 32px;
    color: var(--color-muted);
    font-size: 13px;
    font-weight: 600;
  }

  .chips :global(button[aria-pressed="true"]) {
    background: var(--color-fill-strong);
    color: var(--color-text);
  }

  p {
    margin: 0;
    color: var(--color-muted);
    font-size: 15px;
    line-height: 22px;
  }

  .beats > :global(button) {
    margin-block-start: 1px;
  }
</style>
