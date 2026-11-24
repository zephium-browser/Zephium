import type { DeskAgentStateV1 } from "$shared/ipc/bindings";

export const live = (state: DeskAgentStateV1) =>
  state === "starting" || state === "working" || state === "waiting";
