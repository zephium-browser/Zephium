<script lang="ts">
  import { ArrowRight01Icon, DragDropVerticalIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { FileDiff } from "$shared/ipc/bindings";
  import Icon from "$shared/ui/Icon";
  import ListRow from "$shared/ui/ListRow";
  import { writeResult } from "../lib/handoff";
  import { fileFolder, fileName } from "../lib/turns";
  import Diff from "./Diff.svelte";

  let {
    files,
    diff = null,
    session,
    turn,
  }: {
    files: readonly FileDiff[];
    /** The turn's whole diff, when the agent gave one and no file did. */
    diff?: string | null;
    session: string;
    turn: string;
  } = $props();
  let opened = $state<string | null>(null);
  const added = $derived(files.reduce((sum, file) => sum + file.added, 0));
  const removed = $derived(files.reduce((sum, file) => sum + file.removed, 0));
  let copied = $state<string | null>(null);

  async function copy(path: string) {
    try {
      await navigator.clipboard.writeText(path);
      copied = path;
      setTimeout(() => (copied = copied === path ? null : copied), 1600);
    } catch {
      copied = null;
    }
  }
</script>

<section class="changes" aria-label={m.agent_changes()}>
  <header>
    <span class="title"
      >{files.length === 1
        ? m.agent_changes_one()
        : files.length
          ? m.agent_changes_many({ count: files.length })
          : m.agent_changes()}</span
    >
    {#if files.length}<span class="lines"
        ><span class="added">+{added}</span><span class="removed">−{removed}</span></span
      >{/if}
    <span
      class="grip"
      aria-hidden="true"
      draggable="true"
      title={m.agent_drag_turn()}
      ondragstart={(event) =>
        writeResult(event.dataTransfer, { session, source: { kind: "turn", turn } })}
      ><Icon icon={DragDropVerticalIcon} size={14} /></span
    >
  </header>
  {#if files.length}
    <ul>
      {#each files as file (file.path)}
        {@const open = opened === file.path}
        <li class:open>
          {#snippet chevron()}<span class="chevron" aria-hidden="true"
              ><Icon icon={ArrowRight01Icon} size={12} strokeWidth={2} /></span
            >{/snippet}
          {#snippet facts()}<span class="facts"
              >{#if file.kind.kind === "add"}<span class="kind">{m.agent_file_new()}</span>
              {:else if file.kind.kind === "delete"}<span class="kind"
                  >{m.agent_file_deleted()}</span
                >{/if}<span class="lines"
                ><span class="added">+{file.added}</span><span class="removed">−{file.removed}</span
                ></span
              ></span
            >{/snippet}
          <ListRow
            size="compact"
            leading={chevron}
            trailing={facts}
            aria-expanded={open}
            title={copied === file.path ? m.agent_path_copied() : file.path}
            onclick={() => (opened = open ? null : file.path)}
            oncontextmenu={(event) => {
              event.preventDefault();
              void copy(file.path);
            }}
            ><span class="path"
              ><span class="name">{fileName(file.path)}</span><span class="folder" dir="ltr"
                >{fileFolder(file.path)}</span
              ></span
            ></ListRow
          >
          {#if open}<div class="body"><Diff diff={file.diff} path={file.path} flush /></div>{/if}
        </li>
      {/each}
    </ul>
  {:else if diff}
    <div class="body"><Diff {diff} flush /></div>
  {/if}
</section>

<style>
  .changes {
    margin-block: 4px 8px;
    overflow: hidden;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-card);
    background: var(--color-surface);
  }

  header {
    display: flex;
    align-items: center;
    gap: 10px;
    block-size: 38px;
    padding-inline: 14px 8px;
  }

  .title {
    color: var(--color-text);
    font-size: var(--text-label);
    font-weight: 600;
  }

  .grip {
    display: grid;
    margin-inline-start: auto;
    color: var(--color-faint);
    opacity: 0;
    cursor: grab;
    place-items: center;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  header:hover .grip {
    opacity: 1;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    border-block-start: 1px solid var(--color-border);
  }

  li > :global(.ui-list-row) {
    width: calc(100% - 8px);
    margin: 3px 4px;
  }

  .path {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-inline-size: 0;
    color: var(--color-text);
  }

  .facts {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .chevron {
    display: grid;
    flex: none;
    color: var(--color-faint);
    place-items: center;
    transition: rotate var(--motion-fast) var(--ease-out);
  }

  .open .chevron {
    rotate: 90deg;
  }

  .name {
    flex: none;
    max-inline-size: 50%;
    overflow: hidden;
    font-family: var(--font-mono);
    font-size: var(--text-caption);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .folder {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    color: var(--color-faint);
    font: var(--text-caption) var(--font-mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .kind {
    flex: none;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .lines {
    display: flex;
    flex: none;
    gap: 6px;
    font: var(--text-caption) var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  .added {
    color: var(--color-success);
  }

  .removed {
    color: var(--color-danger);
  }

  .body {
    border-block-start: 1px solid var(--color-border);
  }

  @media (prefers-reduced-motion: reduce) {
    .chevron,
    .grip {
      transition: none;
    }
  }
</style>
