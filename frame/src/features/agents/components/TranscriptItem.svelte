<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import type { AgentItemV1 } from "$shared/ipc/bindings";
  import Diff from "./Diff.svelte";
  import Markdown from "./Markdown.svelte";
  import { outputLines } from "../lib/content";
  import { writeResult } from "../lib/handoff";

  let { item, session = "" }: { item: AgentItemV1; session?: string } = $props();
  const body = $derived(item.body);
  const output = $derived(body.kind === "command" ? outputLines(body.output_tail) : null);
  const canDrag = $derived(
    session && (body.kind === "agent" || body.kind === "file_change") && item.status === "done",
  );
  let outputOpen = $state(false);
  let copyStatus = $state<string | null>(null);

  async function copy(path: string) {
    try {
      await navigator.clipboard.writeText(path);
      copyStatus = m.agent_path_copied();
    } catch {
      copyStatus = m.agent_copy_failed();
    }
  }

  function drag(event: DragEvent) {
    writeResult(event.dataTransfer, { session, source: { kind: "item", item: item.id } });
  }
</script>

<article
  class="item"
  class:user={body.kind === "user"}
  class:child={body.kind === "subagent" && body.parent !== null}
  data-agent-item={item.id}
  data-kind={body.kind}
>
  {#if canDrag}
    <span
      class="drag"
      draggable="true"
      ondragstart={drag}
      title={m.agent_drag_result()}
      aria-hidden="true">⠿</span
    >
  {/if}
  {#if body.kind === "user"}
    <Markdown text={body.text} />
    {#if body.attachments.length}
      <ul class="attachments">
        {#each body.attachments as attachment (attachment.id)}<li>{attachment.label}</li>{/each}
      </ul>
    {/if}
    {#if body.handoff}<span class="meta">{m.agent_handoff_text()}</span>{/if}
  {:else if body.kind === "agent"}
    <Markdown text={body.markdown} streaming={item.status === "running"} />
  {:else if body.kind === "reasoning"}
    <details class="quiet">
      <summary>{m.agent_reasoning()}</summary>
      <p>{body.summary}</p>
    </details>
  {:else if body.kind === "command"}
    <div class="command">
      <div class="line">
        <code title={body.cwd}>$ {body.command}</code>
        {#if body.exit_code !== null}
          <span class="badge" class:failure={body.exit_code !== 0}
            >{m.agent_exit_badge({ code: body.exit_code })}</span
          >
        {/if}
        {#if body.duration_ms !== null}<span class="meta"
            >{m.agent_duration({ seconds: (body.duration_ms / 1000).toFixed(1) })}</span
          >{/if}
      </div>
      {#if output?.first}<pre>{output.first}</pre>{/if}
      {#if output?.rest}
        <details bind:open={outputOpen}>
          <summary>{m.agent_command_output()}</summary>
          {#if outputOpen}<pre>{output.rest}</pre>{/if}
        </details>
      {/if}
    </div>
  {:else if body.kind === "file_change"}
    <div class="files">
      {#each body.files as file, index (index)}
        <div class="file">
          <button
            type="button"
            class="path"
            title={file.path}
            aria-label={m.agent_copy_path({ path: file.path })}
            onclick={() => void copy(file.path)}>{file.path}</button
          >
          {#if file.kind.kind === "move"}
            {@const from = file.kind.from}
            <button
              type="button"
              class="path previous"
              title={from}
              aria-label={m.agent_copy_path({ path: from })}
              onclick={() => void copy(from)}>{from}</button
            >
          {/if}
          <Diff diff={file.diff}>
            {#snippet summary()}
              <span class="diff-title">{m.agent_diff()}</span>
              <span class="added">+{file.added}</span>
              <span class="removed">−{file.removed}</span>
            {/snippet}
          </Diff>
        </div>
      {/each}
    </div>
    {#if copyStatus}<p class="meta" role="status">{copyStatus}</p>{/if}
  {:else if body.kind === "tool"}
    <details class="quiet">
      <summary>{body.server ? `${body.server} · ` : ""}{body.name}</summary>
      {#if body.input}<h3>{m.agent_input()}</h3>
        <pre>{body.input}</pre>{/if}
      {#if body.result}<h3 class:failure={body.error}>{m.agent_result()}</h3>
        <pre>{body.result}</pre>{/if}
    </details>
  {:else if body.kind === "search"}
    <p class="quiet">{m.agent_search()} · {body.query}</p>
  {:else if body.kind === "plan"}
    <ol class="plan" aria-label={m.agent_plan()}>
      {#each body.entries as entry, index (index)}
        <li>
          <span
            class="plan-status"
            aria-label={entry.status === "completed"
              ? m.agent_plan_done()
              : entry.status === "in_progress"
                ? m.agent_plan_active()
                : m.agent_plan_pending()}
          >
            {entry.status === "completed" ? "✓" : entry.status === "in_progress" ? "◐" : "○"}</span
          >{entry.text}
        </li>
      {/each}
    </ol>
  {:else if body.kind === "subagent"}
    <p class="quiet">{m.agent_subagent()} · {body.label}</p>
  {:else}
    <p class="quiet" class:failure={body.level === "error"}>{body.text}</p>
  {/if}
  {#if item.status !== "done" && (body.kind !== "agent" || item.status !== "running")}
    <span class="status">
      {{
        running: m.agent_running_label,
        failed: m.agent_item_failed,
        declined: m.agent_item_declined,
        interrupted: m.agent_item_interrupted,
      }[item.status]()}
    </span>
  {/if}
</article>

<style>
  .item {
    position: relative;
    min-inline-size: 0;
    padding: 12px 20px;
    overflow-wrap: anywhere;
    user-select: text;
  }

  .user {
    inline-size: fit-content;
    max-inline-size: min(90%, 580px);
    margin-inline-start: auto;
    padding: 12px 16px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-card);
    background: var(--color-fill);
  }

  .child {
    margin-inline-start: 24px;
    border-inline-start: 1px solid var(--color-border-strong);
  }

  .drag {
    position: absolute;
    inset-inline-start: 0;
    color: var(--color-muted);
    cursor: grab;
    user-select: none;
  }

  .quiet,
  .meta,
  .status {
    color: var(--color-muted);
  }

  .meta,
  .status,
  .badge {
    font-size: var(--text-caption);
  }

  .line,
  .attachments,
  .file,
  .plan li {
    display: flex;
    gap: 8px;
    align-items: baseline;
  }

  .line {
    flex-wrap: wrap;
  }

  .badge {
    padding-inline: 6px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }

  .files {
    display: grid;
    gap: 4px;
  }

  .file {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    padding: 8px 12px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-inset);
  }

  .diff-title,
  .added {
    margin-inline-end: 8px;
  }

  .path {
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    text-align: start;
    white-space: nowrap;
    font: var(--text-label) var(--font-mono);
  }

  .previous {
    color: var(--color-muted);
  }

  .path:hover {
    color: var(--color-accent);
  }

  .added,
  .plan-status {
    color: var(--color-success);
  }

  .removed,
  .failure {
    color: var(--color-danger);
  }

  .attachments,
  .plan {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .attachments {
    flex-wrap: wrap;
    margin-block-start: 8px;
  }

  .attachments li {
    padding: 2px 8px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }

  .plan li + li {
    margin-block-start: 4px;
  }

  code,
  pre {
    font-family: var(--font-mono);
    font-size: var(--text-label);
  }

  pre {
    max-block-size: 288px;
    margin: 4px 0 0;
    padding: 8px 12px;
    overflow: auto;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    white-space: pre-wrap;
  }

  p,
  h3 {
    margin: 0;
  }

  h3 {
    font-size: var(--text-label);
  }

  summary {
    cursor: pointer;
  }
</style>
