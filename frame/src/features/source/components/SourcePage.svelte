<script lang="ts">
  import { tick } from "svelte";
  import { ArrowLeft02Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { commands, type PageSourceView } from "$shared/ipc/bindings";
  import { observe } from "$shared/lib/observe";
  import { surface as browser } from "$domain/surface";
  import Button from "$shared/ui/Button";
  import IconButton from "$shared/ui/IconButton";
  import { sourceLines } from "../lib/source-lines";

  let { tab }: { tab: string } = $props();

  // Native waits up to eight seconds for the document.
  const REPLY_TIMEOUT_MS = 10_000;
  let source = $state<PageSourceView | null>(null);
  let fault = $state<"gone" | "failed" | null>(null);
  let reading = $state(false);
  let viewer = $state<HTMLElement>();
  let copyState = $state<"idle" | "pending" | "copied" | "failed">("idle");
  let reset: ReturnType<typeof setTimeout> | undefined;
  let visit: AbortController;

  $effect(() => {
    const current = new AbortController();
    visit = current;
    source = null;
    fault = null;
    copyState = "idle";
    void read(tab, current.signal);
    return () => {
      current.abort();
      clearTimeout(reset);
    };
  });

  async function read(id: string, signal: AbortSignal, retry?: HTMLButtonElement) {
    reading = true;
    const result = await observe(commands.pageSource(id), REPLY_TIMEOUT_MS, signal);
    if (signal.aborted) return;
    reading = false;
    if (
      result.state !== "received" ||
      (result.value !== null &&
        (typeof result.value?.text !== "string" ||
          typeof result.value.url !== "string" ||
          typeof result.value.truncated !== "boolean"))
    ) {
      fault = "failed";
      return;
    }
    source = result.value;
    fault = source ? null : "gone";
    if (source && retry && document.activeElement === retry) {
      await tick();
      if (!signal.aborted && document.activeElement === document.body) viewer?.focus();
    }
  }

  let lines = $derived(source ? sourceLines(source.text) : null);
  let digits = $derived(String(lines?.total ?? 1).length);
  const number = new Intl.NumberFormat();

  async function copy() {
    if (!source || copyState === "pending") return;
    const { signal } = visit;
    clearTimeout(reset);
    copyState = "pending";
    try {
      const result = await observe(
        navigator.clipboard.writeText(source.text),
        REPLY_TIMEOUT_MS,
        signal,
      );
      if (signal.aborted) return;
      if (result.state !== "received") {
        copyState = "failed";
        return;
      }
      copyState = "copied";
      reset = setTimeout(() => (copyState = "idle"), 1600);
    } catch {
      // The Clipboard API can be unavailable in the host.
      if (!signal.aborted) copyState = "failed";
    }
  }
</script>

<section class="library-shell">
  <header class="internal-toolbar">
    <IconButton
      icon={ArrowLeft02Icon}
      label={m.settings_back()}
      onclick={() => void browser.close()}
    /><span class="toolbar-current">{m.source_title()}</span>
    {#if source}<span class="address" title={source.url}>{source.url}</span>{/if}
    <span class="spacer"></span>
    {#if lines}<span class="count">{m.source_lines({ count: number.format(lines.total) })}</span
      >{/if}
    {#if source}<Button
        size="compact"
        aria-disabled={copyState === "pending"}
        onclick={() => void copy()}
        >{copyState === "copied" ? m.source_copied() : m.source_copy()}</Button
      >{/if}
  </header>

  {#if fault}
    <div class="note retry">
      <span role="alert">{fault === "gone" ? m.source_gone() : m.surface_render_failed()}</span>
      <Button
        size="compact"
        aria-disabled={reading}
        onclick={(event) => {
          if (!reading) void read(tab, visit.signal, event.currentTarget);
        }}>{m.surface_retry()}</Button
      >
    </div>
  {:else if source && lines}
    {#if copyState === "failed"}<p class="note" role="alert">{m.panel_action_failed()}</p>{/if}
    {#if source.truncated || lines.cut}<p class="note" role="status">
        {m.source_truncated()}
      </p>{/if}
    <!-- Plain text only: each line is a text node, never markup. Focusable so the
         keyboard can scroll it. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      class="viewer"
      bind:this={viewer}
      role="region"
      aria-label={m.source_title()}
      tabindex="0"
      style:--digits={digits}
    >
      {#each lines.chunks as chunk (chunk.start)}
        <div class="chunk">
          {#each chunk.lines as line, at (at)}<div class="line" data-n={chunk.start + at + 1}>
              {line}
            </div>{/each}
        </div>
      {/each}
    </div>
  {:else if reading}
    <p class="note" role="status">{m.surface_loading()}</p>
  {/if}
</section>

<style>
  .address {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-faint);
    user-select: text;
  }

  .spacer {
    flex: 1;
  }

  .count {
    flex: none;
    color: var(--color-faint);
    font-variant-numeric: tabular-nums;
  }

  .note {
    margin: 0;
    padding: 6px 16px 10px;
    color: var(--color-muted);
    font-size: var(--text-body);
  }

  .retry {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .viewer {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 4px 0 24px;
    font-family: var(--font-mono);
    font-size: 12px;
    line-height: 1.6;
    color: var(--color-text);
    tab-size: 4;
    user-select: text;
  }

  .viewer:focus-visible {
    outline: 2px solid var(--color-accent);
    outline-offset: -2px;
  }

  /* Blocks that are off screen are skipped by the browser, so a long source
     costs what is in view. */
  .chunk {
    content-visibility: auto;
    contain-intrinsic-size: auto 3200px;
  }

  .line {
    display: grid;
    grid-template-columns: calc(var(--digits) * 1ch + 24px) minmax(0, 1fr);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    padding-inline-end: 16px;
  }

  .line::before {
    content: attr(data-n);
    padding-inline-end: 12px;
    text-align: end;
    color: var(--color-faint);
    user-select: none;
    font-variant-numeric: tabular-nums;
  }
</style>
