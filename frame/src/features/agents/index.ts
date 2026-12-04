import type { AgentDeskAreas, AgentTransport } from "$domain/agent-sessions";

export function installAgentSessions(client?: AgentTransport, areas?: AgentDeskAreas) {
  if (!client) return;
  let live = true;
  let uninstall: (() => void) | undefined;
  void import("./components/session-source").then(
    ({ installSessionSource }) => {
      if (!live) return;
      uninstall = installSessionSource(client, areas);
    },
    () => {},
  );
  return () => {
    live = false;
    uninstall?.();
  };
}

export function installNativeAgentSessions() {
  let live = true;
  let dispose: (() => void) | undefined;
  void import("./components/native-sessions").then(({ nativeTransport }) => {
    if (live) dispose = installAgentSessions(nativeTransport);
  });
  return () => {
    live = false;
    dispose?.();
  };
}

export { rememberAgent, rememberedAgent } from "./lib/field-agent";
export const loadAgentPicker = () => import("./components/AgentPicker.svelte");
export const loadDeskSessionRows = () => import("./components/DeskSessionRows.svelte");
