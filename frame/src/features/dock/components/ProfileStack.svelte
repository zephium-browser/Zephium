<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { onMount, type Snippet } from "svelte";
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
  } from "@hugeicons/core-free-icons";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import { commands } from "$shared/ipc/bindings";
  import * as tools from "$session/tools.svelte";
  import { accountFoot, accountSession } from "$domain/account";
  import { keymap } from "$domain/keymap";
  import { preferences } from "$domain/preferences";
  import { drawn, profiles } from "$domain/profiles";
  import { tabs } from "$domain/tabs";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import { IS_MAC } from "$shared/platform";
  import Icon from "$shared/ui/Icon";
  import ProfileAvatar from "$shared/ui/ProfileAvatar";

  let {
    name,
    privately,
    you,
    opener,
  }: {
    name: string;
    privately: boolean;
    /** Who you browse as, drawn as the button draws it. */
    you: Snippet<[number]>;
    /** The profile button, where a tool opened from here returns focus. */
    opener: () => HTMLElement | null;
  } = $props();

  onMount(() => {
    void accountSession.retain();
    return () => accountSession.release();
  });

  const others = $derived(privately ? [] : profiles.others());
  const aside = $derived(profiles.privateAside());
  const privateLabel = $derived(aside ? m.private_return() : m.tool_private_window());
  const foot = accountFoot({ private: () => privately });
  const spaces = $derived(privately ? [] : tabs.spaces());
  const account = $derived(foot.available && !privately);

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
  function choose(id: string) {
    if (id.startsWith("space:")) {
      const space = id.slice(6);
      if (space !== tabs.activeSpaceId()) void tabs.switchSpace(space);
    } else if (id.startsWith("tool:"))
      tools.open(id.slice(5) as tools.ToolKind, { opener: opener() });
    else if (id === "voice") run("settings.voice");
    else if (id === "cloud") run("settings.cloud");
    else if (id === "settings") run("browser.settings");
  }
</script>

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

<!-- The stack's rows, nearest the button first: your account, who you browse
     as and who else you could be, the spaces, the places you keep, Settings. -->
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
      ><span class="ui-menu-icon"><Icon icon={UserCircleIcon} size={16} /></span><span class="label"
        >{m.settings_sign_in()}</span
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

<style>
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
  :global(.profile-stack[data-open="true"]) :is(.stack-row, .head, .account, .heading) {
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
    .chip,
    .keys {
      transition: none;
    }

    :global(.profile-stack[data-open="true"]) :is(.stack-row, .head, .account, .heading) {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) :is(.stack-row, .head, .account, .heading) {
    animation: none;
  }
</style>
