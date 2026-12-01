export {
  desks,
  TITLE_BYTES,
  type DeskMoveAsk,
  type DeskNotice,
  type Done,
  type SearchMark,
} from "./desks.svelte";
export {
  deskLabel,
  heldWhy,
  matching,
  merged,
  movable,
  since,
  stableOrder,
  type DeskCard,
  type DeskRefusal,
  type HeldWhy,
} from "./model";
export { deskChangeRefusal, deskRefusalText } from "./words";
export {
  DESK_COORDINATE_LIMIT,
  deskThingKey,
  type DeskElement,
  type DeskElementKind,
  type DeskMove,
  type DeskPlacement,
  type DeskPlacements,
  type DeskThing,
} from "./placement.svelte";
