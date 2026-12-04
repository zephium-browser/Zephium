<script lang="ts">
  import { Attachment01Icon, CheckmarkCircle02Icon, CircleIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { AgentItemV1 } from "$shared/ipc/bindings";
  import Icon from "$shared/ui/Icon";
  import { Shimmer } from "$shared/ui/presence";
  import { writeResult } from "../lib/handoff";
  import Markdown from "./Markdown.svelte";
  import WorkStep from "./WorkStep.svelte";

  let { item, session = "" }: { item: AgentItemV1; session?: string } = $props();
  const body = $derived(item.body);
  const canDrag = $derived(session && body.kind === "agent" && item.status === "done");

  function drag(event: DragEvent) {
    writeResult(event.dataTransfer, { session, source: { kind: "item", item: item.id } });
  }
</script>

<article
  class="item"
  class:user={body.kind === "user"}
  data-agent-item={item.id}
  data-kind={body.kind}
  draggable={canDrag ? "true" : undefined}
  ondragstart={canDrag ? drag : undefined}
  title={canDrag ? m.agent_drag_result() : undefined}
>
  {#if body.kind === "user"}
    <div class="bubble">
      {#if body.handoff}<p class="handoff">{m.agent_handoff_text()}</p>{/if}
      <Markdown text={body.text} />
      {#if body.attachments.length}
        <ul class="attachments">
          {#each body.attachments as attachment (attachment.id)}<li>
              <Icon icon={Attachment01Icon} size={12} />{attachment.label}
            </li>{/each}
        </ul>
      {/if}
    </div>
  {:else if body.kind === "agent"}
    <Markdown text={body.markdown} streaming={item.status === "running"} />
  {:else if body.kind === "plan"}
    <ol class="plan" aria-label={m.agent_plan_title()}>
      {#each body.entries as entry, index (index)}
        <li data-status={entry.status}>
          <span
            class="check"
            aria-label={entry.status === "completed"
              ? m.agent_plan_done()
              : entry.status === "in_progress"
                ? m.agent_plan_active()
                : m.agent_plan_pending()}
            ><Icon
              icon={entry.status === "completed" ? CheckmarkCircle02Icon : CircleIcon}
              size={15}
              strokeWidth={1.6}
            /></span
          ><span class="entry"
            >{#if entry.status === "in_progress"}<Shimmer
                text={entry.text}
              />{:else}{entry.text}{/if}</span
          >
        </li>
      {/each}
    </ol>
  {:else if body.kind === "notice"}
    <p class="notice" class:bad={body.level === "error"}>{body.text}</p>
  {:else}
    <WorkStep {item} />
  {/if}
  {#if body.kind === "agent" && item.status !== "done" && item.status !== "running"}
    <p class="status">
      {{
        failed: m.agent_item_failed,
        declined: m.agent_item_declined,
        interrupted: m.agent_item_interrupted,
      }[item.status]()}
    </p>
  {/if}
</article>

<style>
  .item {
    position: relative;
    min-inline-size: 0;
    overflow-wrap: anywhere;
    user-select: text;
  }

  .user {
    display: flex;
    justify-content: flex-end;
  }

  .bubble {
    display: grid;
    gap: 6px;
    max-inline-size: min(85%, 560px);
    padding: 10px 14px;
    border-radius: var(--radius-card);
    background: var(--color-fill);
  }

  .handoff {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .attachments {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .attachments li {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill-strong);
    color: var(--color-label-secondary);
    font-size: var(--text-caption);
  }

  .plan {
    display: grid;
    gap: 2px;
    margin: 0;
    padding: 10px 12px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-card);
    list-style: none;
  }

  .plan li {
    display: flex;
    align-items: center;
    gap: 10px;
    min-block-size: 26px;
    font-size: var(--text-label);
  }

  .check {
    display: grid;
    flex: none;
    color: var(--color-faint);
    place-items: center;
  }

  .entry {
    min-inline-size: 0;
  }

  [data-status="completed"] .check {
    color: var(--color-success);
  }

  [data-status="completed"] .entry {
    color: var(--color-muted);
  }

  [data-status="in_progress"] .check {
    color: var(--color-text);
  }

  .notice,
  .status {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .bad {
    color: var(--color-danger);
  }
</style>
