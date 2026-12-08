import type { agentSessions } from "$domain/agent-sessions";
import type { AgentProviderLabelV1, AgentSessionV1 } from "$shared/ipc/bindings";

/** The coding sessions' store, loaded with the agents after launch. */
export type SessionStore = typeof agentSessions;

type Provider = "open_ai" | "anthropic" | "google" | "compatible";

/** Something with an agent at work, or waiting on the person, as the column's Working lists it. */
export type WorkingRow = {
  key: string;
  kind: "desk" | "session";
  id: string;
  name: string;
  waiting: boolean;
  /** When the work began, epoch milliseconds, where native says. */
  since: number | null;
  provider?: Provider;
};

/** Enough to read at a glance; the rest are a press away in their desks. */
export const WORKING_SHOWN = 6;

function provider(label: AgentProviderLabelV1): Provider {
  if (label.kind === "codex") return "open_ai";
  if (label.kind === "claude") return "anthropic";
  return label.acp_agent === "gemini" ? "google" : "compatible";
}

const running = (row: AgentSessionV1) =>
  row.state.kind === "starting" || row.state.kind === "working" || row.state.kind === "needs_you";

function started(row: AgentSessionV1): number | null {
  const at = row.started_at ? Date.parse(row.started_at) : Number.NaN;
  return Number.isFinite(at) ? at : null;
}

/** The space's coding sessions that are running or waiting on the person, newest first. */
export function workingSessions(sessions: SessionStore | null, space: string | null): WorkingRow[] {
  if (!sessions) return [];
  const scope = sessions.scope();
  if (!space || scope?.space !== space) return [];
  const asking = new Set(sessions.needs(space).map((need) => need.session));
  return sessions
    .bySpace(space)
    .filter((row) => asking.has(row.session) || running(row))
    .map((row): WorkingRow => ({
      key: `session:${row.session}`,
      kind: "session",
      id: row.session,
      name: row.title || row.provider.label,
      waiting: asking.has(row.session) || row.state.kind === "needs_you",
      since: started(row),
      provider: provider(row.provider),
    }))
    .toSorted((a, b) => (b.since ?? 0) - (a.since ?? 0));
}
