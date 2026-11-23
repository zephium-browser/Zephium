import { curvePath, type Point } from "$shared/canvas";

export type LineState = "drawn" | "reading" | "refused";

/**
 * One stroke of a tree's lines, leading to one node (`to`). `full` is the
 * whole way from the parent to the node, drawn over the rest while it is lit.
 */
export type Line = {
  from: string;
  to: string | null;
  d: string;
  state: LineState;
  full: string | null;
};

export type Kid = { id: string; at: Point; state: LineState };

/** The lines from a parent to its children: one soft curve to each. */
export function fan(parent: string, from: Point, kids: readonly Kid[]): Line[] {
  return kids.map((kid) => {
    const d = curvePath(from, kid.at);
    return { from: parent, to: kid.id, d, state: kid.state, full: kids.length > 1 ? d : null };
  });
}
