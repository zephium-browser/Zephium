import { withStyleRetry } from "$shared/ui/LazyView";

export const loadAccountButton = withStyleRetry(() => import("./components/AccountButton.svelte"));
