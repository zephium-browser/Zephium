<script lang="ts">
  import { untrack } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { MoreHorizontalIcon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import AreaGlyph, { tileLetter } from "$shared/ui/AreaGlyph";
  import { tabs } from "$domain/tabs";
  import { deskAgents } from "$domain/desk-agents";
  import { deskLabel, desks } from "$domain/desks";
  import { deskLook } from "../lib/desk-look.svelte";

  let {
    request,
    onclose,
  }: {
    request?: { serial: number; create?: () => boolean } | null;
    onclose?: (opened?: boolean) => void;
  } = $props();

  const OTHERS = 3;
  const kept = $derived(desks.available && tabs.profile()?.kind !== "incognito");
  const others = $derived(
    kept
      ? desks.all
          .filter((desk) => desk.id !== tabs.selectedDeskId() && !desk.archived)
          .slice(0, OTHERS)
      : [],
  );
  const waiting = (id: string) =>
    !!deskAgents.current?.elsewhere.some((one) => one.desk === id && one.waiting > 0);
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
    if (!anchor || !popover || !open) return;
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

  const show = (id: string) =>
    void desks.open(id).then((done) => {
      if (done.ok) onclose?.(true);
    });
  const loadShelf = () => import("./DeskShelf.svelte");
</script>

<!-- The Space's other desks, a few by their glyph and the rest in the shelf. -->
{#each others as desk (desk.id)}
  {@const look = deskLook(tabs.profile()?.id, desk.id)}
  <li data-desk-drop={desk.id}>
    <button
      type="button"
      class="rail-item"
      data-plate
      title={deskLabel(desk)}
      aria-label={deskLabel(desk)}
      onclick={() => show(desk.id)}
      ><AreaGlyph
        icon={look.icon}
        color={look.color}
        tile={tileLetter(deskLabel(desk))}
      />{#if waiting(desk.id)}<span class="waiting" aria-hidden="true"></span>{/if}</button
    >
  </li>
{/each}
{#if kept}<li>
    <button
      bind:this={toggle}
      type="button"
      class="rail-item"
      data-plate
      data-state={open ? "open" : undefined}
      title={m.left_desks_more()}
      aria-label={m.left_desks_more()}
      aria-expanded={open}
      onclick={() => (open ? close(false) : (open = true))}
      onkeydown={(event) => {
        if (open && event.key === "Escape") {
          event.preventDefault();
          close(true);
        }
      }}><Icon icon={MoreHorizontalIcon} size={16} /></button
    >
    {#if open}<div class="rail-shelf" bind:this={panel} popover="manual">
        {#await loadShelf() then { default: DeskShelf }}
          <DeskShelf
            space={tabs.activeSpace()?.name ?? ""}
            spaceId={tabs.activeSpaceId()}
            createOnOpen={request?.create}
            modal
            onclose={close}
          />
        {/await}
      </div>{/if}
  </li>{/if}

<style>
  .waiting {
    position: absolute;
    inset-block-start: 7px;
    inset-inline-end: 7px;
    inline-size: 6px;
    block-size: 6px;
    border-radius: 50%;
    background: var(--color-accent);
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
</style>
