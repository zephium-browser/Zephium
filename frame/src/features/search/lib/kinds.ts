import type { SearchAction, SearchResult } from "$shared/ipc/bindings";

/*
 * The field's suggestion kinds (stage 2, C.4) as the frame reads them.
 * Native sends `kind` as a string; the desk kinds and their actions are
 * local here until the generated bindings carry them, and this is the one
 * file to swap when they do. Kinds the field places: search, url,
 * suggestion, tab, desk, desk_search, history, bookmark, search_history,
 * note, command.
 */

/** Local until generated: what a desk row and an earlier desk search run. */
type DeskAction =
  { type: "OpenDesk"; id: string } | { type: "RunDeskSearch"; desk: string; search: string };

export type FieldAction = SearchAction | DeskAction;

export const actionOf = (result: SearchResult): FieldAction => result.action as FieldAction;

/** The earlier desk search a row stands for, which ⇧Delete forgets. */
export function deskSearchOf(result: SearchResult): string | null {
  const action = actionOf(result);
  return result.kind === "desk_search" && action.type === "RunDeskSearch" ? action.search : null;
}
