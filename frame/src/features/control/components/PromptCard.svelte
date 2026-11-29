<script lang="ts">
  import type { Snippet } from "svelte";
  import * as m from "$shared/i18n/messages";

  let {
    title,
    source,
    detail,
    failed,
    children,
    options,
  }: {
    title: string;
    source?: string;
    detail?: string;
    failed: boolean;
    children: Snippet;
    options?: Snippet;
  } = $props();
  const uid = $props.id();
</script>

<article aria-labelledby={uid}>
  {#if source}<p class="source"><bdi>{source}</bdi></p>{/if}
  <h3 id={uid}><bdi>{title}</bdi></h3>
  {#if detail}<p class="detail"><bdi>{detail}</bdi></p>{/if}
  {#if options}<div class="options">{@render options()}</div>{/if}
  <div class="actions">{@render children()}</div>
  {#if failed}<p class="error" role="alert">{m.control_answer_failed()}</p>{/if}
</article>

<style>
  article {
    display: grid;
    align-content: start;
    gap: 5px;
    min-inline-size: 0;
    padding: 14px;
    border-radius: var(--radius-card);
    background: var(--color-state-needs-soft);
    box-shadow: var(--shadow-card);
    overflow-wrap: anywhere;
  }

  h3,
  p {
    margin: 0;
  }

  h3 {
    color: var(--color-text);
    font-size: var(--text-card-title, var(--text-page-title));
    font-weight: 650;
  }

  .source,
  .detail,
  .error {
    font-size: var(--text-label);
  }

  .source {
    color: var(--color-muted);
  }

  .error {
    color: var(--color-danger);
  }

  .options {
    margin-block-start: 3px;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-block-start: 5px;
  }

  @media (forced-colors: active) {
    article {
      border: 1px solid CanvasText;
    }
  }
</style>
