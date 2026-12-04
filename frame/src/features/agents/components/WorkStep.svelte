<script lang="ts">
  import {
    AiBrain01Icon,
    ArrowRight01Icon,
    CommandLineIcon,
    File01Icon,
    FileEditIcon,
    Search01Icon,
    UserGroupIcon,
    InformationCircleIcon,
  } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { AgentItemV1 } from "$shared/ipc/bindings";
  import Icon from "$shared/ui/Icon";
  import ListRow from "$shared/ui/ListRow";
  import { Shimmer } from "$shared/ui/presence";
  import { outputLines } from "../lib/content";
  import { duration, toolSubject } from "../lib/turns";
  import Diff from "./Diff.svelte";

  let { item, live = false }: { item: AgentItemV1; live?: boolean } = $props();
  const body = $derived(item.body);
  const running = $derived(item.status === "running");
  let open = $state(false);
  const failed = $derived(
    item.status === "failed" ||
      (body.kind === "command" && body.exit_code !== null && body.exit_code !== 0) ||
      (body.kind === "tool" && body.error),
  );
  const READ = /^(read|view|open|cat)/iu;
  const verb = $derived.by(() => {
    switch (body.kind) {
      case "reasoning":
        return m.agent_step_thought();
      case "command":
        return running ? m.agent_step_running() : m.agent_step_ran();
      case "tool":
        return READ.test(body.name) ? m.agent_step_read() : body.name;
      case "search":
        return m.agent_step_searched();
      case "subagent":
        return m.agent_step_helper();
      case "file_change": {
        const kind = body.files[0]?.kind.kind;
        return kind === "add"
          ? m.agent_step_created()
          : kind === "delete"
            ? m.agent_step_deleted()
            : kind === "move"
              ? m.agent_step_moved()
              : m.agent_step_edited();
      }
      default:
        return "";
    }
  });
  const subject = $derived.by(() => {
    switch (body.kind) {
      case "reasoning":
        return body.summary;
      case "command":
        return body.command;
      case "tool":
        return toolSubject(body.input);
      case "search":
        return body.query;
      case "subagent":
        return body.label;
      case "file_change":
        return body.files.length === 1
          ? body.files[0]!.path
          : m.agent_step_files({ count: body.files.length });
      case "notice":
        return body.text;
      default:
        return "";
    }
  });
  const icon = $derived(
    {
      reasoning: AiBrain01Icon,
      command: CommandLineIcon,
      tool: READ.test(body.kind === "tool" ? body.name : "") ? File01Icon : CommandLineIcon,
      search: Search01Icon,
      subagent: UserGroupIcon,
      file_change: FileEditIcon,
      notice: InformationCircleIcon,
    }[body.kind as "reasoning"] ?? InformationCircleIcon,
  );
  const mono = $derived(
    body.kind === "command" || body.kind === "tool" || body.kind === "file_change",
  );
  const lines = $derived(
    body.kind === "file_change"
      ? body.files.reduce(
          (sum, file) => ({ added: sum.added + file.added, removed: sum.removed + file.removed }),
          { added: 0, removed: 0 },
        )
      : null,
  );
  const output = $derived(body.kind === "command" ? outputLines(body.output_tail) : null);
  const openable = $derived(
    (body.kind === "command" && !!body.output_tail.trim()) ||
      (body.kind === "tool" && !!(body.input || body.result)) ||
      (body.kind === "file_change" && body.files.some((file) => file.diff)) ||
      (body.kind === "reasoning" && body.summary.length > 120),
  );
  const NEWLINE = "\n";
</script>

{#snippet glyph()}<Icon {icon} size={14} strokeWidth={1.7} />{/snippet}
{#snippet line()}<span class="line"
    >{#if verb}<span class="verb"
        >{#if live && running}<Shimmer text={verb} />{:else}{verb}{/if}</span
      >{/if}<span class="subject" class:mono class:prose={body.kind === "reasoning"} dir="auto"
      >{subject}</span
    ></span
  >{/snippet}
{#snippet facts()}<span class="facts"
    >{#if lines}<span class="lines"
        ><span class="added">+{lines.added}</span><span class="removed">−{lines.removed}</span
        ></span
      >{/if}{#if failed}<span class="failed">{m.agent_step_failed()}</span>
    {:else if body.kind === "command" && body.duration_ms !== null}<span class="meta"
        >{duration(body.duration_ms)}</span
      >{:else if item.status === "declined"}<span class="meta">{m.agent_item_declined()}</span>
    {:else if item.status === "interrupted"}<span class="meta">{m.agent_item_interrupted()}</span
      >{/if}{#if openable}<span class="chevron" aria-hidden="true"
        ><Icon icon={ArrowRight01Icon} size={12} strokeWidth={2} /></span
      >{/if}</span
  >{/snippet}

<div class="step" class:open data-kind={body.kind} data-status={item.status}>
  {#if openable}
    <ListRow
      size="compact"
      leading={glyph}
      trailing={facts}
      aria-expanded={open}
      onclick={() => (open = !open)}>{@render line()}</ListRow
    >
  {:else}
    <div class="head">
      <span class="glyph" aria-hidden="true">{@render glyph()}</span
      >{@render line()}{@render facts()}
    </div>
  {/if}
  {#if open}
    <div class="detail">
      {#if body.kind === "command" && output}
        <pre class="output">{output.first}{#if output.rest}{NEWLINE}{output.rest}{/if}</pre>
      {:else if body.kind === "tool"}
        {#if body.input}<pre class="output">{body.input}</pre>{/if}
        {#if body.result}<pre class="output" class:bad={body.error}>{body.result}</pre>{/if}
      {:else if body.kind === "file_change"}
        {#each body.files as file, index (index)}
          {#if body.files.length > 1}<p class="file">{file.path}</p>{/if}
          <Diff diff={file.diff} path={file.path} />
        {/each}
      {:else if body.kind === "reasoning"}
        <p class="thought">{body.summary}</p>
      {/if}
    </div>
  {/if}
</div>

<style>
  .step {
    min-inline-size: 0;
  }

  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-block-size: 28px;
    padding: 4px 6px;
    font-size: var(--text-label);
  }

  .glyph {
    display: grid;
    flex: none;
    inline-size: 22px;
    block-size: 22px;
    color: var(--color-faint);
    place-items: center;
  }

  .line {
    display: flex;
    flex: 1;
    gap: 8px;
    min-inline-size: 0;
    color: var(--color-muted);
  }

  .facts {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
  }

  .verb {
    flex: none;
    color: var(--color-label-secondary);
    font-weight: 500;
  }

  .subject {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mono {
    font-family: var(--font-mono);
    font-size: var(--text-caption);
  }

  .prose {
    color: var(--color-muted);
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

  .removed,
  .failed,
  .bad {
    color: var(--color-danger);
  }

  .meta,
  .failed {
    flex: none;
    font-size: var(--text-caption);
  }

  .meta {
    color: var(--color-faint);
    font-variant-numeric: tabular-nums;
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

  .detail {
    display: grid;
    gap: 6px;
    padding: 2px 6px 8px 36px;
  }

  .output {
    max-block-size: 260px;
    margin: 0;
    padding: 8px 10px;
    overflow: auto;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    color: var(--color-label-secondary);
    font: var(--text-caption) / 18px var(--font-mono);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }

  .file {
    margin: 4px 0 0;
    color: var(--color-muted);
    font: var(--text-caption) var(--font-mono);
  }

  .thought {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.55;
    user-select: text;
  }

  @media (prefers-reduced-motion: reduce) {
    .chevron {
      transition: none;
    }
  }
</style>
