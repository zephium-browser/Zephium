<script lang="ts">
  import type { DeskTask } from "$domain/desk-tasks";
  import { duration, easing } from "$shared/lib/motion";
  import TaskState from "$shared/ui/TaskState";

  let {
    task,
    from,
    to,
    fallback,
    onfinish,
  }: {
    task: DeskTask;
    from: DOMRect;
    to: DOMRect;
    fallback: boolean;
    onfinish: () => void;
  } = $props();

  function fly(ghost: HTMLElement) {
    const width = 280;
    const height = 40;
    const animation = ghost.animate(
      [
        {
          transform: `translate(${from.left}px, ${from.top}px) scale(${from.width / width}, ${from.height / height})`,
        },
        {
          transform: `translate(${to.left}px, ${to.top}px) scale(${to.width / width}, ${to.height / height})`,
          opacity: fallback ? 0 : 1,
        },
      ],
      { duration: duration("slow"), easing: easing("emphasized"), fill: "both" },
    );
    void animation.finished.then(onfinish, () => {});
    return () => animation.cancel();
  }
</script>

<div class="ghost" aria-hidden="true" inert {@attach fly}>
  <TaskState state={task.state} />
  <span>{task.title}</span>
</div>

<style>
  .ghost {
    position: fixed;
    z-index: 50;
    inset: 0 auto auto 0;
    display: flex;
    align-items: center;
    gap: 8px;
    inline-size: 280px;
    block-size: 40px;
    padding-inline: 12px;
    border-radius: var(--radius-row);
    background: var(--color-card);
    box-shadow: var(--shadow-card);
    color: var(--color-text);
    font-size: var(--text-body);
    font-weight: 600;
    pointer-events: none;
    transform-origin: top left;
  }

  span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
