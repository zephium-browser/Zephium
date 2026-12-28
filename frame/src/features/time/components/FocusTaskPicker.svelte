<!--
  The open tasks a focus round can be for. Loaded only while the picker is
  open, because the Tasks listing is larger than the card that asks for it.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { taskSession } from "$domain/resources";
  import SearchField from "$shared/ui/SearchField";
  import { offeredTasks } from "$session/focus-task";

  let {
    profile,
    surface = "panel",
    onpick,
  }: {
    profile: string;
    surface?: string;
    onpick: (id: string, title: string) => void;
  } = $props();

  let query = $state("");
  let session = $state.raw(untrack(() => taskSession(profile, `focus:${surface}`)));
  let offered = $derived(offeredTasks(session.rows));

  // Open only while this picker is mounted; the rows stay for the next open.
  $effect(() => {
    const listing = session;
    const today = new Date();
    const day = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, "0")}-${String(today.getDate()).padStart(2, "0")}`;
    listing.start();
    listing.setView("all", day);
    return () => listing.stop();
  });
</script>

<div class="picker">
  <SearchField
    label={m.task_search_action()}
    placeholder={m.task_search_action()}
    bind:value={query}
    oninput={(value) => session.search(value)}
  />
  {#if session.failure}
    <p class="quiet">{m.task_failed()}</p>
  {:else if session.loading && offered.length === 0}
    <p class="quiet">{m.task_loading()}</p>
  {:else if offered.length === 0}
    <p class="quiet">{query.trim() ? m.task_empty_search() : m.focus_task_empty()}</p>
  {:else}
    <ul aria-label={m.focus_task_choose()}>
      {#each offered as row (row.id)}
        <li>
          <button type="button" onclick={() => onpick(row.id, row.title)}>
            <span class="name">{row.title}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .picker {
    display: grid;
    gap: 6px;
    min-width: 0;
  }

  ul {
    display: grid;
    max-block-size: 180px;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  li button {
    display: flex;
    align-items: center;
    gap: 8px;
    inline-size: 100%;
    min-height: 30px;
    padding-inline: 8px;
    border: 0;
    border-radius: var(--radius-row);
    background: none;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-label);
    text-align: start;
    cursor: pointer;
  }

  li button:hover {
    background: var(--row-hover);
  }

  li button:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .quiet {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }
</style>
