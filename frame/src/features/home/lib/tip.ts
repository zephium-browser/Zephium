import * as m from "$shared/i18n/messages";
import type { HomeNode } from "./layout";
import { NETWORK_NAME } from "./marks";
import { refusal, sectionRefusal } from "./refusal";
import { MADE_WORD, partSaid, requestSaid } from "./agent";

/** What a node is, from what is already held: nothing here asks for more. */
export type Tip = {
  title: string;
  host: string | null;
  kind: string;
  /** How it stands: why it could not be read, or that it is still being read. */
  note: string | null;
  known: readonly { id: string; label: string }[];
};

const KNOWN = 8;

/** What the pointer resting on a stop, or the keyboard arriving at it, shows of it. */
export function tipOf(node: HomeNode, stop: string): Tip | null {
  const base = { host: null, note: null, known: [] };
  switch (node.kind) {
    case "request":
      return { ...base, kind: m.home_hover_request(), title: node.search.text };
    case "results":
      return {
        ...base,
        kind: m.home_hover_results(),
        title: node.search.text,
        note:
          node.results.state === "failed"
            ? refusal(node.results.failure ?? "no_results")
            : node.results.state === "reading"
              ? m.home_results_reading()
              : null,
      };
    case "site": {
      const network = stop.startsWith("e:")
        ? node.social.find((one) => stop.endsWith(`/${one}`))
        : null;
      if (network) return { ...base, kind: node.place.title, title: NETWORK_NAME[network] };
      return {
        ...base,
        kind: m.home_hover_site(),
        title: node.place.title,
        host: node.place.host,
        note:
          node.place.state === "failed"
            ? refusal(node.place.failure ?? "unreadable")
            : node.place.state === "arriving"
              ? m.home_reading_site({ host: node.place.host })
              : null,
      };
    }
    case "section": {
      const site = node.place.title;
      const inside = node.inside;
      const held = node.row.menu
        ? node.row.inside?.state === "open"
          ? node.row.inside.rows
          : []
        : node.row.known;
      return {
        kind: node.action ? m.home_hover_action({ site }) : m.home_hover_section({ site }),
        title: node.row.label,
        host: node.row.host,
        note:
          inside?.state === "refused"
            ? sectionRefusal(inside.reason)
            : inside?.state === "opening"
              ? m.home_reading()
              : held.length && !node.open
                ? m.home_hover_held({ count: held.length })
                : null,
        known: node.open ? [] : held.slice(0, KNOWN).map(({ id, label }) => ({ id, label })),
      };
    }
    case "child":
      return { ...base, kind: m.home_on_site(), title: node.row.label, host: node.row.host };
    case "result":
      return {
        ...base,
        kind:
          node.also.kind === "video"
            ? m.home_video()
            : node.also.kind === "discussion"
              ? m.home_discussion()
              : m.home_also(),
        title: node.also.title,
        host: node.also.host,
      };
    case "page":
      return {
        ...base,
        kind: node.page.tab ? m.home_page_open() : m.home_hover_page(),
        title: node.page.title,
        host: node.page.host,
      };
    case "address":
      return {
        ...base,
        kind: m.home_hover_page(),
        title: node.entry.title || node.entry.host,
        host: node.entry.title ? node.entry.host : null,
      };
    case "agent":
    case "agentFolded":
      return {
        ...base,
        kind: m.agent_hover_request(),
        title: node.request.text,
        note: requestSaid(node.request).text,
      };
    case "part":
      return {
        ...base,
        kind: m.agent_hover_part(),
        title: node.part.title,
        note: partSaid(node.part).text,
      };
    case "visit":
      return {
        ...base,
        kind: node.visit.kind === "search" ? m.agent_hover_search() : m.agent_hover_page(),
        title: node.visit.title,
        host: node.visit.kind === "search" ? null : node.visit.host,
        note: node.found?.text ?? (node.visit.state === "live" ? m.agent_visit_live() : null),
      };
    case "reply":
      return node.request.reply
        ? { ...base, kind: m.agent_hover_reply(), title: node.request.reply.headline }
        : null;
    case "made":
      return {
        ...base,
        kind: `${m.agent_hover_made()} · ${MADE_WORD[node.made.kind]()}`,
        title: node.made.title || MADE_WORD[node.made.kind](),
      };
    default:
      return null;
  }
}
