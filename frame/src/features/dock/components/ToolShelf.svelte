<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { onMount, type Component } from "svelte";
  import {
    CloudIcon,
    IncognitoIcon,
    Mic01Icon,
    Settings02Icon,
    UserIcon,
    ZapIcon,
  } from "@hugeicons/core-free-icons";
  import { commands } from "$shared/ipc/bindings";
  import * as tools from "$session/tools.svelte";
  import type { ToolKind } from "$session/tools.svelte";
  import { OUTSIDE_POINTER_DOWN, raiseChrome } from "$session/chrome-raise";
  import { accountFoot, accountSession } from "$domain/account";
  import { preferences } from "$domain/preferences";
  import { surface as browserPage } from "$domain/surface";
  import { tabs } from "$domain/tabs";
  import { drawn, profiles } from "$domain/profiles";
  import { loadAccountCard } from "$features/account";
  import { duration } from "$shared/lib/motion";
  import Disclosure from "$shared/ui/Disclosure";
  import Icon from "$shared/ui/Icon";
  import ProfileAvatar from "$shared/ui/ProfileAvatar";
  import { MAKE_TOOLS, RECORD_TOOLS, toolPresentation } from "../lib/dock-tools";
  import NoticePip from "./NoticePip.svelte";
  import { keymap } from "$domain/keymap";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import { IS_MAC } from "$shared/platform";

  let {
    compact = false,
    automations,
  }: {
    compact?: boolean;
    /** Down the rail there is no tool strip, so the menu holds Automations too. */
    automations?: () => void;
  } = $props();

  let AccountCard = $state<Component<{ onopen: () => void }> | null>(null);
  onMount(() => {
    void profiles.retain();
    void accountSession.retain();
    let live = true;
    // The card waits for the launch to settle; the menu is never open before it.
    void loadAccountCard().then(
      (module) => {
        if (live) AccountCard = module.default;
      },
      () => {},
    );
    return () => {
      live = false;
      profiles.release();
      accountSession.release();
    };
  });
  const name = $derived(tabs.profile()?.name ?? profiles.current()?.name ?? "");
  const privately = $derived(profiles.inPrivate() || tabs.profile()?.kind === "incognito");
  const others = $derived(privately ? [] : profiles.others());
  /** The private window is open behind the regular tabs, and this brings it back. */
  const aside = $derived(profiles.privateAside());
  const privateLabel = $derived(aside ? m.private_return() : m.tool_private_window());
  /** The avatar the profile chose; a private window shows none. */
  const foot = accountFoot({ private: () => privately });
  // A tool whose feature is off is not offered here either.
  // AI Chat reads the page in front of you, so it stays out of a private window.
  const making = $derived(
    MAKE_TOOLS.filter((kind) =>
      kind === "ai" ? preferences.aiEnabled() && !privately : preferences.enabled(kind),
    ),
  );
  // Beside the full column the strip holds the everyday tools; the menu keeps the rest.
  const STRIP = new Set<ToolKind>(["tasks", "notes", "time", "downloads"]);
  const rows = $derived([...making, ...RECORD_TOOLS].filter((kind) => compact || !STRIP.has(kind)));
  const makingShown = $derived(making.filter((kind) => compact || !STRIP.has(kind)).length);
  const automationsShown = $derived(compact && !!automations && !privately);
  const account = $derived(foot.available && AccountCard !== null);
  // Rows settle nearest the case first, so each counts from the bottom:
  // Settings, the tools, the account, the others, then who you are.
  const accountStep = $derived(rows.length + (automationsShown ? 1 : 0) + (privately ? 1 : 3));
  const othersStep = $derived(accountStep + (account ? 1 : 0));
  const headStep = $derived(othersStep + (others.length > 0 ? 1 : 0));

  let shelf = $state<HTMLElement>();
  const disc = () => shelf?.querySelector<HTMLElement>(".case") ?? null;
  function pick(kind: ToolKind) {
    tools.toggle(kind, { opener: disc() });
  }
  // Each row says its key, so the menu teaches the way past itself.
  function keysFor(command: string) {
    const accelerator = keymap.all().find((entry) => entry.id === command)?.accelerator;
    return accelerator ? acceleratorKeys(accelerator, IS_MAC).join(IS_MAC ? "" : "+") : null;
  }
  const named = (label: string, keys: string | null) => (keys ? `${label}  ${keys}` : label);
  const run = (id: string) => void commands.runCommand(id).catch(() => {});
  // The full native menu stays one gesture away, where a Mac user reaches for
  // everything else a control can do.
  function nativeMenu(event: MouseEvent) {
    event.preventDefault();
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    void commands.toolsMenuPopup(rect.left, rect.top);
  }

  // Typing a letter moves to the next row it starts.
  function typeAhead(event: KeyboardEvent) {
    if (event.key.length !== 1 || event.metaKey || event.ctrlKey || event.altKey) return;
    const letter = event.key.toLocaleLowerCase();
    if (!/\p{L}|\p{N}/u.test(letter)) return;
    const panel = (event.currentTarget as HTMLElement).closest(".ui-disclosure-panel");
    const items = [...(panel?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    const order = [...items.slice(at + 1), ...items.slice(0, at + 1)];
    const next = order.find((item) =>
      (item.dataset.label ?? item.textContent ?? "").trim().toLocaleLowerCase().startsWith(letter),
    );
    if (!next) return;
    event.preventDefault();
    next.focus();
  }

  // Down the rail the menu spills past the column over the main view: with a
  // page in front, the chrome is raised over it for as long as it is open.
  const overPage = $derived(
    browserPage.currentPage() === null &&
      !!tabs.activeTab()?.url &&
      !(tabs.homeOn() && !!tabs.activeTab()?.home),
  );
  let raised = false;
  let lowering: ReturnType<typeof setTimeout> | undefined;
  function opened() {
    clearTimeout(lowering);
    if (!compact || !overPage) return;
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        const stack = shelf?.querySelector<HTMLElement>(".shelf-stack");
        if (!stack || stack.inert) return;
        raised = true;
        void raiseChrome(stack.getBoundingClientRect(), "tool_panel");
      }),
    );
  }
  function closed() {
    if (!raised) return;
    clearTimeout(lowering);
    lowering = setTimeout(() => {
      raised = false;
      void raiseChrome(null, "tool_panel");
    }, duration("fast"));
  }
  $effect(() => {
    // Windows' input shield takes the press beside the raised menu: a press
    // outside, so the menu goes the way any outside press sends it.
    const shielded = (event: Event) => {
      if (raised && event instanceof CustomEvent && event.detail === "tool_panel")
        window.dispatchEvent(new PointerEvent("pointerdown"));
    };
    window.addEventListener(OUTSIDE_POINTER_DOWN, shielded);
    return () => {
      window.removeEventListener(OUTSIDE_POINTER_DOWN, shielded);
      clearTimeout(lowering);
      if (raised) void raiseChrome(null, "tool_panel");
    };
  });
</script>

{#snippet row(
  icon: typeof UserIcon,
  label: string,
  keys: string | null,
  step: number,
  onclick: () => void,
  current = false,
)}
  <button
    type="button"
    role="menuitem"
    class="ui-menu-item shelf-item"
    style:--step={step}
    data-label={label}
    aria-current={current || undefined}
    {onclick}
  >
    <span class="ui-menu-icon"><Icon {icon} size={16} /></span>
    <span>{label}</span>{#if keys}<span class="shelf-keys">{keys}</span>{/if}
  </button>
{/snippet}

<!--
  The foot of the column is you: the profile this window browses as, opening
  onto everything about you. A click opens the stack rising out of the avatar,
  nearest first, the way a stack opens from the Dock; nothing opens on hover.
  Its head is who you are, with a private window at hand and your other
  profiles beside; then your account; then the tools, each opening in the
  panel beside the column; Settings closes it.
-->
<div
  bind:this={shelf}
  class="shelf"
  data-compact={compact}
  data-morph="profile"
  role="presentation"
  oncontextmenu={nativeMenu}
>
  <Disclosure
    label={name ? `${m.dock_tools()} — ${name}` : m.dock_tools()}
    menu
    triggerClass={["case", tools.activeTool() !== null && "case-lit"].filter(Boolean).join(" ")}
    panelClass="shelf-stack sidebar-softens"
    onopen={opened}
    onclose={closed}
  >
    {#snippet trigger()}{#if foot.face}<ProfileAvatar
          view={foot.face}
          size={compact ? 36 : 32}
        />{:else}<Icon
          icon={UserIcon}
          size={compact ? 16 : 17}
          strokeWidth={1.7}
        />{/if}{#if compact}<NoticePip />{/if}{/snippet}
    <div class="shelf-menu" role="presentation" onkeydown={typeAhead}>
      <div class="shelf-head" role="presentation" style:--step={headStep}>
        {#if privately}<div class="shelf-me shelf-private-head">
            <span class="avatar" aria-hidden="true"
              ><Icon icon={IncognitoIcon} size={18} strokeWidth={1.7} /></span
            >
            <span class="shelf-me-name">{m.tool_private()}</span>
          </div>{:else}<button
            type="button"
            role="menuitem"
            class="ui-menu-item shelf-me"
            data-label={name}
            aria-label={`${name} — ${m.browse_profile_settings()}`}
            onclick={() => run("settings.profiles")}
          >
            {#if foot.face}<ProfileAvatar view={foot.face} size={32} />{:else}<span
                class="avatar"
                aria-hidden="true"><Icon icon={UserIcon} size={18} strokeWidth={1.8} /></span
              >{/if}
            <span class="shelf-me-text">
              <span class="shelf-me-name">{name}</span>
              <span class="shelf-me-caption">{m.browse_profile_settings()}</span>
            </span>
          </button>
          <button
            type="button"
            role="menuitem"
            class="shelf-private"
            data-aside={aside || undefined}
            data-label={privateLabel}
            title={named(privateLabel, keysFor("window.newPrivate"))}
            aria-label={privateLabel}
            onclick={() => run("window.newPrivate")}
            ><Icon icon={IncognitoIcon} size={16} strokeWidth={1.7} /></button
          >{/if}
      </div>
      {#if others.length > 0}<div class="shelf-chips" role="presentation" style:--step={othersStep}>
          {#each others as profile (profile.id)}
            <button
              type="button"
              role="menuitem"
              class="shelf-chip"
              data-label={profile.name}
              title={profile.name}
              aria-label={m.profiles_menu_label({ name: profile.name })}
              onclick={() => void profiles.switchTo(profile.id)}
              ><ProfileAvatar view={drawn(profile)} size={24} /></button
            >
          {/each}
        </div>{/if}
      {#if account && AccountCard}<div
          class="shelf-account"
          role="presentation"
          style:--step={accountStep}
        >
          <AccountCard onopen={() => tools.open("account", { opener: disc() })} />
        </div>{/if}
      <div class="shelf-rule" role="separator"></div>
      {#if !privately}<button
          type="button"
          role="menuitem"
          class="ui-menu-item shelf-item"
          style:--step={rows.length + (automationsShown ? 1 : 0) + 2}
          data-label={m.shell_voice()}
          onclick={() => run("settings.voice")}
        >
          <span class="ui-menu-icon"><Icon icon={Mic01Icon} size={16} /></span>
          <span>{m.shell_voice()}</span><span class="shelf-new">{m.shell_new()}</span>
        </button>
        {@render row(
          CloudIcon,
          m.shell_cloud(),
          null,
          rows.length + (automationsShown ? 1 : 0) + 1,
          () => run("settings.cloud"),
        )}
        <div class="shelf-rule" role="separator"></div>{/if}
      {#if automationsShown}{@render row(ZapIcon, m.left_automations(), null, rows.length + 1, () =>
          automations?.(),
        )}{/if}
      {#each rows as kind, index (kind)}
        {@const view = toolPresentation(kind)}
        {#if compact && index === makingShown && index > 0}<div
            class="shelf-rule"
            role="separator"
          ></div>{/if}
        {@render row(
          view.icon,
          view.label(),
          keysFor(`tool.${kind}`),
          rows.length - index,
          () => pick(kind),
          tools.activeTool() === kind,
        )}
      {/each}
      <div class="shelf-rule" role="separator"></div>
      {@render row(
        Settings02Icon,
        m.command_browser_settings(),
        keysFor("browser.settings"),
        0,
        () => run("browser.settings"),
      )}
    </div>
  </Disclosure>
</div>

<style>
  .shelf {
    --shelf-stagger: 12ms;

    position: relative;
    z-index: 20;
    flex: none;
  }

  /* You, at the head of the row: lit the way the current tab is, with light
     caught only along its top edge, and round where every kept site is
     square, so it reads as yours rather than as one more site. */
  .shelf :global(.case) {
    position: relative;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    margin-inline: 2px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--row-active);
    box-shadow: var(--shine-top);
    color: var(--color-label-secondary);
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out),
      scale var(--motion-slow) var(--ease-spring);
  }

  .shelf :global(.case:hover),
  .shelf :global(.case[data-state="open"]),
  .shelf :global(.case.case-lit) {
    background: var(--row-pressed);
    color: var(--color-text);
  }

  .shelf :global(.case:active) {
    scale: 0.94;
    transition-duration: var(--motion-instant);
  }

  .shelf :global(.case:focus-visible) {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }

  /* A chosen picture fills the lit circle; its light still catches the top. */
  .shelf :global(.case .profile-avatar) {
    pointer-events: none;
  }

  .shelf :global(.case:has(.profile-avatar)::after) {
    position: absolute;
    border-radius: inherit;
    box-shadow: var(--shine-top);
    content: "";
    inset: 0;
    pointer-events: none;
  }

  /* The account glyph where no picture has been chosen. */
  .avatar {
    display: grid;
    flex: none;
    width: 32px;
    height: 32px;
    border-radius: var(--radius-capsule);
    background: var(--row-active);
    box-shadow: var(--shine-top);
    color: var(--color-label-secondary);
    place-items: center;
  }

  /* The stack rises out of the case rather than dropping from it, and never
     past the window: a short one scrolls its rows instead. Its width follows
     the column; down the rail it keeps its own and spills past it. */
  .shelf :global(.shelf-stack) {
    top: auto;
    bottom: calc(100% + 8px);
    inline-size: max(248px, calc(var(--sidebar-width, 264px) - 16px));
    min-width: 0;
    max-height: calc(100vh - 120px);
    overflow-y: auto;
    overscroll-behavior: contain;
    transform-origin: bottom left;
    scale: 0.98;
    transition:
      opacity var(--motion-fast) var(--ease-smooth),
      scale var(--motion-fast) var(--ease-smooth),
      translate var(--motion-fast) var(--ease-smooth),
      visibility 0s linear var(--motion-fast);
  }

  .shelf[data-compact="true"] :global(.shelf-stack) {
    inline-size: 264px;
  }

  .shelf :global(.shelf-stack[data-open="true"]) {
    scale: 1;
    transition:
      opacity var(--motion-base) var(--ease-smooth),
      scale var(--motion-base) var(--ease-smooth),
      translate var(--motion-base) var(--ease-smooth),
      visibility 0s;
  }

  .shelf :global(.shelf-stack:not([data-open="true"])) {
    translate: 0 6px;
  }

  .shelf-menu {
    display: contents;
  }

  /* Who you are, with a private window at hand. */
  .shelf-head {
    display: flex;
    align-items: center;
    gap: 4px;
    min-block-size: 56px;
  }

  .shelf-me {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 10px;
    min-width: 0;
    min-height: 48px;
    border: 0;
    background: transparent;
    font: inherit;
    text-align: start;
  }

  .shelf-private-head {
    padding-inline: var(--menu-item-inset);
  }

  .shelf-me-text {
    display: grid;
    gap: 1px;
    min-width: 0;
  }

  .shelf-me-name {
    overflow: hidden;
    color: var(--color-text);
    font-size: var(--text-body);
    font-weight: 600;
    letter-spacing: -0.005em;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .shelf-me-caption {
    overflow: hidden;
    color: var(--color-faint);
    font-size: var(--text-caption);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .shelf-private {
    display: grid;
    flex: none;
    width: 28px;
    height: 28px;
    margin-inline-end: 6px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    color: var(--color-muted);
    cursor: default;
    outline: none;
    place-items: center;
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      color var(--motion-instant) var(--ease-smooth),
      scale var(--motion-base) var(--ease-spring);
  }

  /* Open and set aside: lit, so the way back reads as a way back. */
  .shelf-private[data-aside] {
    background: var(--row-active);
    color: var(--color-accent);
  }

  /* Your other profiles, one press away. */
  .shelf-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 0 var(--menu-item-inset) 6px;
  }

  .shelf-chip {
    display: grid;
    width: 32px;
    height: 32px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-capsule);
    background: transparent;
    cursor: default;
    outline: none;
    place-items: center;
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      scale var(--motion-base) var(--ease-spring);
  }

  .shelf-chip:hover,
  .shelf-chip:focus-visible,
  .shelf-private:hover,
  .shelf-private:focus-visible {
    background: var(--row-active);
    color: var(--color-text);
  }

  .shelf-chip:focus-visible,
  .shelf-private:focus-visible {
    box-shadow: inset 0 0 0 2px var(--color-ring);
  }

  .shelf-chip:active,
  .shelf-private:active {
    scale: 0.92;
    background: var(--row-pressed);
  }

  .shelf :global(.shelf-item) {
    min-height: 32px;
    padding-block: 4px;
    width: 100%;
    border: 0;
    background: transparent;
    font: inherit;
    font-size: var(--text-body);
    text-align: start;
  }

  /* A caption, not a keycap: the key belongs to the row and steps forward
     with it when the row is pointed at. */
  .shelf-keys {
    margin-inline-start: auto;
    padding-inline-start: 24px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.02em;
    transition: color var(--motion-instant) var(--ease-smooth);
  }

  /* Said once, quietly, beside the name: no badge, no colour. */
  .shelf-new {
    margin-inline-start: auto;
    padding-inline-start: 24px;
    color: var(--color-faint);
    font-size: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.02em;
  }

  .shelf :global(.shelf-item:hover .shelf-keys),
  .shelf :global(.shelf-item:focus-visible .shelf-keys) {
    color: var(--color-muted);
  }

  .shelf :global(:is(.shelf-item, .shelf-me):hover),
  .shelf :global(:is(.shelf-item, .shelf-me):focus-visible) {
    outline: none;
    background: var(--row-active);
  }

  .shelf :global(:is(.shelf-item, .shelf-me):focus-visible) {
    box-shadow: inset 0 0 0 2px var(--color-ring);
  }

  .shelf :global(:is(.shelf-item, .shelf-me):active) {
    background: var(--row-pressed);
  }

  .shelf :global(.shelf-item[aria-current="true"] .ui-menu-icon) {
    color: var(--color-accent);
  }

  /* Each row settles in behind the one below it, so the stack reads as
     unfolding from the case instead of arriving as a block. */
  .shelf
    :global(
      .shelf-stack[data-open="true"] :is(.shelf-item, .shelf-head, .shelf-chips, .shelf-account)
    ) {
    animation: shelf-item-in var(--motion-base) var(--ease-smooth) both;
    animation-delay: calc(var(--step) * var(--shelf-stagger));
  }

  /* stylelint-disable-next-line keyframes-name-pattern -- Svelte's global prefix. */
  @keyframes -global-shelf-item-in {
    from {
      opacity: 0;
      translate: 0 6px;
    }
  }

  .shelf-rule {
    height: 1px;
    margin: 4px var(--menu-item-inset);
    background: var(--color-border);
  }

  /* At rail width: a square plate like every other rail item. */
  .shelf[data-compact="true"] :global(.case) {
    width: 36px;
    height: 36px;
    margin-inline: 0;
  }

  @media (forced-colors: active) {
    .shelf :global(.case.case-lit) {
      border: 1px solid Highlight;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .shelf {
      --shelf-stagger: 0ms;
    }

    .shelf :global(.shelf-stack) {
      transition-delay: 0s;
    }

    .shelf
      :global(
        .shelf-stack[data-open="true"] :is(.shelf-item, .shelf-head, .shelf-chips, .shelf-account)
      ) {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .shelf {
    --shelf-stagger: 0ms;
  }

  :global(:root[data-reduce-motion="true"]) .shelf :global(.shelf-stack) {
    transition-delay: 0s;
  }

  :global(:root[data-reduce-motion="true"])
    .shelf
    :global(
      .shelf-stack[data-open="true"] :is(.shelf-item, .shelf-head, .shelf-chips, .shelf-account)
    ) {
    animation: none;
  }
</style>
