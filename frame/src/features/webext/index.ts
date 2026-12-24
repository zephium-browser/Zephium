export const loadWebExtensionManager = () => import("./components/WebExtensionManager.svelte");
export const loadWebExtensionReview = () => import("./components/WebExtensionReview.svelte");
export const loadWebExtensionAccessPrompt = () =>
  import("./components/WebExtensionAccessPrompt.svelte");
export { default as StoreInstallRail } from "./components/StoreInstallRail.svelte";
