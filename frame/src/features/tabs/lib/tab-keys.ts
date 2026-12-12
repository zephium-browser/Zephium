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
    // Pinned and Today are separate lists on the same sheet.
    const region = list.closest<HTMLElement>("[data-tabs-drop]") ?? list;
    const rows = [...region.querySelectorAll<HTMLElement>("[data-zephium-tab-id]")];
    const visible = rows.filter((entry) => entry.matches(shownRows));
    const index = visible.indexOf(row);
    const candidates = [...visible.slice(index + 1), ...visible.slice(0, index).reverse()].map(
      (entry) => entry.dataset.zephiumTabId,
    );
    // Activating a survivor can unfold its folder. Don't focus a new replacement tab.
    const active = tabs.activeId();
    if (
      active &&
      !candidates.includes(active) &&
      rows.some((entry) => entry.dataset.zephiumTabId === active)
    )
      candidates.push(active);
    const previous = origin;
    void tick().then(() => {
      if (
        scope() !== previous ||
        !region.isConnected ||
        !document.hasFocus() ||
        document.activeElement !== document.body
      )
        return;
      const remaining = new Map(
        [...region.querySelectorAll<HTMLElement>(shownRows)].map((entry) => [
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
