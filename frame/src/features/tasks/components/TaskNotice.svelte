<script lang="ts">
  import Icon from "$shared/ui/Icon";
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { TasksModel } from "../lib/model.svelte";

  let { model }: { model: TasksModel } = $props();
  const LINGER_MS = 6000;
  let notice = $derived(model.notice);
  let prompt = $derived(model.prompt);
  let confirm = $state<HTMLButtonElement>();

  // What the person did is said for a while, then leaves on its own. A refusal stays
  // until it is answered or another action replaces it.
  $effect(() => {
    if (notice?.kind !== "done") return;
    const said = notice;
    const timer = setTimeout(() => {
      if (model.notice === said) model.dismiss();
    }, LINGER_MS);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    if (prompt) confirm?.focus();
  });
</script>

{#if prompt}<div class="notice prompt" role="alertdialog" aria-label={prompt.title}>
    <p>{prompt.title}</p>
    <div class="actions">
      <button type="button" class="action" onclick={() => (model.prompt = null)}
        >{m.task_cancel()}</button
      ><button
        bind:this={confirm}
        type="button"
        class="action strong"
        onclick={prompt.confirm}
        onkeydown={(event) => {
          if (event.key !== "Escape") return;
          event.preventDefault();
          model.prompt = null;
        }}>{prompt.action}</button
      >
    </div>
  </div>{:else if notice}<div
    class="notice"
    data-kind={notice.kind}
    role={notice.kind === "refused" ? "alert" : "status"}
  >
    <p>{notice.text}</p>
    {#if notice.kind === "done" && notice.undo}<button
        type="button"
        class="action"
        onclick={notice.undo}>{m.task_undo()}</button
      >{:else if notice.kind === "refused" && notice.retry}<button
        type="button"
        class="action"
        onclick={notice.retry}>{m.tasks_try_again()}</button
      >{/if}
    <button
      type="button"
      class="close"
      aria-label={m.task_notice_dismiss()}
      onclick={() => model.dismiss()}><Icon icon={Cancel01Icon} size={11} /></button
    >
  </div>{/if}

<style>
  .notice {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 8px 8px;
    padding: 6px 6px 6px 12px;
    border-radius: var(--radius-control-large);
    background: var(--color-float);
    box-shadow: var(--shadow-float);
    color: var(--color-text);
    font-size: 12px;
    animation: notice-in var(--motion-base) var(--ease-emphasized);
  }

  p {
    flex: 1;
    min-inline-size: 0;
    margin: 0;
    line-height: 16px;
  }

  .notice[data-kind="refused"] p {
    color: var(--color-danger);
  }

  .notice[data-kind="pending"] p {
    color: var(--color-muted);
  }

  .prompt {
    flex-direction: column;
    align-items: stretch;
    gap: 8px;
    padding: 10px 10px 10px 12px;
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .action {
    flex: none;
    block-size: 24px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    font-weight: 550;
    cursor: default;
  }

  .action:hover {
    background: var(--color-fill-hover);
  }

  .action:active {
    background: var(--color-fill-pressed);
  }

  .strong {
    background: var(--color-accent);
    color: var(--color-on-accent);
  }

  .strong:hover {
    background: var(--color-accent-hover);
  }

  .close {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 22px;
    block-size: 22px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-faint);
    cursor: default;
  }

  .close:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .action:focus-visible,
  .close:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 1px;
  }

  @keyframes notice-in {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .notice {
      animation: none;
    }
  }
</style>
