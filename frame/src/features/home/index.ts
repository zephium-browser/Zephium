export const loadHome = () => import("./components/HomeFrame.svelte");
export { homeDesk } from "./lib/editing.svelte";

export const loadHomeSearchGroups = () => import("./components/HomeSearchGroups.svelte");
export type { HomeSearchStage } from "./lib/search-stage";
