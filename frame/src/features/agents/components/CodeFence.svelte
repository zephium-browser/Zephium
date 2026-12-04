<script lang="ts" module>
  import { loadTokenizer } from "$shared/ui/data/Code";

  type Tokenizer = Awaited<ReturnType<typeof loadTokenizer>>;
  let tokenizer: Tokenizer | undefined;
  let loading: Promise<Tokenizer> | undefined;
  function readTokenizer() {
    loading ??= loadTokenizer().then((module) => (tokenizer = module));
    return loading;
  }
  const NEWLINE = "\n";
</script>

<script lang="ts">
  import { Copy01Icon, Tick02Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import IconButton from "$shared/ui/IconButton";

  let { text, lang }: { text: string; lang: string } = $props();
  let ready = $state.raw<Tokenizer | undefined>(tokenizer);
  let copied = $state(false);
  const rows = $derived(
    ready && lang && ready.languageOf(lang) ? ready.tokenize(lang, text, 400) : null,
  );
  $effect(() => {
    if (ready || !lang) return;
    let live = true;
    void readTokenizer().then((module) => {
      if (live) ready = module;
    });
    return () => {
      live = false;
    };
  });

  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      copied = true;
      setTimeout(() => (copied = false), 1600);
    } catch {
      copied = false;
    }
  }
</script>

<figure class="fence">
  <figcaption>
    <span class="lang">{lang}</span>
    <IconButton
      icon={copied ? Tick02Icon : Copy01Icon}
      size={14}
      buttonSize={24}
      label={copied ? m.agent_code_copied() : m.agent_code_copy()}
      onclick={() => void copy()}
    />
  </figcaption>
  <pre><code
      >{#if rows}{#each rows as row, index (index)}{#each row as token, at (at)}{#if token.kind === "plain"}{token.text}{:else}<span
                class={token.kind}>{token.text}</span
              >{/if}{/each}{NEWLINE}{/each}{:else}{text}{/if}</code
    ></pre>
</figure>

<style>
  .fence {
    margin: 0;
    overflow: hidden;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-inset);
    background: var(--color-surface);
  }

  figcaption {
    display: flex;
    align-items: center;
    justify-content: space-between;
    block-size: 30px;
    padding-inline: 12px 4px;
    border-block-end: 1px solid var(--color-border);
    color: var(--color-faint);
    font-size: var(--text-caption);
  }

  .fence:not(:hover, :focus-within) figcaption :global(button) {
    opacity: 0;
  }

  pre {
    margin: 0;
    padding: 10px 12px;
    overflow: auto;
    border: 0;
    background: none;
    font: var(--text-caption) / 20px var(--font-mono);
    tab-size: 2;
  }

  code {
    font: inherit;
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
