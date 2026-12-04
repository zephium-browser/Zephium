<script module lang="ts">
  let parser: Promise<typeof import("$shared/lib/markdown")> | undefined;

  function loadParser() {
    parser ??= import("$shared/lib/markdown").catch((error: unknown) => {
      parser = undefined;
      throw error;
    });
    return parser;
  }
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import type { Block, Inline } from "$shared/lib/markdown";

  let {
    text,
    streaming = false,
    compact = false,
    onopenlink,
    code,
    children,
  }: {
    text: string;
    streaming?: boolean;
    compact?: boolean;
    onopenlink?: (event: MouseEvent, href: string) => void;
    /** Draws a fenced block in place of the plain one. */
    code?: Snippet<[{ text: string; lang: string }]>;
    children?: Snippet;
  } = $props();
  let parse = $state.raw<typeof import("$shared/lib/markdown").parse>();
  const tree = $derived(!streaming && parse ? parse(text) : null);
  $effect(() => {
    if (streaming || parse) return;
    let active = true;
    void loadParser().then(
      (module) => {
        if (active) parse = module.parse;
      },
      () => {},
    );
    return () => {
      active = false;
    };
  });
</script>

{#snippet inline(nodes: readonly Inline[])}
  {#each nodes as node, index (index)}
    {#if node.kind === "text" || node.kind === "fresh"}{node.text}
    {:else if node.kind === "strong"}<strong>{@render inline(node.children)}</strong>
    {:else if node.kind === "em"}<em>{@render inline(node.children)}</em>
    {:else if node.kind === "del"}<del>{@render inline(node.children)}</del>
    {:else if node.kind === "code"}<code>{node.text}</code>
    {:else if node.kind === "link" && onopenlink}<a
        href={node.href}
        title={node.href}
        target="_blank"
        rel="noopener noreferrer"
        onclick={(event) => onopenlink?.(event, node.href)}>{@render inline(node.children)}</a
      >
    {:else if node.kind === "link"}{@render inline(node.children)}
    {:else if node.kind === "cite"}⟦{node.n}⟧{node.after}
    {:else if node.kind === "break"}<br />{/if}
  {/each}
{/snippet}

{#snippet blocks(nodes: readonly Block[])}
  {#each nodes as node, index (index)}
    {#if node.kind === "paragraph"}<p>{@render inline(node.children)}</p>
    {:else if node.kind === "heading"}<p class="heading">{@render inline(node.children)}</p>
    {:else if node.kind === "list"}
      {#if node.ordered}<ol start={node.start}>
          {#each node.items as item, at (at)}<li>{@render blocks(item)}</li>{/each}
        </ol>
      {:else}<ul>
          {#each node.items as item, at (at)}<li>{@render blocks(item)}</li>{/each}
        </ul>{/if}
    {:else if node.kind === "code" && code}{@render code({
        text: node.text,
        lang: node.lang ?? "",
      })}
    {:else if node.kind === "code"}<pre><code>{node.text}</code></pre>
    {:else if node.kind === "quote"}<blockquote>{@render blocks(node.children)}</blockquote>
    {:else}<hr />{/if}
  {/each}
{/snippet}

<div class="markdown" class:compact>
  {#if tree}{@render blocks(tree)}{:else}<p class="stream">{text}</p>{/if}
  {@render children?.()}
</div>

<style>
  .markdown {
    display: grid;
    gap: 8px;
    overflow-wrap: anywhere;
    user-select: text;
  }

  .markdown :is(p, ul, ol, blockquote, pre) {
    margin: 0;
  }

  .markdown :is(ul, ol) {
    padding-inline-start: 24px;
    list-style-position: outside;
  }

  ul {
    list-style-type: disc;
  }

  ol {
    list-style-type: decimal;
  }

  ul ul {
    list-style-type: circle;
  }

  .compact {
    gap: 0;
    user-select: none;
  }

  .compact :is(ul, ol) {
    padding-inline-start: 18px;
  }

  .heading {
    font-weight: 650;
  }

  .stream {
    white-space: pre-wrap;
  }

  code {
    font-family: var(--font-mono);
    font-size: 0.92em;
  }

  pre {
    padding: 12px;
    overflow: auto;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }

  blockquote {
    padding-inline-start: 12px;
    border-inline-start: 2px solid var(--color-border-strong);
    color: var(--color-muted);
  }

  a {
    color: var(--color-accent);
    text-decoration: underline;
  }

  hr {
    inline-size: 100%;
    border: 0;
    border-block-start: 1px solid var(--color-border);
  }
</style>
