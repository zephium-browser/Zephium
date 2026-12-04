import * as m from "$shared/i18n/messages";
import type { AgentNeedV1, AgentProviderLabelV1, AgentSessionV1 } from "$shared/ipc/bindings";
import { agentIntent, agentSessions } from "./sessions.svelte";

type CodingMark = "open_ai" | "anthropic" | "google" | "compatible";
type CodingState = "starting" | "working" | "needs_you" | "ready" | "done" | "failed" | "stopped";

/** A coding session as the left side lists it under its desk. */
type CodingSessionRow = {
  session: string;
  title: string;
  agent: string;
  mark: CodingMark;
  state: CodingState;
  /** Its state in a word or two, for the row's quiet second line. */
  words: string;
};

/** Something a coding agent waits on, for Needs you. */
type CodingNeed = {
  session: string;
  request: string;
  agent: string;
  mark: CodingMark;
  title: string;
  summary: string;
  detail: string | null;
  options: readonly { id: string; label: string; primary: boolean }[];
  createdAt: string;
};

function codingMark(provider: AgentProviderLabelV1): CodingMark {
  if (provider.kind === "codex") return "open_ai";
  if (provider.kind === "claude") return "anthropic";
  return provider.acp_agent === "gemini" ? "google" : "compatible";
}

function stateOf(row: AgentSessionV1, asking: boolean): CodingState {
  if (asking) return "needs_you";
  switch (row.state.kind) {
    case "starting":
    case "working":
    case "failed":
    case "stopped":
      return row.state.kind;
    case "needs_you":
      return "needs_you";
    case "stopping":
      return "stopped";
    case "ready":
      return row.attention_reason === "finished" ? "done" : "ready";
  }
}

const WORDS: Record<CodingState, () => string> = {
  starting: m.desk_agent_starting,
  working: m.agent_working,
  needs_you: m.agent_needs_you,
  ready: m.desk_agent_ready,
  done: m.desk_agent_finished,
  failed: m.agent_failed,
  stopped: m.agent_stopped,
};

/** The coding sessions that live on a desk, newest first. */
export function codingSessionRows(desk: string): readonly CodingSessionRow[] {
  const scope = agentSessions.scope();
  if (!scope) return [];
  const asking = agentSessions.needs(scope.space).map((need) => need.session);
  return agentSessions
    .bySpace(scope.space)
    .filter((row) => (agentSessions.tile(row.session)?.home_desk ?? row.home_desk) === desk)
    .toSorted((a, b) => ((a.started_at ?? a.updated_at) < (b.started_at ?? b.updated_at) ? 1 : -1))
    .map((row) => {
      const state = stateOf(row, asking.includes(row.session));
      return {
        session: row.session,
        title: row.title || row.provider.label,
        agent: row.provider.label,
        mark: codingMark(row.provider),
        state,
        words: WORDS[state](),
      };
    });
}

/** Everything the coding agents of the current space wait on. */
export function codingNeeds(): readonly CodingNeed[] {
  const scope = agentSessions.scope();
  if (!scope) return [];
  return agentSessions.needs(scope.space).flatMap((need: AgentNeedV1) => {
    const row = agentSessions.session(need.session);
    if (!row) return [];
    return [
      {
        session: need.session,
        request: need.request,
        agent: row.provider.label,
        mark: codingMark(row.provider),
        title: row.title,
        summary: need.summary,
        detail: need.kind.kind === "command" ? need.kind.command.slice(0, 400) : null,
        options: need.options.map((option) => ({
          id: option.native,
          label: option.label,
          primary: option.kind === "allow_once",
        })),
        createdAt: need.created_at,
      },
    ];
  });
}

/** Answers one of them with one of its own choices; true once native took it. */
export async function answerCodingNeed(session: string, request: string, option: string) {
  const need = agentSessions.requests(session).find((one) => one.request === request);
  if (!need?.options.some((choice) => choice.native === option)) return false;
  const result = await agentIntent(
    (client) => client.answer(session, request, { kind: "option", native: option }),
    session,
  );
  return result.kind === "settled";
}

/** Opens a session full size over its desk, as a click on its card does. */
export function openCodingSession(session: string) {
  const scope = agentSessions.scope();
  if (!scope || !agentSessions.session(session)) return false;
  window.dispatchEvent(
    new CustomEvent("zephium:control-reveal", {
      detail: { profile: scope.profile, space: scope.space, session },
    }),
  );
  return true;
}
