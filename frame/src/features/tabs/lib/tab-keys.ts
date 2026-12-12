import { tick } from "svelte";
import { tabs } from "$domain/tabs";
import { IS_MAC } from "$shared/platform";

/** Undo belongs to the tab buttons only. Editors and page views keep their own history. */
export function undoTabClose(event: KeyboardEvent) {
  const primary = IS_MAC ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  if (
    !primary ||
    event.key.toLowerCase() !== "z" ||
    event.altKey ||
    event.shiftKey ||
    event.defaultPrevented ||
    event.repeat ||
    event.isComposing ||
    event.keyCode === 229 ||
    event.target !== event.currentTarget ||
    event.target !== document.activeElement
  )
    return;
  event.preventDefault();
  void tabs.reopen();
}

const shownRows = "[data-zephium-tab-id]:not(.hidden, .hidden *)";

/** The native snapshot may change before the old rows leave the DOM. */
export function tabFocus() {
  const scope = () => JSON.stringify([tabs.profile()?.id, tabs.activeSpaceId()]);
  let origin: string | undefined;

  function remember() {
    origin = scope();
  }

  function restore(list: HTMLElement | undefined) {
    const focused = document.activeElement;
    if (
      !list ||
      !(focused instanceof HTMLButtonElement) ||
      !list.contains(focused) ||
      origin !== scope() ||
      !document.hasFocus()
    )
      return;
    const row = focused.closest<HTMLElement>(shownRows);
    if (!row || tabs.tabs().some((tab) => tab.id === row.dataset.zephiumTabId)) return;
    const index = [...list.querySelectorAll(shownRows)].indexOf(row);
    const previous = origin;
    void tick().then(() => {
      if (
        scope() !== previous ||
        !list.isConnected ||
        !document.hasFocus() ||
        document.activeElement !== document.body
      )
        return;
      const buttons = list.querySelectorAll<HTMLButtonElement>(
        `${shownRows} > :is(.tab-open, .rail-item)`,
      );
      buttons[Math.min(index, buttons.length - 1)]?.focus({ preventScroll: true });
    });
  }

  return { remember, restore };
}
