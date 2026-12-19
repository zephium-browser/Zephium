<script lang="ts">
  import { tick } from "svelte";
  import { Add01Icon, Cancel01Icon, GridViewIcon } from "@hugeicons/core-free-icons";
  import { tabs } from "$domain/tabs";
  import { favicons } from "$domain/favicons";
  import { preferences } from "$domain/preferences";
  import { isHidden } from "$session/sidebar-mode.svelte";
  import * as m from "$shared/i18n/messages";
  import { fullscreen } from "$shared/lib/fullscreen.svelte";
  import { IS_MAC, IS_WINDOWS } from "$shared/platform";
  import AudioControl from "$shared/ui/AudioControl";
  import CaptureControl from "$shared/ui/CaptureControl";
  import FavIcon from "$shared/ui/FavIcon";
  import Icon from "$shared/ui/Icon";
  import { tabFallbackIcon } from "../lib/tab-icon";
  import { closeOnMiddleClick } from "../lib/middle-click";

  let {
    closable,
    onSelect,
    switcher,
  }: {
    closable: ReadonlySet<string>;
    onSelect: (id: string) => void;
    switcher: () => void;
  } = $props();

  let list = $state<HTMLUListElement>();
  let width = $state(0);
  let current = $derived(tabs.tabs().findIndex((tab) => tab.id === tabs.activeId()));
  let all = $derived(m.tab_switcher_all({ count: tabs.tabs().length }));
  let always = $derived(preferences.value("tabs.close-button") === "always");

  // A new native selection or a narrower window can put the current tab offscreen.
  $effect(() => {
    // A close can select a different tab at the same index.
    if (tabs.activeId() && width > 0 && current >= 0)
      list?.children[current]?.scrollIntoView({
        block: "nearest",
        inline: "nearest",
        behavior: "instant",
      });
  });

  // Keep keyboard focus in this strip only when its focused control disappeared.
  $effect.pre(() => {
    const focused = document.activeElement;
    if (!tabs.tabs().length || !list?.contains(focused) || !(focused instanceof HTMLButtonElement))
      return;
    void tick().then(() => {
      if (!focused.isConnected && document.activeElement === document.body && document.hasFocus())
        list?.querySelector<HTMLButtonElement>('[aria-current="page"]')?.focus();
    });
  });

  function move(event: KeyboardEvent, index: number) {
    if (
      !list ||
      event.defaultPrevented ||
      event.isComposing ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey ||
      event.shiftKey
    )
      return;
    const step = getComputedStyle(list).direction === "rtl" ? -1 : 1;
    const count = list.children.length;
    let next;
    switch (event.key) {
      case "Home":
        next = 0;
        break;
      case "End":
        next = count - 1;
        break;
      case "ArrowLeft":
        next = (index - step + count) % count;
        break;
      case "ArrowRight":
        next = (index + step + count) % count;
        break;
      default:
        return;
    }
    event.preventDefault();
    list.children[next]?.querySelector<HTMLButtonElement>(".open")?.focus();
  }

  function scroll(event: WheelEvent) {
    if (
      !list ||
      !event.deltaY ||
      event.deltaX ||
      event.ctrlKey ||
      event.metaKey ||
      event.shiftKey ||
      event.altKey ||
      event.defaultPrevented ||
      list.scrollWidth <= list.clientWidth
    )
      return;
    const unit =
      event.deltaMode === WheelEvent.DOM_DELTA_LINE
        ? 16
        : event.deltaMode === WheelEvent.DOM_DELTA_PAGE
          ? list.clientWidth
          : 1;
    event.preventDefault();
    list.scrollLeft += event.deltaY * unit * (getComputedStyle(list).direction === "rtl" ? -1 : 1);
  }
</script>

<!-- Only the sidebar owns the tab presentation markers checked by the host. -->
<nav
  class="tab-strip"
  aria-label={all}
  data-tauri-drag-region
  class:windows={IS_WINDOWS}
  class:lights={IS_MAC && !fullscreen() && isHidden()}
>
  <ul bind:this={list} bind:clientWidth={width} class:always onwheel={scroll} role="list">
    {#each tabs.tabs() as tab, index (tab.id)}
      {@const active = tab.id === tabs.activeId()}
      {@const canClose = closable.has(tab.id) && !tabs.loneNewTab(tab.id)}
      {@const title = tab.title || m.untitled_tab()}
      <li class:active data-audio-host>
        <button
          type="button"
          class="open"
          {title}
          aria-label={title}
          aria-current={active ? "page" : undefined}
          onclick={() => onSelect(tab.id)}
          onkeydown={(event) => move(event, index)}
          oncontextmenu={(event) => {
            event.preventDefault();
            tabs.openTabMenu(tab.id, event.clientX, event.clientY);
          }}
          {...canClose ? closeOnMiddleClick(() => tabs.close(tab.id)) : {}}
        >
          <FavIcon
            image={favicons.image(tab.icon)}
            tone={favicons.tone(tab.icon)}
            loading={tab.loading}
            lit={active}
            size={16}
            fallback={tabFallbackIcon(tab.content)}
            notched={!!tab.audio}
          />
          <span dir="auto">{title}</span>
        </button>
        {#if tab.audio}<AudioControl
            audio={tab.audio}
            size={16}
            offset={8}
            onToggle={(muted) => void tabs.setMuted(tab.id, muted)}
          />{/if}
        {#if tab.capture}<CaptureControl
            site={tab.url ?? tab.title}
            capture={tab.capture}
            onOpen={(x, y) => tabs.openMediaMenu(tab.id, x, y)}
          />{/if}
        {#if canClose}
          <button
            type="button"
            class="close"
            title={m.close_tab()}
            aria-label={m.close_named_tab({ title })}
            onclick={() => tabs.close(tab.id)}><Icon icon={Cancel01Icon} size={12} /></button
          >
        {/if}
      </li>
    {/each}
  </ul>
  <button type="button" class="switcher" title={all} aria-label={all} onclick={switcher}>
    <Icon icon={GridViewIcon} size={16} />
  </button>
  <button
    type="button"
    class="new"
    title={m.new_tab()}
    aria-label={m.new_tab()}
    onclick={tabs.open}
  >
    <Icon icon={Add01Icon} size={16} />
  </button>
</nav>

<style>
  .tab-strip {
    container-type: inline-size;
    display: flex;
    flex: none;
    align-items: center;
    gap: 4px;
    min-width: 0;
    height: calc(var(--titlebar-height) + 8px);
    padding: 0 0 8px 8px;
    color: var(--color-label-secondary);
  }

  /* Native caption controls keep their physical corners, including in RTL. */
  .windows {
    padding-right: 138px;
  }

  .lights {
    padding-left: var(--traffic-light-inset);
  }

  ul {
    display: flex;
    gap: 4px;
    min-width: 0;
    overflow-x: auto;
    overscroll-behavior-x: contain;
    scrollbar-width: none;
  }

  li {
    position: relative;
    display: flex;
    flex: 0 1 auto;
    width: 180px;
    align-items: center;
    min-width: 104px;
    height: var(--titlebar-height);
    border-radius: var(--radius-control-compact);
    font-size: var(--text-label);
    font-weight: var(--sidebar-row-weight);
  }

  li.active {
    background: var(--row-active);
    box-shadow: var(--row-rim);
    color: var(--color-text);
    font-weight: var(--sidebar-row-weight-current);
  }

  button {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: var(--titlebar-height);
    height: var(--titlebar-height);
    border-radius: var(--radius-control-compact);
    outline-offset: -2px;
  }

  li:not(.active):hover,
  button:not(.open):hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .open {
    flex: 1;
    justify-content: flex-start;
    gap: 8px;
    min-width: 0;
    padding-inline: 8px;
    text-align: start;
  }

  .open span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .close {
    width: 22px;
    height: 22px;
    margin-inline-end: 4px;
    border-radius: var(--radius-inset);
  }

  @media (hover: hover) {
    ul:not(.always) li:not(:hover, :focus-within) .close {
      opacity: 0;
    }
  }

  .switcher {
    display: none;
  }

  @container (width < 140px) {
    ul {
      display: none;
    }

    .switcher {
      display: flex;
    }
  }

  @container (width < 68px) {
    .new {
      display: none;
    }
  }
</style>
