<script lang="ts">
  import { sessions, type SessionTile } from "$domain/sessions";
  import Icon from "$shared/ui/Icon";
  import Markdown from "$shared/ui/Markdown";
  import { ArrowUpRight01Icon, StopIcon, WorkHistoryIcon } from "../../lib/icons";
  import SessionMark from "./SessionMark.svelte";
  import { sessionLabels } from "./state";
  import * as m from "$shared/i18n/messages";
  let {
    tile,
    onopen,
    onfailure,
  }: { tile: SessionTile; onopen: () => void; onfailure: (retry: () => Promise<boolean>) => void } =
    $props();
  let pending = $state(false);
  const transfer = "application/x-zephium-session";
  const elapsed = $derived(Math.max(0, Math.floor((tile.updatedAt - tile.startedAt) / 1000)));
  const live = $derived(["starting", "working", "waiting", "needs_you"].includes(tile.state));
  const listMarker = /^ {0,3}(?:[-+*]|\d{1,9}[.)])[ \t]+/mu;
  async function write(fn: () => Promise<boolean> | undefined) {
    if (pending) return;
    pending = true;
    try {
      if (!(await fn())) onfailure(async () => !!(await fn()));
    } catch {
      onfailure(async () => !!(await fn()));
    } finally {
      pending = false;
    }
  }
  function open() {
    sessions.source?.seen(tile.id);
    onopen();
  }
  function drop(e: DragEvent) {
    e.preventDefault();
    e.stopPropagation();
    const session = e.dataTransfer?.getData(transfer);
    const text = e.dataTransfer?.getData("text/plain");
    if (session && session !== tile.id && session.length <= 128)
      void write(() => sessions.source?.handoff(tile.id, { kind: "session", session }));
    else if (!session && text?.trim() && text.length <= 2000)
      void write(() => sessions.source?.handoff(tile.id, { kind: "text", text }));
  }
</script>

<article
  class="tile nodrag nopan"
  class:asking={!!tile.ask}
  data-state={tile.state}
  draggable="true"
  ondragstart={(e) => e.dataTransfer?.setData(transfer, tile.id)}
  ondragover={(e) => {
    if (e.dataTransfer?.types.some((t) => t === transfer || t === "text/plain")) e.preventDefault();
  }}
  ondrop={drop}
>
  <button
    class="hit"
    data-canvas-stop={"session:" + tile.id}
    aria-label={m.desk_session_open() + " " + tile.title}
    onclick={open}
  ></button>
  <header>
    <SessionMark agent={tile.agent} lit={tile.lit && !tile.ask} /><strong>{tile.title}</strong><span
      class="chip">{sessionLabels[tile.state]()}</span
    >
  </header>
  <div class="meta">
    {[
      tile.model,
      tile.folder,
      tile.continuity === "continued"
        ? m.desk_session_continued()
        : tile.continuity === "forked"
          ? m.desk_session_forked()
          : null,
      tile.pair && `${tile.pair.role} · ${tile.pair.round}/${tile.pair.limit}`,
    ]
      .filter(Boolean)
      .join(" · ")}
  </div>
  {#if tile.ask}{@const ask = tile.ask}
    <div class="ask">
      <strong>{ask.text}</strong>{#if ask.detail}<code>{ask.detail}</code>{/if}
      <div class="options">
        {#each [...ask.options]
          .slice(0, 3)
          .sort((a, b) => Number(b.tone === "primary") - Number(a.tone === "primary")) as option (option.id)}<button
            disabled={pending}
            data-tone={option.tone}
            onclick={() => void write(() => sessions.source?.answer(tile.id, ask.id, option.id))}
            >{option.label}</button
          >{/each}
      </div>
    </div>
  {:else}<div class="tail">
      {#each tile.tail.slice(tile.state === "failed" && tile.reason ? -5 : -6) as line (line.id)}<div
          class="line"
          data-kind={line.kind}
        >
          {#if line.kind === "command"}<span>$</span>{:else if line.kind === "tool"}<Icon
              icon={WorkHistoryIcon}
              size={12}
            />{/if}{#if line.kind === "message" && listMarker.test(line.text)}
            <div class="list-preview"><Markdown text={line.text.slice(0, 240)} compact /></div>
          {:else}<span>{line.text}</span>{/if}{#if line.meta}<small
              class:bad={line.kind === "command" && line.meta !== "0"}
              >{#if line.kind === "diff"}{#each line.meta.split(/\s+/u) as count (count)}<span
                    class:bad={/^[-−]/u.test(count)}
                    >{count}
                  </span>{/each}{:else}{line.meta}{/if}</small
            >{/if}
        </div>{/each}{#if (tile.state === "failed" || tile.state === "starting") && tile.reason}<div
          class="line"
          class:bad={tile.state === "failed"}
        >
          {tile.reason}
        </div>{/if}
    </div>{/if}
  <footer>
    <span>{Math.floor(elapsed / 60)}m {elapsed % 60}s</span>{#if live}<button
        aria-label={m.desk_session_stop()}
        disabled={pending}
        onclick={() => void write(() => sessions.source?.stop(tile.id))}
        ><Icon icon={StopIcon} size={12} /></button
      >{:else if tile.retryable && sessions.source?.retry}<button
        disabled={pending}
        onclick={() => void write(() => sessions.source?.retry?.(tile.id))}
        >{m.agent_retry_session()}</button
      >{/if}<button aria-label={m.desk_session_open()} onclick={open}
      ><Icon icon={ArrowUpRight01Icon} size={12} /></button
    >
  </footer>
</article>

<style>
  .tile {
    position: relative;
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    width: 336px;
    height: 216px;
    gap: 4px;
    padding: 12px;
    border-radius: var(--radius-card);
    background: var(--color-card);
    box-shadow: var(--shadow-card);
    color: var(--color-text);
  }

  .asking {
    background: var(--color-state-needs-soft);
  }

  header,
  footer,
  .line,
  .options {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  header {
    height: 24px;
  }

  .hit {
    position: absolute;
    inset: 0;
    border: 0;
    border-radius: inherit;
    background: none;
  }

  .tile :focus-visible {
    outline: 2px solid var(--color-ring);
  }

  strong {
    font-size: 13px;
    font-weight: 600;
  }

  .meta,
  .chip,
  footer,
  small {
    font-size: var(--text-caption);
    color: var(--color-faint);
  }

  .meta,
  header strong,
  .line span,
  .line small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .chip {
    margin-inline-start: auto;
    white-space: nowrap;
    font-weight: 600;
  }

  .chip::before {
    display: inline-block;
    width: 6px;
    height: 6px;
    margin-inline-end: 4px;
    border-radius: 50%;
    background: currentcolor;
    content: "";
  }

  [data-state="working"] .chip,
  [data-state="starting"] .chip {
    color: var(--color-state-running);
  }

  [data-state="needs_you"] .chip {
    color: var(--color-state-needs);
  }

  [data-state="done"] .chip {
    color: var(--color-state-done);
  }

  [data-state="failed"] .chip,
  .line.bad,
  .line .bad,
  [data-kind="error"] {
    color: var(--color-danger);
  }

  .tail,
  .ask {
    display: flex;
    flex: 1;
    flex-direction: column;
    justify-content: end;
    min-height: 0;
    overflow: hidden;
  }

  .tail {
    mask-image: var(--mask-fade-above);
    pointer-events: none;
  }

  .line {
    height: 18px;
    flex: none;
    font-size: 12px;
    color: var(--color-muted);
    animation: arrive var(--motion-fast) var(--ease-emphasized);
  }

  .line:has(.list-preview) {
    height: auto;
    line-height: 18px;
  }

  .list-preview {
    min-inline-size: 0;
    max-block-size: 108px;
    overflow: hidden;
  }

  [data-kind="thinking"] {
    font-style: italic;
    color: var(--color-faint);
  }

  [data-kind="command"],
  code {
    font-family: var(--font-mono);
    font-size: 11.5px;
  }

  .line small {
    margin-inline-start: auto;
  }

  [data-kind="diff"] small {
    color: var(--color-success);
  }

  .ask {
    justify-content: space-between;
    gap: 4px;
  }

  .ask strong,
  code {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }

  code {
    padding: 4px 8px;
    border-radius: var(--radius-inset);
    background: var(--color-tile);
  }

  footer {
    height: 20px;
  }

  footer :where(span) {
    margin-inline-end: auto;
  }

  footer :where(button),
  .options :where(button) {
    position: relative;
    border: 0;
    border-radius: var(--radius-control);
    background: var(--color-tile);
    color: var(--color-text);
  }

  footer :where(button) {
    opacity: 0;
  }

  .tile:where(:hover) footer :where(button),
  .tile:where(:focus-within) footer :where(button),
  [data-state="failed"] footer :where(button) {
    opacity: 1;
  }

  .options :where(button) {
    padding: 4px 8px;
  }

  .options [data-tone="primary"] {
    background: var(--color-text);
    color: var(--color-canvas);
  }

  @keyframes arrive {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .line {
      animation: none;
    }
  }
</style>
