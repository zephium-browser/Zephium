import type {
  AgentPicture,
  AgentVisit,
  AgentFound,
  AgentPart,
  MadeKind,
  AgentMade,
  AskChoice,
  AgentAsk,
  AgentRequest,
  AgentElsewhere,
  AgentSnapshot,
  AskRefusal,
  AgentIntent,
  AgentAnswer,
} from "$shared/ipc/desk-agent-wire";

export type {
  AgentVisit,
  AgentFound,
  AgentPart,
  MadeKind,
  AgentMade,
  AskChoice,
  AgentAsk,
  AgentRequest,
  AgentElsewhere,
  AgentSnapshot,
  AskRefusal,
  AgentIntent,
  AgentAnswer,
};

/** Native limits the frame mirrors to say them before asking, never to enforce them. */
export const MAX_RUNNING = 4;
export const MAX_DESK_AGENTS = 32;
export const MAX_PARTS = 16;
const MAX_VISITS = 64;
const MAX_FOUND = 16;
const MAX_MADE = 24;
const MAX_STEPS = 200;
const MAX_SOURCES = 64;
const MAX_ELSEWHERE = 32;
const MAX_ASK_TEXT = 2000;
const MAX_ASK_FACTS = 6;
const MAX_ASK_TOTAL = 99;
const TEXT = 300;
const LABEL = 120;
export const ASK_BYTES = 4096;

const HIDDEN = /[\p{Cc}\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/gu;

/** Text made fit to show: no control or reordering characters, one line, bounded. */
function line(text: unknown, limit = TEXT): string {
  const flat = String(text ?? "")
    .replace(HIDDEN, " ")
    .replace(/\s+/gu, " ")
    .trim();
  const chars = Array.from(flat);
  return chars.length > limit
    ? `${chars
        .slice(0, limit - 1)
        .join("")
        .trimEnd()}…`
    : flat;
}

const ID = /^[\w.:-]{1,64}$/u;
const fitId = (id: unknown): id is string => typeof id === "string" && ID.test(id);
const PICTURE =
  /^(?:zephium-preview:\/\/localhost|http:\/\/zephium-preview\.localhost)\/[\w/-]+\?v=\d{1,20}$/u;
const fitPicture = (value: unknown): AgentPicture | null =>
  typeof value === "string" && value.length <= 512 && PICTURE.test(value) ? value : null;

const ofIds = <T extends { id: unknown }>(list: readonly T[] | undefined, limit: number): T[] => {
  const seen = new Set<string>();
  const admitted: T[] = [];
  for (const one of list ?? []) {
    if (!fitId(one.id) || seen.has(one.id)) continue;
    seen.add(one.id);
    admitted.push(one);
    if (admitted.length === limit) break;
  }
  return admitted;
};

function visit(one: AgentVisit): AgentVisit | null {
  const title = line(one.title, LABEL);
  const host = line(one.host, LABEL);
  if (!title && !host) return null;
  return {
    ...one,
    title,
    host,
    picture: fitPicture(one.picture),
    tab: fitId(one.tab) ? one.tab : null,
  };
}

function part(one: AgentPart): AgentPart | null {
  const title = line(one.title, LABEL);
  if (!title) return null;
  const visits = ofIds(one.visits, MAX_VISITS).flatMap((each) => visit(each) ?? []);
  const known = new Set(visits.map((each) => each.id));
  return {
    ...one,
    title,
    now: one.now ? line(one.now, LABEL) || null : null,
    visits,
    found: ofIds(one.found, MAX_FOUND).flatMap((found) => {
      const text = line(found.text, LABEL);
      return text
        ? [{ ...found, text, visit: found.visit && known.has(found.visit) ? found.visit : null }]
        : [];
    }),
  };
}

function ask(one: AgentAsk | null): AgentAsk | null {
  if (!one || !fitId(one.id)) return null;
  const headline = line(one.headline);
  if (!headline) return null;
  const of = Math.max(1, Math.min(MAX_ASK_TOTAL, Math.floor(one.of) || 1));
  return {
    ...one,
    headline,
    exact: one.exact === null ? null : String(one.exact).slice(0, MAX_ASK_TEXT),
    facts: one.facts
      .slice(0, MAX_ASK_FACTS)
      .map((fact) => ({ label: line(fact.label, 40), value: line(fact.value, LABEL) })),
    host: line(one.host, LABEL),
    picture: fitPicture(one.picture),
    choices: [
      ...new Set(one.choices.filter((choice) => ["allow", "deny", "allow_site"].includes(choice))),
    ],
    at: Math.max(1, Math.min(of, Math.floor(one.at) || 1)),
    of,
  };
}

function request(one: AgentRequest): AgentRequest | null {
  const text = line(one.text);
  if (!text || !Number.isFinite(one.at)) return null;
  const parts = ofIds(one.parts, MAX_PARTS).flatMap((each) => part(each) ?? []);
  return {
    ...one,
    text,
    now: one.now ? line(one.now, LABEL) || null : null,
    end:
      one.end?.kind === "unknown" ? { kind: "unknown", site: line(one.end.site, LABEL) } : one.end,
    parts,
    reply: one.reply
      ? { headline: line(one.reply.headline, LABEL), text: line(one.reply.text, 480) }
      : null,
    made: ofIds(one.made, MAX_MADE).flatMap((made) =>
      made.data && typeof made.data === "object"
        ? [{ ...made, title: line(made.title, LABEL) }]
        : [],
    ),
    ask: one.state === "waiting" || one.ask?.state !== "waiting" ? ask(one.ask) : null,
    detail: {
      steps: ofIds(one.detail.steps, MAX_STEPS).map((step) => ({ ...step, text: line(step.text) })),
      sources: one.detail.sources
        .slice(0, MAX_SOURCES)
        .map((source) => ({ title: line(source.title, LABEL), host: line(source.host, LABEL) })),
      model: one.detail.model ? line(one.detail.model, 60) : null,
      seconds: Math.max(0, Math.floor(one.detail.seconds) || 0),
      cost: one.detail.cost ? line(one.detail.cost, 40) : null,
    },
  };
}

/** A snapshot as native sent it, made fit to draw: bounded, deduplicated, nameless things dropped. */
export function admit(snapshot: AgentSnapshot): AgentSnapshot {
  return {
    desk: fitId(snapshot.desk) ? snapshot.desk : null,
    requests: ofIds(snapshot.requests, MAX_DESK_AGENTS).flatMap((one) => request(one) ?? []),
    elsewhere: snapshot.elsewhere
      .filter((one) => fitId(one.desk) && one.desk !== snapshot.desk)
      .slice(0, MAX_ELSEWHERE)
      .map((one) => ({
        ...one,
        name: line(one.name, LABEL),
        working: Math.max(0, Math.floor(one.working) || 0),
        waiting: Math.max(0, Math.floor(one.waiting) || 0),
      }))
      .filter((one) => one.working + one.waiting > 0),
    running: Math.max(0, Math.floor(snapshot.running) || 0),
  };
}
