<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import * as m from "$shared/i18n/messages";
  import "$shared/ui/Shine/shine.css";
  import { Add01Icon, Globe02Icon, PencilEdit02Icon } from "@hugeicons/core-free-icons";
  import type { SpaceView } from "$shared/ipc/bindings";
  import { tabs } from "$domain/tabs";
  import { favicons } from "$domain/favicons";
  import { preferences } from "$domain/preferences";
  import AreaGlyph from "$shared/ui/AreaGlyph";
  import Icon from "$shared/ui/Icon";
  import FavIcon from "$shared/ui/FavIcon";
  import { useAreas } from "../lib/sessions.svelte";
  import { TYPE_AHEAD_MS, typeAheadMatch } from "../lib/type-ahead";

  let {
    spaces,
    active,
    open = true,
    onchoose,
    making = false,
    failed = false,
    onedit,
    onnew,
    keysOf = () => null,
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
    /** The keys that select the area at an index, as the menu bar shows them. */
    keysOf?: (index: number) => string | null;
  } = $props();

  // With the task layer on, each row says what waits there; off, the counts stay away.
  const counted = $derived(preferences.enabled("tasks"));
  const areas = useAreas(() => counted);
  const countsOf = (id: string) => (counted ? areas.current?.find(id)?.counts : undefined);
  const openWords = (count: number) =>
    count === 1 ? m.area_open_tasks_one() : m.area_open_tasks({ count: String(count) });

  let list = $state<HTMLElement>();
  let held = $state<{ id: string; pointerId: number; from: number; y: number; to: number } | null>(
    null,
  );
  let moved = $state(false);
  const here = $derived(spaces.find((space) => space.id === active) ?? null);

  // Holding Control names the key of every row, as a menu's alternates appear.
  let ctrl = $state(false);
  $effect(() => {
    if (!open) {
      ctrl = false;
      held = null;
      moved = false;
      return;
    }
    const read = (event: KeyboardEvent) => (ctrl = event.ctrlKey);
    const lost = () => {
      ctrl = false;
      held = null;
    };
    window.addEventListener("keydown", read, true);
    window.addEventListener("keyup", read, true);
    window.addEventListener("blur", lost);
    // Before a row captures the pointer it may be released anywhere in the window.
    window.addEventListener("pointerup", cancel);
    window.addEventListener("pointercancel", cancel);
    return () => {
      window.removeEventListener("keydown", read, true);
      window.removeEventListener("keyup", read, true);
      window.removeEventListener("blur", lost);
      window.removeEventListener("pointerup", cancel);
      window.removeEventListener("pointercancel", cancel);
      ctrl = false;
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

  // The list is one menu: the arrows, Home and End move along it, letters find a
  // name, and Option with an arrow carries the row instead.
  const items = () => [...(list?.querySelectorAll<HTMLElement>("[data-switch-item]") ?? [])];
  function focusItem(at: number) {
    const all = items();
    if (all.length) all[(at + all.length) % all.length]!.focus();
  }

  let typed = "";
  let typedAt = 0;
  function typeAhead(key: string, from: number) {
    const now = performance.now();
    typed = now - typedAt > TYPE_AHEAD_MS ? key : typed + key;
    typedAt = now;
    const at = typeAheadMatch(
      spaces.map((space) => space.name),
      typed,
      from,
    );
    if (at >= 0) focusItem(at);
  }

  function reorderKey(event: KeyboardEvent, index: number) {
    const id = spaces[index]!.id;
    if (event.key === "ArrowUp" && index > 0) void tabs.reorderSpace(id, spaces[index - 1]!.id);
    if (event.key === "ArrowDown" && index < spaces.length - 1)
      void tabs.reorderSpace(id, spaces[index + 2]?.id ?? null);
  }

  function keydown(event: KeyboardEvent) {
    const all = items();
    const at = all.indexOf(event.currentTarget as HTMLElement);
    if (event.altKey && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
      event.preventDefault();
      event.stopPropagation();
      if (at >= 0 && at < spaces.length) reorderKey(event, at);
      return;
    }
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (step || event.key === "Home" || event.key === "End") {
      event.preventDefault();
      event.stopPropagation();
      focusItem(step ? at + step : event.key === "Home" ? 0 : all.length - 1);
    } else if (event.key.length === 1 && event.key !== " " && !isComposing(event)) {
      event.preventDefault();
      typeAhead(event.key, Math.min(at, spaces.length - 1));
    }
  }

  // Opened, the list starts on the area shown, so the arrows begin from there.
  $effect(() => {
    if (!open || !list) return;
    const target = list.querySelector<HTMLElement>('[data-switch-item][aria-checked="true"]');
    const frame = requestAnimationFrame(() => {
      if (!list?.contains(document.activeElement)) target?.focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(frame);
  });
</script>

<div
  class="switcher"
  role="menu"
  aria-label={m.space_switcher()}
  bind:this={list}
  data-keys={ctrl || undefined}
>
  {#each spaces as space, index (space.id)}
    {@const current = space.id === active}
    {@const keys = keysOf(index)}
    {@const shown = Math.min(space.tabs, 3)}
    {@const counts = countsOf(space.id)}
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
        data-switch-item
        aria-checked={current}
        aria-keyshortcuts={keys ?? undefined}
        onpointerdown={(event) => down(event, space.id, index)}
        onpointermove={move}
        onpointerup={up}
        onlostpointercapture={cancel}
        onkeydown={keydown}
        onclick={(event) => choose(event, space.id)}
      >
        <AreaGlyph icon={space.icon} color={space.color} size={16} />
        <span class="switch-name">{space.name}</span>
        {#if counts && counts.needs_you > 0}<span class="switch-needs" aria-hidden="true"
          ></span><span class="switch-said">{m.area_needs_you()}</span>{/if}
        {#if counts && counts.open > 0}<span class="switch-open" aria-hidden="true"
            >{counts.open}</span
          ><span class="switch-said">{openWords(counts.open)}</span>{/if}
        <span class="switch-tail">
          {#if shown > 0}<span class="switch-stack" aria-hidden="true"
              >{#each { length: shown }, at (at)}{@const ref = space.previews[at] ?? null}<span
                  class="switch-fav"
                  style:--at={at}
                  ><FavIcon
                    image={favicons.image(ref)}
                    tone={favicons.tone(ref)}
                    size={16}
                    fallback={Globe02Icon}
                  /></span
                >{/each}{#if space.tabs > 3}<span class="switch-more">+{space.tabs - 3}</span
                >{/if}</span
            >{/if}
          {#if keys}<span class="switch-keys" aria-hidden="true">{keys}</span>{/if}
        </span>
      </button>
      <button
        type="button"
        class="switch-edit"
        title={m.space_edit_label({ name: space.name })}
        aria-label={m.space_edit_label({ name: space.name })}
        onclick={() => onedit(space)}><Icon icon={PencilEdit02Icon} size={13} /></button
      >
    </div>
  {/each}
  <div class="switch-rule" role="separator"></div>
  <button
    type="button"
    role="menuitem"
    class="ui-menu-item switch-new"
    data-switch-item
    aria-disabled={making || undefined}
    onkeydown={keydown}
    onclick={() => !making && onnew()}
  >
    <Icon icon={Add01Icon} size={16} strokeWidth={1.8} />
    <span class="switch-name">{m.space_new()}</span>
  </button>
  {#if here}<button
      type="button"
      role="menuitem"
      class="ui-menu-item switch-new"
      data-switch-item
      onkeydown={keydown}
      onclick={() => onedit(here)}
    >
      <Icon icon={PencilEdit02Icon} size={15} />
      <span class="switch-name">{m.area_edit_current()}</span>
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
    min-height: 34px;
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

  /* What waits in the area: a warm point when something needs you, and the
     count of its open tasks in the quiet ink of the keys. */
  .switch-needs {
    flex: none;
    inline-size: 6px;
    block-size: 6px;
    margin-inline-start: -4px;
    border-radius: 50%;
    background: var(--color-warning);
  }

  .switch-open {
    flex: none;
    color: var(--color-faint);
    font-size: var(--text-label);
    font-variant-numeric: tabular-nums;
  }

  /* Said to assistive technology alongside the marks it stands for. */
  .switch-said {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  /* The stack and the keys share one place; holding Control swaps them. */
  .switch-tail {
    display: grid;
    flex: none;
    place-items: center end;
  }

  .switch-tail > * {
    grid-area: 1 / 1;
    transition: opacity var(--motion-fast) var(--ease-out);
  }

  .switch-stack {
    display: flex;
    align-items: center;
  }

  /* Each icon sits over the one after it, ringed in the panel's own ground. */
  .switch-fav {
    display: grid;
    border-radius: 5px;
    background: var(--color-float);
    box-shadow: 0 0 0 1.5px var(--color-float);
    z-index: calc(4 - var(--at));
  }

  .switch-fav + .switch-fav {
    margin-inline-start: -6px;
  }

  .switch-more {
    margin-inline-start: 5px;
    color: var(--color-faint);
    font-size: var(--text-label);
    font-variant-numeric: tabular-nums;
  }

  .switch-keys {
    color: var(--color-faint);
    font-size: var(--text-label);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.02em;
    opacity: 0;
  }

  .switcher[data-keys] .switch-keys {
    opacity: 1;
  }

  .switcher[data-keys] .switch-stack {
    opacity: 0;
  }

  /* The pencil takes the stack's place on approach: the stack fades out as it
     fades in, so a row at rest has no hole. */
  .switch-edit {
    position: absolute;
    inset-block: 0;
    inset-inline-end: 4px;
    display: grid;
    width: 24px;
    height: 24px;
    margin-block: auto;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    opacity: 0;
    place-items: center;
    pointer-events: none;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      background-color var(--motion-instant) var(--ease-out),
      color var(--motion-instant) var(--ease-out);
  }

  .switch-edit:hover,
  .switch-edit:focus-visible {
    outline: none;
    background: var(--row-pressed);
    color: var(--color-text);
    opacity: 1;
    pointer-events: auto;
  }

  .switch-row:is(:hover, :focus-within) .switch-edit {
    opacity: 1;
    pointer-events: auto;
  }

  .switch-row:is(:hover, :focus-within) .switch-stack {
    opacity: 0;
  }

  .switcher[data-keys] .switch-edit {
    opacity: 0;
    pointer-events: none;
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
    .switch-edit,
    .switch-row,
    .switch-tail > * {
      transition: none;
    }
  }
</style>
