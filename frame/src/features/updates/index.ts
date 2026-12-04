export { default as UpdateNotice } from "./components/UpdateNotice.svelte";
export * as updateNotices from "./lib/notices.svelte";
export const loadWhatsNew = () => import("./components/WhatsNew.svelte");
