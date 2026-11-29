/** The task feature's public surface: the tool body a host frames, its model, and the capture.
 *  Everything but the reveal is loaded on demand, so the browser's startup carries none of it. */
export const loadTasksTool = () => import("./components/TasksTool.svelte");
export const loadTasksPage = () => import("./components/TasksPage.svelte");
export const loadTasksHost = () => import("./lib/host");
export const loadCapture = () => import("./lib/capture");
export type { TasksModel } from "./lib/model.svelte";
export type { Place } from "./lib/place";
export { revealTask } from "./lib/reveal.svelte";
