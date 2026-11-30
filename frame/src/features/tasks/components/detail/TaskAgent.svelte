<script lang="ts">
  import type {
    AgentTileV1_Serialize as AgentTile,
    TaskRow_Serialize as TaskRow,
  } from "$shared/ipc/bindings";
  import Icon from "$shared/ui/Icon";
  import ProviderMark from "$shared/ui/ProviderMark";
  import { PlayIcon, Robot01Icon, StopIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { PHASE_LABEL } from "../../lib/labels";

  let {
    row,
    sessions,
    pending = false,
    onstart,
    onstop,
  }: {
    row: TaskRow;
    sessions: readonly AgentTile[];
    pending?: boolean;
    onstart: () => void;
    /** `long` when it has run for over a minute, which is worth asking about. */
    onstop: (long: boolean) => void;
  } = $props();

  let latest = $derived(sessions[0] ?? null);
  let working = $derived(row.status === "running" || row.status === "needs_you");
  let label = $derived(row.agent?.label ?? latest?.provider.label ?? m.tasks_an_agent());
  let mark = $derived(
    (row.agent?.kind ?? latest?.provider.kind) === "codex"
      ? ("open_ai" as const)
      : (row.agent?.kind ?? latest?.provider.kind) === "claude"
        ? ("anthropic" as const)
        : null,
  );
  let state = $derived.by(() => {
    if (row.live) return PHASE_LABEL[row.live.state]();
    const kind = latest?.state.kind;
    if (kind === "failed") return m.tasks_agent_failed();
    if (kind === "stopped") return m.tasks_agent_stopped();
    if (row.status === "done") return m.tasks_phase_finished();
    return null;
  });
  let tail = $derived((latest?.tail ?? []).slice(-3));
  let started = $derived(latest?.started_at ? Number(latest.started_at) : null);
</script>

<section class="agent" aria-label={m.tasks_agent()}>
  <div class="head">
    <span class="mark" aria-hidden="true"
      >{#if mark}<ProviderMark provider={mark} size={14} />{:else}<Icon
          icon={Robot01Icon}
          size={14}
        />{/if}</span
    >
    <span class="name">{label}</span>
    {#if state}<span class="pill" data-state={row.live?.state ?? latest?.state.kind}>{state}</span
      >{/if}
    {#if working}<button
        type="button"
        class="action"
        disabled={pending}
        onclick={() => onstop(started !== null && Date.now() - started > 60_000)}
        ><Icon icon={StopIcon} size={12} /><span>{m.tasks_agent_stop()}</span></button
      >{:else if row.status !== "done" && row.status !== "cancelled"}<button
        type="button"
        class="action"
        disabled={pending}
        onclick={onstart}
        ><Icon icon={PlayIcon} size={12} /><span>{m.tasks_agent_start({ agent: label })}</span
        ></button
      >{/if}
  </div>
  {#if row.live?.line}<p class="line">{row.live.line}</p>{/if}
  {#if tail.length}<ol class="tail">
      {#each tail as entry (entry.id)}<li>{entry.text}</li>{/each}
    </ol>{:else if !row.live && !latest}<p class="quiet">{m.tasks_agent_none()}</p>{/if}
  {#if latest && latest.changed_files > 0}<p class="quiet">
      {m.task_agent_changed_files({ count: latest.changed_files })}
    </p>{/if}
</section>

<style>
  .agent {
    display: grid;
    gap: 6px;
    padding: 10px 12px;
    border-radius: var(--radius-control-large);
    background: var(--color-fill);
  }

  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .mark {
    display: grid;
    place-items: center;
    color: var(--color-muted);
  }

  .name {
    flex: 1;
    min-inline-size: 0;
    font-size: var(--text-body);
    font-weight: 550;
  }

  .pill {
    padding: 1px 8px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill-strong);
    color: var(--color-muted);
    font-size: var(--text-caption);
    font-weight: 550;
  }

  .pill[data-state="running"],
  .pill[data-state="working"] {
    color: var(--color-state-running);
  }

  .pill[data-state="needs_you"] {
    background: var(--color-state-needs-soft);
    color: var(--color-warning);
  }

  .pill[data-state="failed"] {
    color: var(--color-danger);
  }

  .action {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    block-size: 24px;
    padding: 0 9px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: var(--color-control);
    box-shadow: var(--shadow-control);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    cursor: default;
  }

  .action:disabled {
    opacity: 0.6;
  }

  .action:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 1px;
  }

  .action:hover:not(:disabled) {
    background: var(--color-control-hover);
  }

  .line,
  .quiet {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .tail {
    display: grid;
    gap: 2px;
    margin: 0;
    padding: 0;
    color: var(--color-label-secondary);
    font-family: var(--font-mono);
    font-size: var(--text-caption);
    list-style: none;
  }

  .tail li {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
