export { default as BlockerShield } from "./components/BlockerShield.svelte";
export const loadHidingBar = () => import("./components/HidingBar.svelte");
export { hideElements, toggleSiteProtection } from "./lib/site-commands";
