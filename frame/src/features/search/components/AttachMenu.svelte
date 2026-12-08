<script lang="ts">
  import { PlusSignIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
  import type { MenuEntry } from "$shared/ui/Menu";
  import { ATTACH_ROWS, attachShown, type AttachKind } from "../lib/attach";
  import { ATTACH_GLYPH } from "./FieldChip.svelte";

  type MenuModule = typeof import("$shared/ui/Menu");

  let {
    offered,
    loadMenu,
    onattach,
  }: {
    offered: readonly AttachKind[];
    /** The menu's machinery, loaded on the first approach, as the engine's is. */
    loadMenu?: () => Promise<MenuModule>;
    onattach: (kind: AttachKind) => void;
  } = $props();

  const LABEL: Record<AttachKind, () => string> = {
    page: m.field_attach_page,
    pages: m.field_attach_pages,
    file: m.field_attach_file,
    note: m.field_attach_note,
    selection: m.field_attach_selection,
    task: m.field_attach_task,
  };

  let entries = $derived<MenuEntry[]>(
    ATTACH_ROWS.filter((kind) => attachShown(kind, offered)).map((kind) => ({
      kind: "item",
      id: kind,
      label: LABEL[kind](),
      icon: ATTACH_GLYPH[kind],
      // Tasks arrive with the next stage: named now, not yet offered.
      ...(kind === "task" ? { hint: m.field_soon(), disabled: true } : {}),
    })),
  );

  let open = $state(false);
  let MenuView = $state<MenuModule["default"] | null>(null);
  let loading: Promise<void> | null = null;
  function load(opening = false) {
    if (!loadMenu) return;
    loading ??= loadMenu()
      .then((module) => {
        MenuView = module.default;
      })
      .catch(() => {
        loading = null;
      });
    if (opening) void loading.then(() => (open = true));
  }
  function select(id: string) {
    const kind = ATTACH_ROWS.find((one) => one === id);
    if (kind && kind !== "task") onattach(kind);
  }
</script>

{#snippet plus()}<Icon icon={PlusSignIcon} size={16} strokeWidth={1.8} />{/snippet}

<span class="host">
  {#if MenuView}
    <MenuView
      label={m.field_attach()}
      {entries}
      triggerClass="field-attach"
      contentClass="attach-menu"
      returnFocus={() => false}
      onselect={select}
      bind:open
      trigger={plus}
    />
  {:else}
    <button
      type="button"
      class="field-attach"
      aria-label={m.field_attach()}
      aria-haspopup={loadMenu ? "menu" : undefined}
      onpointerenter={() => load()}
      onfocus={() => load()}
      onclick={() => load(true)}>{@render plus()}</button
    >
  {/if}
</span>

<style>
  .host {
    display: contents;
  }

  /* The field's leading slot: a quiet press target the size of a compact
     control, centred on the first line. */
  :global(.field-attach) {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 28px;
    block-size: 28px;
    margin-inline: -6px -4px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      color var(--motion-instant) var(--ease-smooth);
  }

  :global(.field-attach:hover),
  :global(.field-attach[data-state="open"]) {
    background: var(--color-fill);
    color: var(--color-text);
  }

  :global(.field-attach:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  :global(.attach-menu) {
    background: var(--color-float);
    box-shadow: var(--shadow-panel);
  }

  @media (prefers-reduced-motion: reduce) {
    :global(.field-attach) {
      transition: none;
    }
  }
</style>
