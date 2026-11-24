import type { Rect, Viewport } from "$shared/canvas";
import type { Laid } from "./layout";

const finite = (...values: number[]) => values.every(Number.isFinite);
const validBox = ({ x, y, width, height }: Rect) =>
  finite(x, y, width, height, x + width, y + height);

export function canvasGeometry(report: (kind: "layout" | "viewport") => void) {
  let reported = false;
  function keep<T>(kind: "layout" | "viewport", valid: boolean, next: T, previous: T): T {
    if (valid) return next;
    if (!reported) {
      reported = true;
      report(kind);
    }
    return previous;
  }
  return {
    layout(next: Laid, previous: Laid): Laid {
      const valid =
        finite(next.height) &&
        next.nodes.every((node) => validBox(node.box)) &&
        next.stops.every((stop) => validBox(stop.rect)) &&
        Object.values(next.lanes).every(
          ({ box, top, head, reach, focus }) =>
            finite(top) &&
            validBox(box) &&
            validBox(head) &&
            validBox(reach) &&
            (!focus || validBox(focus)),
        );
      return keep("layout", valid, next, previous);
    },
    viewport(next: Viewport, previous: Viewport): Viewport {
      return keep("viewport", next.zoom > 0 && finite(next.x, next.y, next.zoom), next, previous);
    },
  };
}
