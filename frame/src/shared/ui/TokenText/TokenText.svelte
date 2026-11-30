<script lang="ts">
  import { segments, type TokenSpan } from "./segments";

  let {
    text,
    spans,
    priority,
    wrap = false,
    x = 0,
    y = 0,
  }: {
    text: string;
    spans: readonly TokenSpan[];
    /** The priority a priority token reads as, for its tint. */
    priority?: string | null;
    /** Words wrap as a text area's do; else they run on one line. */
    wrap?: boolean;
    /** How far the field over it has scrolled. */
    x?: number;
    y?: number;
  } = $props();
  let parts = $derived(segments(text, spans));
</script>

<!-- Drawn under a field in the same box and font: a token's plate sits exactly
     under the words the field draws, which stay the field's own. -->
<span class="token-text" class:wrap aria-hidden="true" style:translate={`${-x}px ${-y}px`}
  >{#each parts as part (part.start)}{#if part.kind}<span
        class="token"
        data-kind={part.kind}
        data-priority={part.kind === "priority" ? (priority ?? undefined) : undefined}
        >{part.text}</span
      >{:else}{part.text}{/if}{/each}{wrap ? "​" : ""}</span
>

<style>
  .token-text {
    display: block;
    flex: none;
    color: transparent;
    white-space: pre;
    pointer-events: none;
  }

  .token-text.wrap {
    flex: 1;
    min-inline-size: 0;
    white-space: pre-wrap;
    overflow-wrap: break-word;
  }

  /* A token is a soft plate behind its words, grown outward by a flat spread
     so it never moves a glyph. Dates and repeats are underlined instead: they
     read as part of the sentence. */
  .token {
    --token-fill: var(--color-fill-strong);

    border-radius: 0.3em;
    background: var(--token-fill);
    box-shadow: 0 0 0 0.16em var(--token-fill);
    transition:
      background-color var(--motion-fast) var(--ease-smooth),
      box-shadow var(--motion-fast) var(--ease-smooth);
  }

  .token[data-kind="owner"] {
    --token-fill: var(--color-soft-lilac-wash);
  }

  .token[data-kind="priority"] {
    --token-fill: var(--color-soft-peach-wash);
  }

  .token[data-kind="priority"][data-priority="urgent"] {
    --token-fill: var(--color-soft-rose-wash);
  }

  .token:is([data-kind="date"], [data-kind="time"], [data-kind="repeat"]) {
    --token-fill: transparent;

    text-decoration: underline;
    text-decoration-color: var(--color-accent);
    text-decoration-thickness: 0.09em;
    text-underline-offset: 0.3em;
  }

  @media (prefers-reduced-motion: reduce) {
    .token {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .token {
    transition: none;
  }

  @media (forced-colors: active) {
    .token {
      background: transparent;
      box-shadow: none;
      text-decoration: underline;
      text-decoration-color: CanvasText;
    }
  }
</style>
