import type {
  DeskAgentAskV1,
  DeskAgentIntentV1_Deserialize,
  DeskAgentPartV1,
  DeskAgentRequestV1_Serialize,
  DeskAgentResponseV1_Serialize,
  DeskAgentSnapshotV1_Serialize,
  DeskAgentVisitV1,
  DeskAgentsChanged,
} from "$shared/ipc/bindings";
import { activeAsk } from "./asks";

export type {
  DeskAgentAskV1 as AgentAsk,
  DeskAgentFoundV1 as AgentFound,
  DeskAgentIntentV1_Deserialize as AgentIntent,
  DeskAgentMadeKindV1 as MadeKind,
  DeskAgentMadeV1_Serialize as AgentMade,
  DeskAgentPartV1 as AgentPart,
  DeskAgentRefusalV1 as AskRefusal,
  DeskAgentRequestV1_Serialize as AgentRequest,
  DeskAgentResponseV1_Serialize as AgentAnswer,
  DeskAgentSnapshotV1_Serialize as AgentSnapshot,
  DeskAgentVisitV1 as AgentVisit,
} from "$shared/ipc/bindings";

export type AgentPort = {
  call(intent: DeskAgentIntentV1_Deserialize): Promise<DeskAgentResponseV1_Serialize>;
  watch(changed: (event: DeskAgentsChanged) => void): (() => void) | Promise<() => void>;
};

export const MAX_RUNNING = 4;
export const MAX_DESK_AGENTS = 32;
export const MAX_PARTS = 16;
const MAX_VISITS = 64;
const MAX_FOUND = 16;
const MAX_MADE = 24;
const MAX_STEPS = 200;
const MAX_SOURCES = 64;
const MAX_ELSEWHERE = 32;
const MAX_ASKS = 64;
const MAX_ASK_TEXT = 2000;
const MAX_ASK_FACTS = 6;
const MAX_ASK_OPTIONS = 8;
const MAX_REPLY_POINTS = 5;
const MAX_REPLY_FIGURES = 4;
const MAX_PICTURE = 512;
const TEXT = 300;
const LABEL = 120;
const WIRE_TITLE = 240;
const WIRE_LINE = 480;
const MODEL = 60;
const COST = 40;
const MAX_DATE = 8.64e15;
const SNAPSHOT_ARTIFACT_BYTES = 16 * 1024;

const HIDDEN = /[\p{Cc}\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/gu;
const ID = /^[\w.:-]{1,64}$/u;
const PICTURE =
  /^(?:zephium-media:\/\/localhost|http:\/\/zephium-media\.localhost)\/(?:desk\/[\w-]+\/[\w-]+\/[\w-]+\?v=\d{1,20}|frame\/[\w-]+\/[\w-]+\/\d{1,10})$/u;

const PREVIEW =
  /^(?:zephium-media:\/\/localhost|http:\/\/zephium-media\.localhost)\/link\/[\w-]+\/[\w-]+\/[1-9]\d{0,19}$/u;
const preview = (value: unknown) =>
  typeof value === "string" && value.length <= MAX_PICTURE && PREVIEW.test(value) ? value : null;

const fitId = (id: unknown): id is string => typeof id === "string" && ID.test(id);
const picture = (value: string | null) =>
  typeof value === "string" && value.length <= MAX_PICTURE && PICTURE.test(value) ? value : null;
const count = (value: number) => (Number.isSafeInteger(value) ? Math.max(0, value) : 0);
const fits = (value: unknown, limit: number): value is string =>
  typeof value === "string" && value.length <= limit * 2 && Array.from(value).length <= limit;

function line(text: string, limit = TEXT): string {
  const flat = text.replace(HIDDEN, " ").replace(/\s+/gu, " ").trim();
  const chars = Array.from(flat);
  return chars.length > limit
    ? `${chars
        .slice(0, limit - 1)
        .join("")
        .trimEnd()}…`
    : flat;
}

function ofIds<T extends { id: string }>(list: T[], limit: number): T[] {
  const seen = new Set<string>();
  return list.slice(0, limit).filter(({ id }) => {
    if (!fitId(id) || seen.has(id)) return false;
    seen.add(id);
    return true;
  });
}

function visit(one: DeskAgentVisitV1): DeskAgentVisitV1 | null {
  const title = line(one.title, LABEL);
  const host = line(one.host, LABEL);
  return title || host
    ? {
        ...one,
        title,
        host,
        picture: picture(one.picture),
        ...(one.preview === undefined ? {} : { preview: preview(one.preview) }),
        tab: fitId(one.tab) ? one.tab : null,
      }
    : null;
}

function part(one: DeskAgentPartV1, visits: DeskAgentVisitV1[]): DeskAgentPartV1 | null {
  const title = line(one.title, LABEL);
  if (!title) return null;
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

function ask(one: DeskAgentAskV1, request: string): DeskAgentAskV1 | null {
  if (!["waiting", "decide_elsewhere", "allowed", "denied", "expired"].includes(one.state))
    return null;
  const indices = new Set<number>();
  const complete =
    fits(one.headline, MAX_ASK_TEXT) &&
    !!one.headline &&
    (one.exact === null || fits(one.exact, MAX_ASK_TEXT)) &&
    one.facts.length <= MAX_ASK_FACTS &&
    one.facts.every(({ label, value }) => fits(label, WIRE_TITLE) && fits(value, WIRE_TITLE)) &&
    one.options.length <= MAX_ASK_OPTIONS &&
    (!one.options.length ||
      (one.exact === null &&
        one.facts.length === 0 &&
        one.choices.includes("deny") &&
        !one.choices.includes("allow"))) &&
    one.options.every(({ index, label }) => {
      if (
        !Number.isInteger(index) ||
        index < 0 ||
        index >= MAX_ASK_OPTIONS ||
        indices.has(index) ||
        !fits(label, WIRE_TITLE) ||
        !label.length
      )
        return false;
      indices.add(index);
      return true;
    });
  const elsewhere = one.elsewhere;
  return {
    ...one,
    headline: complete ? one.headline : line(one.headline),
    asked_by: line(one.asked_by, LABEL),
    exact: complete ? one.exact : null,
    facts: complete ? one.facts : [],
    options: complete && one.state === "waiting" ? one.options : [],
    choices: activeAsk(one)
      ? [
          ...new Set(
            one.choices.filter(
              (choice) =>
                choice === "deny" ||
                (choice === "allow" && complete && one.state === "waiting" && !one.options.length),
            ),
          ),
        ]
      : [],
    elsewhere:
      one.state === "decide_elsewhere" &&
      elsewhere &&
      elsewhere.work === request &&
      elsewhere.step === one.id &&
      fitId(elsewhere.execution) &&
      fitId(elsewhere.step)
        ? elsewhere
        : null,
    host: line(one.host, LABEL),
    picture: picture(one.picture),
    at: activeAsk(one) && one.at <= one.of ? Math.min(MAX_ASKS, count(one.at)) : 0,
    of: activeAsk(one) ? Math.min(MAX_ASKS, count(one.of)) : 0,
  };
}

const encoder = new TextEncoder();

function request(one: DeskAgentRequestV1_Serialize): DeskAgentRequestV1_Serialize | null {
  const text = line(one.text);
  if (!text) return null;
  const parts = ofIds(one.parts, MAX_PARTS);
  const ids = new Set<string>();
  function visits(input: DeskAgentVisitV1[]) {
    return ofIds(input, MAX_VISITS).flatMap((item) => {
      if (ids.size >= MAX_VISITS || ids.has(item.id)) return [];
      ids.add(item.id);
      return visit(item) ?? [];
    });
  }
  const loose = visits(one.visits);
  const reply = one.reply;
  return {
    ...one,
    text: one.state === "not_started" && fits(one.text, MAX_ASK_TEXT) ? one.text : text,
    at: one.at !== null && Math.abs(one.at) <= MAX_DATE ? one.at : null,
    now: one.now ? line(one.now, LABEL) || null : null,
    end:
      one.end?.kind === "unknown" ? { kind: "unknown", site: line(one.end.site, LABEL) } : one.end,
    parts: parts.flatMap((each) => part(each, visits(each.visits)) ?? []),
    visits: loose,
    reply: reply
      ? {
          headline: line(reply.headline, LABEL),
          text: line(reply.text, WIRE_LINE),
          points: reply.points.slice(0, MAX_REPLY_POINTS).map((point) => line(point, WIRE_LINE)),
          figures: reply.figures.slice(0, MAX_REPLY_FIGURES).map(({ label, value, note }) => ({
            label: line(label, WIRE_TITLE),
            value: line(value, WIRE_TITLE),
            note: note ? line(note, WIRE_TITLE) : null,
          })),
        }
      : null,
    made: ofIds(one.made, MAX_MADE).flatMap((made) => {
      if (!fitId(made.execution) || !MADE_KINDS.has(made.kind)) return [];
      const data =
        made.data &&
        !made.withheld &&
        encoder.encode(JSON.stringify(made.data)).length <= SNAPSHOT_ARTIFACT_BYTES
          ? made.data
          : null;
      return [
        {
          ...made,
          title: line(made.title, LABEL),
          summary: line(made.summary, WIRE_LINE),
          data,
          withheld: data
            ? null
            : made.withheld === "size"
              ? ("size" as const)
              : ("unavailable" as const),
        },
      ];
    }),
    asks: ofIds(one.asks, MAX_ASKS).flatMap((item) =>
      one.state === "waiting" || !activeAsk(item) ? (ask(item, one.id) ?? []) : [],
    ),
    detail: {
      steps: ofIds(one.detail.steps, MAX_STEPS).map((step) => ({ ...step, text: line(step.text) })),
      sources: one.detail.sources
        .slice(0, MAX_SOURCES)
        .map((source) => ({ title: line(source.title, LABEL), host: line(source.host, LABEL) })),
      model: one.detail.model ? line(one.detail.model, MODEL) : null,
      seconds: count(one.detail.seconds),
      cost: one.detail.cost ? line(one.detail.cost, COST) : null,
    },
  };
}

const MADE_KINDS = new Set(["document", "table", "chart", "checklist", "plan", "code", "picks"]);

export function admit(snapshot: DeskAgentSnapshotV1_Serialize): DeskAgentSnapshotV1_Serialize {
  return {
    ...snapshot,
    requests: ofIds(snapshot.requests, MAX_DESK_AGENTS).flatMap((one) => request(one) ?? []),
    elsewhere: snapshot.elsewhere
      .slice(0, MAX_ELSEWHERE)
      .filter((one) => fitId(one.desk) && one.desk !== snapshot.desk)
      .map((one) => ({
        ...one,
        name: line(one.name, LABEL),
        working: count(one.working),
        waiting: count(one.waiting),
      }))
      .filter((one) => one.working + one.waiting > 0),
    running: count(snapshot.running),
  };
}
