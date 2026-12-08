<script lang="ts">
  import { getContext, untrack } from "svelte";
  import ObjectView from "../objects/ObjectView.svelte";
  import { canvasBoard, canvasOpen, type BoardActions } from "../../lib/canvas-context";
  import type { CanvasItem } from "../../lib/canvas-model";
  import type { ObjectActions, ObjectView as View } from "../../lib/board/types";
  import { workTasksKey, type WorkTasks } from "../../lib/work-tasks.svelte";
  import * as m from "$shared/i18n/messages";

  let {
    id,
    item,
    selected = false,
  }: { id: string; item: CanvasItem; selected?: boolean } = $props();
  const board = getContext<BoardActions | undefined>(canvasBoard);
  const open = getContext<((id: string) => void) | undefined>(canvasOpen);
  const tasks = getContext<WorkTasks | undefined>(workTasksKey);
  /** A checkable plan's or list's steps, ticked where their task is done in Tasks. */
  const made = $derived(tasks ? tasks.tasks(id) : []);
  const view = $derived.by((): View => {
    const base = item.object!.view;
    if (base.kind === "draft") {
      const edit = board?.drafted?.(id);
      return edit
        ? {
            ...base,
            ...(edit.body !== undefined ? { body: edit.body } : {}),
            ...(edit.review ? { review: edit.review } : {}),
            ...(edit.send ? { send: edit.send } : {}),
            ...(edit.note ? { note: edit.note } : {}),
          }
        : base;
    }
    if (!made.some(Boolean)) return base;
    const done = (index: number) => !!made[index]?.completed;
    if (base.kind === "plan")
      return {
        ...base,
        steps: base.steps.map((step, index) => (done(index) ? { ...step, done: true } : step)),
      };
    if (base.kind === "list")
      return {
        ...base,
        items: base.items.map((entry, index) => (done(index) ? { ...entry, done: true } : entry)),
      };
    return base;
  });
  /** A blocked site the person can carry the run on at with their session. */
  const continuation = $derived(
    view.kind === "reply" && view.state !== "pending" ? board?.siteContinuation?.(id) : undefined,
  );
  /**
   * The answer's one ending: its sentence, Continue with the session and Open
   * on the site, in one block; the session offer joins the run's own ending.
   */
  const shown = $derived.by((): View => {
    if (!continuation || view.kind !== "reply") return view;
    const site = view.ending?.site ?? continuation.site;
    const said = {
      sign_in: m.work_session_sign_in,
      challenge: m.work_session_check,
      denied: m.work_session_denied,
    }[continuation.reason]({ site });
    return {
      ...view,
      ending: {
        ...(view.ending ?? { said }),
        site,
        offer: view.ending?.offer ?? {
          label: m.work_session_open_site({ site }),
          url: continuation.url,
        },
        session: { label: m.work_session_continue({ site }) },
      },
    };
  });
  const width = $derived(item.size?.width ?? 0);
  /** What has no surface of its own stands on a card; sets, pages and pictures are their own. */
  const plated = $derived(
    !!item.owned ||
      (view.kind === "reply" && view.state !== "pending") ||
      view.kind === "plan" ||
      view.kind === "diagram" ||
      view.kind === "note" ||
      (view.kind === "list" && view.style !== "questions"),
  );
  const shared: ObjectActions = {
    open: (target) => open?.(target),
    choose: (element, chosen) => board?.choose(element, chosen),
    ask: (subject) => board?.ask(subject),
    evidence: (reference) => board?.evidence(reference),
    link: (url) => board?.page(url),
    compare: (target) => board?.compare?.(target),
    send: (target) => board?.send?.(target),
    write: (target, markdown) => board?.write?.(target, markdown),
    review: (target, review) => board?.review?.(target, review),
    // A step made into a task opens it in Tasks; its tick lives there.
    check: (_object, index) => {
      const task = made[index];
      if (task) tasks?.open(task.id);
    },
  };
  /** What the person owns is changed in place; what the agent made is not. */
  const actions = $derived<ObjectActions>({
    ...shared,
    ...(item.owned ? { edit: (target, change) => board?.edit?.(target, change) } : {}),
    ...(continuation ? { session: continuation.useSession } : {}),
  });

  let body = $state<HTMLElement>();
  // The object's height at its width, so its run makes the room it takes.
  let reported = "";
  $effect(() => {
    const element = body;
    const across = width;
    if (!element || view.state === "pending") return;
    const report = () => {
      const height = Math.ceil(element.offsetHeight);
      const key = `${across}|${height}`;
      if (!height || key === reported) return;
      reported = key;
      untrack(() => board?.measure(id, across, false, height));
    };
    report();
    let frame = 0;
    const observer = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(report);
    });
    observer.observe(element);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  });
</script>

<div
  class="object work-drag-handle {view.kind}"
  class:plated
  class:answer={view.kind === "reply"}
  class:selected
  data-card-id={id}
>
  <div class="body" bind:this={body}>
    <ObjectView object={shown} {actions} />
  </div>
</div>

<style>
  .object {
    box-sizing: border-box;
    inline-size: 100%;
    block-size: 100%;
    border-radius: var(--radius-card);
    transition:
      box-shadow var(--motion-fast) var(--ease-out),
      background-color var(--motion-fast) var(--ease-out);
  }

  /* Only the cards of a set take the pointer: its gaps belong to the canvas. */
  .object.picks,
  .object.picks > div {
    pointer-events: none;
  }

  /* One solid card a step above the desk: the object's own padding is the card's. */
  .object.plated {
    --object-plate: transparent;
    --object-plate-shadow: none;
    --object-plate-pad: 0;

    background: var(--desk-card, var(--color-surface));
    box-shadow: var(--desk-card-shadow, var(--shadow-raised));
  }

  .plated > .body {
    box-sizing: border-box;
    padding: 18px 20px;
  }

  .answer > .body {
    padding: 22px 24px 20px;
  }

  .object.selected {
    box-shadow:
      0 0 0 5px var(--color-lit-soft),
      var(--desk-card-shadow, var(--shadow-raised));
  }

  .object.picks.selected,
  .object.page.selected,
  .object.media.selected {
    box-shadow: 0 0 0 5px var(--color-lit-soft);
  }
</style>
