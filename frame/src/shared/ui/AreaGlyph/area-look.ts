import {
  Airplane01Icon,
  Book02Icon,
  Briefcase01Icon,
  BulbIcon,
  Camera01Icon,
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
} from "@hugeicons/core-free-icons";

/** The curated symbols, in the order Rust stores their index. */
export const AREA_SYMBOLS = [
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
export const AREA_COLORS = 10;

/** The mark a person gave an area: one of the symbols, or an emoji. */
export type AreaIcon = { kind: "symbol"; index: number } | { kind: "emoji"; text: string };

/** The first letter of a name, as a tile carries it. */
export function tileLetter(name: string | undefined): string {
  return Array.from(name?.trim() ?? "")[0]?.toLocaleUpperCase() ?? "";
}
