import type { InstalledAgentV1 } from "$shared/ipc/bindings";
import * as m from "$shared/i18n/messages";

export const names = {
  claude_code: m.work_agent_claude,
  codex: m.work_agent_codex,
  gemini: m.work_agent_gemini,
};

export const marks = {
  claude_code: "anthropic",
  codex: "open_ai",
  gemini: "google",
} as const;

export function offered(agents: readonly InstalledAgentV1[], aiEnabled: boolean) {
  return aiEnabled ? agents : [];
}
