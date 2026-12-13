/** The visible part of a pin inside the scrolling strip, if any. */
export function pinnedButtonAnchor(button: HTMLElement): DOMRect | null {
  const strip = button.parentElement?.getBoundingClientRect();
  if (!strip) return null;
  const rect = button.getBoundingClientRect();
  const left = Math.max(rect.left, strip.left);
  const right = Math.min(rect.right, strip.right);
  return left < right ? new DOMRect(left, rect.top, right - left, rect.height) : null;
}
