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

/** A desk in the column's own ink: a quiet frame with the field across its
 *  top, the shape every desk has before anything is on it. */
export const DESK_MARK = [
  [
    "path",
    {
      d: "M3 12c0-4.24 0-6.36 1.32-7.68S7.76 3 12 3s6.36 0 7.68 1.32S21 7.76 21 12s0 6.36-1.32 7.68S16.24 21 12 21s-6.36 0-7.68-1.32S3 16.24 3 12Z",
    },
  ],
  ["path", { d: "M8.5 8H15.5", strokeLinecap: "round" }],
] as unknown as IconSvgElement;
