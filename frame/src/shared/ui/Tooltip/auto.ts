import type { Tip, TooltipSide } from "./context";

/** What can be pressed; bare icon controls and those handed a tip are named by the tooltip. */
const CONTROL = '[data-tip], button, a[href], [role="button"], [role="tab"], [role="radio"]';
const DELAY_MS = 500;
const SKIP_MS = 300;

const SIDES = new Set<TooltipSide>(["top", "bottom", "left", "right"]);

export type TipHost = {
  show(node: HTMLElement, tip: Tip): void;
  hide(): void;
  readonly open: boolean;
};

function sideOf(control: Element): TooltipSide {
  const asked =
    control.getAttribute("data-tip-side") ??
    control.closest("[data-tooltip-side]")?.getAttribute("data-tooltip-side");
  if (asked && SIDES.has(asked as TooltipSide)) return asked as TooltipSide;
  return control.closest('[aria-orientation="vertical"]') ? "right" : "bottom";
}

function keysOf(control: Element): string[] {
  try {
    const keys: unknown = JSON.parse(control.getAttribute("data-tip-keys") ?? "[]");
    return Array.isArray(keys) ? keys.filter((key): key is string => typeof key === "string") : [];
  } catch {
    return [];
  }
}

function tipOf(control: Element): Tip | null {
  if (control.closest("[data-no-tooltip]")) return null;
  if (control.getAttribute("aria-expanded") === "true") return null;
  if (control.matches(":disabled, [aria-disabled='true']")) return null;
  const given = control.getAttribute("data-tip")?.trim();
  if (given) return { label: given, keys: keysOf(control), side: sideOf(control) };
  if ((control.textContent ?? "").trim() !== "") return null;
  const named = (
    control.getAttribute("aria-label") ??
    control.getAttribute("data-tooltip-title") ??
    control.getAttribute("title")
  )?.trim();
  return named ? { label: named, keys: [], side: sideOf(control) } : null;
}

/**
 * One listener for the window: where the pointer and the keyboard go, the
 * control's tip (or a bare icon control's own name) goes to the one tooltip.
 * A `title` is held aside while the tooltip stands in for it, so no system
 * tooltip doubles it.
 */
export function installAutoTooltips(host: TipHost, doc: Document = document) {
  let current: HTMLElement | null = null;
  let held: string | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let closedAt = 0;
  // WebKit sets :focus-visible after focusin, so the last input says how focus came.
  let keyed = false;

  function release() {
    clearTimeout(timer);
    if (!current) return;
    if (held !== null) {
      if (!current.hasAttribute("title")) current.setAttribute("title", held);
      current.removeAttribute("data-tooltip-title");
    }
    if (host.open) {
      host.hide();
      closedAt = performance.now();
    }
    current = null;
    held = null;
  }

  function take(control: HTMLElement, immediate: boolean) {
    const tip = tipOf(control);
    if (!tip) return;
    current = control;
    held = control.getAttribute("title");
    if (held !== null) {
      control.setAttribute("data-tooltip-title", held);
      control.removeAttribute("title");
    }
    const warm = host.open || performance.now() - closedAt < SKIP_MS;
    if (immediate || warm) host.show(control, tip);
    else timer = setTimeout(() => current === control && host.show(control, tip), DELAY_MS);
  }

  const over = (event: PointerEvent) => {
    if (event.pointerType === "touch") return;
    const control =
      event.target instanceof Element ? event.target.closest<HTMLElement>(CONTROL) : null;
    if (control === current) return;
    const wasOpen = host.open;
    release();
    if (control) take(control, false);
    if (wasOpen && !current) closedAt = performance.now();
  };

  const focus = (event: FocusEvent) => {
    const control =
      event.target instanceof Element ? event.target.closest<HTMLElement>(CONTROL) : null;
    if (!control || !(keyed || control.matches(":focus-visible"))) return;
    release();
    take(control, true);
  };

  const away = () => {
    keyed = false;
    release();
  };
  const key = (event: KeyboardEvent) => {
    if (!event.metaKey && !event.ctrlKey) keyed = true;
  };
  const left = (event: FocusEvent) => {
    if (event.target === current) release();
  };

  doc.addEventListener("pointerover", over, true);
  doc.addEventListener("focusin", focus, true);
  doc.addEventListener("keydown", key, true);
  doc.addEventListener("pointerdown", away, true);
  doc.addEventListener("focusout", left, true);
  doc.defaultView?.addEventListener("blur", away);
  return () => {
    release();
    doc.removeEventListener("pointerover", over, true);
    doc.removeEventListener("focusin", focus, true);
    doc.removeEventListener("keydown", key, true);
    doc.removeEventListener("pointerdown", away, true);
    doc.removeEventListener("focusout", left, true);
    doc.defaultView?.removeEventListener("blur", away);
  };
}
