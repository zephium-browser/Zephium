export const loadNewTab = () => import("./components/NewTab.svelte");
export const loadDesk = () => import("./components/Desk.svelte");
export type { DeskStage } from "./lib/desk";
export type { FieldAsk } from "./lib/field";
export const loadToday = () => import("./components/Today.svelte");
export const loadNeedsYouNotice = () => import("./components/NeedsYouNotice.svelte");
export type { TodaySearch } from "./lib/today";
