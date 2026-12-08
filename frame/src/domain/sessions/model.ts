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
  /** The desk it lives on, when it has one. */
  desk?: string | null;
  changedFiles?: number;
  plan?: { done: number; total: number } | null;
};
export type SessionLinkState =
  "idle" | "passing" | "reviewing" | "returning" | "passed" | "stopped" | "needs_you";
/** One agent works on what another produces; `back` repeats until the second says it passes. */
export type SessionLink = {
  id: string;
  from: string;
  to: string;
  back: boolean;
  limit: number;
  round: number;
  state: SessionLinkState;
};
/** An agent installed on this computer, as the desk offers it. */
export type SessionInstalled = { agent: SessionAgent; label: string };
export type SessionViewProps = {
  profile: string;
  session: string;
  insetTop: number;
  onclose: () => void;
  /** Starts the other coding agent on a review of this session's work. */
  onreview?: (agent: SessionAgent) => void;
};
/** A start asked from outside the desk: the agent chosen and the words already written. */
export type SessionStartAsk = {
  agent?: SessionAgent;
  text?: string;
  /** The session whose work the new one reviews, in that session's folder. */
  review?: string;
};
export type SessionStartProps = {
  profile: string;
  space: string;
  area: string | null;
  agent?: SessionAgent;
  /** Words the person already wrote for the agent, set in its composer. */
  text?: string;
  mode: "new" | "continue";
  /** The session whose work this one reviews; it starts in that folder, joined by a line. */
  review?: string;
  /** The desk a session started or continued here lives on. */
  desk?: string | null;
  /** Free room in the person's view for a new card, as its top-left; native keeps it clear. */
  spot?: () => { x: number; y: number } | null;
  onclose: () => void;
  onstarted: (session: string, at: { x: number; y: number } | null) => void;
};
export interface SessionSource {
  tiles(profile: string, desk: string): readonly SessionTile[];
  answer(session: string, ask: string, option: string): Promise<boolean>;
  retry?(session: string): Promise<boolean>;
  stop(session: string): Promise<boolean>;
  seen(session: string): void;
  loadView(): Promise<{ default: Component<SessionViewProps> }>;
  /** Starts the agent at once; its first screen is the running session. */
  loadStart(): Promise<{ default: Component<SessionStartProps> }>;
  /** Picks up a session the agent ran outside Zephium. */
  loadContinue(): Promise<{ default: Component<SessionStartProps> }>;
  handoff(
    target: string,
    payload: { kind: "session"; session: string } | { kind: "text"; text: string },
  ): Promise<boolean>;
  installed?(profile: string, space: string): Promise<readonly SessionInstalled[]>;
  leave?(session: string): Promise<boolean>;
  links?(profile: string, desk: string): readonly SessionLink[];
  /** Each resolves to null once native took it, else the words for why not. */
  link?(desk: string, from: string, to: string): Promise<string | null>;
  linkBack?(link: string, back: boolean): Promise<string | null>;
  unlink?(link: string): Promise<string | null>;
}

export { provideSessionSource, sessions } from "./registry.svelte";
