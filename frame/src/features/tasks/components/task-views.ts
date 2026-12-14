import { withStyleRetry } from "$shared/ui/LazyView";

// The page preloads the same detail view the panel opens on demand.
export const loadDetail = withStyleRetry(() => import("./TaskDetail.svelte"));
export const loadBoard = () => import("./TaskBoard.svelte");
