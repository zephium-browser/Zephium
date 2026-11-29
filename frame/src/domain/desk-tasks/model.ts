import type { SessionAgent, SessionAsk } from "$domain/sessions";

export type DeskTaskState = "todo" | "running" | "needs_you" | "waiting" | "done";
export type DeskTaskAgent = {
  id: string;
  agent: SessionAgent;
  lit: boolean;
  asking: boolean;
  seed?: string;
};
export type DeskTaskAsk =
  | {
      kind: "work";
      objective: string;
      step: string;
      text: string;
      options: { id: string; label: string; tone: "primary" | "neutral" | "danger" }[];
    }
  | { kind: "session"; session: string; ask: SessionAsk }
  | { kind: "failed"; objective: string; text: string };
export type DeskTask = {
  area: string;
  task: string | null;
  title: string;
  state: DeskTaskState;
  finished: boolean;
  due: { date: string; time: string | null } | null;
  agents: readonly DeskTaskAgent[];
  line: string | null;
  ask: DeskTaskAsk | null;
  picture: string | null;
  activity: number;
  completedAt: string | null;
};
