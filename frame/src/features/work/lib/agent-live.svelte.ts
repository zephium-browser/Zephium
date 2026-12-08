/**
 * A working agent's state on the desk, for the island to give it its place.
 * The agent line writes it while it stands docked; the desk only reads it.
 */
export type AgentLive = {
  /** The run is working now. */
  working: boolean;
  /** The run waits on the person: a question, an approval or a page. */
  waiting: boolean;
  /** The one line the agent says now, already in the person's words. */
  line: string;
  /** A finished run's line still stands, not yet put away. */
  told?: boolean;
  /** Puts a finished run's line away, so the island is its tools again. */
  rest?: () => void;
};

let current = $state.raw<AgentLive | null>(null);

export const agentLive = {
  get current() {
    return current;
  },
};

export function setAgentLive(next: AgentLive | null) {
  if (
    next &&
    current &&
    next.working === current.working &&
    next.waiting === current.waiting &&
    next.line === current.line &&
    !!next.told === !!current.told
  )
    return;
  current = next;
}
