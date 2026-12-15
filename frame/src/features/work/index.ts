export const loadWorkEnvironmentWorkspace = () =>
  import("./components/WorkEnvironmentWorkspace.svelte");
/** The composer's model chip and dictation, for the sidebar assistant's composer. */
export const loadModelPicker = () => import("./components/bar/ModelPicker.svelte");
export { default as Dictation } from "./components/bar/Dictation.svelte";
