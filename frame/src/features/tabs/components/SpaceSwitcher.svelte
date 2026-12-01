<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import "$shared/ui/Shine/shine.css";
  import {
    Add01Icon,
    Tick02Icon,
    Layers01Icon,
    PencilEdit02Icon,
  } from "@hugeicons/core-free-icons";
  import type { SpaceView } from "$shared/ipc/bindings";
  import { tabs } from "$domain/tabs";
  import Icon from "$shared/ui/Icon";
  import SpaceGlyph from "./SpaceGlyph.svelte";
  import { spaceKeys } from "../lib/space-keys";

  let {
    spaces,
    active,
    open = true,
    onchoose,
    making = false,
    failed = false,
    onedit,
    onnew,
  }: {
    spaces: SpaceView[];
    active: string | null;
    /** The panel is showing, which is when the keys are listened for. */
    open?: boolean;
    /** A new space was asked for and has not appeared yet. */
    making?: boolean;
    failed?: boolean;
    onchoose: (id: string) => void;
    onedit: (space: SpaceView, rename?: boolean) => void;
    onnew: () => void;
  } = $props();

  const activeSpace = $derived(spaces.find((space) => space.id === active));
  let list = $state<HTMLElement>();
  $effect(() => {
    if (open && list) list.querySelector<HTMLElement>('[aria-checked="true"]')?.focus();
  });
  let held = $state<{ id: string; pointerId: number; from: number; y: number; to: number } | null>(
    null,
  );
  let moved = $state(false);

  $effect(() => {
    if (!open) {
      held = null;
      moved = false;
      return;
    }
    const lost = () => {
      held = null;
    };
    window.addEventListener("blur", lost);
    window.addEventListener("pointerup", cancel);
    window.addEventListener("pointercancel", cancel);
    return () => {
      window.removeEventListener("blur", lost);
      window.removeEventListener("pointerup", cancel);
      window.removeEventListener("pointercancel", cancel);
    };
  });
  // Rows reorder by dragging them, or with Option and the arrows.
  function down(event: PointerEvent, id: string, from: number) {
    if (event.button !== 0 || (held && held.pointerId !== event.pointerId)) return;
    held = { id, pointerId: event.pointerId, from, y: event.clientY, to: from };
    moved = false;
  }

  function move(event: PointerEvent) {
    if (!held || held.pointerId !== event.pointerId || !list) return;
    if (event.pointerType === "mouse" && (event.buttons & 1) === 0) {
      held = null;
      return;
    }
    if (!moved && Math.abs(event.clientY - held.y) < 5) return;
    if (!moved) (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    moved = true;
    const rows = [...list.querySelectorAll<HTMLElement>("[data-space-row]")];
    const to = rows.findIndex((row) => {
      const rect = row.getBoundingClientRect();
      return event.clientY < rect.top + rect.height / 2;
    });
    held = { ...held, to: to === -1 ? rows.length : to };
  }

  function up(event: PointerEvent) {
    if (!held || held.pointerId !== event.pointerId) return;
    const { id, from, to } = held;
    held = null;
    if (!moved || to === from || to === from + 1) return;
    void tabs.reorderSpace(id, spaces[to]?.id ?? null);
  }

  function cancel(event: PointerEvent) {
    if (held?.pointerId === event.pointerId) held = null;
  }

  function choose(event: MouseEvent, id: string) {
    if (held) return;
    if (moved && event.detail > 0) {
      moved = false;
      return;
    }
    onchoose(id);
  }

  function keydown(event: KeyboardEvent, index: number) {
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    event.preventDefault();
    event.stopPropagation();
    const id = spaces[index]!.id;
    const step = event.key === "ArrowUp" ? -1 : 1;
    if (event.altKey) {
      if (step === -1 && index > 0) void tabs.reorderSpace(id, spaces[index - 1]!.id);
      if (step === 1 && index < spaces.length - 1)
        void tabs.reorderSpace(id, spaces[index + 2]?.id ?? null);
    } else list?.querySelectorAll<HTMLElement>('[role="menuitemradio"]')[index + step]?.focus();
  }
</script>

<div class="switcher" role="menu" aria-label={m.space_switcher()} bind:this={list}>
  {#each spaces as space, index (space.id)}
    {@const current = space.id === active}
    {@const keys = spaceKeys(index)}
    <div
      role="presentation"
      class="switch-row"
      class:ui-shine={current}
      data-space-row
      data-current={current || undefined}
      data-held={held?.id === space.id && moved ? "" : undefined}
      data-drop-before={held && moved && held.to === index && held.from !== index ? "" : undefined}
      data-drop-after={held && moved && held.to === spaces.length && index === spaces.length - 1
        ? ""
        : undefined}
      oncontextmenu={(event) => {
        event.preventDefault();
        onedit(space, true);
      }}
    >
      <button
        type="button"
        role="menuitemradio"
        class="ui-menu-item switch-pick"
        aria-checked={current}
        aria-keyshortcuts={keys ?? undefined}
        onpointerdown={(event) => down(event, space.id, index)}
        onpointermove={move}
        onpointerup={up}
        onlostpointercapture={cancel}
        onkeydown={(event) => keydown(event, index)}
        onclick={(event) => choose(event, space.id)}
      >
        {#if space.icon}<SpaceGlyph icon={space.icon} color={space.color} size={18} />{:else}<Icon
            icon={Layers01Icon}
            size={18}
          />{/if}
        <span class="switch-name">{space.name}</span>
        {#if current}<Icon icon={Tick02Icon} size={14} />{/if}
      </button>
    </div>
  {/each}
  <div class="switch-rule" role="separator"></div>
  <button
    type="button"
    role="menuitem"
    class="ui-menu-item switch-new"
    aria-disabled={making || undefined}
    onclick={() => !making && onnew()}
  >
    <Icon icon={Add01Icon} size={16} strokeWidth={1.8} />
    <span class="switch-name">{m.space_new()}</span>
  </button>
  {#if activeSpace}<button
      type="button"
      role="menuitem"
      class="ui-menu-item switch-new"
      onclick={() => onedit(activeSpace)}
    >
      <Icon icon={PencilEdit02Icon} size={16} />
      <span class="switch-name">{m.desk_space_edit()}</span>
    </button>{/if}
  {#if failed}<p class="switch-error" role="alert">{m.space_new_failed()}</p>{/if}
</div>

<style>
  .switcher {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .switch-row {
    --shine-radius: calc(var(--radius-menu) - var(--menu-pad));

    position: relative;
    display: flex;
    align-items: center;
    border-radius: var(--shine-radius);
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  .switch-row:not([data-current]):is(:hover, :focus-within) {
    background: var(--row-hover);
  }

  .switch-pick,
  .switch-new {
    flex: 1;
    min-width: 0;
    width: 100%;
    min-height: 36px;
    padding: 5px 10px;
    border: 0;
    background: transparent;
    font: inherit;
    font-size: var(--text-body);
    text-align: start;
  }

  .switch-new {
    color: var(--color-muted);
    padding-inline-start: 10px;
  }

  .switch-pick:focus-visible,
  .switch-new:focus-visible {
    outline: none;
    background: var(--row-hover);
  }

  .switch-new:hover,
  .switch-new:focus-visible {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .switch-new[aria-disabled] {
    opacity: 0.55;
  }

  .switch-pick:active,
  .switch-new:active {
    background: var(--row-pressed);
  }

  .switch-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    line-height: 18px;
  }

  .switch-row[data-held] {
    opacity: 0.55;
  }

  .switch-row[data-drop-before]::before,
  .switch-row[data-drop-after]::after {
    position: absolute;
    height: 2px;
    border-radius: var(--radius-capsule);
    background: var(--color-text);
    content: "";
    inset-inline: 10px;
  }

  .switch-row[data-drop-before]::before {
    inset-block-start: -2px;
  }

  .switch-row[data-drop-after]::after {
    inset-block-end: -2px;
  }

  .switch-rule {
    height: 1px;
    margin: 4px var(--menu-item-inset);
    background: var(--color-border);
  }

  .switch-error {
    padding: 2px var(--menu-item-inset) 4px;
    color: var(--color-danger);
    font-size: var(--text-label);
    line-height: 16px;
  }

  @media (prefers-reduced-motion: reduce) {
    .switch-row {
      transition: none;
    }
  }
</style>
