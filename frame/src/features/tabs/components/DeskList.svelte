<script lang="ts">
  import { onDestroy, tick, untrack, type Snippet } from "svelte";
  import { on } from "svelte/events";
  import * as m from "$shared/i18n/messages";
  import {
    Add01Icon,
    ArrowRight01Icon,
    Delete02Icon,
    DeskIcon,
    PencilEdit02Icon,
  } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import FavIcon from "$shared/ui/FavIcon";
  import { ListMotion } from "$shared/lib/list-motion";
  import { tabs } from "$domain/tabs";
  import { favicons } from "$domain/favicons";
  import { deskAgents } from "$domain/desk-agents";
  import { deskLabel, desks, TITLE_BYTES, type DeskCard, type DeskNotice } from "$domain/desks";
  import { Shelf } from "../lib/desk-shelf.svelte";
  import { deskFace } from "../lib/sidebar-model";
  import TabRow from "./TabRow.svelte";

  let {
    onSelect,
    request,
    onclose,
    agents,
  }: {
    /** Shows the desk in front: the Space's Home. */
    onSelect: (id: string) => void;
    /** A menu asked for the desks, or for a new one. */
    request?: { serial: number; create?: () => boolean } | null;
    onclose?: (opened?: boolean) => void;
    /** The current desk's agents, under its row. */
    agents?: Snippet;
  } = $props();

  const SHOWN = 5;
  const NOTE_READ = 9000;
  const none = () => {};

  const shelf = new Shelf(() => {
    holding = false;
    onclose?.(true);
  });
  onDestroy(() => shelf.dispose());

  const home = $derived(tabs.tabs().find((tab) => tab.home) ?? null);
  const kept = $derived(desks.available && tabs.profile()?.kind !== "incognito");
  const current = $derived(
    kept ? desks.frontCard(tabs.profile()?.id, tabs.activeSpaceId(), tabs.selectedDeskId()) : null,
  );
  const name = $derived(kept ? deskLabel(current, tabs.activeSpace()?.name) : m.desk_name());
  const others = $derived(kept ? desks.all.filter((desk) => desk.id !== current?.id) : []);
  let expanded = $state(false);
  const more = $derived(others.length + 1 > SHOWN);
  const shown = $derived(expanded || !more ? others : others.slice(0, SHOWN - 1));
  let sorting = $state(false);
  const scope = $derived(JSON.stringify([tabs.profile()?.id, tabs.activeSpaceId()]));
  $effect(() => {
    void scope;
    untrack(() => {
      expanded = false;
      sorting = false;
      shelf.renaming = null;
      shelf.asking = null;
      shelf.trouble = null;
    });
  });

  let root = $state<HTMLElement>();
  const rowOf = (id: string) =>
    root?.querySelector<HTMLElement>(`li[data-desk-drop="${CSS.escape(id)}"] > button`);
  const focusRow = (id: string) => void tick().then(() => rowOf(id)?.focus());

  // Asked for by a menu, the list holds the column out until a desk is chosen
  // or focus leaves it.
  let holding = false;
  let handled: number | undefined;
  $effect(() => {
    if (!kept || !request || request.serial === handled) return;
    handled = request.serial;
    const create = request.create;
    untrack(() => {
      if (create) {
        if (create()) void shelf.create("");
        return;
      }
      expanded = true;
      holding = true;
      void tick().then(() => (rowOf(others[0]?.id ?? "") ?? rowOf(current?.id ?? ""))?.focus());
    });
  });

  function keys(event: KeyboardEvent) {
    const target = event.target;
    if (event.isComposing || event.defaultPrevented || !(target instanceof HTMLButtonElement))
      return;
    const id = target.parentElement?.dataset.deskDrop;
    if (!id || !desks.all.some((desk) => desk.id === id)) return;
    if (event.key === "F2") {
      event.preventDefault();
      shelf.rename(id);
    } else if (event.key === "Delete" || event.key === "Backspace") {
      event.preventDefault();
      void shelf.ask(id);
    }
  }

  function left(event: FocusEvent) {
    if (!holding || (event.relatedTarget instanceof Node && root?.contains(event.relatedTarget)))
      return;
    holding = false;
    onclose?.();
  }

  function renameKeys(event: KeyboardEvent, id: string) {
    if (event.isComposing) return;
    if (event.key === "Enter") {
      event.preventDefault();
      void shelf.commit(id, (event.currentTarget as HTMLInputElement).value);
      focusRow(id);
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      shelf.renaming = null;
      focusRow(id);
    }
  }

  const ready = (node: HTMLElement) => {
    node.focus();
    if (node instanceof HTMLInputElement) node.select();
  };

  const wording: Record<DeskNotice, () => string> = {
    capacity: m.desk_not_kept,
    unavailable: m.desk_not_kept_unavailable,
    conflict: m.desk_not_kept_conflict,
    corrupt: m.desk_not_kept_corrupt,
    outcome_unknown: m.desk_outcome_unknown,
  };
  let said = $state<number>();
  const note = $derived(
    kept && desks.notice && desks.notice.serial !== said ? desks.notice.kind : null,
  );
  $effect(() => {
    const serial = desks.notice?.serial;
    if (serial === undefined || serial === untrack(() => said)) return;
    const timer = setTimeout(() => (said = serial), NOTE_READ);
    return () => clearTimeout(timer);
  });
  const away = $derived(kept && !!deskAgents.current?.elsewhere.length ? deskAgents.current : null);
  const loadAway = () => import("./AgentAway.svelte");
  const loadShelf = () => import("./DeskShelf.svelte");
  const loadNote = () => import("./DeskNote.svelte");

  let list = $state<HTMLUListElement>();
  const motion = new ListMotion({ enter: () => "rise" });
  const shape = $derived(shown.map((desk) => desk.id).join(" "));
  $effect.pre(() => {
    void shape;
    untrack(() => motion.capture(list));
  });
  $effect(() => {
    void shape;
    untrack(() => motion.play(list));
  });
</script>

{#snippet tools(desk: DeskCard, label: string)}{#if shelf.renaming === desk.id}<input
      class="rename"
      data-rename
      dir="auto"
      aria-label={m.desk_rename_field()}
      value={desk.titled ? desk.name : ""}
      placeholder={label}
      maxlength={TITLE_BYTES + 1}
      spellcheck="false"
      {@attach ready}
      onkeydown={(event) => renameKeys(event, desk.id)}
      onblur={(event) => void shelf.commit(desk.id, event.currentTarget.value)}
    />{:else}<span class="tools">
      <button
        type="button"
        class="tool"
        tabindex="-1"
        title={m.desk_rename({ name: label })}
        aria-label={m.desk_rename({ name: label })}
        onclick={() => shelf.rename(desk.id)}><Icon icon={PencilEdit02Icon} size={14} /></button
      >
      <button
        type="button"
        class="tool"
        tabindex="-1"
        title={m.desk_delete({ name: label })}
        aria-label={m.desk_delete({ name: label })}
        onclick={() => void shelf.ask(desk.id)}><Icon icon={Delete02Icon} size={14} /></button
      >
    </span>{/if}{/snippet}

{#snippet currentTools()}{#if current}{@render tools(current, name)}{/if}{/snippet}

{#snippet answer(
  at: string,
  desk?: DeskCard,
  label?: string,
)}{#if shelf.trouble?.at === at || (desk && shelf.asking?.kind === "desk" && shelf.asking.id === at)}{#await loadNote() then { default: DeskNote }}<DeskNote
        {shelf}
        {at}
        {desk}
        {label}
        onescape={() => focusRow(at)}
      />{/await}{/if}{/snippet}

<section
  bind:this={root}
  class="desks"
  aria-labelledby="left-desks-title"
  aria-busy={shelf.working !== null || (kept && !desks.ready)}
  {@attach (node) => on(node, "keydown", keys)}
  {@attach (node) => on(node, "focusout", left)}
>
  <div class="head">
    <h2 id="left-desks-title">{m.left_desks()}</h2>
    {#if kept}<button
        type="button"
        class="add"
        title={m.desk_new()}
        aria-label={m.desk_new()}
        aria-busy={shelf.working === "new"}
        onclick={() => void shelf.create("")}><Icon icon={Add01Icon} size={14} /></button
      >{/if}
  </div>
  <ul bind:this={list} class="rows" role="list">
    {#if home}
      <TabRow
        tab={home}
        home
        {name}
        drop={current?.id}
        trailing={current ? currentTools : undefined}
        active={home.id === tabs.activeId()}
        closable={false}
        splitCandidate={false}
        {onSelect}
        onClose={none}
        onContextMenu={(event) => event.preventDefault()}
        onPointerDown={none}
        onPointerMove={none}
        onPointerUp={none}
        onPointerCancel={none}
      />
    {:else}
      <li class="row" data-desk-drop={current?.id}>
        <button type="button" class="open" onclick={tabs.open}
          ><span class="glyph"><Icon icon={DeskIcon} size={16} /></span><span class="name"
            >{name}</span
          ></button
        >
      </li>
    {/if}
    {#if current}{@render answer(current.id, current, name)}{/if}
    {#if agents}<li class="under">{@render agents()}</li>{/if}
    {#if away}<li class="under">
        {#await loadAway() then { default: AgentAway }}<AgentAway
            agents={away}
            onopen={() => (expanded = true)}
          />{/await}
      </li>{/if}
    {#each shown as desk (desk.id)}
      {@const label = deskLabel(desk)}
      {@const face = deskFace(tabs.tabs(), desk.id, tabs.activeId())}
      <li
        class="row"
        data-motion-key={`desk:${desk.id}`}
        data-desk-drop={desk.id}
        aria-busy={shelf.working === desk.id}
      >
        <button
          type="button"
          class="open"
          data-desk-row={desk.id}
          aria-keyshortcuts="F2 Delete"
          onclick={() => void shelf.open(desk.id)}
          ondblclick={(event) => {
            event.preventDefault();
            shelf.rename(desk.id);
          }}
          ><span class="glyph"
            >{#if face}<FavIcon
                image={favicons.image(face.icon)}
                tone={favicons.tone(face.icon)}
                size={16}
              />{:else}<Icon icon={DeskIcon} size={16} />{/if}</span
          ><span class="name" dir="auto">{label}</span></button
        >
        {@render tools(desk, label)}
      </li>
      {@render answer(desk.id, desk, label)}
    {/each}
    {#if more}<li class="row">
        <button type="button" class="open more" onclick={() => (expanded = !expanded)}
          ><span class="glyph"></span><span class="name"
            >{expanded ? m.left_desks_fewer() : m.left_desks_all()}</span
          ></button
        >
      </li>{/if}
    {@render answer("new")}
    {#if kept && desks.failure}<li class="row failed" role="status">
        <span class="open static"
          ><span class="glyph"></span><span class="name">{m.left_desks_unavailable()}</span></span
        >
        <button type="button" class="retry" onclick={() => void desks.refresh()}
          >{m.left_desks_retry()}</button
        >
      </li>{/if}
    {#if kept && desks.held > 0}<li class="row">
        <button
          type="button"
          class="open more"
          aria-expanded={sorting}
          onclick={() => (sorting = !sorting)}
          ><span class="glyph"></span><span class="name"
            >{desks.held === 1
              ? m.desk_held_entry_one()
              : m.desk_held_entry({ count: desks.held })}</span
          ><Icon icon={ArrowRight01Icon} size={12} /></button
        >
      </li>{/if}
  </ul>
  {#if sorting}{#await loadShelf() then { default: DeskShelf }}<DeskShelf
        held
        space={tabs.activeSpace()?.name ?? ""}
        spaceId={tabs.activeSpaceId()}
        onclose={(restore) => {
          sorting = false;
          if (restore) void tick().then(() => root?.querySelector<HTMLElement>(".add")?.focus());
        }}
      />{/await}{/if}
  {#if note}<p class="note" role="status">{wording[note]()}</p>{/if}
</section>

<style>
  .desks {
    --row-sidebar: 32px;

    display: flex;
    flex-direction: column;
    padding-inline: var(--sidebar-inset);
    padding-block: 6px 4px;
  }

  .head {
    display: flex;
    align-items: center;
    block-size: 24px;
    padding-inline: 9px 4px;
  }

  h2 {
    flex: 1;
    margin: 0;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 600;
  }

  .add {
    display: grid;
    inline-size: 24px;
    block-size: 24px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    cursor: default;
    opacity: 0;
    place-items: center;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .add:hover,
  .add:focus-visible {
    background: var(--row-hover);
    color: var(--color-text);
    outline-offset: -2px;
  }

  .desks:is(:hover, :focus-within) .add {
    opacity: 1;
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--sidebar-row-gap);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .row {
    position: relative;
    display: flex;
    align-items: center;
    block-size: var(--row-sidebar);
    border-radius: var(--radius-row);
    color: var(--color-label-secondary);
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .row:hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .row:active:not(.failed) {
    background: var(--row-pressed);
  }

  .row[aria-busy="true"] {
    opacity: 0.6;
  }

  .open {
    display: flex;
    flex: 1;
    align-items: center;
    align-self: stretch;
    gap: 10px;
    min-inline-size: 0;
    padding-inline: 8px 4px;
    border: 0;
    border-radius: inherit;
    background: transparent;
    color: inherit;
    font: inherit;
    font-size: var(--sidebar-row-text);
    font-weight: var(--sidebar-row-weight);
    letter-spacing: -0.005em;
    text-align: start;
    cursor: default;
  }

  .open:focus-visible {
    outline-offset: -2px;
  }

  .more {
    color: var(--color-muted);
  }

  .glyph {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 16px;
    color: var(--color-muted);
  }

  .name {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    white-space: nowrap;
    mask-image: var(--mask-fade-end);
  }

  .name:dir(rtl) {
    mask-image: var(--mask-fade-end-rtl);
  }

  .row:is(:hover, :focus-within) .name {
    margin-inline-end: 52px;
  }

  .tools {
    position: absolute;
    inset-inline-end: 4px;
    display: flex;
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  :global(li:is(:hover, :focus-within)) > .tools {
    opacity: 1;
    pointer-events: auto;
  }

  .tool {
    display: grid;
    inline-size: 24px;
    block-size: 24px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-faint);
    cursor: default;
    place-items: center;
  }

  .tool:hover {
    background: var(--row-active);
    color: var(--color-text);
  }

  /* Renaming lays the field over the row, so the row itself never leaves. */
  .rename {
    position: absolute;
    inset: 0;
    z-index: 1;
    min-inline-size: 0;
    padding-inline: 34px 8px;
    border: 0;
    border-radius: var(--radius-row);
    background: var(--row-active);
    color: var(--color-text);
    font: inherit;
    font-size: var(--sidebar-row-text);
    font-weight: var(--sidebar-row-weight);
    outline: none;
  }

  .rename::placeholder {
    color: var(--color-faint);
  }

  .under {
    display: flex;
    flex-direction: column;
  }

  .static {
    cursor: default;
  }

  .failed {
    color: var(--color-muted);
  }

  .failed:hover {
    background: transparent;
    color: var(--color-muted);
  }

  .retry {
    flex: none;
    block-size: 24px;
    margin-inline-end: 4px;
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

  .retry:hover {
    background: var(--row-active);
    color: var(--color-text);
  }

  .note {
    margin: 4px 0 2px;
    padding: 7px 10px 8px;
    border-radius: var(--radius-row);
    background: var(--row-hover);
    color: var(--color-muted);
    font-size: 12px;
    line-height: 16px;
  }

  @media (prefers-reduced-motion: reduce) {
    .add,
    .row,
    .tools,
    .retry {
      transition: none;
    }
  }

  @media (forced-colors: active) {
    .name {
      mask-image: none;
    }
  }
</style>
