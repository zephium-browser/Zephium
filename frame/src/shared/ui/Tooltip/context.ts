export type TooltipSide = "top" | "bottom" | "left" | "right";

export type Tip = { label: string; keys: string[]; side: TooltipSide };

/** "⌘⇧T" stays one key hint; "Ctrl+Shift+T" reads as its parts. */
export function shortcutKeys(shortcut: string | string[] | undefined): string[] {
  if (!shortcut) return [];
  if (Array.isArray(shortcut)) return shortcut.filter(Boolean);
  return shortcut.includes("+") && shortcut.length > 1
    ? shortcut.split("+").filter(Boolean)
    : [shortcut];
}

export function titleText(label: string, keys: string[]): string {
  return keys.length
    ? `${label} (${keys.join(keys.some((key) => key.length > 1) ? "+" : "")})`
    : label;
}

/** What a control hands the window's one tooltip, read when the pointer or the keyboard arrives. */
export function tipAttributes(label: string, keys: string[], side: TooltipSide | undefined) {
  return {
    "data-tip": label,
    "data-tip-keys": keys.length ? JSON.stringify(keys) : undefined,
    "data-tip-side": side,
  };
}
