const TEXT_TYPES = new Set(["", "text", "search", "url", "email", "tel"]);

/** A field the words may land in: never a password, never a read-only one. */
function writable(element: Element | null): element is HTMLElement {
  if (element instanceof HTMLTextAreaElement) return !element.readOnly && !element.disabled;
  if (element instanceof HTMLInputElement)
    return TEXT_TYPES.has(element.type) && !element.readOnly && !element.disabled;
  return element instanceof HTMLElement && element.isContentEditable;
}

/** Where a take's words go: the field you were in, else the address field. */
export function voiceTarget(root: Document = document): HTMLElement | null {
  const active = root.activeElement;
  if (writable(active)) return active;
  const address = root.querySelector<HTMLInputElement>('form[role="search"] input');
  return address && writable(address) && address.getClientRects().length > 0 ? address : null;
}

/** Puts the words at the caret as typing would, so the field's own bindings hear them. */
export function insertWords(target: HTMLElement, words: string): boolean {
  if (!target.isConnected || !writable(target)) return false;
  target.focus({ preventScroll: true });
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    const start = target.selectionStart ?? target.value.length;
    const end = target.selectionEnd ?? start;
    const before = target.value.slice(0, start);
    const text = before && !/\s$/u.test(before) ? ` ${words}` : words;
    target.setRangeText(text, start, end, "end");
    target.dispatchEvent(
      new InputEvent("input", { bubbles: true, inputType: "insertText", data: text }),
    );
    return true;
  }
  return document.execCommand("insertText", false, words);
}
