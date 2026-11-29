<script lang="ts">
  import { untrack } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { ArrowDown01Icon, DeskIcon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import { tabs } from "$domain/tabs";
  import { deskLabel, desks, type DeskNotice } from "$domain/desks";
  import { deskAgents } from "$domain/desk-agents";
  import TabRow from "./TabRow.svelte";

  let {
    onSelect,
    rail = false,
    request,
    onclose,
  }: {
    onSelect: (id: string) => void;
    rail?: boolean;
    request?: { serial: number; create?: () => boolean } | null;
    onclose?: (opened?: boolean) => void;
  } = $props();
  const home = $derived(tabs.tabs().find((tab) => tab.home) ?? null);
  const none = () => {};
  const kept = $derived(desks.available && tabs.profile()?.kind !== "incognito");
  const name = $derived(
    kept
      ? deskLabel(desks.frontCard(tabs.profile()?.id, tabs.activeSpaceId(), tabs.selectedDeskId()))
      : m.desk_name(),
  );
  const space = $derived(tabs.activeSpace()?.name ?? "");
  const many = $derived(desks.all.length > 1 || desks.held > 0);
  const scope = $derived(JSON.stringify([tabs.profile()?.id, tabs.activeSpaceId()]));

  let open = $state(false);
  let toggle = $state<HTMLButtonElement>();
  let panel = $state<HTMLDivElement>();
  let handled: number | undefined;
  let previousScope: string | undefined;

  function close(restore: boolean, opened?: boolean) {
    open = false;
    if (restore) toggle?.focus();
    onclose?.(opened);
  }
  function flip() {
    if (open) close(false);
    else open = true;
  }

  $effect(() => {
    const key = scope;
    const enabled = kept;
    untrack(() => {
      if (!enabled || (previousScope !== undefined && key !== previousScope)) close(false);
      previousScope = key;
    });
  });

  $effect(() => {
    if (!kept || !request || request.serial === handled) return;
    handled = request.serial;
    open = true;
  });

  $effect(() => {
    const anchor = toggle;
    const popover = panel;
    if (!rail || !anchor || !popover || !open) return;
    function place() {
      if (!anchor || !popover) return;
      const box = anchor.getBoundingClientRect();
      const rtl = getComputedStyle(anchor).direction === "rtl";
      const edge = rtl ? window.innerWidth - box.left : box.right;
      popover.style.setProperty("--desk-anchor-inline", `${edge}px`);
      popover.style.setProperty("--desk-anchor-block", `${box.top}px`);
    }
    const outside = (event: PointerEvent) => {
      if (open && !event.composedPath().includes(anchor) && !event.composedPath().includes(popover))
        close(false);
    };
    const blur = () => close(false);
    place();
    popover.showPopover();
    window.addEventListener("pointerdown", outside, true);
    window.addEventListener("scroll", place, true);
    window.addEventListener("resize", place);
    window.addEventListener("blur", blur);
    return () => {
      window.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("scroll", place, true);
      window.removeEventListener("resize", place);
      window.removeEventListener("blur", blur);
    };
  });

  const NOTE_READ = 9000;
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
  // The agent at work on another desk of this Space, fetched only while it is.
  const agents = $derived(kept ? deskAgents.current : null);
  const away = $derived(!!agents?.elsewhere.length);
  const loadAway = () => import("./AgentAway.svelte");
  // The list is drawn the first time it is asked for, and kept.
  const loadShelf = () => import("./DeskShelf.svelte");
</script>

{#snippet switcher()}{#if kept}<button
      bind:this={toggle}
      type="button"
      class="desk-toggle"
      data-many={many || undefined}
      data-state={open ? "open" : "closed"}
      aria-expanded={open}
      aria-label={m.desk_show_desks()}
      title={m.desk_show_desks()}
      onclick={flip}><Icon icon={ArrowDown01Icon} size={12} strokeWidth={2} /></button
    >{/if}{/snippet}

{#snippet contents()}{#await loadShelf() then { default: DeskShelf }}
    <DeskShelf
      {space}
      spaceId={tabs.activeSpaceId()}
      createOnOpen={request?.create}
      modal={rail}
      onclose={close}
    />
  {/await}{/snippet}

{#if rail}
  <button
    bind:this={toggle}
    type="button"
    class="rail-item"
    data-plate
    title={note && !open ? wording[note]() : kept ? m.desk_show_desks() : m.desk_name()}
    aria-label={kept ? m.desk_show_desks() : m.desk_name()}
    aria-current={home?.id === tabs.activeId() ? "page" : undefined}
    aria-expanded={kept ? open : undefined}
    onclick={() => (kept ? flip() : home ? onSelect(home.id) : tabs.open())}
    onkeydown={(event) => {
      if (open && event.key === "Escape") {
        event.preventDefault();
        close(true);
      }
    }}
    ><Icon
      icon={DeskIcon}
      size={16}
    />{#if agents && away}{#await loadAway() then { default: AgentAway }}<AgentAway
          {agents}
          rail
          onopen={flip}
        />{/await}{/if}</button
  >
  {#if note && !open}<span class="sr-only" role="status">{wording[note]()}</span>{/if}
  {#if open}<div class="rail-shelf" bind:this={panel} popover="manual">
      {@render contents()}
      {#if note}<p class="note" role="status">{wording[note]()}</p>{/if}
    </div>{/if}
{:else}
  <div class="desk-entry">
    <ul class="home-entry" role="list" aria-label={m.desk_name()}>
      {#if home}
        <TabRow
          tab={home}
          home
          {name}
          trailing={switcher}
          active={home.id === tabs.activeId()}
          closable={false}
          splitCandidate={false}
          {onSelect}
          onClose={none}
          onContextMenu={(event, tab) => {
            event.preventDefault();
            tabs.openTabMenu(tab.id, event.clientX, event.clientY);
          }}
          onPointerDown={none}
          onPointerMove={none}
          onPointerUp={none}
          onPointerCancel={none}
        />
      {:else}
        <li class="open">
          <button type="button" onclick={tabs.open}
            ><Icon icon={DeskIcon} size={16} /><span>{name}</span></button
          >
          {@render switcher()}
        </li>
      {/if}
    </ul>
    {#if agents && away && !open}{#await loadAway() then { default: AgentAway }}<AgentAway
          {agents}
          onopen={flip}
        />{/await}{/if}
    {#if open}<div class="fold">{@render contents()}</div>{/if}
    {#if note}<p class="note fold" role="status">{wording[note]()}</p>{/if}
  </div>
{/if}

<style>
  .rail-item {
    position: relative;
  }

  .rail-shelf {
    position: fixed;
    inset: auto;
    inset-inline-start: calc(var(--desk-anchor-inline) + 8px);
    inset-block-start: min(var(--desk-anchor-block), 45vh);
    box-sizing: border-box;
    inline-size: min(280px, calc(100vw - var(--desk-anchor-inline) - 16px));
    max-block-size: calc(100vh - min(var(--desk-anchor-block), 45vh) - 8px);
    margin: 0;
    overflow: auto;
    border: 0;
    border-radius: var(--radius-row);
    background: var(--color-float);
    color: var(--color-text);
    box-shadow: var(--shadow-tile);
  }

  .open {
    display: flex;
    align-items: center;
  }

  .desk-entry {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .home-entry {
    display: flex;
    flex-direction: column;
    min-width: 0;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* Until native has made the space's Home, the row opens one. */
  .open button:first-child {
    display: flex;
    align-items: center;
    gap: 10px;
    inline-size: 100%;
    height: var(--row-sidebar);
    padding-inline: 8px 4px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-label-secondary);
    font: inherit;
    font-size: var(--sidebar-row-text);
    font-weight: var(--sidebar-row-weight);
    text-align: start;
    cursor: default;
  }

  .open button:first-child:hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  /* The way to the Space's other desks rides the row's end: there whenever
     there are others, and otherwise only when the row is approached. */
  .desk-toggle {
    display: grid;
    flex: none;
    inline-size: 26px;
    block-size: 26px;
    margin-inline-end: 5px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-faint);
    cursor: default;
    opacity: 0;
    place-items: center;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out),
      rotate var(--motion-base) var(--ease-out);
  }

  .desk-toggle[data-many],
  .desk-toggle[data-state="open"],
  .desk-toggle:focus-visible,
  :global(li:hover > .desk-toggle) {
    opacity: 1;
  }

  .desk-toggle:hover,
  .desk-toggle:focus-visible {
    background: var(--row-active);
    color: var(--color-text);
    outline-offset: -2px;
  }

  .desk-toggle[data-state="open"] {
    rotate: 180deg;
    color: var(--color-muted);
  }

  /* Folds out of the row above it. */
  .fold {
    transform-origin: top center;
    animation: fold-out var(--motion-base) var(--ease-out);
  }

  @keyframes fold-out {
    from {
      opacity: 0;
      transform: translateY(-6px) scale(0.98);
    }
  }

  .note {
    margin: 4px 0 2px;
    padding: 7px 10px 8px;
    border-radius: var(--radius-row);
    background: var(--desk-shelf);
    color: var(--color-muted);
    font-size: 12px;
    line-height: 16px;
  }

  @media (prefers-reduced-motion: reduce) {
    .desk-toggle {
      transition: none;
    }

    .fold {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .desk-toggle {
    transition: none;
  }

  :global(:root[data-reduce-motion="true"]) .fold {
    animation: none;
  }
</style>
