export { default as SidebarBody } from "./components/SidebarBody.svelte";
export { default as TabList } from "./components/TabList.svelte";
export { default as TabRail } from "./components/TabRail.svelte";
export const loadTabCapacityState = () => import("./components/TabCapacityState.svelte");
export const loadNavigationError = () => import("./components/NavigationError.svelte");
export { sidebarTree } from "./lib/sidebar-model";
export * as selectionGlide from "./lib/selection-glide";
export { applySpaceTheme, spaceThemeValues } from "./lib/space-theme";
export { default as SpaceChip } from "./components/SpaceChip.svelte";
export const loadTaskList = () => import("./components/TaskList.svelte");

export const loadWakeCover = () => import("./components/TabWakeCover.svelte");
