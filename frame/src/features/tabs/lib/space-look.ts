import {
  Airplane01Icon,
  Book02Icon,
  Briefcase01Icon,
  BulbIcon,
  CodeIcon,
  Coffee01Icon,
  Dumbbell01Icon,
  FavouriteIcon,
  GameController01Icon,
  Globe02Icon,
  Home01Icon,
  Leaf01Icon,
  Moon02Icon,
  Mortarboard01Icon,
  MusicNote01Icon,
  PaintBoardIcon,
  Rocket01Icon,
  ShoppingBag01Icon,
  StarIcon,
  Camera01Icon,
} from "@hugeicons/core-free-icons";
import type { SpaceLookInputV1 } from "$shared/ipc/bindings";

/** The curated symbols, in the order Rust stores their index. */
export const SPACE_SYMBOLS = [
  Globe02Icon,
  Briefcase01Icon,
  Home01Icon,
  CodeIcon,
  PaintBoardIcon,
  Book02Icon,
  Mortarboard01Icon,
  MusicNote01Icon,
  Camera01Icon,
  GameController01Icon,
  Coffee01Icon,
  Leaf01Icon,
  FavouriteIcon,
  StarIcon,
  Rocket01Icon,
  Airplane01Icon,
  ShoppingBag01Icon,
  Dumbbell01Icon,
  BulbIcon,
  Moon02Icon,
] as const;
/** Avatar hues, shared with profiles. */
export const SPACE_COLORS = 10;

/** A new space wears nothing: no icon, no hue, the window's own theme. */
export const FRESH_LOOK: SpaceLookInputV1 = { icon: null, color: 0, theme: null };

let markSegments: Intl.Segmenter | undefined;

/** The first character of a name as a reader sees it: a joined emoji, a flag
 *  and an accent on its letter each stay whole. */
export function firstGrapheme(text: string): string {
  markSegments ??= new Intl.Segmenter(undefined, { granularity: "grapheme" });
  for (const { segment } of markSegments.segment(text)) return segment;
  return "";
}

/** One emoji as typed or pasted, or null when the text is not one. */
export function emojiOf(text: string): string | null {
  const trimmed = text.trim();
  if (!trimmed) return null;
  const first = firstGrapheme(trimmed);
  const pictographic = /\p{Extended_Pictographic}|⃣|\p{Regional_Indicator}/u.test(first);
  return pictographic && new TextEncoder().encode(first).length <= 32 ? first : null;
}
