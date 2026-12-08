import { isComposing } from "$shared/lib/keyboard";

/** What a key does in the capture line. */
export type CaptureKey =
  | { kind: "commit"; keep: boolean }
  | { kind: "notes" }
  | { kind: "close" }
  | { kind: "untoken" }
  | { kind: "move"; by: 1 | -1 }
  | { kind: "pick" }
  | { kind: "dismiss-picker" }
  | null;

export type KeyState = {
  /** A token ends right at the caret, with nothing selected. */
  tokenAtCaret: boolean;
  /** The ambiguity list is open under the line. */
  picking: boolean;
  /** Esc puts the host away (the launcher) rather than clearing the line. */
  closes: boolean;
  mac: boolean;
};

type Key = Pick<KeyboardEvent, "key" | "shiftKey" | "altKey" | "metaKey" | "ctrlKey"> & {
  isComposing?: boolean;
  keyCode?: number;
};

/** One table for the line's keys, so the launcher and inline hosts agree. */
export function captureKey(event: Key, state: KeyState): CaptureKey {
  // WebKit ends a composition before the key that committed it; that key still says 229.
  if (isComposing(event)) return null;
  const mod = state.mac ? event.metaKey : event.ctrlKey;
  const word = state.mac ? event.altKey : event.ctrlKey;
  switch (event.key) {
    case "Enter":
      if (event.shiftKey) return { kind: "notes" };
      if (state.picking && !mod) return { kind: "pick" };
      return { kind: "commit", keep: mod };
    case "Escape":
      return state.picking ? { kind: "dismiss-picker" } : { kind: "close" };
    case "ArrowDown":
    case "ArrowUp":
      return state.picking ? { kind: "move", by: event.key === "ArrowDown" ? 1 : -1 } : null;
    case "Backspace":
      return state.tokenAtCaret && !word && !mod && !event.shiftKey ? { kind: "untoken" } : null;
    default:
      return null;
  }
}
