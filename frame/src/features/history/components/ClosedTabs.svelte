<script lang="ts">
  import { Globe02Icon } from "@hugeicons/core-free-icons";
  import { onDestroy, tick } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { tabs } from "$domain/tabs";
  import { favicons } from "$domain/favicons";
  import { commands, type ClosedTabView } from "$shared/ipc/bindings";
  import { observe } from "$shared/lib/observe";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import FavIcon from "$shared/ui/FavIcon";

  let { profile }: { profile: string } = $props();

  const SHOWN = 5;
  const READ_DEADLINE_MS = 4000;
  const REOPEN_DEADLINE_MS = 8000;

  let closed = $state.raw<ClosedTabView[]>([]);
  let expanded = $state(false);
  const rows = $derived(expanded ? closed : closed.slice(0, SHOWN));

  const opening = new SvelteSet<string>();
  const lifetime = new AbortController();
  onDestroy(() => lifetime.abort());
  let latest: string | undefined;
  let refused = $state<string>();
  let unavailable = $state(false);
  let reading = $state(false);
  let retry = $state(0);
  let retryButton: HTMLButtonElement | undefined = $state();
  let list: HTMLUListElement | undefined = $state();

  // A tab change may arrive before the reopen reply. Read once after the
  // pending opens settle, even if the active tab and count didn't change.
  $effect(() => {
    if (opening.size) return;
    const owner = profile;
    void tabs.activeId();
    void tabs.tabs().length;
    void retry;
    const request = new AbortController();
    void refresh(owner, request.signal);
    return () => request.abort();
  });

  function validRows(rows: ClosedTabView[]) {
    return (
      Array.isArray(rows) &&
      rows.every(
        (row) =>
          typeof row?.id === "string" &&
          row.id !== "" &&
          typeof row.title === "string" &&
          typeof row.url === "string",
      ) &&
      new Set(rows.map((row) => row.id)).size === rows.length
    );
  }

  async function refresh(owner: string, signal: AbortSignal) {
    reading = true;
    const seen = await observe(
      commands.historyCall(owner, { kind: "closed_tabs" }),
      READ_DEADLINE_MS,
      signal,
    );
    if (signal.aborted) return;
    reading = false;
    const result = seen.state === "received" ? seen.value : null;
    if (result?.kind !== "closed_tabs" || !validRows(result.tabs)) {
      unavailable = true;
      return;
    }
    const restore = retryButton === document.activeElement;
    unavailable = false;
    closed = result.tabs;
    if (restore) {
      await tick();
      if (!signal.aborted && document.activeElement === document.body)
        list?.querySelector("button")?.focus();
    }
  }

  async function reopen(id: string) {
    if (opening.has(id)) return;
    opening.add(id);
    latest = id;
    refused = undefined;
    const seen = await observe(
      commands.historyCall(profile, { kind: "reopen_closed", id }),
      REOPEN_DEADLINE_MS,
      lifetime.signal,
    );
    if (lifetime.signal.aborted) return;
    opening.delete(id);
    if (latest === id && (seen.state !== "received" || seen.value?.kind !== "reopened"))
      refused = id;
  }
</script>

{#if closed.length > 0 || unavailable}
  <section class="closed" aria-labelledby="closed-title">
    <h2 id="closed-title">{m.history_recently_closed()}</h2>
    {#if unavailable}
      <div class="retry">
        <span role="alert">{m.panel_load_failed()}</span>
        <Button
          size="compact"
          bind:ref={retryButton}
          aria-disabled={reading || opening.size > 0}
          onclick={() => {
            if (!reading && !opening.size) retry++;
          }}>{m.surface_retry()}</Button
        >
      </div>
    {/if}
    <ul bind:this={list}>
      {#each rows as tab (tab.id)}
        {@const site = favicons.mark(tab.icon, tab.url)}
        <li>
          <button
            type="button"
            aria-disabled={opening.has(tab.id)}
            aria-busy={opening.has(tab.id)}
            onclick={() => void reopen(tab.id)}
          >
            <FavIcon
              image={site?.image ?? null}
              tone={site?.tone}
              size={16}
              lit
              fallback={Globe02Icon}
            />
            <span>{tab.title || tab.url}</span>
          </button>
          {#if refused === tab.id}
            <p role="alert">{m.browser_nav_failed()}</p>
          {/if}
        </li>
      {/each}
    </ul>
    {#if closed.length > SHOWN}
      <button type="button" class="toggle" onclick={() => (expanded = !expanded)}
        >{expanded ? m.history_closed_fewer() : m.history_more()}</button
      >
    {/if}
  </section>
{/if}

<style>
  .closed {
    flex: none;
    padding: 8px 8px 4px;
    border-block-end: 1px solid var(--color-border);
  }

  h2 {
    margin: 0;
    padding: 0 10px 6px;
    font-size: var(--text-label);
    font-weight: 550;
    letter-spacing: 0.01em;
    color: var(--color-muted);
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .retry,
  li p {
    margin: 0;
    padding: 4px 10px;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .retry {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  li button {
    display: grid;
    grid-template-columns: 16px minmax(0, 1fr);
    align-items: center;
    gap: 10px;
    box-sizing: border-box;
    width: 100%;
    block-size: 34px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--radius-row);
    background: none;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    text-align: start;
    cursor: default;
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  li button:hover,
  li button:focus-visible {
    background: var(--row-active);
  }

  li span {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .toggle {
    display: block;
    width: 100%;
    margin: 2px 0 4px;
    padding: 6px 10px;
    border: 0;
    border-radius: var(--radius-row);
    background: none;
    color: var(--color-muted);
    font-size: var(--text-label);
    text-align: center;
    cursor: default;
  }

  .toggle:hover {
    background: var(--color-fill-hover);
  }

  @media (prefers-reduced-motion: reduce) {
    li button {
      transition: none;
    }
  }

  @media (forced-colors: active) {
    li button:focus-visible {
      outline: 1px solid Highlight;
    }
  }
</style>
