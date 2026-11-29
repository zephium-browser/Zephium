/** Everything the tool does from the keyboard. */
export type ToolAction =
  | "down"
  | "up"
  | "open"
  | "new"
  | "toggle"
  | "priority-up"
  | "priority-down"
  | "move-up"
  | "move-down"
  | "schedule"
  | "move"
  | "owner"
  | "repeat"
  | "next"
  | "link"
  | "delete"
  | "undo"
  | "search"
  | "place-1"
  | "place-2"
  | "place-3"
  | "place-4"
  | "inbox"
  | "board"
  | "timeline"
  | "start-agent"
  | "mark"
  | "mark-range"
  | "left"
  | "right";

type Keys = Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "shiftKey" | "altKey">;

const PLAIN: Record<string, ToolAction> = {
  j: "down",
  arrowdown: "down",
  k: "up",
  arrowup: "up",
  enter: "open",
  c: "new",
  x: "toggle",
  s: "schedule",
  m: "move",
  a: "owner",
  r: "repeat",
  n: "next",
  l: "link",
  backspace: "delete",
  delete: "delete",
  "/": "search",
  "1": "place-1",
  "2": "place-2",
  "3": "place-3",
  "4": "place-4",
  "5": "inbox",
  b: "board",
  t: "timeline",
  " ": "mark",
  arrowleft: "left",
  arrowright: "right",
};

/** The action a key press asks for, or null when it is not one of the tool's. The
 *  platform's command key is ⌘ on macOS and Ctrl on Windows; ⌘↩ belongs to the panel. */
export function actionOf(event: Keys, mac: boolean): ToolAction | null {
  const key = event.key.toLowerCase();
  const command = mac ? event.metaKey : event.ctrlKey;
  const stray = mac ? event.ctrlKey : event.metaKey;
  if (stray) return null;
  if (command) {
    if (event.altKey) return null;
    if (key === "z" && !event.shiftKey) return "undo";
    if (key === "a" && event.shiftKey) return "start-agent";
    if (!event.shiftKey && key === "arrowup") return "move-up";
    if (!event.shiftKey && key === "arrowdown") return "move-down";
    return null;
  }
  if (event.altKey) return null;
  if (event.shiftKey) {
    if (key === "arrowup") return "priority-up";
    if (key === "arrowdown") return "priority-down";
    if (key === " ") return "mark-range";
    return null;
  }
  return PLAIN[key] ?? null;
}

/** Whether a key press happened where typing belongs, which the tool leaves alone. */
export function typing(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable ||
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      target instanceof HTMLSelectElement)
  );
}
