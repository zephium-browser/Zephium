<script lang="ts">
  import Button from "$shared/ui/Button";
  import IconButton from "$shared/ui/IconButton";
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
      <Button variant="quiet" onclick={() => (model.prompt = null)}>{m.task_cancel()}</Button
      ><Button
        bind:ref={confirm}
        variant="primary"
        onclick={prompt.confirm}
        onkeydown={(event) => {
          if (event.key !== "Escape") return;
          event.preventDefault();
          model.prompt = null;
        }}>{prompt.action}</Button
      >
    </div>
  </div>{:else if notice}<div
    class="notice"
    data-kind={notice.kind}
    role={notice.kind === "refused" ? "alert" : "status"}
  >
    <p>{notice.text}</p>
    {#if notice.kind === "done" && notice.undo}<Button variant="quiet" onclick={notice.undo}
        >{m.task_undo()}</Button
      >{:else if notice.kind === "refused" && notice.retry}<Button
        variant="quiet"
        onclick={notice.retry}>{m.tasks_try_again()}</Button
      >{/if}
    <IconButton
      icon={Cancel01Icon}
      size={11}
      buttonSize={22}
      shape="circle"
      label={m.task_notice_dismiss()}
      onclick={() => model.dismiss()}
    />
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
    font-size: var(--text-label);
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
