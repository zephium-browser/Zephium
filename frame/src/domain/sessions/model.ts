import type { Component } from "svelte";

export type SessionAgent = "zephium" | "claude_code" | "codex" | "gemini" | "acp";
export type SessionState =
  "starting" | "working" | "needs_you" | "waiting" | "done" | "failed" | "stopped";
type SessionEntry = {
  id: string;
  kind: "message" | "thinking" | "tool" | "command" | "diff" | "plan" | "error";
  text: string;
  meta?: string | null;
  at: number;
};
type SessionAsk = {
  id: string;
  kind: "approval" | "question";
  text: string;
  detail?: string | null;
  options: readonly { id: string; label: string; tone: "primary" | "neutral" | "danger" }[];
};
export type SessionTile = {
  id: string;
  area: string;
  agent: SessionAgent;
  title: string;
  request: string;
  model: string | null;
  folder: string | null;
  continuity: "new" | "continued" | "forked";
  pair: { role: "builder" | "reviewer"; round: number; limit: number } | null;
  state: SessionState;
  reason: string | null;
  retryable?: boolean;
  tail: readonly SessionEntry[];
  ask: SessionAsk | null;
  lit: boolean;
  startedAt: number;
  updatedAt: number;
};
export type SessionViewProps = {
  profile: string;
  session: string;
  taskTitle?: string;
  insetTop: number;
  onclose: () => void;
};
/** A start asked from outside the desk: the agent chosen and the words already written. */
export type SessionStartAsk = { agent?: SessionAgent; text?: string };
export type SessionStartProps = {
  profile: string;
  space: string;
  area: string | null;
  agent?: SessionAgent;
  /** Words the person already wrote for the agent, set in its composer. */
  text?: string;
  mode: "new" | "continue";
  onclose: () => void;
  onstarted: (session: string) => void;
};
export interface SessionSource {
  tiles(profile: string, desk: string): readonly SessionTile[];
  answer(session: string, ask: string, option: string): Promise<boolean>;
  retry?(session: string): Promise<boolean>;
  stop(session: string): Promise<boolean>;
  seen(session: string): void;
  loadView(): Promise<{ default: Component<SessionViewProps> }>;
  loadStart(): Promise<{ default: Component<SessionStartProps> }>;
  handoff(
    target: string,
    payload: { kind: "session"; session: string } | { kind: "text"; text: string },
  ): Promise<boolean>;
}

export { provideSessionSource, sessions } from "./registry.svelte";
