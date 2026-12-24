import { commands } from "$shared/ipc/bindings";

/**
 * Keeps the chrome WebView above native page views wherever a DOM popover
 * (Space picker, profile menu, utility tray, tab menu) is open. Cuts are
 * reported under one key so they merge with — never replace — the download
 * indicator's own keyed cut.
 */
const KEY = "popovers";
let refreshShared = () => {};

/** Re-measures the shared popover cuts after a panel moves without resizing. */
export function refreshAirspaceCuts() {
  refreshShared();
}
const SELECTOR = [
  '.ui-disclosure-panel[data-open="true"]:not([data-airspace-key])',
  '.space-panel[data-open="true"]:not([data-airspace-key])',
  '.ui-popover[data-open="true"]:not([data-airspace-key])',
  '.capture[data-open="true"]:not([data-airspace-key])',
].join(", ");

type Cut = { x: number; y: number; width: number; height: number; radius: number };

/** Clamps an element's rect to the window, as a native airspace cut wants. */
function cutOf(element: Element, radius: number): Cut | null {
  const rect = element.getBoundingClientRect();
  if (rect.width < 1 || rect.height < 1) return null;
  const left = Math.max(0, rect.left);
  const top = Math.max(0, rect.top);
  const right = Math.min(window.innerWidth, rect.right);
  const bottom = Math.min(window.innerHeight, rect.bottom);
  if (right - left < 1 || bottom - top < 1) return null;
  return { x: left, y: top, width: right - left, height: bottom - top, radius };
}

/**
 * Svelte action reporting one popover under its own airspace key, so chrome
 * popovers (bookmarks save, favorites menu, folder list) stack above native
 * page views without touching the shared `popovers`, `download`, `space-menu`
 * or `account-menu` cuts. Usage: `use:airspaceCut={{ key, active }}`.
 */
export function airspaceCut(
  node: HTMLElement,
  params: { key: string; active: boolean; radius?: number },
) {
  let current = params;
  let last = "[]";
  let frame = 0;
  let disposed = false;
  const send = (key: string, rects: Cut[]) => {
    const encoded = JSON.stringify(rects);
    if (encoded === last) return;
    last = encoded;
    void commands.airspaceCuts(key, rects).catch(() => {});
  };
  const clear = (key: string) => {
    if (last === "[]") return;
    last = "[]";
    void commands.airspaceCuts(key, []).catch(() => {});
  };
  const measure = () => {
    frame = 0;
    if (disposed) return;
    if (!current.active || !node.isConnected) {
      clear(current.key);
      return;
    }
    const cut = cutOf(node, current.radius ?? 14);
    send(current.key, cut ? [cut] : []);
  };
  const schedule = () => {
    if (!frame && !disposed) frame = requestAnimationFrame(measure);
  };
  const resize = new ResizeObserver(schedule);
  resize.observe(node);
  const mutation = new MutationObserver(schedule);
  mutation.observe(node, { subtree: true, childList: true, characterData: true, attributes: true });
  window.addEventListener("resize", schedule);
  if (current.active) schedule();
  return {
    update(next: { key: string; active: boolean; radius?: number }) {
      if (next.key !== current.key) clear(current.key);
      current = next;
      if (current.active) schedule();
      else {
        if (frame) cancelAnimationFrame(frame);
        frame = 0;
        clear(current.key);
      }
    },
    destroy() {
      disposed = true;
      resize.disconnect();
      mutation.disconnect();
      window.removeEventListener("resize", schedule);
      if (frame) cancelAnimationFrame(frame);
      clear(current.key);
    },
  };
}

export function installAirspaceCuts(): () => void {
  let frame = 0;
  let disposed = false;
  // An empty cut is the native default; skipping the matching call keeps
  // mount and idle quiet until a popover actually opens.
  let last = "[]";
  const send = (rects: Cut[]) => {
    const key = JSON.stringify(rects);
    if (key === last) return;
    last = key;
    void commands.airspaceCuts(KEY, rects).catch(() => {});
  };
  let watched: Element[] = [];
  function watch() {
    const open = [...document.querySelectorAll(SELECTOR)];
    for (const element of open) {
      if (watched.includes(element)) continue;
      watched.push(element);
      resize.observe(element);
    }
    for (const element of watched) {
      if (element.isConnected && element.matches(SELECTOR)) continue;
      resize.unobserve(element);
    }
    watched = watched.filter((element) => element.isConnected && element.matches(SELECTOR));
  }
  function measure() {
    frame = 0;
    if (disposed) return;
    watch();
    const rects: Cut[] = [];
    for (const element of document.querySelectorAll<HTMLElement>(SELECTOR)) {
      const rect = element.getBoundingClientRect();
      if (rect.width < 1 || rect.height < 1) continue;
      const left = Math.max(0, rect.left);
      const top = Math.max(0, rect.top);
      const right = Math.min(window.innerWidth, rect.right);
      const bottom = Math.min(window.innerHeight, rect.bottom);
      if (right - left < 1 || bottom - top < 1) continue;
      rects.push({ x: left, y: top, width: right - left, height: bottom - top, radius: 18 });
      if (rects.length >= 8) break;
    }
    send(rects);
  }
  function schedule() {
    if (!frame && !disposed) frame = requestAnimationFrame(measure);
  }
  refreshShared = schedule;
  const observer = new MutationObserver(schedule);
  observer.observe(document.body, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ["data-open", "class", "hidden"],
    characterData: true,
  });
  const resize = new ResizeObserver(schedule);
  resize.observe(document.documentElement);
  window.addEventListener("resize", schedule);
  // Panels open with a scale/translate transition; its end is the final rect.
  document.addEventListener("transitionend", schedule, true);
  schedule();
  return () => {
    disposed = true;
    if (refreshShared === schedule) refreshShared = () => {};
    observer.disconnect();
    resize.disconnect();
    watched = [];
    window.removeEventListener("resize", schedule);
    document.removeEventListener("transitionend", schedule, true);
    if (frame) cancelAnimationFrame(frame);
    if (last !== "[]") {
      last = "[]";
      void commands.airspaceCuts(KEY, []).catch(() => {});
    }
  };
}
