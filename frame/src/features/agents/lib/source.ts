import {
  agentIntent,
  agentSessions,
  type AgentDeskAreas,
  type AgentResultRef,
  type AgentTransport,
} from "$domain/agent-sessions";
import { provideSessionSource, type SessionSource } from "$domain/sessions";
import { tabs } from "$domain/tabs";
import {
  agentKind,
  failureLabel,
  linkRefusal,
  secondaryOption,
  stateLabel,
  tileState,
} from "./words";
import { textHandoff } from "./handoff";

export function areaTask(profile: string, space: string, area: string) {
  const desk = tabs.selectedDeskId();
  return desk
    ? (agentSessions
        .areas(profile, space, desk)
        .find((row) => row.area === area && row.task !== null)?.area ?? null)
    : null;
}

export async function handResult(target: string, from: AgentResultRef) {
  if (target === from.session || !agentSessions.session(from.session)) return false;
  if (!agentSessions.session(target)) return false;
  const finish = agentSessions.prepareHandoff(target);
  const result = await agentIntent((client) => client.resolveHandoff(target, from), target);
  return finish(result.kind === "settled" ? { kind: "result", chip: result.value } : undefined);
}

type SessionViews = Pick<SessionSource, "loadView" | "loadStart" | "loadContinue">;

function linkOf(id: string) {
  const space = tabs.activeSpaceId();
  for (const row of space ? agentSessions.bySpace(space) : []) {
    if (!row.home_desk) continue;
    const found = agentSessions.links(row.home_desk).find((link) => link.id === id);
    if (found) return found;
  }
  return undefined;
}

const base: Omit<SessionSource, keyof SessionViews> = {
  tiles(profile, desk) {
    const space = tabs.activeSpaceId();
    if (!space || desk !== tabs.selectedDeskId() || !agentSessions.matches(profile, space))
      return [];
    const needs = agentSessions.needs(space);
    const areas = agentSessions.areas(profile, space, desk);
    return agentSessions.bySpace(space).flatMap((row) => {
      const tile = agentSessions.tile(row.session) ?? row;
      const home = tile.home_desk ?? row.home_desk ?? null;
      const area =
        home === desk
          ? row.task
          : areas.find((entry) => entry.area === row.task && entry.task)?.area;
      if (area === undefined) return [];
      const ask = needs.find((need) => need.session === row.session && need.task === row.task);
      const updatedAt = Date.parse(tile.updated_at) || 0;
      return [
        {
          id: tile.session,
          area,
          agent: agentKind(tile.provider),
          title: tile.title,
          request: tile.request ?? "",
          model: tile.model_label || null,
          folder: tile.folder_name || null,
          continuity: tile.origin,
          pair:
            tile.pair_role && tile.pair_progress
              ? { role: tile.pair_role, ...tile.pair_progress }
              : null,
          state: ask
            ? "needs_you"
            : tile.state.kind === "ready" && tile.attention_reason === "finished"
              ? "done"
              : tileState(tile.state),
          retryable: tile.state.kind === "failed" && row.failure?.action === "restart",
          reason:
            tile.state.kind === "failed"
              ? failureLabel(tile.state.value)
              : tile.state.kind === "starting"
                ? stateLabel(tile.state)
                : tile.line || null,
          tail: (tile.tail ?? []).map((entry) => ({ ...entry, at: Date.parse(entry.at) || 0 })),
          ask: ask
            ? {
                id: ask.request,
                kind: ask.kind.kind === "question" ? "question" : "approval",
                text: ask.summary,
                detail: ask.kind.kind === "command" ? ask.kind.command.slice(0, 400) : null,
                options: ask.options.map((option) => ({
                  id: option.native,
                  label: option.label,
                  tone: secondaryOption(option.kind) ? "neutral" : "primary",
                })),
              }
            : null,
          lit: agentSessions.lit(tile),
          startedAt: Date.parse(tile.started_at ?? "") || 0,
          updatedAt,
          desk: home,
          changedFiles: tile.changed_files,
          plan: tile.plan,
        },
      ];
    });
  },
  async answer(session, ask, option) {
    const task = agentSessions.session(session)?.task;
    const request = agentSessions
      .requests(session)
      .find((row) => row.request === ask && row.task === task);
    if (!request?.options.some((row) => row.native === option)) return false;
    return (
      (
        await agentIntent(
          (client) => client.answer(session, ask, { kind: "option", native: option }),
          session,
        )
      ).kind === "settled"
    );
  },
  async retry(session) {
    return (await agentIntent((client) => client.restart(session), session)).kind === "settled";
  },
  async stop(session) {
    return (await agentIntent((client) => client.stop(session), session)).kind === "settled";
  },
  seen: (session) => agentSessions.seen(session),
  async installed(profile, space) {
    const result = await agentIntent((client) => client.providers(false), { profile, space });
    if (result.kind !== "settled") return [];
    const rows = result.value.filter((row) => row.path && !row.below_floor);
    return rows.flatMap((row, at) => {
      const agent = agentKind(row.provider);
      return rows.findIndex((one) => agentKind(one.provider) === agent) === at
        ? [{ agent, label: row.provider.label }]
        : [];
    });
  },
  async leave(session) {
    return (await agentIntent((client) => client.leave(session), session)).kind === "settled";
  },
  links(profile, desk) {
    return agentSessions.matches(profile) ? agentSessions.links(desk) : [];
  },
  async link(desk, from, to) {
    const result = await agentIntent((client) => client.link(desk, from, to), from);
    if (result.kind === "refused") return linkRefusal(result.reason);
    agentSessions.linked(result.value);
    return null;
  },
  async linkBack(link, back) {
    const known = linkOf(link);
    if (!known) return linkRefusal("not_found");
    const result = await agentIntent((client) => client.linkBack(link, back, null), known.from);
    if (result.kind === "refused") return linkRefusal(result.reason);
    agentSessions.linked(result.value);
    return null;
  },
  async unlink(link) {
    const known = linkOf(link);
    if (!known) return linkRefusal("not_found");
    const result = await agentIntent((client) => client.unlink(link), known.from);
    if (result.kind === "refused") return linkRefusal(result.reason);
    agentSessions.unlinked(known.desk, link);
    return null;
  },
  async handoff(target, payload) {
    if (!agentSessions.session(target)) return false;
    if (payload.kind === "session") return handResult(target, { session: payload.session });
    const draft = textHandoff(payload.text);
    if (!draft) return false;
    return agentSessions.prepareHandoff(target)(draft);
  },
};

export function installAgentSessions(
  views: SessionViews,
  client: AgentTransport,
  areas?: AgentDeskAreas,
) {
  const dispose = agentSessions.install(
    client,
    () => {
      const profile = tabs.profile();
      const space = tabs.activeSpaceId();
      return profile && profile.kind !== "incognito" && space
        ? { profile: profile.id, space }
        : null;
    },
    areas,
  );
  const unregister = provideSessionSource({ ...base, ...views });
  return () => {
    unregister();
    dispose();
  };
}
