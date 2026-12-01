<script lang="ts">
  import { untrack } from "svelte";
  import {
    Delete02Icon,
    PauseIcon,
    PencilEdit02Icon,
    PlayIcon,
    ComputerIcon,
  } from "@hugeicons/core-free-icons";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import {
    AutomationHistory,
    type Automation,
    type AutomationState,
    type AutomationsSession,
  } from "$domain/automations";
  import * as m from "$shared/i18n/messages";
  import { GLYPHS } from "../lib/glyph";
  import {
    moment,
    nextWords,
    placeWords,
    refusalWords,
    statusWords,
    summaryWords,
    triggerWords,
  } from "../lib/words";
  import RunPlace from "./RunPlace.svelte";

  let {
    session,
    automation,
    phase,
    desk,
    now,
    onedit,
    ondeleted,
    onwaiting,
    refusal = null,
  }: {
    session: AutomationsSession;
    automation: Automation;
    phase: AutomationState;
    /** The desk it runs on, by name; null when that desk is gone. */
    desk: string | null;
    now: Date;
    onedit: () => void;
    ondeleted: () => void;
    /** Opens where its question waits: Tasks' Waiting on you. */
    onwaiting?: () => void;
    /** Why it could not be turned on as it was made, in words. */
    refusal?: string | null;
  } = $props();

  const uid = $props.id();
  let history = $state.raw<AutomationHistory | null>(null);
  $effect(() => {
    const { profile, area } = session;
    const id = automation.id;
    return untrack(() => {
      const current = new AutomationHistory(profile, area, id);
      history = current;
      void current.start();
      return () => current.dispose();
    });
  });

  let notice = $state<string | null>(untrack(() => refusal));
  let confirming = $state(false);
  const trigger = $derived(automation.draft.trigger.trigger);
  const busy = $derived(session.pending(automation.id));
  const latest = $derived(history?.runs[0] ?? null);
  const changed = $derived(latest?.diff ?? null);
  const meta = $derived(
    [
      triggerWords(trigger),
      desk ? m.automation_on_desk({ desk }) : null,
      nextWords(trigger, phase, now, session.nextRun(automation.id)),
    ]
      .filter(Boolean)
      .join(" · "),
  );

  async function act(write: () => ReturnType<AutomationsSession["runNow"]>) {
    notice = null;
    const written = await write();
    if (!written.ok) notice = refusalWords(written.refusal);
    else if ("deleted" in written) ondeleted();
    else void history?.refresh();
  }
</script>

<article class="detail" aria-labelledby={`${uid}-name`}>
  <header>
    <span class="glyph"><Icon icon={GLYPHS[trigger.kind]} size={18} /></span>
    <div class="heading">
      <h1 id={`${uid}-name`} dir="auto">{automation.draft.name}</h1>
      <p class="meta">{meta}</p>
    </div>
  </header>

  <div class="bar" role="toolbar" aria-label={m.automation_actions()}>
    <Button
      size="compact"
      disabled={busy || !automation.draft.enabled || phase === "running"}
      onclick={() => void act(() => session.runNow(automation))}
      ><Icon icon={PlayIcon} size={13} />{m.automation_run_now()}</Button
    >
    <Button
      size="compact"
      disabled={busy}
      onclick={() => void act(() => session.setEnabled(automation, !automation.draft.enabled))}
      ><Icon icon={automation.draft.enabled ? PauseIcon : PlayIcon} size={13} />{automation.draft
        .enabled
        ? m.automation_pause()
        : m.automation_resume()}</Button
    >
    <Button size="compact" disabled={busy} onclick={onedit}
      ><Icon icon={PencilEdit02Icon} size={13} />{m.automation_edit()}</Button
    >
    <span class="gap"></span>
    {#if confirming}
      <span class="confirm" role="group" aria-label={m.automation_delete_ask()}>
        <span>{m.automation_delete_ask()}</span>
        <Button size="compact" variant="ghost" onclick={() => (confirming = false)}
          >{m.automation_keep()}</Button
        >
        <Button
          size="compact"
          variant="danger"
          disabled={busy}
          onclick={() => void act(() => session.remove(automation))}>{m.automation_delete()}</Button
        >
      </span>
    {:else}
      <Button size="compact" variant="ghost" disabled={busy} onclick={() => (confirming = true)}
        ><Icon icon={Delete02Icon} size={13} />{m.automation_delete()}</Button
      >
    {/if}
  </div>

  {#if notice}<p class="notice" role="alert">{notice}</p>{/if}
  {#if phase === "waiting"}
    <div class="waiting" role="status">
      <span class="dot" aria-hidden="true"></span>
      <p>{m.automation_waiting_detail()}</p>
      {#if onwaiting}<Button size="compact" variant="quiet" onclick={onwaiting}
          >{m.automation_open_waiting()}</Button
        >{/if}
    </div>
  {/if}

  <section class="result" aria-labelledby={`${uid}-result`}>
    <div class="head">
      <h2 id={`${uid}-result`}>{m.automation_result()}</h2>
      {#if latest?.finished_at}<span class="when"
          >{m.automation_updated({ when: moment(new Date(latest.finished_at), now) })}</span
        >{/if}
    </div>
    {#if history?.result}
      {#if changed}<div class="changed" aria-label={m.automation_what_changed()}>
          {#if changed.removed}<del dir="auto">{changed.removed}</del>{/if}
          {#if changed.added}<ins dir="auto">{changed.added}</ins>{/if}
        </div>{/if}
      <p class="text" dir="auto">{history.result.text}</p>
    {:else if history?.ready}
      <p class="empty">{m.automation_result_none()}</p>
    {:else}
      <span class="lines" aria-hidden="true"><i></i><i></i><i></i></span>
    {/if}
  </section>

  <section class="runs" aria-labelledby={`${uid}-runs`}>
    <h2 id={`${uid}-runs`}>{m.automation_runs()}</h2>
    {#if history?.runs.length}
      <ol>
        {#each history.runs as run (run.id)}
          <li data-status={run.status}>
            <span class="mark" aria-hidden="true"></span>
            <span class="time">{moment(new Date(run.started_at), now)}</span>
            <span class="what" dir="auto"
              ><span class="status">{statusWords(run.status)}</span>
              {summaryWords(run.summary)}</span
            >
            <span class="place" title={placeWords()}
              ><Icon icon={ComputerIcon} size={12} /><span class="sr-only">{placeWords()}</span
              ></span
            >
          </li>
        {/each}
      </ol>
      {#if history.more}<Button
          size="compact"
          variant="ghost"
          pending={history.loading}
          onclick={() => void history?.loadMore()}>{m.automation_runs_more()}</Button
        >{/if}
    {:else if history?.error}
      <p class="empty">{refusalWords(history.error)}</p>
    {:else if history?.ready}
      <p class="empty">{m.automation_runs_none()}</p>
    {/if}
  </section>

  <section class="where" aria-labelledby={`${uid}-place`}>
    <h2 id={`${uid}-place`}>{m.automation_row_runs()}</h2>
    <RunPlace />
  </section>
</article>

<style>
  .detail {
    display: grid;
    gap: 20px;
  }

  header {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .glyph {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 40px;
    block-size: 40px;
    border-radius: var(--radius-card);
    background: var(--color-accent-soft);
    color: var(--color-accent);
  }

  .heading {
    display: grid;
    gap: 2px;
    min-inline-size: 0;
  }

  h1 {
    margin: 0;
    overflow: hidden;
    font-size: var(--text-title);
    font-weight: 600;
    letter-spacing: -0.015em;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-body);
    font-variant-numeric: tabular-nums;
  }

  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin-block-start: -4px;
  }

  .gap {
    flex: 1;
  }

  .confirm {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--color-text);
    font-size: var(--text-label);
  }

  .notice {
    margin: -8px 0 0;
    color: var(--color-danger);
    font-size: var(--text-label);
  }

  .waiting {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 8px 8px 12px;
    border-radius: var(--radius-row);
    background: var(--color-accent-soft);
    color: var(--color-text);
    font-size: var(--text-body);
  }

  .waiting p {
    flex: 1;
    margin: 0;
  }

  .waiting .dot {
    flex: none;
    inline-size: 6px;
    block-size: 6px;
    border-radius: 50%;
    background: var(--color-accent);
  }

  h2 {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.01em;
  }

  .result {
    display: grid;
    gap: 10px;
    padding: 14px 16px 16px;
    border-radius: var(--radius-card);
    background: var(--color-raised);
    box-shadow: var(--shadow-card);
  }

  .head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
  }

  .when {
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
  }

  .text {
    max-block-size: 320px;
    margin: 0;
    overflow: auto;
    font-size: var(--text-body);
    line-height: 20px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .changed {
    display: grid;
    gap: 4px;
    font-size: var(--text-body);
    line-height: 20px;
  }

  ins,
  del {
    padding: 2px 6px;
    border-radius: var(--radius-inset);
    text-decoration: none;
    overflow-wrap: anywhere;
  }

  ins {
    background: var(--color-soft-mint-wash);
    color: var(--color-soft-mint-ink);
  }

  del {
    background: var(--color-soft-rose-wash);
    color: var(--color-soft-rose-ink);
    text-decoration: line-through;
    text-decoration-color: color-mix(in oklab, currentcolor 50%, transparent);
  }

  .empty {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-body);
  }

  .lines {
    display: grid;
    grid-auto-rows: 20px;
    align-items: center;
  }

  .lines i {
    block-size: 8px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
  }

  .lines i:last-child {
    inline-size: 58%;
  }

  .runs,
  .where {
    display: grid;
    gap: 8px;
    justify-items: start;
  }

  ol {
    display: grid;
    inline-size: 100%;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: grid;
    grid-template-columns: 6px 136px minmax(0, 1fr) auto;
    gap: 12px;
    align-items: baseline;
    padding: 7px 8px;
    border-block-start: 1px solid var(--color-border);
    font-size: var(--text-body);
  }

  li:first-child {
    border-block-start: 0;
  }

  .mark {
    align-self: center;
    inline-size: 6px;
    block-size: 6px;
    border-radius: 50%;
    background: var(--color-success);
  }

  [data-status="failed"] .mark {
    background: var(--color-danger);
  }

  [data-status="waiting_on_you"] .mark {
    background: var(--color-accent);
  }

  [data-status="running"] .mark,
  [data-status="queued"] .mark {
    background: var(--color-state-running);
  }

  [data-status="skipped"] .mark {
    background: var(--color-faint);
  }

  .time {
    color: var(--color-muted);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .what {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .status {
    color: var(--color-muted);
  }

  .status::after {
    content: " ·";
  }

  .place {
    align-self: center;
    color: var(--color-faint);
  }

  @media (width <= 520px) {
    li {
      grid-template-columns: 6px minmax(0, 1fr) auto;
    }

    .time {
      grid-column: 2;
    }

    .what {
      grid-column: 2 / -1;
    }
  }

  @media (forced-colors: active) {
    .mark,
    .waiting .dot {
      background: CanvasText;
    }
  }
</style>
