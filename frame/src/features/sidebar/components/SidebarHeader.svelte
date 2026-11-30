<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import {
    ArrowLeft02Icon,
    ArrowRight02Icon,
    EllipsisIcon,
    Refresh01Icon,
    SidebarLeftIcon,
  } from "@hugeicons/core-free-icons";
  import { tabs } from "$domain/tabs";
  import { deskLabel, desks } from "$domain/desks";
  import { blocker, siteMenuState } from "$domain/blocker";
  import { pageSite } from "$domain/site-data";
  import { extensions } from "$domain/extensions";
  import { webext } from "$domain/webext";
  import { uiCommands as ui } from "$domain/ui-commands";
  import { untrack } from "svelte";
  import { commands } from "$shared/ipc/bindings";
  import { IS_MAC, IS_WINDOWS } from "$shared/platform";
  import { fullscreen } from "$shared/lib/fullscreen.svelte";
  import IconButton from "$shared/ui/IconButton";
  import WindowControls from "$shared/ui/WindowControls";
  import type { Snippet } from "svelte";

  let {
    compact,
    ontoggle,
    pageControls = true,
    area,
    onexpand,
  }: {
    compact: boolean;
    ontoggle: () => void;
    /** Back, forward and reload act on a page; Work shows none. */
    pageControls?: boolean;
    /** The area switcher, which leads the row after the window's own controls. */
    area?: Snippet;
    /** Set when icons only is the person's own width: the way back to the full side. */
    onexpand?: () => void;
  } = $props();

  let active = $derived(tabs.activeTab());
  // A desk's page at the start of its history goes back to its desk, and stays open.
  let backDesk = $derived(
    active?.desk_id && !active.home && !active.can_go_back
      ? deskLabel(desks.all.find((desk) => desk.id === active?.desk_id) ?? null)
      : null,
  );
  // In fullscreen the lights are gone, and so is the room kept for them.
  let lights = $derived(IS_MAC && !fullscreen());

  // At rail width the extensions' buttons live in this menu; a popup chosen
  // there hangs from the button that opened it.
  let menuAnchor: DOMRect | null = null;
  function openSidebarMenu(event: MouseEvent) {
    const target = event.currentTarget;
    if (!(target instanceof HTMLButtonElement)) return;
    const anchor = target.getBoundingClientRect();
    menuAnchor = anchor;
    const { siteProtected, canHide } = siteMenuState(blocker.status());
    // A private window keeps nothing to clear, and only a web page has a site.
    const canClearData =
      tabs.profile()?.kind !== "incognito" &&
      (active?.content ?? "web") === "web" &&
      pageSite(active?.url) !== null;
    const listed = extensions
      .activeActions(tabs.profile()?.id ?? null, tabs.activeId())
      .map((action) => ({
        id: action.runtime.install_id,
        label: action.badge ? `${action.label} (${action.badge})` : action.label,
        icon: action.icon_rgba_base64,
        enabled: action.enabled,
      }));
    void commands.sidebarMenuPopup(
      anchor.left,
      anchor.bottom,
      siteProtected,
      canHide,
      canClearData,
      listed,
      webext.isAvailable(),
    );
  }

  // Back and Forward hold the pages behind and ahead; a held press or a right
  // click lists them in a native menu.
  function openHistoryMenu(forward: boolean, anchor: DOMRect) {
    const id = tabs.activeId();
    if (id) void commands.historyMenuPopup(id, forward, anchor.left, anchor.bottom);
  }

  let handledCommand = 0;
  $effect(() => {
    const command = ui.uiCommand();
    if (command.seq === 0 || command.seq === handledCommand) return;
    handledCommand = command.seq;
    if (!command.id.startsWith("extension.action=")) return;
    const id = command.id.slice("extension.action=".length);
    untrack(() => {
      const profile = tabs.profile()?.id ?? null;
      const tab = tabs.activeId();
      const action = extensions
        .activeActions(profile, tab)
        .find((candidate) => candidate.runtime.install_id === id);
      if (profile === null || tab === null || !action || !menuAnchor) return;
      void extensions.invoke(profile, tab, action, menuAnchor);
    });
  });
</script>

<!--
  macOS keeps AppKit's traffic lights through the overlay title bar, so the
  leading 52px of the top row belongs to the system, except in fullscreen,
  where AppKit hides them. Windows reveals native
  controls at the top-right edge. On Linux the controls are ours, and at rail width they move into the collapsed menu
  because three buttons cannot fit beside anything else.
-->
{#if compact}
  <!--
    The rail's head: which environment you are in, then the two controls that
    act on the column. At 56px two 26px buttons are exactly what fits on one
    line, and the rule below them says where the head ends.
  -->
  <header class="flex shrink-0 flex-col items-center gap-[3px]" aria-label={m.ui_navigation()}>
    {#if lights}
      <div style:height="var(--titlebar-height)" aria-hidden="true"></div>
    {:else if IS_MAC}
      <div style:height="8px" aria-hidden="true"></div>
    {/if}
    {#if onexpand}<IconButton
        icon={SidebarLeftIcon}
        label={m.sidebar_show_full()}
        size={15}
        buttonSize={26}
        onclick={onexpand}
      />{/if}
    <!-- Its menu acts on the page and the column's shape; Work has neither. -->
    {#if pageControls}<IconButton
        icon={EllipsisIcon}
        label={m.ui_sidebar_options()}
        size={15}
        buttonSize={26}
        haspopup
        onclick={openSidebarMenu}
      />{/if}
    <span class="mt-[6px] mb-[7px] h-px w-[22px] rounded-full bg-border" aria-hidden="true"></span>
  </header>
{:else}
  <!--
    One row: the window's own controls on macOS, the area the column holds, and
    the way to put the column away at its far end. On Windows the caption
    buttons stand at the window's other corner, so the area leads the row.
  -->
  <header
    class="sidebar-head"
    data-lights={lights || undefined}
    data-tauri-drag-region
    aria-label={m.ui_navigation()}
  >
    {#if area}<div class="head-area">{@render area()}</div>{/if}
    <span class="head-gap" data-tauri-drag-region aria-hidden="true"></span>
    {#if pageControls}<div class="head-page" role="group" aria-label={m.ui_navigation()}>
        <IconButton
          icon={ArrowLeft02Icon}
          label={backDesk ? m.left_back_to_desk({ desk: backDesk }) : m.ui_back()}
          shape="rounded"
          buttonSize={28}
          size={16}
          disabled={active?.can_go_back !== true && !backDesk}
          onclick={tabs.backActive}
          onmenu={(anchor) => openHistoryMenu(false, anchor)}
        />
        <IconButton
          icon={ArrowRight02Icon}
          label={m.ui_forward()}
          shape="rounded"
          buttonSize={28}
          size={16}
          disabled={active?.can_go_forward !== true}
          onclick={tabs.forwardActive}
          onmenu={(anchor) => openHistoryMenu(true, anchor)}
        />
        <IconButton
          icon={Refresh01Icon}
          label={m.ui_reload()}
          shape="rounded"
          buttonSize={28}
          size={16}
          disabled={!active?.url}
          onclick={tabs.reloadActive}
        />
      </div>{/if}
    <IconButton
      icon={SidebarLeftIcon}
      label={m.ui_compact_mode()}
      shape="rounded"
      buttonSize={28}
      size={16}
      onclick={ontoggle}
    />

    {#if !IS_MAC && !IS_WINDOWS}
      <WindowControls />
    {/if}
  </header>
{/if}

<style>
  .sidebar-head {
    position: relative;
    z-index: 31;
    display: flex;
    flex-shrink: 0;
    align-items: center;
    gap: 2px;
    block-size: var(--titlebar-height);
    padding-inline: 6px;
    container: head / inline-size;
  }

  /* macOS keeps the leading room for AppKit's lights, which sit on the row. */
  .sidebar-head[data-lights] {
    padding-inline-start: var(--traffic-light-inset);
  }

  .head-area {
    display: flex;
    min-inline-size: 0;
  }

  .head-gap {
    flex: 1;
    align-self: stretch;
    min-inline-size: 4px;
  }

  .head-page {
    display: flex;
    flex: none;
    align-items: center;
    gap: 1px;
  }

  /* Narrow, a page's controls keep their room and the area keeps its mark. */
  @container head (inline-size < 250px) {
    .sidebar-head:has(.head-page) .head-area :global(.space-name) {
      display: none;
    }
  }
</style>
