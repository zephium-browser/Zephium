import type { AgentState } from "$shared/ipc/desk-agent-wire";

/** Still at work: it holds one of the app's four places. */
export const live = (state: AgentState) =>
  state === "starting" || state === "working" || state === "waiting";
