import type { AgentDeskAreas, AgentTransport } from "$domain/agent-sessions";
import { installAgentSessions as install } from "./lib/source";

export type { AgentRequestCardProps } from "./lib/request";
export const loadAgentRequestCard = () => import("./components/RequestCard.svelte");

export const installAgentSessions = (client?: AgentTransport, areas?: AgentDeskAreas) =>
  install(
    {
      loadView: () => import("./components/WorkingView.svelte"),
      loadStart: () => import("./components/StartSheet.svelte"),
    },
    client,
    areas,
  );
