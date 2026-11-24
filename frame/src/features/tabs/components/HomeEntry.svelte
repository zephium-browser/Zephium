<script lang="ts">
  import { untrack } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { ArrowDown01Icon, DeskIcon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import { tabs } from "$domain/tabs";
  import { desks } from "$domain/desks";
  import { uiCommands as ui } from "$domain/ui-commands";
  import TabRow from "./TabRow.svelte";
  import { deskLabel } from "../lib/desk-words";

  let { onSelect }: { onSelect: (id: string) => void } = $props();
  // Native keeps one Home a space; it is the untouched new tab, drawn here and not among today's pages.
  let home = $derived(tabs.tabs().find((tab) => tab.home) ?? null);
  const none = () => {};

  // A private window keeps no desks: the row is the desk, and nothing folds out of it.
  let kept = $derived(desks.available && tabs.profile()?.kind !== "incognito");
  $effect(() => {
    const profile = tabs.profile()?.id;
    const space = tabs.activeSpaceId();
    const scope = kept && profile && space ? `${profile}/${space}` : null;
    untrack(() => desks.follow(scope));
  });
  let name = $derived(kept ? deskLabel(desks.current) : m.desk_name());
  let space = $derived(tabs.spaces().find((one) => one.id === tabs.activeSpaceId())?.name ?? "");
  let many = $derived(desks.all.length > 1 || desks.held > 0);

  let open = $state(false);
  let toggle = $state<HTMLButtonElement>();
  $effect(() => {
    if (!kept) open = false;
  });
  function close(restore: boolean, opened: boolean) {
    open = false;
    if (opened && home) tabs.activate(home.id);
    if (restore) toggle?.focus();
  }

  $effect(() => {
    const command = ui.uiCommand();
    if (command.id !== "desk.switch" && command.id !== "desk.new") return;
    untrack(() => {
      if (!kept) return;
      if (command.id === "desk.new")
        void desks.create().then((done) => {
          if (done.ok && home) tabs.activate(home.id);
        });
      else open = !open;
    });
  });

  // The desk being full is said once, under the desk's row, for as long as it takes to read.
  const NOTE_READ = 9000;
  let said = $state<number | null>(null);
  let note = $derived(
    !!desks.notKept && desks.notKept.serial !== said && desks.notKept.desk === desks.selected,
  );
  $effect(() => {
    const serial = desks.notKept?.serial;
    if (serial === undefined || serial === untrack(() => said)) return;
    const timer = setTimeout(() => (said = serial), NOTE_READ);
    return () => clearTimeout(timer);
  });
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
      onclick={() => (open = !open)}
      ><Icon icon={ArrowDown01Icon} size={12} strokeWidth={2} /></button
    >{/if}{/snippet}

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
      </li>
    {/if}
  </ul>
  {#if open}{#await loadShelf() then { default: DeskShelf }}<div class="fold">
        <DeskShelf {space} spaceId={tabs.activeSpaceId()} onclose={close} />
      </div>{/await}{/if}
  {#if note && !open}<p class="note fold" role="status">{m.desk_not_kept()}</p>{/if}
</div>

<style>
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
  .open button {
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

  .open button:hover {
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
