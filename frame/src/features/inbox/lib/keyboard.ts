import { isComposing } from "$shared/lib/keyboard";

export type InboxKey =
  | { kind: "move"; by: 1 | -1 }
  | { kind: "edge"; to: "first" | "last" }
  | { kind: "open" }
  | { kind: "recommended" }
  | { kind: "option"; index: number }
  | { kind: "dismiss" }
  | { kind: "select"; range: boolean }
  | { kind: "select_section" }
  | { kind: "line" }
  | { kind: "capture"; action: "schedule" | "move" | "owner" | "done" | "delete" }
  | { kind: "undo" }
  | { kind: "escape" };

const elementOf = (target: EventTarget | null): Element | null =>
  target && typeof (target as Element).closest === "function" ? (target as Element) : null;

const CAPTURE = { s: "schedule", m: "move", a: "owner", x: "done" } as const;

/**
 * The Inbox's keys, from a keydown in its list. Nothing is taken while the person types
 * in a field or composes text, and a held Alt or Ctrl+Alt is someone else's shortcut.
 * `mod` is the platform's command key: ⌘ on macOS, Ctrl on Windows.
 */
export function inboxKey(
  event: Pick<
    KeyboardEvent,
    "key" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey" | "isComposing" | "keyCode" | "target"
  >,
  mac: boolean,
): InboxKey | null {
  if (isComposing(event) || event.altKey) return null;
  const target = elementOf(event.target);
  if (
    target &&
    ((target as HTMLElement).isContentEditable || target.closest("input, textarea, select"))
  )
    return null;
  const mod = mac ? event.metaKey : event.ctrlKey;
  const other = mac ? event.ctrlKey : event.metaKey;
  if (other) return null;
  const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
  if (mod) {
    if (key === "Enter") return { kind: "recommended" };
    if (key === "a" && !event.shiftKey) return { kind: "select_section" };
    if (key === "z" && !event.shiftKey) return { kind: "undo" };
    return null;
  }
  // A button keeps its own Enter and Space.
  const onButton = !!target?.closest("button, [role='menuitem']");
  switch (key) {
    case "j":
    case "ArrowDown":
      return { kind: "move", by: 1 };
    case "k":
    case "ArrowUp":
      return { kind: "move", by: -1 };
    case "Home":
      return { kind: "edge", to: "first" };
    case "End":
      return { kind: "edge", to: "last" };
    case "Enter":
      return onButton ? null : { kind: "open" };
    case " ":
      return onButton ? null : { kind: "select", range: event.shiftKey };
    case "e":
      return { kind: "dismiss" };
    case "/":
      return { kind: "line" };
    case "Escape":
      return { kind: "escape" };
    case "Backspace":
    case "Delete":
      return { kind: "capture", action: "delete" };
  }
  if (event.shiftKey) return null;
  if (key in CAPTURE) return { kind: "capture", action: CAPTURE[key as keyof typeof CAPTURE] };
  if (/^[1-4]$/u.test(key)) return { kind: "option", index: Number(key) - 1 };
  return null;
}
