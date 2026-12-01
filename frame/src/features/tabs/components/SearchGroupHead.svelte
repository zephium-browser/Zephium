<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { commands } from "$shared/ipc/bindings";
  import { settle } from "$domain/operations";
  import { Search01Icon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";

  let {
    search,
    text,
    motionKey,
    class: className = "",
  }: { search: string; text: string; motionKey?: string; class?: string } = $props();
</script>

<!-- A branch of the desk's outline: the search, with the pages found by it
     hanging under it. It takes nothing dropped on it; it shows the desk at
     that search, which native settles. -->
<li class={["search-head", className]} data-motion-key={motionKey}>
  <button
    type="button"
    aria-label={m.home_search_group({ text })}
    onclick={() => void settle(commands.homeFocusSearch(search))}
    ><span class="glyph" aria-hidden="true"><Icon icon={Search01Icon} size={14} /></span><span
      class="text"
      dir="auto">{text}</span
    ></button
  >
</li>

<style>
  .search-head {
    display: flex;
    margin-block-start: 4px;
  }

  .search-head:first-child {
    margin-block-start: 0;
  }

  button {
    display: flex;
    flex: 1;
    align-items: center;
    min-width: 0;
    gap: 10px;
    height: 30px;
    padding-inline: 9px 8px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-label-secondary);
    font: inherit;
    font-size: 12.5px;
    font-weight: 600;
    letter-spacing: -0.003em;
    text-align: start;
    cursor: default;
    transition:
      color var(--motion-fast) var(--ease-out),
      background-color var(--motion-fast) var(--ease-out);
  }

  button:hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .glyph {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 14px;
    color: var(--color-faint);
  }

  button:focus-visible {
    outline-offset: -2px;
  }

  /* The fade sits at the column's edge, so only words that reach it fade. */
  .text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    mask-image: var(--mask-fade-end);
  }

  .text:dir(rtl) {
    mask-image: var(--mask-fade-end-rtl);
  }

  @media (prefers-reduced-motion: reduce) {
    button {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) button {
    transition: none;
  }

  @media (forced-colors: active) {
    .text {
      mask-image: none;
    }
  }
</style>
