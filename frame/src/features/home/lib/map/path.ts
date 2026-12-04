import { grow, type Grown } from "$shared/lib/tree";
import type { MapSearch, Opened } from "$domain/home";
import { fork } from "./route";
import { MAP, PATH_PAGES } from "./size";

type Box = { x: number; y: number; width: number; height: number };

/** A page on the path the person took from a search, as the map draws it. */
export type PathPiece = {
  kind: "page";
  stop: string;
  box: Box;
  page: Opened;
  /** The stop it was opened from: the search's own, or another page's. */
  parent: string;
  /** Its branch: 0 for the first pages, one more for each tab opened from them. */
  depth: number;
};

/** The results, folded into one handle on the search, or shown again from it. */
export type Handle = { stop: string; box: Box; count: number; shown: boolean };

const pageStop = (search: string, page: string) => `p:${search}/${page}`;
export const handleStop = (search: string) => `h:${search}`;

/**
 * The pages the person opened from a search, each under the one it came
 * from: a page opened from the map stands on the first branch, a tab opened
 * from it on a branch of its own. The search's own results page is the
 * search, not a page of it.
 */
export function pathOf(search: MapSearch): Grown<Opened>[] {
  const pages = search.pages
    .filter((page) => page.from !== null || page.parent !== null)
    .slice(0, PATH_PAGES);
  return grow(pages);
}

/** The handle's place: under the search, at its left edge. */
export function handleBox(root: Box): Box {
  return {
    x: root.x,
    y: root.y + root.height + MAP.handle.gap,
    width: MAP.root.width,
    height: MAP.handle.height,
  };
}

/**
 * The path as a tree read left to right, like branches in version control:
 * a page's first tab runs on its row, each later one drops to a row of its
 * own below everything before it. Lines leave a page square and turn once.
 */
export function layPath(
  search: MapSearch,
  trees: readonly Grown<Opened>[],
  root: Box,
  trunk: number,
): { pieces: PathPiece[]; paths: { id: string; d: string }[] } {
  const { page, pathGap } = MAP;
  const left = root.x + root.width + pathGap.x;
  const pitch = page.height + pathGap.y;
  const pieces: PathPiece[] = [];
  const paths: { id: string; d: string }[] = [];
  let rows = 0;
  const lay = (tree: Grown<Opened>, depth: number, row: number, parent: string): PathPiece => {
    rows = Math.max(rows, row + 1);
    const box = {
      x: left + depth * (page.width + pathGap.x),
      y: trunk - page.height / 2 + row * pitch,
      width: page.width,
      height: page.height,
    };
    const piece: PathPiece = {
      kind: "page",
      stop: pageStop(search.id, tree.item.id),
      box,
      page: tree.item,
      parent,
      depth,
    };
    pieces.push(piece);
    const kids = tree.children.map((child, n) => lay(child, depth + 1, n ? rows : row, piece.stop));
    if (kids.length) {
      const start = { x: box.x + box.width, y: box.y + box.height / 2 };
      const ends = kids.map((kid) => ({ x: kid.box.x, y: kid.box.y + kid.box.height / 2 }));
      paths.push({
        id: `from-${piece.stop}`,
        d: fork(start, start.x + pathGap.x / 2, ends).join(" "),
      });
    }
    return piece;
  };
  const head = `s:${search.id}`;
  const first = trees.map((tree, n) => lay(tree, 0, n ? rows : 0, head));
  if (first.length) {
    const start = { x: root.x + root.width, y: trunk };
    const ends = first.map((one) => ({ x: one.box.x, y: one.box.y + one.box.height / 2 }));
    paths.unshift({ id: "trunk", d: fork(start, start.x + pathGap.x / 2, ends).join(" ") });
  }
  return { pieces, paths };
}
