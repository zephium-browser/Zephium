<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { commands } from "$shared/ipc/bindings";
  import { keymap } from "$domain/keymap";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import { IS_MAC } from "$shared/platform";
  import { DESK_MARK } from "$shared/ui/AreaGlyph";
  import Icon from "$shared/ui/Icon";

  let { name }: { name: string } = $props();

  const keys = $derived.by(() => {
    const accelerator =
      keymap.all().find((entry) => entry.id === "tab.new")?.accelerator ?? "CmdOrCtrl+T";
    return acceleratorKeys(accelerator, IS_MAC).join(IS_MAC ? "" : "+");
  });
  const open = () => void commands.runCommand("launcher.toggle").catch(() => {});
</script>

<!-- Where the address stands on a page: on a desk, the desk's name, and the way into the launcher. -->
<div class="desk-name-slot">
  <button
    type="button"
    class="desk-name"
    data-left-row
    aria-keyshortcuts={keys}
    aria-label={`${name}. ${m.shell_search_row_label()}`}
    onclick={open}
  >
    <Icon icon={DESK_MARK} size={15} />
    <span class="words" dir="auto">{name}</span>
    <kbd>{keys}</kbd>
  </button>
</div>

<style>
  .desk-name-slot {
    flex: none;
    padding-block-end: 8px;
  }

  .desk-name {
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

  .desk-name:hover {
    background: var(--color-address-hover);
    color: var(--color-muted);
  }

  .desk-name:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .words {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    color: var(--color-text);
    font-weight: 550;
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
    .desk-name {
      transition: none;
    }
  }
</style>
