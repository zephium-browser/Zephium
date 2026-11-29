import type { SearchResult } from "$shared/ipc/bindings";

/** The earlier desk search a row stands for, which ⇧Delete forgets. */
export function deskSearchOf(result: SearchResult): string | null {
  return result.kind === "desk_search" && result.action.type === "FocusDeskSearch"
    ? result.action.id
    : null;
}
