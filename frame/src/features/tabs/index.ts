export { default as SidebarBody } from "./components/SidebarBody.svelte";
export { default as TabList } from "./components/TabList.svelte";
export { default as TabRail } from "./components/TabRail.svelte";
export const loadTabCapacityState = () => import("./components/TabCapacityState.svelte");
export const loadNavigationError = () => import("./components/NavigationError.svelte");
export { sidebarTree } from "./lib/sidebar-model";
export * as selectionGlide from "./lib/selection-glide";
export { applySpaceTheme, spaceThemeValues } from "./lib/space-theme";
export { default as HomeEntry } from "./components/HomeEntry.svelte";
/** The desk's agents and the reads behind them: kept out of startup, as Work is. */
export const loadDeskAgents = () => import("./components/DeskAgents.svelte");
