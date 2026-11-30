import type { SessionAgent } from "$domain/sessions";

const KEY = "zephium.field.agent";
const AGENTS: readonly SessionAgent[] = ["zephium", "claude_code", "codex", "gemini", "acp"];

/** The agent the field's Agent mode asks, as the person last chose it. */
export function rememberedAgent(): SessionAgent {
  try {
    const saved = globalThis.localStorage?.getItem(KEY);
    return AGENTS.find((agent) => agent === saved) ?? "zephium";
  } catch {
    return "zephium";
  }
}

export function rememberAgent(agent: SessionAgent) {
  try {
    globalThis.localStorage?.setItem(KEY, agent);
  } catch {
    // Kept for this window's life only.
  }
}
