<script lang="ts" module>
  import {
    BrowserIcon,
    CheckListIcon,
    File01Icon,
    Note01Icon,
    TextSelectionIcon,
  } from "@hugeicons/core-free-icons";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import type { AttachKind } from "../lib/attach";

  export const ATTACH_GLYPH: Record<AttachKind, IconSvgElement> = {
    page: BrowserIcon,
    pages: BrowserIcon,
    file: File01Icon,
    note: Note01Icon,
    selection: TextSelectionIcon,
    task: CheckListIcon,
  };
</script>

<script lang="ts">
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
  import FavIcon from "$shared/ui/FavIcon";
  import type { FieldChipItem } from "../lib/attach";

  let { chip, onremove }: { chip: FieldChipItem; onremove: () => void } = $props();
</script>

<!-- One thing going with the request: its mark and one line of its name.
     The cross stands in for the mark under the pointer, so the chip never
     widens to make room for it. -->
<span class="chip" data-kind={chip.kind}>
  <span class="mark" aria-hidden="true">
    {#if chip.site?.image}<FavIcon
        image={chip.site.image}
        tone={chip.site.tone}
        size={14}
        lit
        fallback={ATTACH_GLYPH[chip.kind]}
      />{:else}<Icon icon={ATTACH_GLYPH[chip.kind]} size={14} />{/if}
  </span>
  <span class="label" dir="auto">{chip.label}</span>
  <button
    type="button"
    class="remove"
    aria-label={m.field_remove({ name: chip.label })}
    onpointerdown={(event) => event.preventDefault()}
    onclick={onremove}><Icon icon={Cancel01Icon} size={12} strokeWidth={2} /></button
  >
</span>

<style>
  .chip {
    position: relative;
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 6px;
    box-sizing: border-box;
    max-inline-size: 180px;
    block-size: 24px;
    padding-inline: 7px 9px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 16px;
  }

  .mark {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 14px;
    block-size: 14px;
    transition: opacity var(--motion-instant) var(--ease-out);
  }

  .label {
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* The cross takes the mark's place, so nothing moves when it shows. */
  .remove {
    position: absolute;
    inset-block: 0;
    inset-inline-start: 4px;
    display: grid;
    place-items: center;
    inline-size: 20px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-swatch);
    background: transparent;
    color: var(--color-text);
    opacity: 0;
    cursor: default;
    transition: opacity var(--motion-instant) var(--ease-out);
  }

  .chip:hover .remove,
  .chip .remove:focus-visible {
    opacity: 1;
  }

  .chip:hover .mark,
  .chip:has(.remove:focus-visible) .mark {
    opacity: 0;
  }

  .chip .remove:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 0;
  }

  @media (prefers-reduced-motion: reduce) {
    .mark,
    .remove {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) :is(.chip .mark, .chip .remove) {
    transition: none;
  }

  @media (forced-colors: active) {
    .chip {
      border: 1px solid CanvasText;
    }
  }
</style>
