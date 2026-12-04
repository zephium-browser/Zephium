<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { Search01Icon } from "@hugeicons/core-free-icons";
  import { commands } from "$shared/ipc/bindings";
  import { keymap } from "$domain/keymap";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import { IS_MAC } from "$shared/platform";
  import Icon from "$shared/ui/Icon";

  const keys = $derived.by(() => {
    const accelerator =
      keymap.all().find((entry) => entry.id === "tab.new")?.accelerator ?? "CmdOrCtrl+T";
    return acceleratorKeys(accelerator, IS_MAC).join(IS_MAC ? "" : "+");
  });
  const open = () => void commands.runCommand("launcher.toggle").catch(() => {});
</script>

<!-- Where the address stands while a page is in front: the one way into the launcher. -->
<div class="search-row-slot">
  <button
    type="button"
    class="search-row"
    data-left-row
    aria-keyshortcuts={keys}
    aria-label={m.shell_search_row_label()}
    onclick={open}
  >
    <Icon icon={Search01Icon} size={15} strokeWidth={1.8} />
    <span class="words">{m.shell_search_row()}</span>
    <kbd>{keys}</kbd>
  </button>
</div>

<style>
  .search-row-slot {
    flex: none;
    padding-block-end: 8px;
  }

  .search-row {
    display: flex;
    align-items: center;
    gap: 8px;
    inline-size: 100%;
    block-size: 34px;
    padding-inline: 11px 10px;
    border: 0;
    border-radius: var(--radius-row);
    background: var(--color-address);
    box-shadow: var(--shadow-tile);
    color: var(--color-faint);
    font: inherit;
    font-size: var(--sidebar-row-text);
    text-align: start;
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .search-row:hover {
    background: var(--color-address-hover);
    color: var(--color-muted);
  }

  .search-row:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .words {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    color: var(--color-muted);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  kbd {
    flex: none;
    padding: 0;
    border: 0;
    background: none;
    box-shadow: none;
    color: var(--color-faint);
    font: inherit;
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.02em;
  }

  @media (prefers-reduced-motion: reduce) {
    .search-row {
      transition: none;
    }
  }
</style>
