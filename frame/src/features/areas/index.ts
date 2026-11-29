export { default as AreaEmpty } from "./components/AreaEmpty.svelte";
/** The switcher and editor open from the left side's area row, loaded the first time. */
export const loadAreaSwitcher = () => import("./components/AreaSwitcher.svelte");
export const loadAreaEditor = () => import("./components/AreaEditor.svelte");
/** Settings connects GitHub with the same control an area's connections use. */
export const loadGithubConnect = () => import("./components/GithubConnect.svelte");
