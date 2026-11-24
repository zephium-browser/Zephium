import { beforeEach, expect, it, vi } from "vitest";
import { agentScene, cart, standingDesks, stopped } from "$shared/testing/desk-agents";
import type {
  AgentAnswer,
  AgentPort,
  AgentRequest,
  AgentSnapshot,
} from "$shared/ipc/desk-agent-wire";
import { askText, DeskAgents } from "../desk-agents.svelte";
import { admit, ASK_BYTES, MAX_DESK_AGENTS, MAX_PARTS } from "../model";

const DESK = "01JDESKLISBON0000000000001";
const BIDI_OVERRIDE = String.fromCharCode(0x202e);
let agents: DeskAgents;
let scene: ReturnType<typeof agentScene>;
beforeEach(async () => {
  agents = new DeskAgents();
  scene = agentScene({ desk: DESK, step: 10 });
  scene.set("desks");
  agents.connect(scene.port);
  agents.follow("profile/space", DESK);
  await agents.refresh();
});

const snapshot = (requests: AgentRequest[], more: Partial<AgentSnapshot> = {}): AgentSnapshot => ({
  desk: DESK,
  requests,
  elsewhere: [],
  running: 0,
  ...more,
});

it("is unavailable, and draws nothing, until native offers the agent on a desk", async () => {
  const none = new DeskAgents();
  none.follow("profile/space", DESK);
  await none.refresh();
  expect(none.available).toBe(false);
  expect(none.requests).toEqual([]);
  expect(await none.ask("plan a trip")).toEqual({ ok: false, refusal: null });
  const nowhere = new DeskAgents();
  nowhere.connect(scene.port);
  await nowhere.refresh();
  expect(nowhere.available).toBe(false);
});

it("draws what native reports, and only for the desk in front", async () => {
  expect(agents.requests.map((one) => one.id)).toEqual(["a-desks"]);
  const other = {
    ...scene.port,
    read: async () => snapshot([stopped()], { desk: "01JDESKOTHER" }),
  };
  agents.connect(other);
  await agents.refresh();
  expect(agents.requests).toEqual([]);
});

it("keeps a newer read over an older one that settles after it", async () => {
  let slow: (value: AgentSnapshot) => void = () => {};
  const reads = [
    new Promise<AgentSnapshot>((done) => (slow = done)),
    Promise.resolve(snapshot([standingDesks()])),
  ];
  const port: AgentPort = { read: () => reads.shift()!, watch: () => () => {}, call: vi.fn() };
  agents.connect(port);
  await agents.refresh();
  slow(snapshot([stopped()]));
  await Promise.resolve();
  expect(agents.requests.map((one) => one.id)).toEqual(["a-desks"]);
});

it("forgets a desk's requests the moment another desk is in front", async () => {
  agents.follow("profile/space", "01JDESKOTHER");
  expect(agents.requests).toEqual([]);
  expect(agents.available).toBe(true);
});

it("takes a request as admitted, never as done, and says why it refused one", async () => {
  const asked = await agents.ask("  plan four days\nin Lisbon  ");
  expect(asked.ok).toBe(true);
  const fresh = agents.requests.find((one) => asked.ok && one.id === asked.request);
  expect(fresh?.text).toBe("plan four days in Lisbon");
  expect(fresh?.state).toBe("starting");
  scene.refuse("model");
  expect(await agents.ask("again")).toEqual({ ok: false, refusal: "model" });
  expect(await agents.ask("   ")).toEqual({ ok: false, refusal: null });
});

it("says a broken call's outcome is unknown rather than that it failed", async () => {
  agents.connect({ ...scene.port, call: () => Promise.reject(new Error("gone")) });
  await agents.refresh();
  expect(await agents.ask("plan a trip")).toEqual({ ok: false, refusal: "unknown" });
});

it("holds a stop or an answer as settling until native reports it settled", async () => {
  scene.set("cart");
  await agents.refresh();
  const stop = agents.stop("a-cart");
  expect(agents.pending.has("a-cart")).toBe(true);
  await stop;
  expect(agents.pending.has("a-cart")).toBe(false);

  scene.set("cart");
  await agents.refresh();
  await agents.answer("a-cart", cart().ask!.id, "allow");
  expect(agents.requests.find((one) => one.id === "a-cart")?.ask?.state).toBe("allowed");
  expect(agents.pending.has("a-cart")).toBe(false);
});

it("names the limit before a request is sent: four at work, thirty-two on a desk", async () => {
  scene.set("limit");
  await agents.refresh();
  expect(agents.limit).toBe("running");
  const full = Array.from({ length: MAX_DESK_AGENTS }, (_, n) => ({ ...stopped(), id: `a-${n}` }));
  agents.connect({ ...scene.port, read: async () => snapshot(full) });
  await agents.refresh();
  expect(agents.limit).toBe("full");
});

it("marks the tabs the agent is using now, and lets go once it ends", async () => {
  scene.set("two");
  scene.tab("w4", "tab-1");
  await agents.refresh();
  expect(agents.driving.includes("tab-1")).toBe(true);
  await agents.stop("a-lisbon");
  expect(agents.driving.includes("tab-1")).toBe(false);
});

it("bounds what it shows: parts, ids, words and pictures from untrusted pages", () => {
  const long = standingDesks();
  const parts = Array.from({ length: MAX_PARTS + 4 }, (_, n) => ({
    ...long.parts[0]!,
    id: `p${n}`,
  }));
  const admitted = admit(
    snapshot([
      {
        ...long,
        text: `find${BIDI_OVERRIDE} me ${"a".repeat(400)}`,
        parts: [
          ...parts,
          { ...long.parts[0]!, id: "p0" },
          { ...long.parts[0]!, id: "bad id with spaces" },
          { ...long.parts[0]!, id: "p-empty", title: "  " },
        ],
        made: [
          { ...long.made[0]!, id: "m1" },
          { ...long.made[0]!, id: "m1" },
        ],
      },
      { ...long, id: "a-desks" },
      { ...stopped(), text: "" },
      { ...cart(), state: "working" },
    ]),
  );
  const [first] = admitted.requests;
  expect(admitted.requests).toHaveLength(2);
  expect(first!.text).not.toContain(BIDI_OVERRIDE);
  expect(Array.from(first!.text).length).toBeLessThanOrEqual(300);
  expect(first!.parts).toHaveLength(MAX_PARTS);
  expect(first!.made).toHaveLength(1);
  expect(admitted.requests[1]!.ask).toBeNull();
  const pictured = admit(
    snapshot([
      {
        ...long,
        parts: [
          {
            ...long.parts[0]!,
            visits: [
              { ...long.parts[0]!.visits[1]!, picture: "https://tracker.example/pixel.png" },
            ],
          },
        ],
      },
    ]),
  );
  expect(pictured.requests[0]!.parts[0]!.visits[0]!.picture).toBeNull();
});

it("keeps the words sent to the agent within their byte bound, whole characters only", () => {
  const sent = askText("é".repeat(ASK_BYTES));
  expect(new TextEncoder().encode(sent).length).toBeLessThanOrEqual(ASK_BYTES);
  expect(sent.endsWith("é")).toBe(true);
});

it("ignores a former scope's read and releases the old watcher when reconnecting", async () => {
  let readOld: (value: AgentSnapshot) => void = () => {};
  const old = new Promise<AgentSnapshot>((resolve) => (readOld = resolve));
  const unwatch = vi.fn();
  const read = vi.fn((scope: string) =>
    scope === "profile/space" ? old : Promise.resolve(snapshot([standingDesks()])),
  );
  agents.connect({ ...scene.port, read, watch: () => unwatch });
  agents.follow("other/space", DESK);
  await agents.refresh();
  readOld(snapshot([stopped()]));
  await old;
  expect(agents.requests.map((one) => one.id)).toEqual(["a-desks"]);
  expect(read).toHaveBeenCalledWith("other/space", DESK);
  agents.connect(null);
  expect(unwatch).toHaveBeenCalledOnce();
  expect(agents.requests).toEqual([]);
  expect(agents.elsewhere).toEqual([]);
  expect(agents.running).toBe(0);
});

it("keeps a stop pending through live snapshots and only sends one intent while it settles", async () => {
  scene.set("cart");
  const call = vi.fn<AgentPort["call"]>().mockResolvedValue({ kind: "applied" });
  agents.connect({ ...scene.port, call });
  await agents.refresh();
  expect(await agents.stop("a-cart")).toEqual({ ok: true });
  await agents.refresh();
  expect(agents.pending.get("a-cart")).toBeNull();
  expect(await agents.stop("a-cart")).toEqual({ ok: false, refusal: "busy" });
  expect(call).toHaveBeenCalledExactlyOnceWith({ kind: "stop", desk: DESK, request: "a-cart" });
  scene.set("states");
  await agents.refresh();
  expect(agents.pending.has("a-cart")).toBe(false);
});

it("keeps a new scope's pending answer when an old scope's call refuses", async () => {
  scene.set("cart");
  let refuseOld: (answer: AgentAnswer) => void = () => {};
  const old = new Promise<AgentAnswer>((resolve) => (refuseOld = resolve));
  const call = vi
    .fn<AgentPort["call"]>()
    .mockReturnValueOnce(old)
    .mockResolvedValue({ kind: "applied" });
  agents.connect({ ...scene.port, call });
  await agents.refresh();
  const first = agents.answer("a-cart", "k1", "deny");
  agents.follow("other/space", DESK);
  expect(agents.pending.has("a-cart")).toBe(false);
  await agents.refresh();
  expect(await agents.answer("a-cart", "k1", "allow")).toEqual({ ok: true });
  refuseOld({ kind: "refused", refusal: "busy" });
  expect(await first).toEqual({ ok: false, refusal: null });
  expect(agents.pending.get("a-cart")).toBe("k1");
  scene.set("empty");
  await agents.refresh();
  expect(agents.pending.has("a-cart")).toBe(false);
});

it("bounds all collections and the exact ask text before drawing them", () => {
  const waiting = cart();
  const pick = standingDesks().made[0]!;
  const base = waiting.parts[0]!;
  const make = <T>(count: number, item: (at: number) => T) =>
    Array.from({ length: count + 1 }, (_, at) => item(at));
  const oversized: AgentRequest = {
    ...waiting,
    parts: [
      {
        ...base,
        visits: make(64, (at) => ({ ...base.visits[0]!, id: `visit-${at}` })),
        found: make(16, (at) => ({ id: `found-${at}`, text: "Read this", visit: "visit-64" })),
      },
    ],
    made: make(24, (at) => ({ ...pick, id: `made-${at}` })),
    ask: {
      ...waiting.ask!,
      exact: "x".repeat(2001),
      facts: make(6, (at) => ({ label: `Fact ${at}`, value: "Value" })),
      choices: ["deny", "allow", "deny", "allow_site", "allow"],
      at: 101,
      of: 100,
    },
    detail: {
      ...waiting.detail,
      steps: make(200, (at) => ({ id: `step-${at}`, text: "Read", part: base.id })),
      sources: make(64, (at) => ({ title: `Page ${at}`, host: "example.com" })),
    },
  };
  const shown = admit(
    snapshot(
      make(MAX_DESK_AGENTS, (at) => (at === 0 ? oversized : { ...stopped(), id: `request-${at}` })),
    ),
  );
  expect(shown.requests).toHaveLength(MAX_DESK_AGENTS);
  expect(shown.requests.at(-1)?.id).toBe("request-31");
  const first = shown.requests[0]!;
  expect(first.parts[0]?.visits).toHaveLength(64);
  expect(first.parts[0]?.visits.at(-1)?.id).toBe("visit-63");
  expect(first.parts[0]?.found).toHaveLength(16);
  expect(first.parts[0]?.found.every(({ visit }) => visit === null)).toBe(true);
  expect(first.made).toHaveLength(24);
  expect(first.detail.steps).toHaveLength(200);
  expect(first.detail.sources).toHaveLength(64);
  expect(first.ask?.exact).toHaveLength(2000);
  expect(first.ask?.facts).toHaveLength(6);
  expect(first.ask?.choices).toEqual(["deny", "allow", "allow_site"]);
  expect(first.ask).toMatchObject({ at: 99, of: 99 });
});

it("drops invalid IDs and nameless visits and excludes this desk and idle desks from elsewhere", () => {
  const request = standingDesks();
  const part = request.parts[0]!;
  const visit = part.visits[0]!;
  const invalid = [
    part,
    { ...part },
    { ...part, id: "x".repeat(65) },
    { ...part, id: "p-blank", title: " " },
  ];
  const one = admit(
    snapshot(
      [
        {
          ...request,
          parts: [
            {
              ...part,
              visits: [
                {
                  ...visit,
                  id: "x".repeat(64),
                  title: `<b>Desk</b>${BIDI_OVERRIDE}\n\u0000 today`,
                },
                { ...visit, id: "blank", title: " ", host: BIDI_OVERRIDE },
              ],
            },
            ...invalid,
          ],
        },
      ],
      {
        elsewhere: [
          { desk: DESK, name: "Here", working: 1, waiting: 0 },
          { desk: "idle", name: "Idle", working: 0, waiting: -1 },
          { desk: "bad id", name: "Bad", working: 5, waiting: 0 },
          { desk: "other", name: `Kitchen${BIDI_OVERRIDE}\n`, working: 0, waiting: 1 },
        ],
      },
    ),
  );
  expect(one.requests[0]?.parts).toHaveLength(1);
  expect(one.requests[0]?.parts[0]?.visits).toEqual([
    {
      ...visit,
      id: "x".repeat(64),
      title: "<b>Desk</b> today",
    },
  ]);
  expect(one.elsewhere).toEqual([{ desk: "other", name: "Kitchen", working: 0, waiting: 1 }]);
});
