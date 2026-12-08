<script lang="ts">
  import { isComposing } from "$shared/lib/keyboard";
  import { on } from "svelte/events";
  import * as m from "$shared/i18n/messages";
  import { deskRefusalText, type DeskCard } from "$domain/desks";
  import type { Shelf } from "../lib/desk-shelf.svelte";
  import { deskGoes } from "../lib/desk-words";

  let {
    shelf,
    at,
    desk,
    label = "",
    onescape,
  }: {
    shelf: Shelf;
    /** The row the note stands under: a desk's id, or "new". */
    at: string;
    desk?: DeskCard;
    label?: string;
    onescape: () => void;
  } = $props();

  const asking = $derived(
    desk && shelf.asking?.kind === "desk" && shelf.asking.id === desk.id ? shelf.asking : null,
  );
  const said = $derived(shelf.trouble?.at === at ? shelf.trouble : null);

  function escape(event: KeyboardEvent) {
    if (event.key !== "Escape" || isComposing(event)) return;
    event.preventDefault();
    event.stopPropagation();
    if (shelf.asking) shelf.keep();
    else shelf.dismiss();
    onescape();
  }
  const keys = (node: HTMLElement) => on(node, "keydown", escape);
  const ready = (node: HTMLElement) => node.focus();
</script>

<!-- Rarely drawn, so it loads only when native has something to ask or refuse. -->
{#if desk && asking}<li
    class="card"
    role="group"
    aria-label={m.desk_delete_ask({ name: label })}
    {@attach keys}
  >
    <p class="card-title">{m.desk_delete_this()}</p>
    <p>{deskGoes(desk, asking.unreadable)}</p>
    <div class="actions">
      <button type="button" class="quiet" {@attach ready} onclick={() => shelf.keep()}
        >{m.desk_delete_keep()}</button
      >
      <button type="button" class="danger" onclick={() => void shelf.confirm()}
        >{m.desk_delete_confirm()}</button
      >
    </div>
  </li>{/if}{#if said}<li class="card" role="status" {@attach keys}>
    <p>{deskRefusalText[said.refusal]()}</p>
    <div class="actions">
      <button
        type="button"
        class="quiet"
        {@attach ready}
        onclick={() => {
          const again = said.again;
          shelf.dismiss();
          again?.();
        }}
        >{!said.again
          ? m.desk_dismiss()
          : said.refusal === "changed" || said.refusal === "running"
            ? m.desk_ask_again()
            : m.desk_try_again()}</button
      >
    </div>
  </li>{/if}

<style>
  .card {
    display: grid;
    gap: 6px;
    padding: 8px 10px;
    border-radius: var(--radius-row);
    background: var(--row-hover);
  }

  p {
    margin: 0;
    color: var(--color-muted);
    font-size: 12px;
    line-height: 16px;
  }

  .card-title {
    color: var(--color-text);
    font-weight: 600;
  }

  .actions {
    display: flex;
    gap: 4px;
  }

  .quiet,
  .danger {
    flex: none;
    block-size: 24px;
    padding-inline: 10px;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: var(--row-hover);
    color: var(--color-label-secondary);
    font: inherit;
    font-size: 12px;
    font-weight: 500;
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .quiet:hover {
    background: var(--row-active);
    color: var(--color-text);
  }

  .danger {
    background: color-mix(in oklab, var(--color-danger) 16%, transparent);
    color: var(--color-danger);
  }

  .danger:hover {
    background: color-mix(in oklab, var(--color-danger) 24%, transparent);
  }

  @media (prefers-reduced-motion: reduce) {
    .quiet,
    .danger {
      transition: none;
    }
  }
</style>
