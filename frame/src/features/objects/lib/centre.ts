import type { MadeView } from "./types";
import { diagramWidth } from "./diagram";

/** The size an object asks of the centre: wide for what spreads, a reading measure for text. */
export function centreSize(object: MadeView): { width: number; height: number } {
  switch (object.kind) {
    case "diagram":
      return {
        width: Math.max(1040, Math.min(1600, diagramWidth(object.diagram) + 96)),
        height: 860,
      };
    case "sheet":
    case "picks":
      return { width: 1280, height: 860 };
    case "plot":
    case "plan":
    case "diff":
    case "code":
    case "media":
      return { width: 1040, height: 820 };
    case "document":
    case "reply":
    case "list":
    case "draft":
    case "subject":
      return { width: 760, height: 860 };
    case "project":
      return { width: 880, height: 860 };
  }
}
