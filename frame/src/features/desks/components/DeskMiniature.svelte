<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import type { SessionTile } from "$domain/sessions";
  import type { Miniature } from "../lib/miniature";

  let {
    picture,
    agents = [],
  }: {
    picture: Miniature | null | undefined;
    /** The coding agents standing on the desk, each a small card in the picture. */
    agents?: readonly SessionTile["state"][];
  } = $props();
  const shownAgents = $derived(agents.slice(0, 3));

  const threads = $derived(picture?.threads ?? []);
  const current = $derived(threads.at(-1) ?? null);
  const earlier = $derived(threads.slice(0, -1).toReversed());
  const initial = (host: string) =>
    host
      .replace(/^www\./u, "")
      .charAt(0)
      .toUpperCase();
  const tint = (host: string) => {
    let sum = 0;
    for (const char of host) sum = (sum + char.charCodeAt(0)) % 6;
    return sum;
  };
</script>

<span
  class="ground"
  aria-hidden="true"
  data-empty={picture && !current && !picture.pages ? "" : undefined}
>
  {#if !picture}
    <span class="waiting"></span>
  {:else if !current && !shownAgents.length}
    <span class="field"
      >{picture.pages
        ? picture.pages === 1
          ? m.desk_pages_one()
          : m.desk_pages({ count: picture.pages })
        : m.desks_nothing_yet()}</span
    >
  {:else}
    {#if current}<span class="spine"></span>{/if}
    {#each earlier as thread, index (index)}
      <span class="card small" style:--step={index + 1}>
        <span class="frames">
          {#each thread.hosts.slice(0, 1) as host (host)}<span class="frame" data-tint={tint(host)}
              >{initial(host)}</span
            >{:else}<span class="frame blank"></span>{/each}
        </span>
        <span class="bar"></span>
        <span class="bar short"></span>
      </span>
    {/each}
    {#if current}<span class="card lead">
        <span class="frames" data-count={Math.min(current.hosts.length, 4)}>
          {#each current.hosts as host (host)}<span class="frame" data-tint={tint(host)}
              >{initial(host)}</span
            >{:else}<span class="frame blank"></span>{/each}
        </span>
        <span class="title" dir="auto">{current.title}</span>
      </span>{/if}
  {/if}
  {#if picture && shownAgents.length}
    <span class="agents">
      {#each shownAgents as state, index (index)}<span class="card agent" data-state={state}
          ><span class="dot"></span><span class="bar"></span><span class="bar short"></span></span
        >{/each}
    </span>
  {/if}
</span>

<style>
  .ground {
    position: relative;
    display: block;
    overflow: hidden;
    aspect-ratio: 16 / 10;
    border-radius: calc(var(--radius-card) - 4px);
    background-color: var(--color-canvas);
  }

  /* The desk's own ground, patchy as it is there, at the picture's scale. */
  .ground::before {
    position: absolute;
    inset: 0;
    background-image: radial-gradient(var(--ground-dot) 0.6px, transparent 0.9px);
    background-size: 8px 8px;
    content: "";
    mask-image:
      radial-gradient(ellipse 40% 45% at 18% 26%, black, transparent),
      radial-gradient(ellipse 42% 45% at 86% 74%, black, transparent);
  }

  .waiting {
    position: absolute;
    inset: 0;
    background: var(--color-fill);
    opacity: 0.5;
  }

  .field {
    position: absolute;
    inset: 0;
    display: grid;
    color: var(--color-faint);
    font-size: var(--text-caption);
    place-items: center;
  }

  .spine {
    position: absolute;
    inset-block-start: 50%;
    inset-inline: 0 18%;
    block-size: 1px;
    background: var(--color-border-strong);
  }

  .card {
    position: absolute;
    display: flex;
    flex-direction: column;
    gap: 4%;
    box-sizing: border-box;
    padding: 2.4%;
    border-radius: var(--radius-inset);
    background: linear-gradient(var(--color-card), var(--color-card)), var(--color-canvas);
    box-shadow:
      0 0 0 1px var(--color-border),
      var(--shadow-card);
  }

  .lead {
    inset-block-start: 14%;
    inset-inline-start: 46%;
    inline-size: 44%;
    block-size: 72%;
    padding: 2%;
    gap: 6%;
  }

  .small {
    inset-block-start: 32%;
    inset-inline-start: calc(46% - var(--step) * 21%);
    inline-size: 18%;
    block-size: 36%;
    opacity: calc(1 - var(--step) * 0.2);
  }

  .frames {
    display: grid;
    flex: 1;
    grid-template-columns: 1fr;
    gap: 3px;
    min-block-size: 0;
  }

  .frames[data-count="2"],
  .frames[data-count="3"],
  .frames[data-count="4"] {
    grid-template-columns: 1fr 1fr;
  }

  .frame {
    display: grid;
    min-block-size: 0;
    border-radius: 3px;
    background: var(--soft-wash, var(--color-fill));
    color: var(--soft-ink, var(--color-muted));
    font-size: 9px;
    font-weight: 600;
    place-items: center;
  }

  .frame.blank {
    background: var(--color-fill);
  }

  .frame[data-tint="0"] {
    --soft-wash: var(--color-soft-sky-wash);
    --soft-ink: var(--color-soft-sky-ink);
  }

  .frame[data-tint="1"] {
    --soft-wash: var(--color-soft-mint-wash);
    --soft-ink: var(--color-soft-mint-ink);
  }

  .frame[data-tint="2"] {
    --soft-wash: var(--color-soft-peach-wash);
    --soft-ink: var(--color-soft-peach-ink);
  }

  .frame[data-tint="3"] {
    --soft-wash: var(--color-soft-lilac-wash);
    --soft-ink: var(--color-soft-lilac-ink);
  }

  .frame[data-tint="4"] {
    --soft-wash: var(--color-soft-lemon-wash);
    --soft-ink: var(--color-soft-lemon-ink);
  }

  .frame[data-tint="5"] {
    --soft-wash: var(--color-soft-rose-wash);
    --soft-ink: var(--color-soft-rose-ink);
  }

  .small .frames {
    flex: 1.4;
  }

  .small .frame {
    font-size: 7px;
  }

  .agents {
    position: absolute;
    inset-block-end: 7%;
    inset-inline-start: 5%;
    display: flex;
    gap: 3%;
    inline-size: 58%;
    block-size: 22%;
  }

  .agent {
    position: relative;
    flex: 0 0 30%;
    gap: 10%;
    padding: 3% 3.5%;
  }

  .dot {
    flex: none;
    inline-size: 5px;
    block-size: 5px;
    border-radius: 50%;
    background: var(--color-faint);
  }

  .agent[data-state="working"] .dot {
    background: var(--color-text);
  }

  .agent[data-state="needs_you"] .dot {
    background: var(--color-accent);
  }

  .agent[data-state="done"] .dot {
    background: var(--color-success);
  }

  .agent[data-state="failed"] .dot {
    background: var(--color-danger);
  }

  .bar {
    flex: none;
    block-size: 7%;
    border-radius: 2px;
    background: var(--color-fill-strong);
  }

  .bar.short {
    inline-size: 60%;
  }

  .agent .bar {
    block-size: 13%;
  }

  .title {
    display: -webkit-box;
    flex: none;
    overflow: hidden;
    color: var(--color-text);
    font-size: 9px;
    font-weight: 600;
    line-height: 1.25;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  @media (forced-colors: active) {
    .card {
      border: 1px solid CanvasText;
    }
  }
</style>
