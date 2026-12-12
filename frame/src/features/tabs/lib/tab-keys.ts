import { tick } from "svelte";
import { tabs } from "$domain/tabs";
import * as notices from "$session/notice.svelte";
import * as m from "$shared/i18n/messages";
import { IS_MAC } from "$shared/platform";

const scope = () => JSON.stringify([tabs.profile()?.id, tabs.activeSpaceId()]);

/** Undo belongs to the tab buttons only. Editors and page views keep their own history. */
export async function undoTabClose(event: KeyboardEvent) {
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
  const origin = scope();
  const { outcome } = await tabs.reopen();
  if ((outcome === "failed" || outcome === "rejected") && scope() === origin) {
    notices.show(m.notice_tab_reopen_unconfirmed(), "warning");
  }
}

const shownRows = "[data-zephium-tab-id]:not(.hidden, .hidden *)";

/** The native snapshot may change before the old rows leave the DOM. */
export function tabFocus() {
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
    // A folder can fold or a split can dissolve along with the closed row.
    const rows = [...list.querySelectorAll<HTMLElement>(shownRows)];
    const index = rows.indexOf(row);
    const candidates = [...rows.slice(index + 1), ...rows.slice(0, index).reverse()].map(
      (entry) => entry.dataset.zephiumTabId,
    );
    const previous = origin;
    void tick().then(() => {
      if (
        scope() !== previous ||
        !list.isConnected ||
        !document.hasFocus() ||
        document.activeElement !== document.body
      )
        return;
      const remaining = new Map(
        [...list.querySelectorAll<HTMLElement>(shownRows)].map((entry) => [
          entry.dataset.zephiumTabId,
          entry,
        ]),
      );
      for (const id of candidates) {
        const button = remaining
          .get(id)
          ?.querySelector<HTMLButtonElement>(":scope > :is(.tab-open, .rail-item)");
        if (!button) continue;
        button.focus({ preventScroll: true });
        break;
      }
    });
  }

  return { remember, restore };
}
