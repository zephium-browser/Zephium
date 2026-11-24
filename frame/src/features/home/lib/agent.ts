import * as m from "$shared/i18n/messages";
import { live, type AgentPart, type AgentRequest, type MadeKind } from "$domain/desk-agents";

/** How a request's state reads: words, and whether they are at work (shimmer) or ask for the person. */
export type Said = { text: string; tone: "work" | "ask" | "quiet" };

/** The request's one state line: what it does now, that it needs the person, or how it ended. */
export function requestSaid(request: AgentRequest): Said {
  switch (request.state) {
    case "not_started":
      return { text: m.agent_state_not_started(), tone: "quiet" };
    case "starting":
      return { text: request.now ?? m.agent_state_starting(), tone: "work" };
    case "working":
      return { text: request.now ?? m.agent_state_working(), tone: "work" };
    case "waiting":
      return { text: m.agent_state_waiting(), tone: "ask" };
    case "done":
      return { text: m.agent_state_done(), tone: "quiet" };
    case "stopped":
      return {
        text: request.end?.kind === "budget" ? m.agent_state_budget() : m.agent_state_stopped(),
        tone: "quiet",
      };
    case "interrupted":
      return { text: m.agent_state_closed(), tone: "quiet" };
    case "unknown":
      return {
        text: m.agent_state_unknown({
          site: request.end?.kind === "unknown" ? request.end.site : "",
        }),
        tone: "ask",
      };
    case "failed":
      return {
        text: request.end?.kind === "provider" ? m.agent_state_provider() : m.agent_state_failed(),
        tone: "quiet",
      };
  }
}

/** The one way on from how a request ended, or null when there is none. */
export function wayOn(request: AgentRequest): string | null {
  if (request.state === "not_started") return m.agent_way_again();
  const end = request.end;
  if (!end || live(request.state)) return null;
  switch (end.kind) {
    case "stopped":
    case "closed":
    case "failed":
      return m.agent_way_again();
    case "budget":
      return m.agent_way_keep();
    case "provider":
      return end.fix === "settings" ? m.agent_way_settings() : m.agent_way_later();
    case "unknown":
      return visitAt(request, end.site) ? m.agent_way_check({ site: end.site }) : null;
  }
}

/** A part's one line: what it does now, or what came of it. */
export function partSaid(part: AgentPart): Said {
  switch (part.state) {
    case "working":
      return { text: part.now ?? m.agent_state_working(), tone: "work" };
    case "waiting":
      // The request says it needs the person; the part only says it waits.
      return { text: m.agent_part_waiting(), tone: "quiet" };
    case "failed":
      return { text: m.agent_part_failed(), tone: "quiet" };
    case "stopped":
      return { text: m.agent_part_stopped(), tone: "quiet" };
    case "done": {
      const pages = part.visits.length;
      const plain = part.found.find((one) => one.visit === null);
      return {
        text: plain
          ? plain.text
          : pages === 0
            ? m.agent_part_none()
            : pages === 1
              ? m.agent_part_page()
              : m.agent_part_pages({ count: pages }),
        tone: "quiet",
      };
    }
  }
}

export const MADE_WORD: Record<MadeKind, () => string> = {
  document: m.agent_made_document,
  table: m.agent_made_table,
  chart: m.agent_made_chart,
  checklist: m.agent_made_checklist,
  plan: m.agent_made_plan,
  code: m.agent_made_code,
  picks: m.agent_made_picks,
};

const MINUTES = new Intl.NumberFormat(undefined, {
  style: "unit",
  unit: "minute",
  unitDisplay: "short",
});
const SECONDS = new Intl.NumberFormat(undefined, {
  style: "unit",
  unit: "second",
  unitDisplay: "short",
});

/** How long it worked, in the larger unit once there is a minute of it. */
export const duration = (seconds: number) =>
  seconds >= 60 ? MINUTES.format(Math.round(seconds / 60)) : SECONDS.format(seconds);

export function visitAt(request: AgentRequest, host: string) {
  return [...request.visits, ...request.parts.flatMap((part) => part.visits)].findLast(
    (one) => one.host === host && one.kind === "page",
  );
}
