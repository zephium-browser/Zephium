import { withStyleRetry } from "$shared/ui/LazyView";

export const loadDetail = withStyleRetry(() => import("./TaskDetail.svelte"));
export const loadBoard = () => import("./TaskBoard.svelte");
