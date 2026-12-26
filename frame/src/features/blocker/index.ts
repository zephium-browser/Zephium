import { loadForHiding } from "./lib/site-commands";

export { default as BlockerShield } from "./components/BlockerShield.svelte";
export { hideElements, toggleSiteProtection } from "./lib/site-commands";
export const loadHidingBar = () => loadForHiding(() => import("./components/HidingBar.svelte"));
