export const loadWorkEnvironmentWorkspace = () =>
  import("./components/WorkEnvironmentWorkspace.svelte");
/** The composer's model chip and dictation, for the sidebar assistant's composer. */
export { loadModelPicker } from "./components/bar/load-model-picker";
export { default as Dictation } from "./components/bar/Dictation.svelte";
