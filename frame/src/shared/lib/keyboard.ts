/** A key still belongs to the input method, including WebKit's legacy marker. */
export function isComposing(
  event: Partial<Pick<KeyboardEvent, "isComposing" | "keyCode">>,
): boolean {
  return event.isComposing === true || event.keyCode === 229;
}
