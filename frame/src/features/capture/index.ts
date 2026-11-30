/** Capture: one line, read by Rust as it is typed, saved as a task.
 *
 *  The launcher's Task mode is composed from these parts by its host; the line and its
 *  reading share one `CaptureLine`. Everything loads lazily, so a window that never
 *  captures never pays for it. */
export const loadCapture = () =>
  import("./components/CaptureLine.svelte").then((module) => ({
    CaptureLine: module.CaptureLine,
    Field: module.default,
    Reading: module.Reading,
  }));

/** "Make these tasks" from an agent's result or a checklist. */
export const loadMakeTasksSheet = () => import("./components/MakeTasksSheet.svelte");
export { listItems } from "./lib/make-tasks";

export { taskCommand, isTaskCommand } from "./lib/field-provider";
export type { CaptureLine } from "./lib/capture-line.svelte";
