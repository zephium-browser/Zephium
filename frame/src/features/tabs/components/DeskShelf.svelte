<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { on } from "svelte/events";
  import * as m from "$shared/i18n/messages";
  import {
    Add01Icon,
    ArrowLeft01Icon,
    ArrowRight01Icon,
    Delete02Icon,
    PencilEdit02Icon,
    Search01Icon,
  } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import { holdChromeModal } from "$domain/surface";
  import { deskLabel, deskRefusalText, desks, heldWhy, movable, TITLE_BYTES } from "$domain/desks";
  import { Shelf } from "../lib/desk-shelf.svelte";
  import { deskCounts, deskGoes, deskWhen, HELD_WHY } from "../lib/desk-words";

  let {
    space,
    spaceId,
    onclose,
    createOnOpen,
    modal = false,
    held = false,
  }: {
    /** The Space's name, for the list's own name. */
    space: string;
    /** Where a desk set apart is moved to. */
    spaceId: string | null;
    onclose: (restore: boolean, opened?: boolean) => void;
    createOnOpen?: () => boolean;
    modal?: boolean;
    /** Opens on the desks set apart. */
    held?: boolean;
  } = $props();

  $effect(() => {
    if (modal) return holdChromeModal();
  });

  const shelf = new Shelf(() => onclose(true, true));
  $effect(() => {
    const create = createOnOpen;
    if (create)
      untrack(() => {
        if (create()) void shelf.create("");
      });
  });
  onDestroy(() => shelf.dispose());
  let root = $state<HTMLElement>();
  let now = $state(Date.now());
  onMount(() => {
    const clock = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(clock);
  });
  const finding = $derived(desks.all.length > 1 || shelf.query !== "");

  const stops = () => [...(root?.querySelectorAll<HTMLElement>("[data-desk-stop]") ?? [])];
  function step(by: number, from: Element | null) {
    const list = stops();
    if (list.length === 0) return;
    const at = from ? list.findIndex((one) => one === from || one.contains(from)) : -1;
    const next = by === Infinity ? list.length - 1 : by === -Infinity ? 0 : at + by;
    list[Math.max(0, Math.min(list.length - 1, at === -1 && by > 0 ? 0 : next))]?.focus();
  }
  export function enter() {
    step(1, null);
  }
  // Opened on the desks set apart, leaving them is leaving the shelf.
  let sorting = $state(false);
  onMount(() => {
    if (!held) return void tick().then(enter);
    sorting = true;
    void shelf.showHeld().then(() => tick().then(enter));
  });
  $effect(() => {
    if (sorting && shelf.view === "desks") untrack(() => onclose(true));
  });

  function keys(event: KeyboardEvent) {
    if (isComposing(event) || event.defaultPrevented) return;
    const target = event.target as HTMLElement;
    const editing = target instanceof HTMLInputElement && target.dataset.rename !== undefined;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (editing) return;
      if (shelf.asking) {
        const id = shelf.asking.kind === "desk" ? shelf.asking.id : shelf.asking.held.key;
        shelf.keep();
        void tick().then(() =>
          root?.querySelector<HTMLElement>(`[data-desk-row="${id}"]`)?.focus(),
        );
      } else if (shelf.trouble) shelf.dismiss();
      else if (shelf.view === "held") {
        shelf.back();
        void tick().then(enter);
      } else if (shelf.query) shelf.search("");
      else onclose(true);
      return;
    }
    if (editing) return;
    const move = { ArrowDown: 1, ArrowUp: -1, Home: -Infinity, End: Infinity }[event.key];
    if (
      move !== undefined &&
      !(target instanceof HTMLInputElement && (event.key === "Home" || event.key === "End"))
    ) {
      event.preventDefault();
      step(move, target);
      return;
    }
    const row = target.dataset.deskRow;
    if (!row || shelf.view !== "desks") return;
    if (event.key === "F2") {
      event.preventDefault();
      shelf.rename(row);
    } else if (event.key === "Delete" || event.key === "Backspace") {
      event.preventDefault();
      void shelf.ask(row);
    }
  }

  function findKeys(event: KeyboardEvent) {
    if (event.key !== "Enter" || isComposing(event)) return;
    const first = shelf.shown[0];
    if (!first) return;
    event.preventDefault();
    void shelf.open(first.id);
  }

  function renameKeys(event: KeyboardEvent, id: string) {
    if (isComposing(event)) return;
    if (event.key === "Enter") {
      event.preventDefault();
      void shelf.commit(id, (event.currentTarget as HTMLInputElement).value);
      void tick().then(() => root?.querySelector<HTMLElement>(`[data-desk-row="${id}"]`)?.focus());
    } else if (event.key === "Escape") {
      shelf.renaming = null;
      void tick().then(() => root?.querySelector<HTMLElement>(`[data-desk-row="${id}"]`)?.focus());
    }
  }

  const ready = (node: HTMLElement) => {
    node.focus();
    if (node instanceof HTMLInputElement) node.select();
  };
</script>

{#snippet trouble(at: string | null)}{#if shelf.trouble && shelf.trouble.at === at}{@const said =
      shelf.trouble}
    <div class="trouble" role="status">
      <p>{deskRefusalText[said.refusal]()}</p>
      <div class="actions">
        {#if said.again}<button
            type="button"
            class="quiet"
            {@attach ready}
            onclick={() => {
              const again = said.again;
              shelf.dismiss();
              again?.();
            }}
            >{said.refusal === "changed" || said.refusal === "running"
              ? m.desk_ask_again()
              : m.desk_try_again()}</button
          >{:else}<button
            type="button"
            class="quiet"
            {@attach ready}
            onclick={() => shelf.dismiss()}>{m.desk_dismiss()}</button
          >{/if}
      </div>
    </div>{/if}{/snippet}

{#snippet ask(label: string, body: string)}<div class="ask" role="group" aria-label={label}>
    <p class="ask-title">{m.desk_delete_this()}</p>
    <p class="ask-body">{body}</p>
    <div class="actions">
      <button type="button" class="quiet" {@attach ready} onclick={() => shelf.keep()}
        >{m.desk_delete_keep()}</button
      >
      <button type="button" class="danger" onclick={() => void shelf.confirm()}
        >{m.desk_delete_confirm()}</button
      >
    </div>
  </div>{/snippet}

<!-- The Space's desks, folded out of the Desk row into the left side itself:
     a layer of the window's material a step deeper, the way the desk is. -->
<div
  bind:this={root}
  class="shelf"
  role="group"
  aria-label={m.desk_list({ space })}
  aria-busy={shelf.working !== null || shelf.finding || !desks.ready}
  {@attach (node) => on(node, "keydown", keys)}
>
  {#if shelf.view === "desks"}
    {#if finding}<label class="find">
        <span class="find-glyph" aria-hidden="true"><Icon icon={Search01Icon} size={14} /></span>
        <input
          data-desk-stop
          type="search"
          placeholder={m.desk_find()}
          aria-label={m.desk_find()}
          autocomplete="off"
          spellcheck="false"
          value={shelf.query}
          oninput={(event) => shelf.search(event.currentTarget.value)}
          onkeydown={findKeys}
        />
      </label>{/if}
    {@render trouble("find")}
    {#if desks.failure}<div class="trouble" role="status">
        <p>{m.desk_list_failed()}</p>
        <div class="actions">
          <button type="button" class="quiet" data-desk-stop onclick={() => void desks.refresh()}
            >{m.desk_try_again()}</button
          >
        </div>
      </div>{/if}
    <ul class="desks" role="list">
      {#each shelf.shown as desk (desk.id)}
        {@const name = deskLabel(desk)}
        <li
          class="desk"
          data-front={desk.front || undefined}
          data-asking={(shelf.asking?.kind === "desk" && shelf.asking.id === desk.id) ||
            shelf.trouble?.at === desk.id ||
            undefined}
          aria-busy={shelf.working === desk.id}
        >
          {#if shelf.renaming === desk.id}
            <div class="row editing">
              <span class="open">
                <input
                  class="name rename"
                  data-rename
                  data-desk-stop
                  dir="auto"
                  aria-label={m.desk_rename_field()}
                  value={desk.titled ? desk.name : ""}
                  placeholder={name}
                  maxlength={TITLE_BYTES + 1}
                  spellcheck="false"
                  {@attach ready}
                  onkeydown={(event) => renameKeys(event, desk.id)}
                  onblur={(event) => void shelf.commit(desk.id, event.currentTarget.value)}
                />
                <span class="meta">{deskCounts(desk)}</span>
              </span>
            </div>
          {:else}
            <div class="row">
              <button
                type="button"
                class="open"
                data-desk-stop
                data-desk-row={desk.id}
                aria-current={desk.front ? "true" : undefined}
                aria-keyshortcuts="F2 Delete"
                ondblclick={(event) => {
                  event.preventDefault();
                  shelf.rename(desk.id);
                }}
                onclick={() => void shelf.open(desk.id)}
              >
                <span class="name" dir="auto">{name}</span>
                <span class="meta">{desk.archived ? m.work_restore() : deskCounts(desk)}</span>
              </button>
              <span class="end">
                {#if desk.front}<span class="front" title={m.desk_in_front()}
                    ><span class="sr-only">{m.desk_in_front()}</span></span
                  >{:else}<span class="when">{deskWhen(desk, now)}</span>{/if}
                <span class="tools">
                  <button
                    type="button"
                    class="tool"
                    tabindex="-1"
                    title={m.desk_rename({ name })}
                    aria-label={m.desk_rename({ name })}
                    onclick={() => shelf.rename(desk.id)}
                    ><Icon icon={PencilEdit02Icon} size={14} /></button
                  >
                  <button
                    type="button"
                    class="tool"
                    tabindex="-1"
                    title={m.desk_delete({ name })}
                    aria-label={m.desk_delete({ name })}
                    onclick={() => void shelf.ask(desk.id)}
                    ><Icon icon={Delete02Icon} size={14} /></button
                  >
                </span>
              </span>
            </div>
          {/if}
          {#if shelf.asking?.kind === "desk" && shelf.asking.id === desk.id}{@render ask(
              m.desk_delete_ask({ name }),
              deskGoes(desk, shelf.asking.unreadable),
            )}{/if}
          {@render trouble(desk.id)}
        </li>
      {/each}
    </ul>
    {#if shelf.query.trim() && shelf.found && shelf.shown.length === 0}<p class="none">
        {m.desk_find_none({ query: shelf.query.trim() })}
      </p>{/if}
    <button
      type="button"
      class="new"
      data-desk-stop
      aria-busy={shelf.working === "new"}
      onclick={() => void shelf.create()}
      ><span class="glyph" aria-hidden="true"><Icon icon={Add01Icon} size={14} /></span><span
        class="new-name"
        dir="auto">{shelf.naming ? m.desk_new_named({ name: shelf.naming }) : m.desk_new()}</span
      ></button
    >
    {@render trouble("new")}
    {#if desks.held > 0}<button
        type="button"
        class="aside"
        data-desk-stop
        onclick={() => {
          void shelf.showHeld().then(() => tick().then(enter));
        }}
        ><span
          >{desks.held === 1
            ? m.desk_held_entry_one()
            : m.desk_held_entry({ count: desks.held })}</span
        ><Icon icon={ArrowRight01Icon} size={12} /></button
      >{/if}
  {:else}
    <button
      type="button"
      class="back"
      data-desk-stop
      onclick={() => {
        shelf.back();
        void tick().then(enter);
      }}><Icon icon={ArrowLeft01Icon} size={12} /><span>{m.desk_held_back()}</span></button
    >
    <p class="intro">{m.desk_held_intro()}</p>
    {@render trouble("held")}
    <ul class="desks" role="list">
      {#each shelf.held ?? [] as held (held.key)}
        {@const name = held.title?.trim() || m.desk_held_untitled()}
        <li
          class="desk held"
          data-asking={(shelf.asking?.kind === "held" && shelf.asking.held.key === held.key) ||
            shelf.trouble?.at === held.key ||
            undefined}
          aria-busy={shelf.working === held.key}
        >
          <div class="row" data-desk-row={held.key} tabindex="-1">
            <span class="open static">
              <span class="name" dir="auto" class:untitled={!held.title?.trim()}>{name}</span>
              <span class="meta">{HELD_WHY[heldWhy(held.reason)]()}</span>
            </span>
          </div>
          <div class="held-actions">
            {#if movable(held) && spaceId}<button
                type="button"
                class="quiet"
                data-desk-stop
                onclick={() => void shelf.move(held, spaceId)}>{m.desk_held_move()}</button
              >{/if}
            <button
              type="button"
              class="quiet"
              data-desk-stop
              aria-label={m.desk_delete({ name })}
              onclick={() => shelf.askHeld(held)}>{m.desk_held_remove()}</button
            >
          </div>
          {#if shelf.asking?.kind === "held" && shelf.asking.held.key === held.key}{@render ask(
              m.desk_delete_ask({ name }),
              m.desk_held_delete(),
            )}{/if}
          {@render trouble(held.key)}
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .shelf {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin-block: 4px 2px;
    padding: 4px;
    border-radius: var(--radius-card);
    background: var(--desk-shelf);
  }

  .find {
    display: flex;
    align-items: center;
    gap: 8px;
    block-size: 32px;
    margin-block-end: 2px;
    padding-inline: 10px 6px;
    border-radius: var(--radius-row);
    background: var(--row-hover);
    color: var(--color-faint);
  }

  .find:focus-within {
    background: var(--row-active);
    color: var(--color-muted);
  }

  .find-glyph {
    display: grid;
    flex: none;
    place-items: center;
  }

  .find input {
    flex: 1;
    min-inline-size: 0;
    border: 0;
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: 12.5px;
    outline: none;
  }

  .find input::placeholder {
    color: var(--color-faint);
  }

  .find input::-webkit-search-cancel-button {
    display: none;
  }

  .desks {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .desk {
    display: flex;
    flex-direction: column;
    border-radius: var(--radius-row);
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  /* A desk being asked about holds its row and the question as one plate. */
  .desk[data-asking] {
    background: var(--row-hover);
  }

  .desk[aria-busy="true"] {
    opacity: 0.6;
  }

  .row {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: var(--radius-row);
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  .row:hover,
  .row:focus-within {
    background: var(--row-hover);
  }

  .desk[data-asking] .row:hover,
  .desk[data-asking] .row:focus-within {
    background: transparent;
  }

  .open {
    display: grid;
    flex: 1;
    gap: 1px;
    min-inline-size: 0;
    padding: 6px 4px 7px 10px;
    border: 0;
    border-radius: inherit;
    background: transparent;
    color: var(--color-label-secondary);
    font: inherit;
    text-align: start;
    cursor: default;
  }

  .open:focus-visible {
    outline-offset: -2px;
  }

  .name {
    overflow: hidden;
    font-size: var(--sidebar-row-text);
    font-weight: var(--sidebar-row-weight);
    letter-spacing: -0.005em;
    line-height: 17px;
    white-space: nowrap;
    mask-image: var(--mask-fade-end);
  }

  .name:dir(rtl) {
    mask-image: var(--mask-fade-end-rtl);
  }

  [data-front] .name,
  .row:hover .name,
  .row:focus-within .name {
    color: var(--color-text);
  }

  .untitled {
    color: var(--color-muted);
  }

  .meta {
    overflow: hidden;
    color: var(--color-faint);
    font-size: 11.5px;
    line-height: 14px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .end {
    position: relative;
    display: flex;
    flex: none;
    align-items: center;
    justify-content: flex-end;
    min-inline-size: 52px;
    block-size: 100%;
    padding-inline-end: 10px;
  }

  .when {
    color: var(--color-faint);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  /* The desk in front, marked as quietly as a row can be. */
  .front {
    inline-size: 6px;
    block-size: 6px;
    margin-inline-end: 4px;
    border-radius: var(--radius-capsule);
    background: var(--color-muted);
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .tools {
    position: absolute;
    inset-inline-end: 4px;
    display: flex;
    gap: 0;
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .row:hover .tools,
  .row:focus-within .tools {
    opacity: 1;
    pointer-events: auto;
  }

  .row:hover .when,
  .row:focus-within .when,
  .row:hover .front,
  .row:focus-within .front {
    opacity: 0;
  }

  .tool {
    display: grid;
    inline-size: 26px;
    block-size: 26px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-faint);
    cursor: default;
    place-items: center;
  }

  .tool:hover {
    background: var(--row-active);
    color: var(--color-text);
  }

  .row.editing {
    background: var(--row-active);
  }

  .rename {
    min-inline-size: 0;
    block-size: 17px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--sidebar-row-text);
    font-weight: var(--sidebar-row-weight);
    outline: none;
    mask-image: none;
  }

  .rename::placeholder {
    color: var(--color-faint);
  }

  .new,
  .aside,
  .back {
    display: flex;
    align-items: center;
    gap: 8px;
    block-size: 32px;
    padding-inline: 10px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: 12.5px;
    font-weight: 500;
    text-align: start;
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .aside {
    justify-content: space-between;
    color: var(--color-faint);
  }

  .back {
    gap: 6px;
    color: var(--color-faint);
  }

  .new:hover,
  .aside:hover,
  .back:hover,
  .new:focus-visible,
  .aside:focus-visible,
  .back:focus-visible {
    background: var(--row-hover);
    color: var(--color-text);
    outline-offset: -2px;
  }

  .new-name {
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .glyph {
    display: grid;
    place-items: center;
    inline-size: 14px;
  }

  .intro,
  .none {
    margin: 0;
    padding: 2px 10px 6px;
    color: var(--color-faint);
    font-size: 11.5px;
    line-height: 15px;
  }

  .held .static {
    cursor: default;
  }

  .held-actions {
    display: flex;
    gap: 2px;
    padding: 0 6px 6px;
  }

  .ask,
  .trouble {
    display: grid;
    gap: 6px;
    padding: 4px 10px 8px;
  }

  .ask p,
  .trouble p {
    margin: 0;
    font-size: 12px;
    line-height: 16px;
  }

  .ask-title {
    color: var(--color-text);
    font-weight: 600;
  }

  .ask-body,
  .trouble p {
    color: var(--color-muted);
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 4px;
  }

  .quiet,
  .danger {
    block-size: 26px;
    padding-inline: 10px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: var(--row-hover);
    color: var(--color-label-secondary);
    font: inherit;
    font-size: 12px;
    font-weight: 500;
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .quiet:hover {
    background: var(--row-active);
    color: var(--color-text);
  }

  .danger {
    background: color-mix(in oklab, var(--color-danger) 16%, transparent);
    color: var(--color-danger);
  }

  .danger:hover {
    background: color-mix(in oklab, var(--color-danger) 24%, transparent);
  }

  .quiet:focus-visible,
  .danger:focus-visible {
    outline-offset: 1px;
  }

  @media (prefers-reduced-motion: reduce) {
    .desk,
    .row,
    .when,
    .front,
    .tools,
    .new,
    .aside,
    .back,
    .quiet,
    .danger {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"])
    :is(.desk, .row, .when, .front, .tools, .new, .aside, .back, .quiet, .danger) {
    transition: none;
  }

  @media (forced-colors: active) {
    .shelf {
      border: 1px solid CanvasText;
    }

    .front {
      background: CanvasText;
    }

    .name {
      mask-image: none;
    }
  }
</style>
