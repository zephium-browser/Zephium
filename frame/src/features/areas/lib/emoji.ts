/** One emoji as typed or pasted, or null when the text is not one. */
export function emojiOf(text: string): string | null {
  const trimmed = text.trim();
  if (!trimmed) return null;
  const segments = [...new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(trimmed)];
  const first = segments[0]?.segment ?? "";
  const pictographic = /\p{Extended_Pictographic}|⃣|\p{Regional_Indicator}/u.test(first);
  return pictographic && new TextEncoder().encode(first).length <= 32 ? first : null;
}
