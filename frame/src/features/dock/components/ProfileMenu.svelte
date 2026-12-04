<script lang="ts" module>
  type MenuView = typeof import("$shared/ui/Menu").default;
  // The menu's code loads with the first reach for it, not with the window.
  let loadedMenu: MenuView | null = null;
</script>

<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { onMount } from "svelte";
  import {
    Bookmark02Icon,
    BubbleChatIcon,
    CloudIcon,
    HistoryIcon,
    IncognitoIcon,
    Mic01Icon,
    Settings02Icon,
    UserIcon,
  } from "@hugeicons/core-free-icons";
  import { commands } from "$shared/ipc/bindings";
  import * as tools from "$session/tools.svelte";
  import { OUTSIDE_POINTER_DOWN, raiseChrome } from "$session/chrome-raise";
  import { accountFoot, accountSession } from "$domain/account";
  import { keymap } from "$domain/keymap";
  import { preferences } from "$domain/preferences";
  import { profiles } from "$domain/profiles";
  import { surface as browserPage } from "$domain/surface";
  import { tabs } from "$domain/tabs";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import { duration } from "$shared/lib/motion";
  import { IS_MAC } from "$shared/platform";
  import Icon from "$shared/ui/Icon";
  import type { MenuEntry } from "$shared/ui/Menu";
  import ProfileAvatar from "$shared/ui/ProfileAvatar";

  let {
    prepare,
  }: {
    /** Warms what the menu's choices open, so Settings arrives drawn. */
    prepare?: () => void;
  } = $props();

  onMount(() => {
    void profiles.retain();
    void accountSession.retain();
    return () => {
      profiles.release();
      accountSession.release();
    };
  });

  const name = $derived(tabs.profile()?.name ?? profiles.current()?.name ?? "");
  const privately = $derived(profiles.inPrivate() || tabs.profile()?.kind === "incognito");
  const others = $derived(privately ? [] : profiles.others());
  const aside = $derived(profiles.privateAside());
  const foot = accountFoot({ private: () => privately });
  const spaces = $derived(privately ? [] : tabs.spaces());

  const menuLabel = $derived(name ? `${m.dock_tools()} — ${name}` : m.dock_tools());

  const keysFor = (command: string) => {
    const accelerator = keymap.all().find((entry) => entry.id === command)?.accelerator;
    return accelerator ? acceleratorKeys(accelerator, IS_MAC).join(IS_MAC ? "" : "+") : undefined;
  };

  const entries = $derived.by((): MenuEntry[] => {
    const list: MenuEntry[] = [];
    if (privately) list.push({ kind: "heading", label: m.tool_private() });
    else {
      list.push({ kind: "item", id: "profile", label: name, mark: face });
      for (const other of others)
        list.push({ kind: "item", id: `profile:${other.id}`, label: other.name, icon: UserIcon });
    }
    if (spaces.length > 1) {
      list.push({ kind: "separator" }, { kind: "heading", label: m.space_switcher() });
      for (const space of spaces)
        list.push({
          kind: "item",
          id: `space:${space.id}`,
          label: space.name,
          checked: space.id === tabs.activeSpaceId(),
        });
    }
    list.push({ kind: "separator" });
    if (!privately) {
      list.push(
        { kind: "item", id: "voice", label: m.shell_voice(), icon: Mic01Icon, hint: m.shell_new() },
        { kind: "item", id: "cloud", label: m.shell_cloud(), icon: CloudIcon },
        { kind: "separator" },
      );
    }
    if (preferences.aiEnabled() && !privately)
      list.push({
        kind: "item",
        id: "tool:ai",
        label: m.tool_ai_chat(),
        icon: BubbleChatIcon,
        hint: keysFor("tool.ai"),
      });
    list.push(
      {
        kind: "item",
        id: "tool:history",
        label: m.menu_history(),
        icon: HistoryIcon,
        hint: keysFor("tool.history"),
      },
      {
        kind: "item",
        id: "tool:bookmarks",
        label: m.tool_bookmarks(),
        icon: Bookmark02Icon,
        hint: keysFor("tool.bookmarks"),
      },
    );
    if (!privately)
      list.push({
        kind: "item",
        id: "private",
        label: aside ? m.private_return() : m.tool_private_window(),
        icon: IncognitoIcon,
        hint: keysFor("window.newPrivate"),
      });
    list.push(
      { kind: "separator" },
      {
        kind: "item",
        id: "settings",
        label: m.command_browser_settings(),
        icon: Settings02Icon,
        hint: keysFor("browser.settings"),
      },
    );
    return list;
  });

  // A secondary click keeps the native menu: new tab, split view and the rest.
  function nativeMenu(event: MouseEvent) {
    event.preventDefault();
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    void commands.toolsMenuPopup(rect.left, rect.top).catch(() => {});
  }

  let Menu = $state.raw<MenuView | null>(loadedMenu);
  const loadMenu = () =>
    import("$shared/ui/Menu").then((module) => (Menu = loadedMenu = module.default));
  const warm = () => void loadMenu().catch(() => {});
  async function openFirst() {
    try {
      await loadMenu();
      open = true;
      changed(true);
    } catch {
      // Without its code the menu stays shut; the next press tries again.
    }
  }

  let host = $state<HTMLElement>();
  const run = (id: string) => void commands.runCommand(id).catch(() => {});
  function choose(id: string) {
    const opener = host?.querySelector<HTMLElement>(".profile-case") ?? null;
    if (id === "profile") run("settings.profiles");
    else if (id.startsWith("profile:")) void profiles.switchTo(id.slice(8));
    else if (id.startsWith("space:")) {
      const space = id.slice(6);
      if (space !== tabs.activeSpaceId()) void tabs.switchSpace(space);
    } else if (id.startsWith("tool:")) tools.open(id.slice(5) as tools.ToolKind, { opener });
    else if (id === "voice") run("settings.voice");
    else if (id === "cloud") run("settings.cloud");
    else if (id === "private") run("window.newPrivate");
    else if (id === "settings") run("browser.settings");
  }

  // The menu spills past the column over the page: the chrome rises over the
  // page for as long as it is open.
  const overPage = $derived(
    browserPage.currentPage() === null &&
      !!tabs.activeTab()?.url &&
      !(tabs.homeOn() && !!tabs.activeTab()?.home),
  );
  let open = $state(false);
  let raised = false;
  let lowering: ReturnType<typeof setTimeout> | undefined;
  function changed(next: boolean) {
    clearTimeout(lowering);
    if (next) {
      prepare?.();
      if (!overPage) return;
      requestAnimationFrame(() =>
        requestAnimationFrame(() => {
          const menu = document.querySelector<HTMLElement>(".profile-menu");
          const column = host?.closest(".browser-sidebar")?.getBoundingClientRect();
          if (!open || !menu || !column) return;
          const rect = menu.getBoundingClientRect();
          if (rect.right <= column.right) return;
          raised = true;
          void raiseChrome(rect, "tool_panel");
        }),
      );
      return;
    }
    if (!raised) return;
    lowering = setTimeout(() => {
      raised = false;
      void raiseChrome(null, "tool_panel");
    }, duration("fast"));
  }
  $effect(() => {
    // Windows' input shield takes the press beside the raised menu.
    const shielded = (event: Event) => {
      if (raised && event instanceof CustomEvent && event.detail === "tool_panel") open = false;
    };
    window.addEventListener(OUTSIDE_POINTER_DOWN, shielded);
    return () => {
      window.removeEventListener(OUTSIDE_POINTER_DOWN, shielded);
      clearTimeout(lowering);
      if (raised) void raiseChrome(null, "tool_panel");
    };
  });
</script>

{#snippet you()}{#if privately}<Icon
      icon={IncognitoIcon}
      size={17}
      strokeWidth={1.7}
    />{:else if foot.face}<ProfileAvatar view={foot.face} size={30} />{:else}<Icon
      icon={UserIcon}
      size={17}
      strokeWidth={1.7}
    />{/if}{/snippet}

{#snippet face()}{#if foot.face}<ProfileAvatar view={foot.face} size={18} />{:else}<Icon
      icon={UserIcon}
      size={15}
    />{/if}{/snippet}

<!-- You, at the foot of the toolbar: everything about you opens from here. -->
<div bind:this={host} class="profile" data-morph="profile" oncontextmenu={nativeMenu} role="none">
  {#if Menu}<Menu
      label={menuLabel}
      {entries}
      side="right"
      align="end"
      triggerClass="profile-case"
      contentClass="profile-menu"
      bind:open
      onopenchange={changed}
      onselect={choose}
    >
      {#snippet trigger()}{@render you()}{/snippet}
    </Menu>{:else}<button
      type="button"
      class="profile-case"
      aria-label={menuLabel}
      aria-haspopup="menu"
      onpointerenter={warm}
      onfocus={warm}
      onclick={() => void openFirst()}>{@render you()}</button
    >{/if}
</div>

<style>
  .profile {
    display: grid;
    flex: none;
    place-items: center;
  }

  .profile :global(.profile-case) {
    position: relative;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--row-active);
    color: var(--color-label-secondary);
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out),
      scale var(--motion-slow) var(--ease-spring);
  }

  .profile :global(.profile-case:hover),
  .profile :global(.profile-case[data-state="open"]) {
    background: var(--row-pressed);
    color: var(--color-text);
  }

  .profile :global(.profile-case:active) {
    scale: 0.94;
    transition-duration: var(--motion-instant);
  }

  .profile :global(.profile-case:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  .profile :global(.profile-case .profile-avatar) {
    pointer-events: none;
  }

  /* It lies over the sidebar's own text: solid, so nothing under it reads. */
  :global(.ui-menu.profile-menu) {
    min-inline-size: 240px;
    background: var(--color-float);
    backdrop-filter: none;
  }
</style>
