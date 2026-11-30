<script lang="ts">
  import "../AreaGlyph/area-hue.css";
  import * as m from "$shared/i18n/messages";
  import AreaGlyph from "../AreaGlyph/AreaGlyph.svelte";
  import { AREA_COLORS, AREA_SYMBOLS, type AreaIcon } from "../AreaGlyph/area-look";

  let {
    icon,
    color,
    label,
    letter,
    onicon,
    oncolor,
  }: {
    icon: AreaIcon | null;
    color: number;
    /** Names the picker for assistive technology. */
    label: string;
    /** The letter the area's tile carries when it has no mark. */
    letter: string;
    onicon: (icon: AreaIcon | null) => void;
    oncolor: (color: number) => void;
  } = $props();

  const hues = Array.from({ length: AREA_COLORS }, (_, hue) => hue);
  const uid = $props.id();

  /** Arrows move the choice inside each group, as a radio group does. */
  function arrows(event: KeyboardEvent, count: number, at: number, pick: (index: number) => void) {
    const rtl = getComputedStyle(event.currentTarget as Element).direction === "rtl";
    const forward = rtl ? "ArrowLeft" : "ArrowRight";
    const back = rtl ? "ArrowRight" : "ArrowLeft";
    const step =
      event.key === forward || event.key === "ArrowDown"
        ? 1
        : event.key === back || event.key === "ArrowUp"
          ? -1
          : 0;
    if (!step) return;
    event.preventDefault();
    const next = (at + step + count) % count;
    pick(next);
    const group = (event.currentTarget as HTMLElement).closest('[role="radiogroup"]');
    requestAnimationFrame(() =>
      group?.querySelector<HTMLElement>('[aria-checked="true"]')?.focus(),
    );
  }

  const symbolAt = $derived(icon?.kind === "symbol" ? icon.index + 1 : 0);
</script>

<!-- A mark and a hue, as an area's editor offers them: the first mark is the
     plain tile with the area's letter. -->
<div class="glyph-picker" aria-label={label} role="group" data-space-hue={color}>
  <div class="symbols" role="radiogroup" aria-labelledby={`${uid}-icon`}>
    <span id={`${uid}-icon`} class="sr-only">{m.space_icon()}</span>
    {#each [null, ...AREA_SYMBOLS.map((_, index) => index)] as index, at (at)}
      {@const checked = at === symbolAt}
      <button
        type="button"
        role="radio"
        class="symbol"
        aria-checked={checked}
        tabindex={checked ? 0 : -1}
        aria-label={index === null
          ? m.space_icon_none()
          : m.space_symbol({ index: String(index + 1) })}
        onclick={() => onicon(index === null ? null : { kind: "symbol", index })}
        onkeydown={(event) =>
          arrows(event, AREA_SYMBOLS.length + 1, symbolAt, (next) =>
            onicon(next === 0 ? null : { kind: "symbol", index: next - 1 }),
          )}
        ><AreaGlyph
          icon={index === null ? null : { kind: "symbol", index }}
          color={checked ? color : 0}
          size={15}
          tile={index === null ? letter : undefined}
        /></button
      >
    {/each}
  </div>
  <div class="colors" role="radiogroup" aria-labelledby={`${uid}-color`}>
    <span id={`${uid}-color`} class="sr-only">{m.space_color()}</span>
    {#each hues as hue (hue)}
      <button
        type="button"
        role="radio"
        class="color"
        data-space-hue={hue}
        aria-checked={color === hue}
        tabindex={color === hue ? 0 : -1}
        aria-label={m.space_color_index({ index: String(hue + 1) })}
        onclick={() => oncolor(hue)}
        onkeydown={(event) => arrows(event, AREA_COLORS, color, oncolor)}
      ></button>
    {/each}
  </div>
</div>

<style>
  .glyph-picker {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .symbols {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    gap: 2px;
  }

  .symbol {
    display: grid;
    block-size: 26px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-muted);
    cursor: default;
    place-items: center;
    transition: background-color var(--motion-instant) var(--ease-out);
  }

  .symbol:hover {
    background: var(--row-hover);
  }

  .symbol:focus-visible {
    outline-offset: -2px;
  }

  .symbol[aria-checked="true"] {
    background: var(--row-active);
  }

  .colors {
    display: flex;
    justify-content: space-between;
    gap: 4px;
    padding-inline: 4px;
  }

  .color {
    flex: 0 1 14px;
    min-inline-size: 10px;
    aspect-ratio: 1;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: var(--space-hue);
    cursor: default;
    outline: 1.5px solid transparent;
    outline-offset: 2px;
    transition:
      scale var(--motion-fast) var(--ease-spring),
      outline-color var(--motion-fast) var(--ease-out);
  }

  .color[data-space-hue="0"] {
    background: var(--avatar-0-top);
  }

  .color:hover {
    scale: 1.12;
  }

  .color[aria-checked="true"] {
    outline-color: var(--space-hue);
  }

  .color[data-space-hue="0"][aria-checked="true"] {
    outline-color: var(--avatar-0-top);
  }

  .color:focus-visible {
    outline-color: var(--color-text);
  }

  @media (prefers-reduced-motion: reduce) {
    .symbol,
    .color {
      transition: none;
    }

    .color:hover {
      scale: none;
    }
  }

  @media (forced-colors: active) {
    .symbol[aria-checked="true"],
    .color[aria-checked="true"] {
      outline: 2px solid Highlight;
    }
  }
</style>
