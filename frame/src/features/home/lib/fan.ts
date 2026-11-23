import { curvePath, type Point } from "$shared/canvas";

export type LineState = "drawn" | "reading" | "refused";

/** One stroke from a parent to a child. */
export type Line = {
  from: string;
  to: string;
  d: string;
  state: LineState;
};

export type Kid = { id: string; at: Point; state: LineState };

/** The lines from a parent to its children: one soft curve to each. */
export function fan(parent: string, from: Point, kids: readonly Kid[]): Line[] {
  return kids.map((kid) => ({
    from: parent,
    to: kid.id,
    d: curvePath(from, kid.at),
    state: kid.state,
  }));
}
