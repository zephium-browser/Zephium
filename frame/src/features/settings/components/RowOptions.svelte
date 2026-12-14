<script lang="ts">
  import MoreHorizontalIcon from "@hugeicons/core-free-icons/MoreHorizontalIcon";
  import Refresh01Icon from "@hugeicons/core-free-icons/Refresh01Icon";
  import { tick } from "svelte";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
  import type { MenuEntry } from "$shared/ui/Menu";

  let {
    label,
    entries,
    onselect,
  }: { label: string; entries: MenuEntry[]; onselect: (id: string) => void } = $props();

  let host: HTMLSpanElement;
  let menu = $state.raw(import("$shared/ui/Menu"));

  async function restoreFocus() {
    await tick();
    if (host && document.activeElement === host) {
      host.querySelector("button")?.focus({ preventScroll: true });
    }
  }

  function retry() {
    // Keep keyboard focus here while the retry button is replaced.
    if (host.contains(document.activeElement)) host.focus({ preventScroll: true });
    menu = import("$shared/ui/Menu");
    void menu.then(restoreFocus, restoreFocus);
  }
</script>

{#snippet trigger()}<Icon icon={MoreHorizontalIcon} size={16} />{/snippet}

<span bind:this={host} tabindex="-1">
  {#await menu}
    <button type="button" class="settings-row-more" aria-label={label} aria-busy="true" disabled>
      {@render trigger()}
    </button>
  {:then { default: Menu }}
    <Menu {label} {entries} {onselect} {trigger} triggerClass="settings-row-more" align="end" />
  {:catch}
    <button
      type="button"
      class="settings-row-more"
      title={m.surface_retry()}
      aria-label={`${label} · ${m.surface_retry()}`}
      onclick={retry}
    >
      <Icon icon={Refresh01Icon} size={16} />
    </button>
  {/await}
</span>

<style>
  span :global(.settings-row-more) {
    display: grid;
    inline-size: 28px;
    block-size: 28px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-muted);
    place-items: center;
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  span :global(.settings-row-more:hover),
  span :global(.settings-row-more[data-state="open"]) {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  span:focus-visible,
  span :global(.settings-row-more:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: 1px;
  }
</style>
