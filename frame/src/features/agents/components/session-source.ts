import type { AgentDeskAreas, AgentTransport } from "$domain/agent-sessions";
import { installAgentSessions } from "../lib/source";

export function installSessionSource(client: AgentTransport, areas?: AgentDeskAreas) {
  return installAgentSessions(
    {
      loadView: () => import("./WorkingView.svelte"),
      loadStart: () => import("./StartSheet.svelte"),
    },
    client,
    areas,
  );
}
