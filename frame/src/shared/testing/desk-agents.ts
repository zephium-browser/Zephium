/** The desk's agent as native would report it, answering the agent port in memory, played forward in time. */
import type { WorkArtifactDataV1_Deserialize } from "$shared/ipc/bindings";
import type {
  AgentAnswer,
  AgentAsk,
  AgentDetail,
  AgentElsewhere,
  AgentFound,
  AgentIntent,
  AgentMade,
  AgentPart,
  AgentPort,
  AgentRequest,
  AgentSnapshot,
  AgentVisit,
  AskRefusal,
  MadeKind,
} from "$shared/ipc/desk-agent-wire";
import { resultsPicture, sitePicture } from "./home-pictures";

const MINUTE = 60_000;

/**
 * Every page the fixture's agent goes through has a picture, named as native
 * names one so the controller admits it. The dev look draws each name as
 * the home scenes draw theirs; a page the agent is on draws anew each step.
 */
const PICTURE = /^zephium-preview:\/\/localhost\/agent\/([\w-]+)\/([\w-]+)\?v=(\d+)$/u;
const seen = new Map<string, { visit: AgentVisit; found: string | null; text: string }>();

function pictured(r: AgentRequest, revisions: Map<string, number>): AgentRequest {
  return {
    ...r,
    parts: r.parts.map((one) => ({
      ...one,
      visits: one.visits.map((visit) => {
        if (visit.picture) return visit;
        const key = `${r.id}/${visit.id}`;
        const found = one.found.find((item) => item.visit === visit.id)?.text ?? null;
        seen.set(key, { visit, found, text: r.text });
        return {
          ...visit,
          picture: `zephium-preview://localhost/agent/${key}?v=${revisions.get(key) ?? 1}`,
        };
      }),
    })),
  };
}

/** A fixture picture's name as an image a test page can show, or null for any other address. */
export function agentPicture(url: string): string | null {
  const match = PICTURE.exec(url);
  const held = match && seen.get(`${match[1]}/${match[2]}`);
  if (!match || !held) return null;
  const { visit, found } = held;
  const revision = Number(match[3]);
  if (visit.kind === "search")
    return resultsPicture(`agent|${match[1]}/${match[2]}`, visit.title, [
      { title: `${visit.title} — the best of it`, host: "timeout.com" },
      { title: `${visit.title}, a guide`, host: "lonelyplanet.com" },
      { title: `Reddit: ${visit.title}`, host: "reddit.com" },
    ]);
  // Read further, the page shows what was found on it, or more of itself.
  const words = revision <= 1 ? visit.title : (found ?? `${visit.title} · ${revision}`);
  return sitePicture(visit.host, words);
}

const page = (
  id: string,
  title: string,
  host: string,
  state: AgentVisit["state"] = "read",
  picture: string | null = null,
): AgentVisit => ({
  id,
  kind: "page",
  title,
  host,
  engine: null,
  icon: null,
  picture,
  state,
  tab: null,
});

const search = (id: string, words: string, state: AgentVisit["state"] = "read"): AgentVisit => ({
  id,
  kind: "search",
  title: words,
  host: "duckduckgo.com",
  engine: "duckduckgo",
  icon: null,
  picture: null,
  state,
  tab: null,
});

const found = (id: string, text: string, visit: string | null = null): AgentFound => ({
  id,
  text,
  visit,
});

const part = (
  id: string,
  title: string,
  visits: AgentVisit[],
  more: Partial<AgentPart> = {},
): AgentPart => ({ id, title, state: "done", now: null, visits, found: [], ...more });

const made = (
  id: string,
  kind: MadeKind,
  title: string,
  data: WorkArtifactDataV1_Deserialize,
): AgentMade => ({
  id,
  kind,
  title,
  data,
});

const detail = (steps: string[], seconds: number, cost: string | null = "$0.04"): AgentDetail => ({
  steps: steps.map((text, n) => ({ id: `t${n}`, text, part: null })),
  sources: [],
  model: "Claude Opus 5.5",
  seconds,
  cost,
});

function request(id: string, text: string, ago: number, more: Partial<AgentRequest>): AgentRequest {
  return {
    id,
    text,
    at: Date.now() - ago,
    state: "done",
    now: null,
    end: null,
    parts: [],
    reply: null,
    made: [],
    ask: null,
    detail: detail([], 0, null),
    ...more,
  };
}

const DESK_SHEET = made("m-desks-sheet", "table", "Three desks under $400", {
  kind: "sheet",
  columns: [
    { label: "Desk", kind: "entity" },
    { label: "Price", kind: "money", currency: "USD", best: "min" },
    { label: "Height range", kind: "text" },
    { label: "Wobble", kind: "text" },
    { label: "Rating", kind: "rating", best: "max" },
  ],
  rows: [
    { cells: ["Flexispot E7", "389", "58–123 cm", "Very little", "4.7/5"] },
    { cells: ["Fezibo 55in", "259", "72–117 cm", "Some at full height", "4.4/5"] },
    { cells: ["Uplift V2 Commercial", "399", "64–129 cm", "Very little", "4.8/5"] },
  ],
});

const DESK_PICKS = made("m-desks-picks", "picks", "The three to choose from", {
  kind: "picks",
  facet: "product",
  items: [
    {
      name: "Flexispot E7",
      subtitle: "Dual motor, 4 memory presets",
      logo_host: "flexispot.com",
      price: { display: "$389", amount: "389", currency: "USD" },
      rating: { value: "4.7", max: 5, count: 3120 },
      recommended: true,
      why: "Steadiest at standing height for the price.",
    },
    {
      name: "Fezibo 55in",
      subtitle: "Single motor",
      logo_host: "fezibo.com",
      price: { display: "$259", amount: "259", currency: "USD", was: "$299" },
      rating: { value: "4.4", max: 5, count: 980 },
    },
    {
      name: "Uplift V2 Commercial",
      subtitle: "On sale this week",
      logo_host: "upliftdesk.com",
      price: { display: "$399", amount: "399", currency: "USD", was: "$549" },
      rating: { value: "4.8", max: 5, count: 5400 },
    },
  ],
});

const DESK_CHART = made("m-desks-chart", "chart", "Price against steadiness", {
  kind: "plot",
  style: "bar",
  x: { kind: "category" },
  y: { label: "Price", format: "money", currency: "USD" },
  series: [
    {
      name: "Price",
      points: [
        { x: "Flexispot E7", y: "389" },
        { x: "Fezibo 55in", y: "259" },
        { x: "Uplift V2", y: "399" },
      ],
    },
  ],
  basis: "Listed prices on each maker's site today.",
});

/** A finished comparison: three parts, the pages they read, a reply and three made things. */
export const standingDesks = (ago = 26 * MINUTE): AgentRequest =>
  request("a-desks", "find me three standing desks under 400 and compare them", ago, {
    parts: [
      part(
        "p1",
        "Find desks under $400",
        [
          search("v1", "standing desk under 400"),
          page("v2", "The best standing desks", "nytimes.com"),
          page("v3", "Flexispot E7 Standing Desk", "amazon.com"),
          page("v4", "Fezibo Electric Standing Desk", "fezibo.com"),
          page("v5", "Uplift V2 Commercial", "upliftdesk.com"),
        ],
        {
          found: [
            found("f1", "Flexispot E7 · $389", "v3"),
            found("f2", "Fezibo 55in · $259", "v4"),
            found("f3", "Uplift V2 · $399 on sale", "v5"),
          ],
        },
      ),
      part(
        "p2",
        "Read what owners say",
        [
          page("v6", "r/StandingDesk: E7 after a year", "reddit.com"),
          page("v7", "Flexispot E7 review", "rtings.com"),
        ],
        { found: [found("f4", "E7 barely sways at 120 cm", "v7")] },
      ),
      part("p3", "Compare them side by side", []),
    ],
    reply: {
      headline: "The Flexispot E7 is the one to get under $400",
      text: "It is the steadiest at standing height and has the widest range. The Fezibo is $130 cheaper if a little sway does not bother you; the Uplift is on sale at $399 but only this week.",
    },
    made: [DESK_SHEET, DESK_PICKS, DESK_CHART],
    detail: {
      ...detail(
        [
          "Split the request into three parts",
          "Searched “standing desk under 400”",
          "Read The best standing desks on nytimes.com",
          "Read Flexispot E7 Standing Desk on amazon.com",
          "Read Fezibo Electric Standing Desk on fezibo.com",
          "Read Uplift V2 Commercial on upliftdesk.com",
          "Read r/StandingDesk: E7 after a year on reddit.com",
          "Read Flexispot E7 review on rtings.com",
          "Made Three desks under $400",
          "Made The three to choose from",
        ],
        94,
        "$0.06",
      ),
      sources: [
        { title: "The best standing desks", host: "nytimes.com" },
        { title: "Flexispot E7 review", host: "rtings.com" },
        { title: "r/StandingDesk: E7 after a year", host: "reddit.com" },
      ],
    },
  });

const LISBON_PLAN = made("m-lisbon-plan", "plan", "Four days in Lisbon", {
  kind: "plan",
  steps: [
    {
      date: "2027-03-11",
      when: "Thu",
      title: "Arrive, Alfama walk and fado",
      kind: "event",
      place: "Alfama",
    },
    { date: "2027-03-12", when: "Fri", title: "Belém and the MAAT", kind: "event", cost: "€22" },
    { date: "2027-03-13", when: "Sat", title: "Day in Sintra", kind: "travel", cost: "€16" },
    {
      date: "2027-03-14",
      when: "Sun",
      title: "LX Factory, sunset at Senhora do Monte",
      kind: "event",
    },
  ],
  total: { label: "Tickets and trains", value: "€38" },
});

const LISBON_LIST = made("m-lisbon-list", "checklist", "Before you go", {
  kind: "list",
  style: "todo",
  items: [
    { title: "Book Pena Palace for Saturday morning", done: true },
    { title: "Buy a Viva Viagem card at the airport" },
    { title: "Reserve fado in Alfama for Thursday" },
    { title: "Pack a rain jacket: March showers" },
  ],
});

/** Planning a trip, step after step: each step is what native would report next. */
const LISBON_STEPS: ((request: AgentRequest) => AgentRequest)[] = [
  (r) => ({ ...r, state: "working", now: "Planning the parts" }),
  (r) => ({
    ...r,
    now: "Looking for where to stay",
    parts: [
      part("l1", "Where to stay", [], { state: "working", now: "Searching" }),
      part("l2", "What is on in March", [], { state: "working", now: "Waiting its turn" }),
      part("l3", "Getting around", [], { state: "working", now: "Waiting its turn" }),
    ],
  }),
  (r) =>
    visit(
      r,
      "l1",
      search("w1", "lisbon where to stay alfama chiado", "live"),
      "Reading the results",
    ),
  (r) =>
    visit(
      r,
      "l1",
      page("w2", "Where to stay in Lisbon", "lisbonlux.com", "live"),
      "Reading lisbonlux.com",
    ),
  (r) =>
    visit(
      r,
      "l2",
      page("w3", "Lisbon in March: what's on", "visitlisboa.com", "live"),
      "Reading visitlisboa.com",
    ),
  (r) =>
    foundIn(
      visit(r, "l1", page("w4", "Memmo Alfama", "booking.com", "live"), "Reading booking.com"),
      "l1",
      found("g1", "Memmo Alfama · €210/night", "w4"),
    ),
  (r) =>
    foundIn(
      visit(
        r,
        "l3",
        page("w5", "Metro and trams", "metrolisboa.pt", "live"),
        "Reading metrolisboa.pt",
      ),
      "l2",
      found("g2", "Fado nights all week", "w3"),
    ),
  (r) => done(foundIn(r, "l3", found("g3", "Viva Viagem card · €6.80/day", "w5")), "l3"),
  (r) =>
    foundIn(
      visit(r, "l2", page("w6", "Sintra day trip", "timeout.com", "live"), "Reading timeout.com"),
      "l2",
      found("g4", "Sintra by train · 40 min", "w6"),
    ),
  (r) => done(done(r, "l1"), "l2"),
  (r) => ({ ...r, now: "Writing the plan" }),
  (r) => ({
    ...r,
    reply: {
      headline: "Four days, staying in Alfama",
      text: "Thursday in Alfama with fado, Belém on Friday, Sintra by train on Saturday and LX Factory on Sunday. Memmo Alfama is €210 a night and close to the tram.",
    },
  }),
  (r) => ({ ...r, made: [LISBON_PLAN] }),
  (r) => ({ ...r, made: [LISBON_PLAN, LISBON_LIST], state: "done", now: null }),
];

function visit(r: AgentRequest, partId: string, next: AgentVisit, now: string): AgentRequest {
  return {
    ...r,
    now,
    parts: r.parts.map((one) =>
      one.id === partId
        ? {
            ...one,
            now,
            visits: [
              ...one.visits.map((v) => (v.state === "live" ? { ...v, state: "read" as const } : v)),
              next,
            ],
          }
        : one,
    ),
  };
}

function foundIn(r: AgentRequest, partId: string, next: AgentFound): AgentRequest {
  return {
    ...r,
    parts: r.parts.map((one) =>
      one.id === partId ? { ...one, found: [...one.found, next] } : one,
    ),
  };
}

function done(r: AgentRequest, partId: string): AgentRequest {
  return {
    ...r,
    parts: r.parts.map((one) =>
      one.id === partId
        ? {
            ...one,
            state: "done" as const,
            now: null,
            visits: one.visits.map((v) =>
              v.state === "live" ? { ...v, state: "read" as const } : v,
            ),
          }
        : one,
    ),
  };
}

const lisbonStart = (): AgentRequest =>
  request("a-lisbon", "plan four days in Lisbon in March", 0, {
    state: "starting",
    now: "Starting",
    detail: detail(["Split the request into three parts", "Searched where to stay"], 41),
  });

/** The trip after `steps` of its steps, or all of them. */
export function lisbon(steps = LISBON_STEPS.length): AgentRequest {
  let r = lisbonStart();
  for (const step of LISBON_STEPS.slice(0, steps)) r = step(r);
  return r;
}
export const LISBON_LENGTH = LISBON_STEPS.length;

const ASK: AgentAsk = {
  id: "k1",
  headline: "Add the Flexispot E7 to your cart on amazon.com",
  exact: null,
  facts: [
    { label: "Price", value: "$389.99" },
    { label: "Arrives", value: "Thursday" },
  ],
  host: "amazon.com",
  picture: null,
  choices: ["deny", "allow"],
  state: "waiting",
  at: 1,
  of: 1,
};

/** A request on a signed-in site, waiting for the person before it puts something in a cart. */
export const cart = (state: AgentAsk["state"] = "waiting", ago = 3 * MINUTE): AgentRequest =>
  request("a-cart", "put the Flexispot E7 in my amazon cart", ago, {
    state: state === "waiting" ? "waiting" : state === "allowed" ? "working" : "working",
    now: state === "waiting" ? "Needs you" : "Adding it to the cart",
    parts: [
      part(
        "c1",
        "Add it to the cart",
        [
          page(
            "x1",
            "Flexispot E7 Standing Desk",
            "amazon.com",
            state === "waiting" ? "live" : "live",
          ),
        ],
        {
          state: state === "waiting" ? "waiting" : "working",
          now: state === "waiting" ? "Needs you" : "Adding to cart",
        },
      ),
    ],
    ask: { ...ASK, state },
    detail: detail(
      ["Opened Flexispot E7 Standing Desk on amazon.com", "Asked before adding it to the cart"],
      18,
    ),
  });

/** A request waiting for the person to sign in to the site it needs. */
const signin = (ago = 4 * MINUTE): AgentRequest =>
  request("a-signin", "what did I order on amazon last month", ago, {
    state: "waiting",
    now: "Needs you to sign in",
    parts: [
      part("s1", "Read your orders", [page("y1", "Sign in", "amazon.com", "signin")], {
        state: "waiting",
        now: "Needs you to sign in",
      }),
    ],
    detail: detail(["Opened Your Orders on amazon.com", "The site asked to sign in"], 9),
  });

/** A request the person stopped halfway: what it read stays. */
export const stopped = (ago = 48 * MINUTE): AgentRequest =>
  request("a-stopped", "find a dentist near me open on saturdays", ago, {
    state: "stopped",
    end: { kind: "stopped" },
    parts: [
      part(
        "d1",
        "Find dentists open Saturday",
        [search("z1", "dentist open saturday"), page("z2", "Dentists near you", "zocdoc.com")],
        { state: "stopped", found: [found("e1", "Smile Studio · Sat 9–14", "z2")] },
      ),
    ],
    detail: detail(
      [
        "Searched “dentist open saturday”",
        "Read Dentists near you on zocdoc.com",
        "Stopped by you",
      ],
      22,
    ),
  });

/** A request the provider refused: one sentence and one fix. */
const failed = (ago = 70 * MINUTE): AgentRequest =>
  request("a-failed", "summarise this week's tech news", ago, {
    state: "failed",
    end: { kind: "provider", fix: "settings" },
    parts: [],
    detail: detail(["The model provider refused the key"], 2, null),
  });

/** A request Zephium closed on. */
const interrupted = (ago = 3 * 60 * MINUTE): AgentRequest =>
  request("a-closed", "compare 3 robot vacuums for pet hair", ago, {
    state: "interrupted",
    end: { kind: "closed" },
    parts: [
      part(
        "r1",
        "Find robot vacuums",
        [search("q1", "robot vacuum pet hair"), page("q2", "Best robot vacuums", "rtings.com")],
        { state: "stopped" },
      ),
    ],
    detail: detail(
      ["Searched “robot vacuum pet hair”", "Read Best robot vacuums on rtings.com"],
      31,
    ),
  });

/** A request whose outward step may or may not have happened: never retried. */
const unknown = (ago = 5 * 60 * MINUTE): AgentRequest =>
  request("a-unknown", "tell the team on slack the demo moved to 3pm", ago, {
    state: "unknown",
    end: { kind: "unknown", site: "slack.com" },
    parts: [part("u1", "Post in #team", [page("n1", "#team", "slack.com")], { state: "failed" })],
    detail: detail(["Opened #team on slack.com", "Sent the message; no answer came back"], 12),
  });

/** A long request: many parts and many made things, to fold. */
export const many = (ago = 12 * MINUTE): AgentRequest =>
  request(
    "a-many",
    "research the 16 best note-taking apps and compare them on price, sync and privacy",
    ago,
    {
      parts: Array.from({ length: 16 }, (_, n) =>
        part(
          `m${n}`,
          `Look at app ${n + 1}`,
          Array.from({ length: 6 }, (_, k) =>
            page(`m${n}v${k}`, `Page ${k + 1}`, `app${n + 1}.com`),
          ),
          {
            found: [found(`m${n}f`, `App ${n + 1} · $${4 + n}/month`, `m${n}v0`)],
          },
        ),
      ),
      reply: {
        headline: "Obsidian and Standard Notes lead on privacy",
        text: "Of the sixteen, two keep notes on your own device by default.",
      },
      made: [
        DESK_SHEET,
        DESK_CHART,
        DESK_PICKS,
        LISBON_PLAN,
        LISBON_LIST,
        DESK_SHEET,
        DESK_CHART,
        DESK_PICKS,
        LISBON_PLAN,
        LISBON_LIST,
      ].map((one, n) => ({ ...one, id: `${one.id}-${n}` })),
      detail: detail(["Split the request into sixteen parts"], 412, "$0.71"),
    },
  );

const ELSEWHERE: readonly AgentElsewhere[] = [
  { desk: "01JDESKKITCHEN000000000001", name: "Kitchen", working: 1, waiting: 0 },
];

export type AgentSceneName =
  "desks" | "lisbon" | "cart" | "signin" | "states" | "two" | "many" | "limit" | "empty";

const SCENES: Record<
  AgentSceneName,
  () => { requests: AgentRequest[]; running?: number; elsewhere?: readonly AgentElsewhere[] }
> = {
  empty: () => ({ requests: [] }),
  desks: () => ({ requests: [standingDesks(2 * MINUTE)] }),
  lisbon: () => ({ requests: [lisbon(), standingDesks()] }),
  cart: () => ({ requests: [cart(), standingDesks()] }),
  signin: () => ({ requests: [signin(), standingDesks()] }),
  states: () => ({
    requests: [stopped(), failed(), interrupted(), unknown(), standingDesks(20 * MINUTE)],
  }),
  two: () => ({ requests: [lisbon(6), cart("waiting", 9 * MINUTE)], elsewhere: ELSEWHERE }),
  many: () => ({ requests: [many()] }),
  limit: () => ({ requests: [lisbon(4)], running: 4, elsewhere: ELSEWHERE }),
};

type Options = { desk: string; delay?: number; step?: number };

/** The agent port in memory: a scene, played forward when asked, answering intent as native would. */
export function agentScene({ desk, delay = 0, step = 1400 }: Options) {
  let requests: AgentRequest[] = [];
  let running: number | null = null;
  let elsewhere: readonly AgentElsewhere[] = [];
  let refusal: AskRefusal | null = null;
  const listeners = new Set<() => void>();
  const timers = new Set<ReturnType<typeof setTimeout>>();
  /** How many steps each page has been the one the agent is on. */
  const revisions = new Map<string, number>();
  const changed = () => listeners.forEach((listener) => listener());
  const later = (ms: number, run: () => void) => {
    const timer = setTimeout(() => {
      timers.delete(timer);
      run();
    }, ms);
    timers.add(timer);
  };
  const put = (next: AgentRequest) => {
    for (const one of next.parts)
      for (const visit of one.visits)
        if (visit.state === "live") {
          const key = `${next.id}/${visit.id}`;
          revisions.set(key, (revisions.get(key) ?? 0) + 1);
        }
    requests = requests.some((one) => one.id === next.id)
      ? requests.map((one) => (one.id === next.id ? next : one))
      : [next, ...requests];
    changed();
  };
  const find = (id: string) => requests.find((one) => one.id === id);

  /** Plays a request forward from where it stands, one step every `step` ms. */
  function play(id: string, steps: ((r: AgentRequest) => AgentRequest)[]) {
    let at = 0;
    const next = () => {
      const now = find(id);
      if (!now || !["starting", "working"].includes(now.state) || at >= steps.length) return;
      put(steps[at++]!(now));
      later(step, next);
    };
    later(step, next);
  }

  const port: AgentPort = {
    async read() {
      if (delay) await new Promise((done) => setTimeout(done, delay));
      const live = requests.filter((one) =>
        ["starting", "working", "waiting"].includes(one.state),
      ).length;
      const snapshot: AgentSnapshot = {
        desk,
        requests: [...requests].sort((a, b) => b.at - a.at).map((one) => pictured(one, revisions)),
        elsewhere,
        running: running ?? live + elsewhere.reduce((sum, one) => sum + one.working, 0),
      };
      return structuredClone(snapshot);
    },
    watch(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    async call(intent: AgentIntent): Promise<AgentAnswer> {
      if (delay) await new Promise((done) => setTimeout(done, delay));
      if (refusal) {
        const said = refusal;
        refusal = null;
        return { kind: "refused", refusal: said };
      }
      if (intent.kind === "ask") {
        const id = `a-asked-${Date.now().toString(36)}`;
        put({ ...lisbonStart(), id, text: intent.text, at: Date.now() });
        play(id, LISBON_STEPS);
        return { kind: "admitted", request: id };
      }
      const now = find(intent.request);
      if (!now) return { kind: "refused", refusal: "busy" };
      if (intent.kind === "stop")
        put({
          ...now,
          state: "stopped",
          now: null,
          end: { kind: "stopped" },
          ask: now.ask ? { ...now.ask, state: "denied" } : null,
          parts: now.parts.map((one) => ({
            ...one,
            state: one.state === "done" ? "done" : "stopped",
            now: null,
            visits: one.visits.map((v) =>
              v.state === "live" ? { ...v, state: "read" as const } : v,
            ),
          })),
        });
      else if (intent.kind === "answer" && now.ask) {
        const allowed = intent.choice !== "deny";
        put({
          ...now,
          state: allowed ? "working" : "done",
          now: allowed ? "Adding it to the cart" : null,
          ask: { ...now.ask, state: allowed ? "allowed" : "denied" },
          parts: now.parts.map((one) => ({
            ...one,
            state: allowed ? "working" : "done",
            now: allowed ? "Adding to cart" : null,
          })),
          ...(allowed
            ? {}
            : {
                reply: {
                  headline: "Nothing was added to your cart",
                  text: "You said no, so the Flexispot E7 stays where it was.",
                },
              }),
        });
      } else if (intent.kind === "forget") {
        requests = requests.filter((one) => one.id !== now.id);
        changed();
      } else if (intent.kind === "again" || intent.kind === "keep_going") {
        put({ ...lisbonStart(), id: `${now.id}-again`, text: now.text, at: Date.now() });
        play(`${now.id}-again`, LISBON_STEPS);
      }
      return { kind: "applied" };
    },
  };

  return {
    port,
    /** Sets the desk's requests to a scene as it stands. */
    set(name: AgentSceneName) {
      timers.forEach(clearTimeout);
      timers.clear();
      const scene = SCENES[name]();
      requests = scene.requests;
      running = scene.running ?? null;
      elsewhere = scene.elsewhere ?? [];
      changed();
    },
    /** Starts the trip from nothing and plays it forward. */
    live() {
      timers.forEach(clearTimeout);
      timers.clear();
      requests = [lisbonStart(), ...requests.filter((one) => one.id !== "a-lisbon")];
      changed();
      play("a-lisbon", LISBON_STEPS);
    },
    /** The next intent is refused for this reason. */
    refuse(next: AskRefusal) {
      refusal = next;
    },
    /** A visit of the trip belongs to this desk as a tab, for the left side. */
    tab(visit: string, tab: string) {
      requests = requests.map((one) => ({
        ...one,
        parts: one.parts.map((p) => ({
          ...p,
          visits: p.visits.map((v) => (v.id === visit ? { ...v, tab } : v)),
        })),
      }));
      changed();
    },
    dispose() {
      timers.forEach(clearTimeout);
      timers.clear();
      listeners.clear();
    },
  };
}
