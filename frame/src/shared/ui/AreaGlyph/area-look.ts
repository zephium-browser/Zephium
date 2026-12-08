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
import type { IconSvgElement } from "@hugeicons/svelte";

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

/** A desk in the column's own ink: two cards on it joined by a straight cable,
 *  what a desk holds, drawn without a frame so it stays clear at 16px. */
export const DESK_MARK = [
  ["rect", { x: "3", y: "3.5", width: "9", height: "7", rx: "2" }],
  ["rect", { x: "12", y: "13.5", width: "9", height: "7", rx: "2" }],
  ["path", { d: "M7.5 10.5V17H12", strokeLinecap: "round", strokeLinejoin: "round" }],
] as unknown as IconSvgElement;
