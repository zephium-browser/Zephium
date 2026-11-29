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
