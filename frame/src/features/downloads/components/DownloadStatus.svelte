<script lang="ts">
  import { untrack } from "svelte";
  import { Cancel01Icon, FolderOpenIcon, PauseIcon } from "@hugeicons/core-free-icons";
  import { DownloadSession, downloadProgress, formatDownloadBytes } from "$domain/downloads";
  import * as attention from "$session/attention.svelte";
  import type { DownloadState, DownloadView } from "$shared/ipc/bindings";
  import IconButton from "$shared/ui/IconButton";
  import * as m from "$shared/i18n/messages";
  import FileGlyph from "./FileGlyph.svelte";
  import { TransferRate, transferLine } from "../lib/transfer";
  import { downloadReason } from "../lib/errors";

  let { profile, onopen }: { profile: string; onopen: () => void } = $props();
  let session = $state.raw(untrack(() => new DownloadSession(profile)));
  /** The finished download whose card has gone, by id, state and revision. */
  let dismissed = $state<string | null>(null);
  let leaving = $state(false);
  let hovered = $state(false);
  let focused = $state(false);
  let card = $state<HTMLDivElement>();
  // The body button can survive a new transfer, but its actions may disappear.
  $effect(() => {
    if (current) focused = card?.contains(document.activeElement) ?? false;
  });
  const rates = new TransferRate();
  let manualExit: ReturnType<typeof setTimeout> | undefined;
  let announced: Record<string, true> = {};
  $effect(() => {
    const next = new DownloadSession(profile);
    session = next;
    // Read one bounded native snapshot, then listen without idle polling.
    void next.start(false);
    return () => {
      next.stop();
      clearTimeout(manualExit);
      dismissed = null;
      leaving = false;
      announced = {};
      rates.retain([]);
    };
  });

  /** How long a finished card stays: long enough to read why one failed. */
  const LINGER: Partial<Record<DownloadState, number>> = {
    completed: 4000,
    cancelled: 3000,
    failed: 8000,
    interrupted: 8000,
  };
  /** After the pointer leaves a card it was resting on. */
  const LINGER_AFTER_HOVER = 2500;
  /** Matches the exit animation below; reduced motion just removes the card. */
  const EXIT = 140;

  const live = (entry: DownloadView) =>
    ["pending", "receiving", "paused", "held", "cancelling", "finalizing"].includes(entry.state);
  let active = $derived(session.entries.filter(live));
  // A held file is a question; keep it in the card even when a later transfer is running.
  let current = $derived(
    active.find((entry) => entry.state === "held") ?? active[0] ?? session.entries[0],
  );
  let progress = $derived(current ? downloadProgress(current) : undefined);
  // A hidden column comes out as a download sets off, and stays while one
  // waits on a decision.
  // Bookkeeping only; nothing redraws from it.
  $effect(() => {
    for (const entry of active) {
      if (announced[entry.id]) continue;
      announced[entry.id] = true;
      if (entry.state === "pending" || entry.state === "receiving") attention.pulse(3500);
    }
  });
  $effect(() => {
    if (active.some((entry) => entry.state === "held")) return attention.hold();
  });
  let problem = $derived(
    current?.state === "failed" ||
      current?.state === "interrupted" ||
      current?.state === "held" ||
      (current?.state === "paused" && current.error !== null),
  );
  let rate = $derived.by(() => {
    rates.retain(active);
    return current?.state === "receiving"
      ? rates.observe(current.id, Number(current.received))
      : null;
  });
  let line = $derived.by(() => {
    if (!current) return "";
    switch (current.state) {
      case "receiving":
        return transferLine(current, rate) || m.download_receiving();
      case "pending":
        return m.download_pending();
      case "cancelling":
        return m.download_cancelling();
      case "finalizing":
        return m.download_finalizing();
      case "completed":
        return formatDownloadBytes(current.total ?? current.received);
      case "cancelled":
        return m.download_cancelled();
      case "held":
        return current.insecure ? m.download_held_insecure_prompt() : m.download_held_prompt();
      case "paused":
        if (!current.error) return m.download_user_paused();
        return downloadReason(current.error, true);
      default:
        return downloadReason(current.error, false);
    }
  });
  // The revision keeps a retry that ends the same way from matching the card
  // already dismissed: each terminal event is announced once.
  let finishedKey = $derived(
    active.length === 0 && current ? `${current.id}:${current.state}:${current.revision}` : "",
  );
  let shown = $derived(
    Boolean(current) && (active.length > 0 || (finishedKey !== "" && finishedKey !== dismissed)),
  );

  function dismiss() {
    const key = finishedKey;
    leaving = true;
    return setTimeout(() => {
      dismissed = key;
      leaving = false;
      if (finishedKey === key) focused = false;
    }, EXIT);
  }

  /** The finished card the pointer rested on; it then leaves sooner once let go. */
  let rested = $state<string | null>(null);

  // A finished card leaves on its own; hovering or focusing it holds it.
  $effect(() => {
    const key = finishedKey;
    if (!key || key === dismissed || hovered || focused) return;
    const state = current?.state;
    const wait = rested === key ? LINGER_AFTER_HOVER : ((state && LINGER[state]) ?? 4000);
    let exit: ReturnType<typeof setTimeout> | undefined;
    const timer = setTimeout(() => {
      exit = dismiss();
    }, wait);
    return () => {
      clearTimeout(timer);
      if (exit !== undefined) {
        clearTimeout(exit);
        leaving = false;
      }
    };
  });

  function enter() {
    hovered = true;
    if (finishedKey) rested = finishedKey;
  }

  // A card can go while the pointer is still on it (its Dismiss is pressed).
  // The pointer cannot leave what is no longer there, so the hold would
  // outlive the card and keep the next one open; it belongs to the card.
  $effect(() => {
    if (shown) return;
    hovered = false;
    rested = null;
  });
</script>

{#if current && shown}
  <!-- Hover only pauses the auto-hide. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={card}
    class="download-card"
    class:leaving={leaving && active.length === 0}
    data-state={current.state}
    onpointerenter={enter}
    onpointerleave={() => (hovered = false)}
    onfocusin={() => (focused = true)}
    onfocusout={(event) => {
      if (!event.currentTarget.contains(event.relatedTarget as Node | null)) focused = false;
    }}
  >
    <button class="body" type="button" onclick={onopen} aria-label={m.download_show_status()}>
      <FileGlyph filename={current.filename} size={30} alert={problem} />
      <span class="copy">
        <strong title={current.filename}>{current.filename}</strong>
        <span class="line"
          >{line}{#if active.length > 1}<span class="more"
              >{m.download_more_active({ count: active.length - 1 })}</span
            >{/if}</span
        >
      </span>
    </button>
    {#if current.state === "held"}
      <div class="decision">
        <button
          type="button"
          class="keep"
          disabled={session.busy}
          onclick={() => void session.perform({ kind: "keep", id: current.id })}
          >{m.download_keep()}</button
        >
        <button
          type="button"
          class="discard"
          disabled={session.busy}
          onclick={() => void session.perform({ kind: "discard", id: current.id })}
          >{m.download_discard()}</button
        >
      </div>
    {:else if current.state === "pending" || current.state === "receiving" || current.state === "paused"}
      {#if current.state === "receiving"}<IconButton
          icon={PauseIcon}
          label={m.download_pause()}
          size={13}
          buttonSize={24}
          disabled={session.busy}
          onclick={() => void session.perform({ kind: "pause", id: current.id })}
        />{/if}
      <IconButton
        icon={Cancel01Icon}
        label={m.download_cancel()}
        size={13}
        buttonSize={24}
        disabled={session.busy}
        onclick={() => void session.perform({ kind: "cancel", id: current.id })}
      />
    {:else if current.state === "completed"}
      <IconButton
        icon={FolderOpenIcon}
        label={m.download_reveal()}
        size={14}
        buttonSize={24}
        disabled={session.busy}
        onclick={() => void session.perform({ kind: "reveal", id: current.id })}
      />
    {:else if active.length === 0}
      <IconButton
        icon={Cancel01Icon}
        label={m.download_dismiss()}
        size={13}
        buttonSize={24}
        onclick={() => {
          clearTimeout(manualExit);
          manualExit = dismiss();
        }}
      />
    {/if}
    {#if current.state === "pending" || current.state === "receiving"}
      <div
        class="track"
        role="progressbar"
        aria-label={m.download_progress({ name: current.filename })}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={progress === undefined ? undefined : Math.round(progress * 100)}
        data-indeterminate={progress === undefined}
      >
        <i style:transform={progress === undefined ? undefined : `scaleX(${progress})`}></i>
      </div>
    {/if}
  </div>
{/if}

<style>
  .download-card {
    position: relative;
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    margin: 6px var(--sidebar-inset);
    padding: 8px 6px 10px 8px;
    overflow: hidden;
    border-radius: var(--radius-row);
    background: var(--row-active);
    box-shadow: var(--row-rim);
    animation: card-in var(--motion-base) var(--ease-emphasized) both;
  }

  .body {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 10px;
    min-width: 0;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: start;
    cursor: default;
  }

  .copy {
    display: grid;
    gap: 2px;
    min-width: 0;
  }

  strong {
    overflow: hidden;
    color: var(--color-text);
    font-size: var(--text-label);
    font-weight: 550;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .line {
    overflow: hidden;
    color: var(--color-muted);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  /* The question needs its words: it wraps, and the choice sits under it. */
  .download-card[data-state="held"] {
    flex-wrap: wrap;
  }

  .download-card[data-state="held"] .line {
    white-space: normal;
  }

  .decision {
    display: flex;
    flex-basis: 100%;
    gap: 6px;
    padding: 6px 2px 0 40px;
  }

  .decision button {
    height: 24px;
    padding: 0 12px;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: 11.5px;
    font-weight: 500;
    cursor: default;
  }

  .decision .keep {
    background: var(--color-control);
    color: var(--color-on-control);
  }

  .decision button:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .decision button:disabled {
    opacity: 0.5;
  }

  .decision button:hover:not(:disabled) {
    color: var(--color-text);
  }

  .more {
    margin-inline-start: 6px;
    color: var(--color-faint);
  }

  .download-card.leaving {
    opacity: 0;
    translate: 0 4px;
    transition:
      opacity var(--motion-fast) var(--ease-exit),
      translate var(--motion-fast) var(--ease-exit);
  }

  .track {
    position: absolute;
    inset-inline: 10px;
    inset-block-end: 4px;
    height: 3px;
    overflow: hidden;
    border-radius: 2px;
    background: var(--color-fill);
  }

  .track i {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--color-accent);
    transform-origin: left center;
    transition: transform var(--motion-base) var(--ease-smooth);
  }

  .track:dir(rtl) i {
    transform-origin: right center;
  }

  .track[data-indeterminate="true"] i {
    width: 35%;
    animation: sweep 1.2s var(--ease-smooth) infinite;
  }

  .body:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
    border-radius: var(--radius-inset);
  }

  @keyframes card-in {
    from {
      opacity: 0;
      translate: 0 6px;
    }
  }

  @keyframes sweep {
    from {
      translate: -100% 0;
    }

    to {
      translate: 300% 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .track i {
      transition: none;
    }

    .download-card,
    .track[data-indeterminate="true"] i {
      animation: none;
    }

    .download-card.leaving {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .track i {
    transition: none;
  }

  :global(:root[data-reduce-motion="true"]) .download-card,
  :global(:root[data-reduce-motion="true"]) .track[data-indeterminate="true"] i {
    animation: none;
  }

  :global(:root[data-reduce-motion="true"]) .download-card.leaving {
    transition: none;
  }
</style>
