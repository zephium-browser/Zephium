import { home } from "$domain/home";
import { pathOf, type DeskPathNode } from "./path";

const roots: readonly DeskPathNode[] = $derived.by(() => {
  const { desk, searches, tabs } = home.pathSource();
  return pathOf(desk, searches, tabs);
});

/** Follows the current desk's path while held; let go when nothing shows it. */
export const retain = () => home.retain();
/** The current desk's path, oldest search first; empty until native answers. */
export const tree = () => roots;
/** The desk the path belongs to. */
export const desk = () => home.deskId();
