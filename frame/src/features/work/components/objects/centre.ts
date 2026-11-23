import { centreSize as madeSize, type MadeView } from "$features/objects";
import type { ObjectView } from "../../lib/board/types";

export { picksSheet } from "$features/objects";

/** The size an object asks of the centre: wide for what spreads, a reading measure for text. */
export function centreSize(object: ObjectView): { width: number; height: number } {
  switch (object.kind) {
    case "page":
      return { width: 1040, height: 820 };
    case "note":
    case "file":
      return { width: 760, height: 860 };
    case "folder":
      return { width: 640, height: 640 };
    default:
      return madeSize(object satisfies MadeView);
  }
}
