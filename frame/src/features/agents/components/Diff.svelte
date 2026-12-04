<script lang="ts" module>
  import { loadTokenizer } from "$shared/ui/data/Code";

  type Tokenizer = Awaited<ReturnType<typeof loadTokenizer>>;
  let tokenizer: Tokenizer | undefined;
  let loading: Promise<Tokenizer> | undefined;
  function readTokenizer() {
    loading ??= loadTokenizer().then((module) => (tokenizer = module));
    return loading;
  }
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import { DIFF_LINES } from "../lib/content";
  import { extension, parseDiff } from "../lib/turns";

  let {
    diff,
    path = "",
    summary,
    flush = false,
  }: {
    diff: string;
    /** The file it changes; its kind decides how the code is coloured. */
    path?: string;
    /** With a summary the diff folds behind it. */
    summary?: Snippet;
    /** Drawn edge to edge inside a card that already frames it. */
    flush?: boolean;
  } = $props();
  let open = $state(false);
  let expanded = $state(false);
  let ready = $state.raw<Tokenizer | undefined>(tokenizer);
  const parsed = $derived(parseDiff(diff, expanded ? Infinity : DIFF_LINES));
  const language = $derived(path ? extension(path) : "");
  const tokens = $derived.by(() => {
    if (!ready || !language || !ready.languageOf(language)) return null;
    const code = parsed.lines.filter((line) => line.kind !== "hunk");
    const rows = ready.tokenize(language, code.map((line) => line.text).join("\n"));
    let at = 0;
    return parsed.lines.map((line) => (line.kind === "hunk" ? null : (rows[at++] ?? [])));
  });
  const digits = $derived(
    String(parsed.lines.reduce((most, line) => Math.max(most, line.old ?? 0, line.new ?? 0), 1))
      .length,
  );
  $effect(() => {
    if (ready || !language || (summary && !open)) return;
    let live = true;
    void readTokenizer().then((module) => {
      if (live) ready = module;
    });
    return () => {
      live = false;
    };
  });
</script>

{#snippet body()}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard access to a scroll region.) -->
  <div
    class="diff"
    class:flush
    role="region"
    aria-label={path ? m.agent_diff_of({ path }) : m.agent_diff()}
    tabindex="0"
    style:--digits={digits}
  >
    <pre>{#each parsed.lines as line, index (index)}{@const row = tokens?.[index]}<span
          class="line"
          data-kind={line.kind}
          >{#if line.kind === "hunk"}<span class="gutter" aria-hidden="true"></span><span
              class="code">{line.text || "⋯"}</span
            >{:else}<span class="gutter" aria-hidden="true"
              ><span class="n">{line.old ?? ""}</span><span class="n">{line.new ?? ""}</span><span
                class="sign">{line.kind === "add" ? "+" : line.kind === "remove" ? "−" : ""}</span
              ></span
            ><span class="code"
              >{#if row}{#each row as token, at (at)}{#if token.kind === "plain"}{token.text}{:else}<span
                      class={token.kind}>{token.text}</span
                    >{/if}{/each}{:else}{line.text}{/if}{#if !line.text}&#8203;{/if}</span
            >{/if}</span
        >{/each}</pre>
  </div>
  {#if parsed.more || expanded}
    <div class="more">
      <Button variant="ghost" size="compact" onclick={() => (expanded = !expanded)}>
        {expanded ? m.agent_show_less() : m.agent_diff_more({ count: parsed.more })}
      </Button>
    </div>
  {/if}
{/snippet}

{#if summary}
  <details bind:open>
    <summary>{@render summary()}</summary>
    {#if open}{@render body()}{/if}
  </details>
{:else}
  {@render body()}
{/if}

<style>
  summary {
    cursor: default;
    list-style: none;
  }

  summary::-webkit-details-marker {
    display: none;
  }

  .diff {
    max-block-size: 420px;
    overflow: auto;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-inset);
    background: var(--color-surface);
    user-select: text;
  }

  .diff.flush {
    border: 0;
    border-radius: 0;
    background: transparent;
  }

  .diff:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  pre {
    inline-size: max-content;
    min-inline-size: 100%;
    margin: 0;
    padding-block: 4px;
    font: var(--text-caption) / 20px var(--font-mono);
    tab-size: 2;
  }

  .line {
    display: flex;
    min-inline-size: 100%;
  }

  .gutter {
    position: sticky;
    inset-inline-start: 0;
    display: flex;
    flex: none;
    background: inherit;
    color: var(--color-faint);
    font-variant-numeric: tabular-nums;
    user-select: none;
  }

  .n {
    inline-size: calc(var(--digits) * 1ch + 12px);
    padding-inline-end: 4px;
    text-align: end;
  }

  .sign {
    inline-size: 20px;
    text-align: center;
  }

  .code {
    flex: 1;
    padding-inline-end: 16px;
    white-space: pre;
  }

  .line[data-kind="add"] {
    background: color-mix(in srgb, var(--color-success) 11%, var(--color-surface));
  }

  .line[data-kind="add"] .sign,
  .line[data-kind="add"] .n {
    color: var(--color-success);
  }

  .line[data-kind="remove"] {
    background: color-mix(in srgb, var(--color-danger) 10%, var(--color-surface));
  }

  .line[data-kind="remove"] .sign,
  .line[data-kind="remove"] .n {
    color: var(--color-danger);
  }

  .line[data-kind="context"],
  .line[data-kind="hunk"] {
    background: var(--color-surface);
  }

  .line[data-kind="hunk"] {
    color: var(--color-muted);
  }

  .line[data-kind="hunk"] .gutter {
    inline-size: calc(var(--digits) * 2ch + 44px);
  }

  .line[data-kind="hunk"] .code {
    background: var(--color-fill);
  }

  .more {
    display: flex;
    justify-content: center;
    padding-block: 4px;
  }

  .comment {
    color: var(--color-code-comment);
    font-style: italic;
  }

  .keyword,
  .tag {
    color: var(--color-code-keyword);
  }

  .string {
    color: var(--color-code-string);
  }

  .number {
    color: var(--color-code-number);
  }

  .function {
    color: var(--color-code-function);
  }

  .type {
    color: var(--color-code-type);
  }

  .property {
    color: var(--color-code-property);
  }

  .attribute {
    color: var(--color-code-attribute);
  }
</style>
