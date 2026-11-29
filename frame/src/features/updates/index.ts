export { default as UpdateNotice } from "./components/UpdateNotice.svelte";
export * as updateNotices from "./lib/notices.svelte";
export * as deskIntro from "./lib/intro.svelte";
export const loadDeskIntro = () => import("./components/DeskIntro.svelte");
