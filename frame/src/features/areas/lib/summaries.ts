import * as m from "$shared/i18n/messages";
import type { AgentModeRule, AreaConnections, AreaRules } from "$shared/ipc/bindings";

export const MODE_WORDS: Record<AgentModeRule, () => string> = {
  ask: m.area_mode_ask,
  read_only: m.area_mode_read_only,
  edits: m.area_mode_edits,
};

const repos = (count: number) =>
  count === 1 ? m.area_repos_one() : m.area_repos_many({ count: String(count) });
const folders = (count: number) =>
  count === 1 ? m.area_folders_one() : m.area_folders_many({ count: String(count) });

/** "2 repositories · 1 folder", or that nothing is connected. */
export function connectionsSummary(connections: AreaConnections): string {
  const parts = [
    connections.repos.length ? repos(connections.repos.length) : null,
    connections.folders.length ? folders(connections.folders.length) : null,
  ].filter((part) => part !== null);
  return parts.length ? parts.join(" · ") : m.area_connections_none();
}

/** The first line of the plain words, after the mode when agents are on. */
export function rulesSummary(rules: AreaRules, agents: boolean): string {
  const line = rules.text.trim().split(/\r?\n/u)[0]?.trim() ?? "";
  if (!agents) return line || m.area_rules_none();
  return line ? `${MODE_WORDS[rules.agent_mode]()} · ${line}` : MODE_WORDS[rules.agent_mode]();
}
