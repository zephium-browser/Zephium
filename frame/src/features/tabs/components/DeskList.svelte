<script lang="ts">
  import { onDestroy, tick, untrack, type Snippet } from "svelte";
  import { on } from "svelte/events";
  import { SvelteSet } from "svelte/reactivity";
  import * as m from "$shared/i18n/messages";
  import {
    Add01Icon,
    ArrowDown01Icon,
    ArrowRight01Icon,
    MoreHorizontalIcon,
  } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import type { MenuEntry } from "$shared/ui/Menu";
  import AreaGlyph, { tileLetter } from "$shared/ui/AreaGlyph";
  import GlyphPicker from "$shared/ui/GlyphPicker";
  import { ListMotion } from "$shared/lib/list-motion";
  import { tabs } from "$domain/tabs";
  import { deskAgents } from "$domain/desk-agents";
  import { deskLabel, desks, TITLE_BYTES, type DeskCard, type DeskNotice } from "$domain/desks";
  import { showDesksOverview } from "$session/desks-overview.svelte";
  import { archiveDesk } from "$session/desk-toast.svelte";
  import { Shelf } from "../lib/desk-shelf.svelte";
  import { deskFolds } from "../lib/desk-folds.svelte";
  import { chooseDeskLook, deskLook } from "../lib/desk-look.svelte";
  import TabRow from "./TabRow.svelte";

  let {
    onSelect,
    request,
    onclose,
    pages,
    count,
    agents,
  }: {
    /** Shows the desk in front: the Space's Home. */
    onSelect: (id: string) => void;
    /** A menu asked for the desks, or for a new one. */
    request?: { serial: number; create?: () => boolean } | null;
    onclose?: (opened?: boolean) => void;
    /** A desk's pages, under its row; folded, only the page in front stays. */
    pages?: Snippet<[desk: string, open: boolean]>;
    /** How many pages a desk holds. */
    count?: (desk: string) => number;
    /** What the agents were asked on the desk in front, under its row. */
    agents?: Snippet;
  } = $props();

  const SHOWN = 7;
  const NOTE_READ = 9000;
  const none = () => {};

  const shelf = new Shelf(() => {
    holding = false;
    onclose?.(true);
  });
  onDestroy(() => shelf.dispose());

  const profile = $derived(tabs.profile()?.id);
  const home = $derived(tabs.tabs().find((tab) => tab.home) ?? null);
  const kept = $derived(desks.available && tabs.profile()?.kind !== "incognito");
  const current = $derived(
    kept ? desks.frontCard(profile, tabs.activeSpaceId(), tabs.selectedDeskId()) : null,
  );
  const currentName = $derived(kept ? deskLabel(current, tabs.activeSpace()?.name) : m.desk_name());
  // Desks keep their places while the person moves between them; a new one comes in at the top.
  const ordered = $derived(kept ? desks.listed : []);
  let expanded = $state(false);
  const more = $derived(ordered.length > SHOWN);
  const shown = $derived.by(() => {
    if (expanded || !more) return ordered;
    const first = ordered.slice(0, SHOWN - 1);
    return current && !first.some((desk) => desk.id === current.id) ? [...first, current] : first;
  });
  const peeked = new SvelteSet<string>();
  let sorting = $state(false);
  let menuFor = $state<string | null>(null);
  let lookFor = $state<string | null>(null);
  const scope = $derived(JSON.stringify([profile, tabs.activeSpaceId()]));
  $effect(() => {
    void scope;
    untrack(() => {
      expanded = false;
      sorting = false;
      menuFor = null;
      lookFor = null;
      peeked.clear();
      shelf.renaming = null;
      shelf.asking = null;
      shelf.trouble = null;
    });
  });

  const isOpen = (id: string) => (id === current?.id ? !deskFolds.has(id) : peeked.has(id));
  function toggle(id: string) {
    if (id === current?.id) {
      if (deskFolds.has(id)) deskFolds.delete(id);
      else deskFolds.add(id);
    } else if (peeked.has(id)) peeked.delete(id);
    else peeked.add(id);
  }

  // What an agent is doing on each desk: the one in front from its own requests,
  // the rest as native reports them from elsewhere in the Space.
  const live = $derived(kept ? deskAgents.current : null);
  function stateOf(id: string): "working" | "waiting" | null {
    if (!live) return null;
    if (id === current?.id) {
      if (live.requests.some((one) => one.state === "waiting")) return "waiting";
      return live.requests.some((one) => one.state === "starting" || one.state === "working")
        ? "working"
        : null;
    }
    const away = live.elsewhere.find((one) => one.desk === id);
    return away?.waiting ? "waiting" : away?.working ? "working" : null;
  }

  let root = $state<HTMLElement>();
  const rowOf = (id: string) =>
    root?.querySelector<HTMLElement>(
      `li[data-desk-drop="${CSS.escape(id)}"] > :is(.open, .tab-open)`,
    );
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
      const first = ordered.find((desk) => desk.id !== current?.id) ?? current;
      if (first) focusRow(first.id);
    });
  });

  const deskOf = (target: EventTarget | null) => {
    const id =
      target instanceof Element
        ? target.closest<HTMLElement>("li[data-desk-drop]")?.dataset.deskDrop
        : undefined;
    return id && ordered.some((desk) => desk.id === id) ? id : null;
  };

  function keys(event: KeyboardEvent) {
    const target = event.target;
    if (event.isComposing || event.defaultPrevented || !(target instanceof HTMLButtonElement))
      return;
    if (!target.matches(".open, .tab-open")) return;
    const id = deskOf(target);
    if (!id) return;
    if (event.key === "F2") {
      event.preventDefault();
      shelf.rename(id);
    } else if (event.key === "Delete" || event.key === "Backspace") {
      event.preventDefault();
      void shelf.ask(id);
    } else if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
      const rtl = getComputedStyle(target).direction === "rtl";
      const opening = (event.key === "ArrowRight") !== rtl;
      if (opening === isOpen(id) || !count?.(id)) return;
      event.preventDefault();
      toggle(id);
    }
  }

  function renameOnDoubleClick(event: MouseEvent) {
    if (!(event.target instanceof Element) || !event.target.closest(".open, .tab-open")) return;
    const id = deskOf(event.target);
    if (!id) return;
    event.preventDefault();
    shelf.rename(id);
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

  function chose(id: string, action: string) {
    menuFor = null;
    if (action === "rename") shelf.rename(id);
    else if (action === "look") lookFor = id;
    else if (action === "archive") {
      const desk = desks.listed.find((one) => one.id === id);
      if (desk) void archiveDesk(desk);
    } else if (action === "delete") void shelf.ask(id);
  }
  const menuEntries = (desk: DeskCard): MenuEntry[] => [
    { kind: "item", id: "rename", label: m.left_desk_rename(), hint: "F2" },
    { kind: "item", id: "look", label: m.left_desk_look() },
    { kind: "separator" },
    { kind: "item", id: "archive", label: m.left_desk_archive() },
    {
      kind: "item",
      id: "delete",
      label: m.left_desk_delete(),
      danger: true,
      disabled: desk.id === shelf.working,
    },
  ];

  function lookKeys(event: KeyboardEvent, id: string) {
    if (event.key !== "Escape" && event.key !== "Enter") return;
    event.preventDefault();
    event.stopPropagation();
    lookFor = null;
    focusRow(id);
  }
  function lookLeft(event: FocusEvent) {
    const next = event.relatedTarget;
    if (next instanceof Node && (event.currentTarget as HTMLElement).contains(next)) return;
    lookFor = null;
  }
  function look(id: string, change: Partial<ReturnType<typeof deskLook>>) {
    chooseDeskLook(profile, id, { ...deskLook(profile, id), ...change });
  }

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
  const loadShelf = () => import("./DeskShelf.svelte");
  const loadMenu = () => import("$shared/ui/Menu");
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

{#snippet glyph(id: string | undefined, name: string)}{@const look = id
    ? deskLook(profile, id)
    : null}<AreaGlyph
    icon={look?.icon ?? null}
    color={look?.color ?? 0}
    tile={tileLetter(name)}
  />{/snippet}

{#snippet currentMark()}{@render glyph(current?.id, currentName)}{/snippet}

{#snippet end(desk: DeskCard, label: string)}
  {@const state = stateOf(desk.id)}
  {@const pageCount = count?.(desk.id) ?? 0}
  {@const open = isOpen(desk.id)}
  {#if shelf.renaming === desk.id}<input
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
    />{/if}
  <span class="end desk-end" data-menu-open={menuFor === desk.id || undefined}>
    {#if state === "working"}<span
        class="busy"
        role="img"
        aria-label={m.left_desk_working()}
        title={m.left_desk_working()}
      ></span>{:else if state === "waiting"}<span
        class="waiting"
        role="img"
        aria-label={m.left_desk_waiting()}
        title={m.left_desk_waiting()}
      ></span>{/if}
    {#if pageCount > 0}<button
        type="button"
        class="fold"
        tabindex="-1"
        aria-expanded={open}
        aria-label={open
          ? m.left_desk_hide_pages({ name: label })
          : m.left_desk_show_pages({ name: label })}
        onclick={() => toggle(desk.id)}
        ><span class="num" data-hidden={open || undefined}>{pageCount}</span><span class="chevron"
          ><Icon icon={open ? ArrowDown01Icon : ArrowRight01Icon} size={12} strokeWidth={2} /></span
        ></button
      >{/if}
    {#await loadMenu() then { default: Menu }}<Menu
        label={m.left_desk_options({ name: label })}
        triggerClass="desk-more"
        align="end"
        open={menuFor === desk.id}
        onopenchange={(next) => {
          if (next) menuFor = desk.id;
          else if (menuFor === desk.id) menuFor = null;
          // The picker takes the keyboard once the menu has let it go.
          if (!next && lookFor === desk.id)
            requestAnimationFrame(() =>
              root
                ?.querySelector<HTMLElement>('.look [role="radiogroup"] [aria-checked="true"]')
                ?.focus(),
            );
        }}
        entries={menuEntries(desk)}
        returnFocus={() => lookFor === null && shelf.renaming === null && shelf.asking === null}
        onselect={(action) => chose(desk.id, action)}
      >
        {#snippet trigger()}<Icon icon={MoreHorizontalIcon} size={14} />{/snippet}
      </Menu>{/await}
  </span>
{/snippet}

{#snippet below(desk: DeskCard, label: string)}
  {#if lookFor === desk.id}<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <li class="look" onfocusout={lookLeft} onkeydown={(event) => lookKeys(event, desk.id)}>
      <GlyphPicker
        label={m.left_desk_look_of({ name: label })}
        letter={tileLetter(label)}
        icon={deskLook(profile, desk.id).icon}
        color={deskLook(profile, desk.id).color}
        onicon={(icon) => look(desk.id, { icon: icon?.kind === "symbol" ? icon : null })}
        oncolor={(color) => look(desk.id, { color })}
      />
    </li>{/if}
  {#if shelf.trouble?.at === desk.id || (shelf.asking?.kind === "desk" && shelf.asking.id === desk.id)}<li
      class="under"
    >
      {#await loadNote() then { default: DeskNote }}<DeskNote
          {shelf}
          at={desk.id}
          {desk}
          {label}
          onescape={() => focusRow(desk.id)}
        />{/await}
    </li>{/if}
  {#if agents && desk.id === current?.id}<li class="under runs">{@render agents()}</li>{/if}
  {#if pages && (count?.(desk.id) ?? 0) > 0}<li class="pages">
      {@render pages(desk.id, isOpen(desk.id))}
    </li>{/if}
{/snippet}

<section
  bind:this={root}
  class="desks"
  aria-labelledby="left-desks-title"
  aria-busy={shelf.working !== null || (kept && !desks.ready)}
  {@attach (node) => on(node, "keydown", keys)}
  {@attach (node) => on(node, "focusout", left)}
  {@attach (node) => on(node, "dblclick", renameOnDoubleClick)}
>
  <div class="head">
    <h2 id="left-desks-title">
      {#if kept}<button
          type="button"
          class="title"
          title={m.desks_show_all()}
          onclick={showDesksOverview}>{m.left_desks()}</button
        >{:else}{m.left_desks()}{/if}
    </h2>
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
    {#if home && !current}
      <TabRow
        tab={home}
        home
        name={currentName}
        mark={currentMark}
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
    {/if}
    {#each shown as desk (desk.id)}
      {@const label = desk.id === current?.id ? currentName : deskLabel(desk)}
      {#snippet trailing()}{@render end(desk, label)}{/snippet}
      {#if desk.id === current?.id && home}
        <TabRow
          tab={home}
          home
          name={label}
          mark={currentMark}
          drop={desk.id}
          {trailing}
          active={home.id === tabs.activeId()}
          closable={false}
          splitCandidate={false}
          {onSelect}
          onClose={none}
          onContextMenu={(event) => {
            event.preventDefault();
            menuFor = desk.id;
          }}
          onPointerDown={none}
          onPointerMove={none}
          onPointerUp={none}
          onPointerCancel={none}
        />
      {:else}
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
            oncontextmenu={(event) => {
              event.preventDefault();
              menuFor = desk.id;
            }}
            onclick={() => void shelf.open(desk.id)}
            >{@render glyph(desk.id, label)}<span class="name" dir="auto">{label}</span></button
          >
          {@render end(desk, label)}
        </li>
      {/if}
      {@render below(desk, label)}
    {/each}
    {#if more}<li class="row">
        <button type="button" class="open more" onclick={() => (expanded = !expanded)}
          ><span class="glyph"></span><span class="name"
            >{expanded ? m.left_desks_fewer() : m.left_desks_all()}</span
          ></button
        >
      </li>{/if}
    {#if shelf.trouble?.at === "new"}<li class="under">
        {#await loadNote() then { default: DeskNote }}<DeskNote
            {shelf}
            at="new"
            onescape={() => root?.querySelector<HTMLElement>(".add")?.focus()}
          />{/await}
      </li>{/if}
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
    display: flex;
    flex-direction: column;
    padding-block: 10px 2px;
  }

  .head {
    display: flex;
    align-items: center;
    block-size: 24px;
    padding-inline: calc(var(--sidebar-inset) + 8px) calc(var(--sidebar-inset) + 5px);
  }

  h2 {
    flex: 1;
    margin: 0;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 600;
  }

  .title {
    margin: 0 -4px;
    padding: 1px 4px;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: default;
  }

  .title:hover,
  .title:focus-visible {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .add {
    display: grid;
    inline-size: 22px;
    block-size: 22px;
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

  .add:focus-visible,
  .head:hover .add {
    opacity: 1;
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--sidebar-row-gap);
    margin: 0;
    padding: 0 var(--sidebar-inset);
    list-style: none;
  }

  /* A desk's pages sit flush under its row and keep their own inset. */
  .pages {
    margin-inline: calc(var(--sidebar-inset) * -1);
  }

  .pages:not(:has(:global(li:not(.hidden)))) {
    display: none;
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
    flex: none;
    inline-size: 16px;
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

  /* The row's end: what the desk is doing, its pages, and its menu. */
  .end {
    display: flex;
    flex: none;
    align-items: center;
    gap: 1px;
    padding-inline-end: 4px;
  }

  :global(.browse-tab > .desk-end) {
    position: absolute;
    inset-inline-end: 0;
  }

  /* The desk in front keeps its name clear of its end. */
  :global(.browse-tab:has(> .desk-end) > .tab-open) {
    padding-inline-end: 72px;
  }

  .busy,
  .waiting {
    display: grid;
    inline-size: 20px;
    block-size: 20px;
    place-items: center;
  }

  .busy::before {
    content: "";
    inline-size: 9px;
    block-size: 9px;
    border: 1.5px solid color-mix(in oklab, var(--color-muted) 28%, transparent);
    border-block-start-color: var(--color-muted);
    border-radius: 50%;
    animation: turn 900ms linear infinite;
  }

  .waiting::before {
    content: "";
    inline-size: 6px;
    block-size: 6px;
    border-radius: 50%;
    background: var(--color-accent);
  }

  @keyframes turn {
    to {
      rotate: 360deg;
    }
  }

  .fold {
    display: grid;
    min-inline-size: 22px;
    block-size: 22px;
    padding-inline: 4px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-faint);
    font: inherit;
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
    cursor: default;
    place-items: center;
  }

  .fold > * {
    grid-area: 1 / 1;
  }

  .fold:hover {
    background: var(--row-active);
    color: var(--color-text);
  }

  .chevron {
    display: grid;
    opacity: 0;
    place-items: center;
  }

  .chevron:dir(rtl) {
    scale: -1 1;
  }

  .num[data-hidden] {
    visibility: hidden;
  }

  /* Pointing at a desk trades its count for the way to fold it, and offers its menu. */
  :global(li:is(:hover, :focus-within)) > .end .num {
    visibility: hidden;
  }

  :global(li:is(:hover, :focus-within)) > .end .chevron {
    opacity: 1;
  }

  .end :global(.desk-more) {
    display: grid;
    inline-size: 22px;
    block-size: 22px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-faint);
    cursor: default;
    opacity: 0;
    place-items: center;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .end :global(.desk-more:hover),
  .end :global(.desk-more[data-state="open"]) {
    background: var(--row-active);
    color: var(--color-text);
  }

  :global(li:is(:hover, :focus-within)) > .end :global(.desk-more),
  .end[data-menu-open] :global(.desk-more),
  .end :global(.desk-more:focus-visible) {
    opacity: 1;
  }

  .end :global(.desk-more:focus-visible) {
    outline-offset: -2px;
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

  .look {
    margin-block: 2px 4px;
    padding: 10px 8px;
    border-radius: var(--radius-row);
    background: var(--row-hover);
  }

  .under {
    display: flex;
    flex-direction: column;
  }

  .runs {
    padding-inline-start: 14px;
  }

  .runs:not(:has(*)) {
    display: none;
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
    font-size: var(--text-caption);
    font-weight: 500;
    cursor: default;
  }

  .retry:hover {
    background: var(--row-active);
    color: var(--color-text);
  }

  .note {
    margin: 4px var(--sidebar-inset) 2px;
    padding: 7px 10px 8px;
    border-radius: var(--radius-row);
    background: var(--row-hover);
    color: var(--color-muted);
    font-size: var(--text-caption);
    line-height: 16px;
  }

  @media (prefers-reduced-motion: reduce) {
    .add,
    .row,
    .end :global(.desk-more) {
      transition: none;
    }

    .busy::before {
      animation: none;
      border-color: var(--color-muted);
      border-inline-end-color: transparent;
    }
  }

  @media (forced-colors: active) {
    .name {
      mask-image: none;
    }

    .waiting::before {
      background: Highlight;
    }
  }
</style>
