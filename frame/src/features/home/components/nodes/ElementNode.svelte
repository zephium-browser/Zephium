<script lang="ts">
  import { getContext, untrack } from "svelte";
  import {
    Calendar03Icon,
    Cancel01Icon,
    CheckListIcon,
    StickyNote03Icon,
    GridTableIcon,
  } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import * as m from "$shared/i18n/messages";
  import { homeTop, type HomeTop } from "../../lib/context";
  import type { HomeNode } from "../../lib/layout";
  import { nodeStop } from "../../lib/node";

  let { id, data }: { id: string; data: { item: Extract<HomeNode, { kind: "element" }> } } =
    $props();
  const top = getContext<HomeTop>(homeTop);
  const stop = nodeStop();
  const element = $derived(data.item.element);
  const GLYPH = {
    note: StickyNote03Icon,
    checklist: CheckListIcon,
    table: GridTableIcon,
    calendar: Calendar03Icon,
  } as const;
  const KIND = {
    note: m.work_block_note,
    checklist: m.work_block_checklist,
    table: m.work_block_table,
    calendar: m.work_block_calendar,
  } as const;
  const title = $derived(element.title.trim() || KIND[element.kind]());
  const sources = $derived(top.elements);
  // Loaded once: what it draws stays mounted while the desk around it changes.
  const view = $derived(sources?.view);
  const loading = $derived(view?.());
  // Typed into once, as it lands; drawn again later it is simply there.
  const fresh = untrack(() => !!top.elements && top.elements.fresh === element.resource);

  let card = $state<HTMLElement>();
  $effect(() => {
    const at = card;
    const key = element.element;
    if (!at) return;
    let frame = 0;
    const report = () => top.measure(key, at.offsetHeight);
    report();
    const observer = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(report);
    });
    observer.observe(at);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  });
  const detach = () => top.intent({ kind: "detach", element: element.element });
  function keys(event: KeyboardEvent) {
    if (event.key !== "Delete" && event.key !== "Backspace") return;
    event.preventDefault();
    event.stopPropagation();
    detach();
  }
</script>

<article
  bind:this={card}
  class="element"
  class:arrive={top.arrived(id)}
  data-element={element.element}
  data-kind={element.kind}
  aria-label={title}
  style:inline-size={`${data.item.box.width}px`}
>
  <header class="head">
    <div
      class="grip"
      role="button"
      tabindex="-1"
      aria-label={`${KIND[element.kind]()}: ${title}`}
      {@attach stop(`e:${element.element}`)}
      onkeydown={keys}
    >
      <span class="glyph" aria-hidden="true"
        ><Icon icon={GLYPH[element.kind]} size={15} strokeWidth={1.7} /></span
      >
      <span class="title" dir="auto">{title}</span>
    </div>
    <button
      type="button"
      class="off"
      aria-label={m.desk_element_remove({ title })}
      title={m.desk_tool_remove()}
      onclick={detach}><Icon icon={Cancel01Icon} size={13} strokeWidth={1.8} /></button
    >
  </header>
  <div class="body">
    {#if sources && loading}{#await loading then { default: Body }}<Body
          {element}
          owned={sources.owned}
          notes={sources.notes}
          {fresh}
        />{/await}{/if}
  </div>
</article>

<style>
  .element {
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    border-radius: var(--radius-card);
    background: var(--home-object);
    box-shadow: var(--shadow-home-object);
    color: var(--color-text);
  }

  .head {
    display: flex;
    align-items: center;
    block-size: 44px;
    padding-inline: 6px;
  }

  .grip {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    min-inline-size: 0;
    block-size: 32px;
    padding-inline: 10px;
    border-radius: var(--radius-control-compact);
    outline: none;
  }

  .glyph {
    display: grid;
    flex: none;
    color: var(--color-faint);
    place-items: center;
  }

  .title {
    overflow: hidden;
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .off {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 26px;
    block-size: 26px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-faint);
    opacity: 0;
    cursor: default;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .off:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .off:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
    opacity: 1;
  }

  .element:hover .off {
    opacity: 1;
  }

  .body {
    padding: 0 18px 18px;
  }

  @media (prefers-reduced-motion: reduce) {
    .off {
      transition: none;
    }
  }
</style>
