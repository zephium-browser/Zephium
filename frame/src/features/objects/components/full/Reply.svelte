<script lang="ts">
  import type { ObjectActions, ReplyView } from "../../lib/types";
  import DocumentView from "$shared/ui/data/Artifact/DocumentView.svelte";
  import Inline from "./Inline.svelte";
  import Shimmer from "$shared/ui/presence/Shimmer.svelte";
  import Button from "$shared/ui/Button";
  import * as m from "$shared/i18n/messages";
  /** The answer, set on the canvas like a caption: a headline, a few lines, the figures. */
  let {
    object,
    actions = {},
    centre = false,
  }: {
    object: ReplyView;
    actions?: ObjectActions;
    /** Opened in the centre: an older answer's remaining paragraphs read on below. */
    centre?: boolean;
  } = $props();
  /** A figure too long to stand whole sets every figure a size down: they wrap whole, never cut, and keep one size. */
  const long = $derived(object.figures.some((figure) => figure.value.length > 12));
  const ending = $derived(object.ending);
  /** The session offer is one tap at a time; a refusal says so beside it. */
  let pending = $state(false);
  let refused = $state(false);
  async function carryOn(event: MouseEvent) {
    event.stopPropagation();
    if (pending || !actions.session) return;
    pending = true;
    refused = false;
    try {
      refused = !(await actions.session(object.id));
    } catch {
      refused = true;
    } finally {
      pending = false;
    }
  }
</script>

<article class="reply" class:waiting={object.state === "pending"} aria-label={object.headline}>
  {#if object.state === "pending"}
    <!-- Still coming: one quiet line where the answer will stand, never set as its headline. -->
    <p class="pending" role="status"><Shimmer text={object.headline} /></p>
  {:else}
    <h2>{object.headline}</h2>
    {#if ending?.said && ending.replace}<p class="text">{ending.said}</p>
    {:else if object.text}<p class="text"><Inline text={object.text} /></p>{/if}
    {#if ending?.said && !ending.replace}<p class="text">{ending.said}</p>{/if}
    {#if ending?.session || ending?.offer}
      <!-- One way on from a partial answer: carry on with the session, else open the site. -->
      <p class="offer nodrag nopan">
        {#if ending.session && actions.session}<Button
            variant="primary"
            size="compact"
            {pending}
            onclick={carryOn}>{ending.session.label}</Button
          >{/if}
        {#if ending.offer}{@const offer = ending.offer}<Button
            variant={ending.session && actions.session ? "ghost" : "quiet"}
            size="compact"
            onclick={(event: MouseEvent) => {
              event.stopPropagation();
              actions.link?.(offer.url);
            }}>{offer.label}</Button
          >{/if}
      </p>
      {#if refused}<p class="refused" role="status">{m.work_session_unavailable()}</p>{/if}
    {/if}
    {#if object.figures.length}
      <dl class="figures">
        {#each object.figures as figure, n (n)}
          <div>
            <dt>{figure.label}</dt>
            <dd>
              <span class="value" class:long>{figure.value}</span>{#if figure.note}<span
                  class="note">{figure.note}</span
                >{/if}
            </dd>
          </div>
        {/each}
      </dl>
    {/if}
    {#if object.points.length}
      <ul class="points">
        {#each object.points as point, n (n)}<li><Inline text={point} /></li>{/each}
      </ul>
    {/if}
  {/if}
  {#if centre && object.more?.length}<div class="more">
      <DocumentView
        document={{ version: 1, document: { type: "doc", content: [...object.more] } }}
      />
    </div>{/if}
</article>

<style>
  .reply {
    display: flex;
    flex-direction: column;
    gap: 14px;
    max-inline-size: 64ch;
    color: var(--color-text);
  }

  h2 {
    margin: 0;
    font-size: var(--text-headline);
    font-weight: 650;
    line-height: 1.18;
    letter-spacing: -0.022em;
    text-wrap: balance;
  }

  .text {
    margin: 0;
    color: var(--color-label-secondary);
    font-size: var(--text-reading);
    line-height: 1.55;
    text-wrap: pretty;
  }

  .figures {
    display: flex;
    flex-wrap: wrap;
    gap: 16px 40px;
    margin: 6px 0 0;
  }

  .figures div {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  dt {
    order: 2;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  dd {
    display: contents;
  }

  .value {
    order: 1;
    max-inline-size: 20ch;
    font-size: var(--text-headline);
    font-weight: 650;
    font-variant-numeric: tabular-nums;
    letter-spacing: -0.02em;
    line-height: 1.1;
    overflow-wrap: break-word;
    text-wrap: balance;
  }

  .value.long {
    font-size: var(--text-page-title);
    line-height: 1.25;
  }

  .offer {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 8px;
    margin: 2px 0 0;
  }

  .refused {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .note {
    order: 3;
    color: var(--color-faint);
    font-size: var(--text-caption);
  }

  .points {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 2px 0 0;
    padding: 0;
    list-style: none;
    color: var(--color-label-secondary);
    font-size: var(--text-reading);
    line-height: 1.45;
  }

  .points li {
    position: relative;
    padding-inline-start: 18px;
  }

  .points li::before {
    position: absolute;
    inset-block-start: 0.62em;
    inset-inline-start: 2px;
    inline-size: 5px;
    block-size: 5px;
    border-radius: var(--radius-capsule);
    background: var(--color-faint);
    content: "";
  }

  /* The answer's place while it is written: one line a light passes along,
     the island's own voice; still once off screen, gone once the answer lands. */
  .pending {
    --shimmer-rest: var(--color-faint);
    --shimmer-lit: var(--color-text);

    margin: 0;
    font-size: var(--text-reading);
    font-weight: 500;
    line-height: 1.4;
  }

  .more {
    color: var(--color-label-secondary);
    font-size: var(--text-reading);
    line-height: 1.55;
  }
</style>
