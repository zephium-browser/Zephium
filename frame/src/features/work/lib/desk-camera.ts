/** What a new thing on the desk is: a search's group, an agent's card, or any canvas item. */
type DeskTarget = { search: string } | { agent: string } | { item: string };

/**
 * The desk's camera, for bringing what just arrived into view. `bring` waits for the
 * target to be placed and measured, then pans the least at the person's zoom between the
 * field and the island, once any move under way settles; it resolves false, without
 * moving, once the person takes the camera after `since` (a `moves()` reading, default now).
 */
export type DeskCamera = {
  bring: (target: DeskTarget, since?: number) => Promise<boolean>;
  moves: () => number;
};
