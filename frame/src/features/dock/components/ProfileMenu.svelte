<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { onMount } from "svelte";
  import { IncognitoIcon, UserIcon } from "@hugeicons/core-free-icons";
  import { commands } from "$shared/ipc/bindings";
  import { OUTSIDE_POINTER_DOWN, raiseChrome } from "$session/chrome-raise";
  import { drawn, profiles } from "$domain/profiles";
  import { surface as browserPage } from "$domain/surface";
  import { tabs } from "$domain/tabs";
  import { duration } from "$shared/lib/motion";
  import Disclosure from "$shared/ui/Disclosure";
  import Icon from "$shared/ui/Icon";
  import ProfileAvatar from "$shared/ui/ProfileAvatar";
  import type ProfileStackView from "./ProfileStack.svelte";

  let {
    prepare,
  }: {
    /** Warms what the menu's choices open, so Settings arrives drawn. */
    prepare?: () => void;
  } = $props();

  onMount(() => {
    void profiles.retain();
    return () => profiles.release();
  });

  const name = $derived(tabs.profile()?.name ?? profiles.current()?.name ?? "");
  const privately = $derived(profiles.inPrivate() || tabs.profile()?.kind === "incognito");
  /** Only the picture the profile chose; the account never stands in for it. */
  const face = $derived.by(() => {
    const current = profiles.current();
    return !privately && current && current.avatar.revision > 0 ? drawn(current) : null;
  });
  const menuLabel = $derived(name ? `${m.dock_tools()} — ${name}` : m.dock_tools());

  // The stack's rows load the first time the button is approached or opened.
  let Stack = $state<typeof ProfileStackView | null>(null);
  let loading: Promise<void> | undefined;
  function warm() {
    loading ??= import("./ProfileStack.svelte").then(
      (module) => {
        Stack = module.default;
      },
      () => {
        loading = undefined;
      },
    );
    return loading;
  }
  let host = $state<HTMLElement>();
  const opener = () => host?.querySelector<HTMLElement>(".profile-case") ?? null;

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
    // Opened before its rows arrived: the first row takes focus when they do,
    // as it would have on opening.
    if (!Stack)
      void warm().then(() =>
        requestAnimationFrame(() => {
          const stack = host?.querySelector<HTMLElement>(".profile-stack");
          if (open && stack && !stack.contains(document.activeElement))
            stack.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
        }),
      );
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
    />{:else if face}<ProfileAvatar view={face} {size} />{:else}<span
      class="plain"
      style:--size={`${size}px`}
      aria-hidden="true"
      ><Icon icon={UserIcon} size={Math.round(size * 0.56)} strokeWidth={1.8} /></span
    >{/if}{/snippet}

<!--
  You, at the foot of the toolbar. A press opens the stack beside the button,
  rising from it, nearest row first; its rows arrive on first approach.
-->
<div
  bind:this={host}
  class="profile"
  data-morph="profile"
  oncontextmenu={nativeMenu}
  onpointerenter={() => void warm()}
  onfocusin={() => void warm()}
  role="none"
>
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
    {#if Stack}<Stack {name} {privately} {you} {opener} />{/if}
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

  @media (prefers-reduced-motion: reduce) {
    .profile :global(.profile-case) {
      transition: none;
    }
  }

  @media (forced-colors: active) {
    .profile :global(.profile-case[data-state="open"]) {
      border: 1px solid Highlight;
    }
  }
</style>
