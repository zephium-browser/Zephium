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
    Tick02Icon,
    UserCircleIcon,
    UserIcon,
  } from "@hugeicons/core-free-icons";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import { commands } from "$shared/ipc/bindings";
  import * as tools from "$session/tools.svelte";
  import { OUTSIDE_POINTER_DOWN, raiseChrome } from "$session/chrome-raise";
  import { accountFoot, accountSession } from "$domain/account";
  import { keymap } from "$domain/keymap";
  import { preferences } from "$domain/preferences";
  import { drawn, profiles } from "$domain/profiles";
  import { surface as browserPage } from "$domain/surface";
  import { tabs } from "$domain/tabs";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import { duration } from "$shared/lib/motion";
  import { IS_MAC } from "$shared/platform";
  import Disclosure from "$shared/ui/Disclosure";
  import Icon from "$shared/ui/Icon";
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
  const privateLabel = $derived(aside ? m.private_return() : m.tool_private_window());
  const foot = accountFoot({ private: () => privately });
  const spaces = $derived(privately ? [] : tabs.spaces());
  const account = $derived(foot.available && !privately);
  const menuLabel = $derived(name ? `${m.dock_tools()} — ${name}` : m.dock_tools());

  type Row = { id: string; icon: IconSvgElement; label: string; keys?: string; checked?: boolean };

  const keysFor = (command: string) => {
    const accelerator = keymap.all().find((entry) => entry.id === command)?.accelerator;
    return accelerator ? acceleratorKeys(accelerator, IS_MAC).join(IS_MAC ? "" : "+") : undefined;
  };
  const privateKeys = $derived(keysFor("window.newPrivate"));

  const places = $derived<Row[]>([
    ...(preferences.aiEnabled() && !privately
      ? [{ id: "tool:ai", icon: BubbleChatIcon, label: m.tool_ai_chat(), keys: keysFor("tool.ai") }]
      : []),
    {
      id: "tool:history",
      icon: HistoryIcon,
      label: m.menu_history(),
      keys: keysFor("tool.history"),
    },
    {
      id: "tool:bookmarks",
      icon: Bookmark02Icon,
      label: m.tool_bookmarks(),
      keys: keysFor("tool.bookmarks"),
    },
    ...(privately
      ? []
      : [
          { id: "voice", icon: Mic01Icon, label: m.shell_voice(), keys: m.shell_new() },
          { id: "cloud", icon: CloudIcon, label: m.shell_cloud() },
        ]),
  ]);
  const spaceRows = $derived<Row[]>(
    spaces.length > 1
      ? spaces.map((space) => ({
          id: `space:${space.id}`,
          icon: Tick02Icon,
          label: space.name,
          checked: space.id === tabs.activeSpaceId(),
        }))
      : [],
  );
  // Rows settle in nearest the button first, so each counts from the foot:
  // Settings, the places, the spaces, who you are, then the account.
  const PLACES_STEP = 1;
  const spacesStep = $derived(PLACES_STEP + places.length);
  const headStep = $derived(spacesStep + spaceRows.length + (spaceRows.length > 0 ? 1 : 0));
  const accountStep = $derived(headStep + 1);

  // The account's card comes after launch; the menu is never opened before it lands.
  const summary = import("$shared/ui/AccountSummary");
  const run = (id: string) => void commands.runCommand(id).catch(() => {});
  let host = $state<HTMLElement>();
  function choose(id: string) {
    const opener = host?.querySelector<HTMLElement>(".profile-case") ?? null;
    if (id.startsWith("space:")) {
      const space = id.slice(6);
      if (space !== tabs.activeSpaceId()) void tabs.switchSpace(space);
    } else if (id.startsWith("tool:")) tools.open(id.slice(5) as tools.ToolKind, { opener });
    else if (id === "voice") run("settings.voice");
    else if (id === "cloud") run("settings.cloud");
    else if (id === "settings") run("browser.settings");
  }

  // A secondary click keeps the native menu: new tab, split view and the rest.
  function nativeMenu(event: MouseEvent) {
    event.preventDefault();
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    void commands.toolsMenuPopup(rect.left, rect.top).catch(() => {});
  }

  // The stack opens beside the column, over the page: the chrome rises over the
  // page for as long as it is open.
  const overPage = $derived(
    browserPage.currentPage() === null &&
      !!tabs.activeTab()?.url &&
      !(tabs.homeOn() && !!tabs.activeTab()?.home),
  );
  let open = false;
  let raised = false;
  let lowering: ReturnType<typeof setTimeout> | undefined;
  function opened() {
    open = true;
    clearTimeout(lowering);
    prepare?.();
    if (!overPage) return;
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        const stack = host?.querySelector<HTMLElement>(".profile-stack");
        const column = host?.closest(".browser-sidebar")?.getBoundingClientRect();
        if (!open || !stack || !column) return;
        const rect = stack.getBoundingClientRect();
        if (rect.right <= column.right) return;
        raised = true;
        void raiseChrome(rect, "tool_panel");
      }),
    );
  }
  function closed() {
    open = false;
    if (!raised) return;
    clearTimeout(lowering);
    lowering = setTimeout(() => {
      raised = false;
      void raiseChrome(null, "tool_panel");
    }, duration("fast"));
  }
  $effect(() => {
    // Windows' input shield takes the press beside the raised stack; it closes
    // the stack as any press outside it does.
    const shielded = (event: Event) => {
      if (raised && open && event instanceof CustomEvent && event.detail === "tool_panel")
        document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    };
    window.addEventListener(OUTSIDE_POINTER_DOWN, shielded);
    return () => {
      window.removeEventListener(OUTSIDE_POINTER_DOWN, shielded);
      clearTimeout(lowering);
      if (raised) void raiseChrome(null, "tool_panel");
    };
  });
</script>

{#snippet you(size: number)}{#if privately}<Icon
      icon={IncognitoIcon}
      size={Math.round(size * 0.56)}
      strokeWidth={1.7}
    />{:else if foot.face}<ProfileAvatar view={foot.face} {size} />{:else}<span
      class="plain"
      style:--size={`${size}px`}
      aria-hidden="true"
      ><Icon icon={UserIcon} size={Math.round(size * 0.56)} strokeWidth={1.8} /></span
    >{/if}{/snippet}

{#snippet row(entry: Row, step: number)}
  <button
    type="button"
    role={entry.checked === undefined ? "menuitem" : "menuitemradio"}
    aria-checked={entry.checked}
    class="ui-menu-item stack-row"
    style:--step={step}
    onclick={() => choose(entry.id)}
  >
    <span class="ui-menu-icon"
      >{#if entry.checked === undefined || entry.checked}<Icon
          icon={entry.icon}
          size={16}
        />{/if}</span
    >
    <span class="label">{entry.label}</span>
    {#if entry.keys}<span class="keys">{entry.keys}</span>{/if}
  </button>
{/snippet}

<!--
  You, at the foot of the toolbar. A press opens the stack beside the button,
  rising from it, nearest row first: your account, who you browse as and who
  else you could be, the spaces, the places you keep, and Settings last.
-->
<div bind:this={host} class="profile" data-morph="profile" oncontextmenu={nativeMenu} role="none">
  <Disclosure
    label={menuLabel}
    triggerTitle={menuLabel}
    menu
    triggerClass="profile-case"
    panelClass="profile-stack sidebar-softens"
    onopen={opened}
    onclose={closed}
  >
    {#snippet trigger()}{@render you(30)}{/snippet}
    {#if account}
      {#if foot.signedIn}<button
          type="button"
          role="menuitem"
          class="ui-menu-item account"
          style:--step={accountStep}
          aria-label={`${m.account_menu()} — ${foot.email ?? ""}`}
          onclick={() => run("settings.account")}
          >{#await summary then { default: AccountSummary }}<AccountSummary
              email={foot.email}
              initials={foot.initials}
              avatar={foot.avatar}
              plan={foot.plan}
              used={foot.used}
              metered={foot.metered}
              tone={foot.tone}
            />{/await}</button
        >{:else}<button
          type="button"
          role="menuitem"
          class="ui-menu-item stack-row"
          style:--step={accountStep}
          onclick={() => run("settings.account")}
          ><span class="ui-menu-icon"><Icon icon={UserCircleIcon} size={16} /></span><span
            class="label">{m.settings_sign_in()}</span
          ></button
        >{/if}
      <div class="rule" role="separator"></div>
    {/if}
    {#if privately}<div class="heading" role="presentation" style:--step={headStep}>
        {m.tool_private()}
      </div>{:else}<div class="head" role="presentation" style:--step={headStep}>
        <button
          type="button"
          role="menuitem"
          class="ui-menu-item me"
          title={m.browse_profile_settings()}
          aria-label={`${name} — ${m.browse_profile_settings()}`}
          onclick={() => run("settings.profiles")}
        >
          {@render you(22)}
          <span class="me-name">{name}</span>
        </button>
        <div class="chips" role="presentation">
          {#each others as profile (profile.id)}
            <button
              type="button"
              role="menuitem"
              class="chip"
              title={profile.name}
              aria-label={m.profiles_menu_label({ name: profile.name })}
              onclick={() => void profiles.switchTo(profile.id)}
              ><ProfileAvatar view={drawn(profile)} size={20} /></button
            >
          {/each}
          <button
            type="button"
            role="menuitem"
            class="chip private"
            data-after-others={others.length > 0 || undefined}
            data-aside={aside || undefined}
            title={privateKeys ? `${privateLabel} (${privateKeys})` : privateLabel}
            aria-label={privateLabel}
            onclick={() => run("window.newPrivate")}
            ><Icon icon={IncognitoIcon} size={16} strokeWidth={1.7} /></button
          >
        </div>
      </div>{/if}
    {#if spaceRows.length > 0}
      <div class="rule" role="separator"></div>
      <div class="heading" role="presentation" style:--step={spacesStep + spaceRows.length}>
        {m.space_switcher()}
      </div>
      {#each spaceRows as entry, index (entry.id)}{@render row(
          entry,
          spacesStep + spaceRows.length - 1 - index,
        )}{/each}
    {/if}
    <div class="rule" role="separator"></div>
    {#each places as entry, index (entry.id)}{@render row(
        entry,
        PLACES_STEP + places.length - 1 - index,
      )}{/each}
    <div class="rule" role="separator"></div>
    {@render row(
      {
        id: "settings",
        icon: Settings02Icon,
        label: m.command_browser_settings(),
        keys: keysFor("browser.settings"),
      },
      0,
    )}
  </Disclosure>
</div>

<style>
  .profile {
    --stack-stagger: 18ms;

    position: relative;
    z-index: 20;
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

  /* Beside the button, its foot level with the button's, rising from it. It
     lies over the sidebar and the page: solid, so nothing under it reads. */
  .profile :global(.profile-stack) {
    top: auto;
    bottom: 0;
    inset-inline-start: calc(100% + 10px);
    min-width: 248px;
    max-width: 300px;
    max-height: calc(100vh - 80px);
    overflow-y: auto;
    overscroll-behavior: contain;
    transform-origin: bottom left;
    background: var(--color-float);
    backdrop-filter: none;
    scale: 0.98;
    translate: -4px 0;
  }

  .profile :global(.profile-stack[data-open="true"]) {
    scale: 1;
    translate: 0 0;
    transition:
      opacity var(--motion-base) var(--ease-smooth),
      scale var(--motion-page) var(--ease-smooth),
      translate var(--motion-page) var(--ease-smooth),
      visibility 0s;
  }

  .plain {
    display: grid;
    flex: none;
    inline-size: var(--size);
    block-size: var(--size);
    border-radius: var(--radius-capsule);
    color: inherit;
    place-items: center;
  }

  .stack-row {
    inline-size: 100%;
    min-block-size: 32px;
    padding-block: 4px;
    border: 0;
    background: transparent;
    font: inherit;
    font-size: var(--text-body);
    text-align: start;
  }

  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* A caption, not a keycap: the key belongs to the row. */
  .keys {
    margin-inline-start: auto;
    padding-inline-start: 24px;
    color: var(--color-faint);
    font-size: var(--text-label);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.02em;
    white-space: nowrap;
    transition: color var(--motion-instant) var(--ease-smooth);
  }

  .stack-row:hover .keys,
  .stack-row:focus-visible .keys {
    color: var(--color-muted);
  }

  /* The account summed up, as a row that opens the rest of it. */
  .account {
    display: block;
    inline-size: 100%;
    padding: 10px var(--menu-item-inset) 12px;
    border: 0;
    background: transparent;
    font: inherit;
    text-align: start;
  }

  .heading {
    padding: 6px var(--menu-item-inset) 2px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 600;
  }

  /* Who you browse as, and who else you could be. */
  .head {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .me {
    flex: 1;
    min-inline-size: 0;
    min-block-size: 34px;
    border: 0;
    background: transparent;
    font: inherit;
    text-align: start;
  }

  .me-name {
    overflow: hidden;
    color: var(--color-text);
    font-size: var(--text-body);
    font-weight: 600;
    letter-spacing: -0.005em;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .chips {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    padding-inline-end: 2px;
  }

  .chip {
    display: grid;
    inline-size: 28px;
    block-size: 28px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: transparent;
    color: var(--color-muted);
    cursor: default;
    outline: none;
    place-items: center;
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      color var(--motion-instant) var(--ease-smooth);
  }

  .chip:hover,
  .chip:focus-visible {
    background: var(--row-active);
    color: var(--color-text);
  }

  .chip:focus-visible {
    box-shadow: inset 0 0 0 1.5px var(--color-text);
  }

  .chip:active {
    background: var(--row-pressed);
  }

  /* Open and set aside: lit, so the way back reads as a way back. */
  .private[data-aside] {
    background: var(--row-active);
    color: var(--color-text);
  }

  /* A private window is not another of your profiles: a hairline keeps it apart. */
  .private[data-after-others] {
    position: relative;
    margin-inline-start: 7px;
  }

  .private[data-after-others]::before {
    position: absolute;
    inline-size: 1px;
    block-size: 14px;
    background: var(--color-border);
    content: "";
    inset-inline-start: -5px;
  }

  :is(.stack-row, .me, .account):hover,
  :is(.stack-row, .me, .account):focus-visible {
    outline: none;
    background: var(--row-active);
  }

  :is(.stack-row, .me, .account):active {
    background: var(--row-pressed);
  }

  .rule {
    block-size: 1px;
    margin: 4px var(--menu-item-inset);
    background: var(--color-border);
  }

  /* Each row settles in behind the one below it, so the stack unfolds from the
     button instead of arriving as a block. */
  .profile :global(.profile-stack[data-open="true"] :is(.stack-row, .head, .account, .heading)) {
    animation: profile-row-in var(--motion-page) var(--ease-smooth) both;
    animation-delay: calc(var(--step) * var(--stack-stagger));
  }

  @keyframes profile-row-in {
    from {
      opacity: 0;
      translate: 0 6px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .profile :global(.profile-case),
    .chip,
    .keys {
      transition: none;
    }

    .profile :global(.profile-stack[data-open="true"] :is(.stack-row, .head, .account, .heading)) {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .profile :is(.stack-row, .head, .account, .heading) {
    animation: none;
  }

  @media (forced-colors: active) {
    .profile :global(.profile-case[data-state="open"]) {
      border: 1px solid Highlight;
    }
  }
</style>
