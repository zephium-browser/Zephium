import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { agentScene, cart, standingDesks, stopped } from "$shared/testing/desk-agents";
import { DeskAgents } from "../desk-agents.svelte";
import {
  admit,
  MAX_DESK_AGENTS,
  MAX_PARTS,
  type AgentAnswer,
  type AgentAsk,
  type AgentIntent,
  type AgentPort,
  type AgentRequest,
  type AgentSnapshot,
  type AskRefusal,
} from "../model";
import type { AskSelection } from "../asks";
import { refusalText } from "../words";

const DESK = "01JDESKLISBON0000000000001";
const OTHER = "01JDESKOTHER";
const BIDI = String.fromCharCode(0x202e);
let agents: DeskAgents;
let scene: ReturnType<typeof agentScene>;
beforeEach(() => {
  agents = new DeskAgents();
  scene = agentScene({ desk: DESK, step: 10 });
  agents.follow("profile/space", DESK);
});
afterEach(async () => {
  scene.dispose();
  await agents.connect(null);
});

const snapshot = (requests: AgentRequest[], more: Partial<AgentSnapshot> = {}): AgentSnapshot => ({
  desk: DESK,
  requests,
  elsewhere: [],
  running: 0,
  omitted: 0,
  unreadable: 0,
  ...more,
});
const read = (requests: AgentRequest[], more?: Partial<AgentSnapshot>): AgentAnswer => ({
  kind: "snapshot",
  snapshot: snapshot(requests, more),
});
const applied = { kind: "applied" } as const;
const waiting = cart();
const file = waiting.asks[0]!;
const question: AgentAsk = {
  ...file,
  headline: "Which text should the note use?",
  exact: null,
  facts: [],
  choices: ["deny"],
  options: [
    { index: 0, label: "First" },
    { index: 4, label: "Fifth" },
  ],
};
const elsewhere = cart("decide_elsewhere").asks[0]!;

async function connect(requests: AgentRequest[], reply: AgentAnswer = applied) {
  const call = vi.fn<(intent: AgentIntent) => Promise<AgentAnswer>>().mockResolvedValue(reply);
  const reads = vi.fn().mockResolvedValue(read(requests));
  let emit: Parameters<AgentPort["watch"]>[0] = () => {};
  const unwatch = vi.fn();
  await agents.connect({
    call: (intent) => (intent.kind === "read" ? reads(intent.desk) : call(intent)),
    watch: (listener) => {
      emit = listener;
      return unwatch;
    },
  });
  return { call, reads, emit, unwatch };
}

it("is unavailable until a matching native snapshot, including for a connected refused port", async () => {
  expect(agents.available).toBe(false);
  const port = await connect([standingDesks()]);
  expect(agents.available).toBe(true);
  expect(agents.requests.map(({ id }) => id)).toEqual(["a-desks"]);
  port.reads.mockResolvedValue(read([stopped()], { desk: OTHER }));
  await agents.follow("profile/space", OTHER);
  expect(agents.requests.map(({ id }) => id)).toEqual(["a-stopped"]);
  expect(port.reads).toHaveBeenLastCalledWith(OTHER);
  port.reads.mockResolvedValue({ kind: "refused", refusal: "model" });
  await agents.follow("other/space", DESK);
  expect(agents.available).toBe(false);
  expect(agents.requests).toEqual([]);
});

it.each(["model", "private", "ai_off"] as const)(
  "hides the last snapshot when native replies %s",
  async (refusal) => {
    const port = await connect([standingDesks()]);
    port.reads.mockResolvedValue({ kind: "refused", refusal });
    await agents.refresh();
    expect(agents.available).toBe(false);
    expect(agents.requests).toEqual([]);
    port.reads.mockResolvedValue(read([stopped()]));
    await agents.refresh();
    expect(agents.available).toBe(true);
  },
);

it("keeps the last snapshot visible and marks a mismatched or failed read stale", async () => {
  const { reads } = await connect([standingDesks()]);
  reads.mockResolvedValueOnce(read([], { desk: OTHER })).mockRejectedValueOnce(new Error("closed"));
  for (let attempt = 0; attempt < 2; attempt++) {
    await agents.refresh();
    expect(agents.stale).toBe(true);
    expect(agents.available).toBe(true);
    expect(agents.requests.map(({ id }) => id)).toEqual(["a-desks"]);
  }
  await agents.refresh();
  expect(agents.stale).toBe(false);
});

it("ignores an event for another desk and releases the listener when replacing the port", async () => {
  const { reads, emit, unwatch } = await connect([standingDesks()]);
  emit({ desk: OTHER });
  expect(reads).toHaveBeenCalledOnce();
  emit({ desk: DESK });
  expect(reads).toHaveBeenCalledTimes(2);
  await connect([]);
  expect(unwatch).toHaveBeenCalledOnce();
  emit({ desk: DESK });
  expect(reads).toHaveBeenCalledTimes(2);
});

it("ignores old reads across a newer read and a change of scope", async () => {
  const { reads } = await connect([standingDesks()]);
  let finish = (_value: AgentAnswer) => {};
  const old = new Promise<AgentAnswer>((resolve) => (finish = resolve));
  reads.mockReturnValueOnce(old);
  const pending = agents.refresh();
  await agents.follow("other/space", DESK);
  finish(read([stopped()]));
  await pending;
  expect(agents.requests.map(({ id }) => id)).toEqual(["a-desks"]);
});

it("returns admission without drawing a request until the snapshot supplies it", async () => {
  const admitted = { kind: "admitted", request: "a-new" } as const;
  const { reads, call } = await connect([], admitted);
  expect(await agents.ask("  plan four days\nin Lisbon ")).toEqual(admitted);
  expect(agents.requests).toEqual([]);
  expect(call).toHaveBeenCalledWith({
    kind: "ask",
    desk: DESK,
    command: expect.stringMatching(/^[0-7][0-9A-Z]{25}$/u),
    text: "plan four days in Lisbon",
    about: null,
    context: [],
  });
  reads.mockResolvedValue(
    read([{ ...waiting, id: admitted.request, state: "starting", asks: [] }]),
  );
  await agents.refresh();
  expect(agents.requests[0]?.state).toBe("starting");
  call.mockResolvedValue(applied);
  expect(await agents.ask("plan the trip")).toEqual({ kind: "refused", refusal: "unknown" });
});

const refusals = [
  "running",
  "full",
  "model",
  "busy",
  "unknown",
  "private",
  "ai_off",
  "not_found",
  "invalid",
  "not_waiting",
  "expired",
] as const satisfies readonly AskRefusal[];

it.each(refusals)(
  "settles the generated %s refusal with words and the original snapshot",
  async (refusal) => {
    await connect([standingDesks()], { kind: "refused", refusal });
    expect(await agents.ask("plan the trip")).toEqual({ kind: "refused", refusal });
    expect(refusalText(refusal).length).toBeGreaterThan(0);
    expect(agents.requests.map(({ id }) => id)).toEqual(["a-desks"]);
  },
);

it("uses generic words for a newer refusal class", async () => {
  const { call } = await connect([]);
  const reply = { kind: "refused", refusal: "__proto__" };
  call.mockImplementation(() => Promise.resolve(JSON.parse(JSON.stringify(reply))));
  expect(await agents.ask("test")).toEqual({ kind: "refused", refusal: "unknown" });
});

const choices: AskSelection[] = ["allow", "deny", 0, 4, 1, -1];
const table: [string, AgentAsk, AskSelection[]][] = [
  ["file", file, ["allow", "deny"]],
  ["question", question, ["deny", 0, 4]],
  ["elsewhere", { ...elsewhere, choices: ["deny", "allow"], options: question.options }, ["deny"]],
  ["allowed", { ...file, state: "allowed" }, []],
  ["denied", { ...file, state: "denied" }, []],
  ["expired", { ...file, state: "expired" }, []],
];
it.each(table)("builds only the permitted answers for %s", async (_name, ask, allowed) => {
  const { call } = await connect([{ ...waiting, asks: [ask] }], {
    kind: "refused",
    refusal: "busy",
  });
  for (const selection of choices) {
    call.mockClear();
    const result = await agents.answer(waiting.id, ask.id, selection);
    if (allowed.includes(selection)) {
      expect(result).toEqual({ kind: "refused", refusal: "busy" });
      expect(call).toHaveBeenCalledExactlyOnceWith({
        kind: "answer",
        desk: DESK,
        request: waiting.id,
        command: expect.any(String),
        ask: ask.id,
        choice: typeof selection === "number" ? null : selection,
        option: typeof selection === "number" ? selection : null,
      });
    } else {
      expect(result.kind).toBe("refused");
      expect(call).not.toHaveBeenCalled();
    }
  }
});

it("holds an applied answer until native settles it and attributes late expiry to its sheet", async () => {
  const { call, reads } = await connect([waiting]);
  expect(await agents.answer(waiting.id, file.id, "allow")).toEqual(applied);
  expect(agents.pending.get(waiting.id)).toBe(file.id);
  expect(await agents.answer(waiting.id, file.id, "deny")).toEqual({
    kind: "refused",
    refusal: "busy",
  });
  reads.mockResolvedValueOnce(read([cart("allowed")]));
  await agents.refresh();
  expect(agents.pending.has(waiting.id)).toBe(false);
  await agents.refresh();
  call.mockResolvedValue({ kind: "refused", refusal: "expired" });
  expect(await agents.answer(waiting.id, file.id, "deny")).toEqual({
    kind: "refused",
    refusal: "expired",
  });
  expect(agents.requests[0]?.state).toBe("waiting");
  expect(agents.requests[0]?.asks[0]).toMatchObject({ state: "expired", choices: [], options: [] });
});

it("settles IPC failure explicitly and frees the pending answer without changing the request", async () => {
  const { call } = await connect([waiting]);
  call.mockRejectedValue(new Error("gone"));
  expect(await agents.answer(waiting.id, file.id, "allow")).toEqual({ kind: "failed" });
  expect(agents.pending.has(waiting.id)).toBe(false);
  expect(agents.requests[0]?.asks[0]?.state).toBe("waiting");
  expect(await agents.ask("plan a trip")).toEqual({ kind: "failed" });
});

it("keeps a new scope's pending answer when an old scope's call refuses", async () => {
  const { call } = await connect([waiting]);
  let finish = (_value: AgentAnswer) => {};
  call.mockReturnValueOnce(new Promise<AgentAnswer>((resolve) => (finish = resolve)));
  const first = agents.answer(waiting.id, file.id, "deny");
  await agents.follow("other/space", DESK);
  expect(await agents.answer(waiting.id, file.id, "allow")).toEqual(applied);
  finish({ kind: "refused", refusal: "busy" });
  expect(await first).toEqual({ kind: "ignored" });
  expect(agents.pending.get(waiting.id)).toBe(file.id);
});

it("offers a fresh ask and forget for not started", async () => {
  const request = { ...stopped(), state: "not_started" as const, end: null };
  const { call } = await connect([request]);
  call.mockResolvedValueOnce({ kind: "admitted", request: "next" });
  expect(await agents.again(request.id)).toEqual({ kind: "admitted", request: "next" });
  expect(call).toHaveBeenLastCalledWith({
    kind: "ask",
    text: request.text,
    desk: DESK,
    command: expect.any(String),
    context: [],
    about: null,
  });
  expect(await agents.forget(request.id)).toEqual(applied);
  expect(call).toHaveBeenLastCalledWith({ kind: "forget", desk: DESK, request: request.id });
  expect(agents.requests[0]?.state).toBe("not_started");
});

it("reads full artifact detail only for a size-withheld item in the current request", async () => {
  const request = standingDesks();
  const artifact = request.made[0]!;
  const { call } = await connect([
    {
      ...request,
      made: [{ ...artifact, data: null, withheld: "size" }],
    },
  ]);
  call.mockResolvedValueOnce({ kind: "artifact", data: artifact.data! });
  expect(await agents.readArtifact(request.id, artifact.id)).toEqual({
    kind: "artifact",
    data: artifact.data,
  });
  expect(call).toHaveBeenCalledExactlyOnceWith({
    kind: "read_artifact",
    desk: DESK,
    request: request.id,
    artifact: artifact.id,
    execution: artifact.execution,
  });
  expect(await agents.readArtifact(request.id, "other")).toEqual({
    kind: "refused",
    refusal: "not_found",
  });
  expect(call).toHaveBeenCalledOnce();
});

it("names the limits and marks driven tabs until native stops the work", async () => {
  scene.set("limit");
  await agents.connect(scene.port);
  expect(agents.limit).toBe("running");
  scene.set("two");
  scene.tab("w4", "tab-1");
  await agents.refresh();
  expect(agents.driving).toContain("tab-1");
  const stop = agents.stop("a-lisbon");
  expect(agents.pending.has("a-lisbon")).toBe(true);
  expect(await stop).toEqual(applied);
  await agents.refresh();
  expect(agents.driving).not.toContain("tab-1");
  expect(agents.pending.has("a-lisbon")).toBe(false);
  await connect(
    Array.from({ length: MAX_DESK_AGENTS }, (_, n) => ({ ...stopped(), id: `a-${n}` })),
  );
  expect(agents.limit).toBe("full");
});

it("bounds a command's input by Unicode characters", async () => {
  const { call } = await connect([]);
  await agents.ask("🟣".repeat(2001));
  expect(call.mock.lastCall?.[0]).toMatchObject({ text: "🟣".repeat(2000) });
  expect(await agents.ask("  ")).toEqual({ kind: "refused", refusal: "invalid" });
  expect(call).toHaveBeenCalledOnce();
});

it("bounds IDs, text, visits, pictures, parts, asks, artifacts, replies and detail", () => {
  const original = standingDesks();
  const base = original.parts[0]!;
  const visit = base.visits[0]!;
  const make = <T>(limit: number, item: (at: number) => T) =>
    Array.from({ length: limit + 1 }, (_, at) => item(at));
  const huge: AgentRequest = {
    ...original,
    state: "waiting",
    text: `Find${BIDI} me ${"a".repeat(400)}`,
    parts: make(MAX_PARTS, (at) => ({
      ...base,
      id: `p${at}`,
      visits: make(64, (n) => ({
        ...visit,
        id: `v${at}-${n}`,
        picture: "https://example.com/pixel",
      })),
      found: make(16, (n) => ({ id: `f${n}`, text: "Read this", visit: "v0-64" })),
    })),
    made: make(24, (at) => ({ ...original.made[0]!, id: `made-${at}` })),
    asks: make(64, (at) => ({ ...file, id: `ask-${at}`, exact: "🟣".repeat(2000) })),
    reply: {
      ...original.reply!,
      points: make(5, () => "Read"),
      figures: make(4, () => ({ label: "Value", value: "1" })),
    },
    detail: {
      ...original.detail,
      steps: make(200, (n) => ({ id: `step-${n}`, text: "Read", part: base.id })),
      sources: make(64, (at) => ({ title: `Page ${at}`, host: "example.com" })),
    },
  };
  const got = admit(
    snapshot(make(MAX_DESK_AGENTS, (at) => (at === 0 ? huge : { ...stopped(), id: `r-${at}` }))),
  );
  expect(got.requests).toHaveLength(MAX_DESK_AGENTS);
  const first = got.requests[0]!;
  expect(first.text).not.toContain(BIDI);
  expect(first.text.length).toBeLessThanOrEqual(300);
  expect(first.parts).toHaveLength(MAX_PARTS);
  expect(first.parts.flatMap((part) => part.visits)).toHaveLength(64);
  expect(first.parts[0]?.visits.at(-1)).toMatchObject({ id: "v0-63", picture: null });
  expect(first.parts[0]?.found).toHaveLength(16);
  expect(first.parts[0]?.found.every(({ visit }) => visit === null)).toBe(true);
  expect(first.made).toHaveLength(24);
  expect(first.asks).toHaveLength(64);
  expect(first.asks[0]?.exact).toBe("🟣".repeat(2000));
  expect(first.reply?.points).toHaveLength(5);
  expect(first.reply?.figures).toHaveLength(4);
  expect(first.detail.steps).toHaveLength(200);
  expect(first.detail.sources).toHaveLength(64);
});

it.each([
  { exact: "🟣".repeat(2001) },
  { headline: "x".repeat(2001) },
  { facts: Array.from({ length: 7 }, () => ({ label: "Fact", value: "Value" })) },
  { facts: [{ label: "Fact", value: "x".repeat(241) }] },
  { options: Array.from({ length: 9 }, (_, index) => ({ index, label: "Choice" })) },
  { options: [{ index: 8, label: "Choice" }] },
  {
    options: [
      { index: 1, label: "First" },
      { index: 1, label: "Second" },
    ],
  },
])("allows only denial if any part of an approval exceeds its bounds", (overflow) => {
  const asks = [{ ...file, ...overflow }];
  const result = admit(snapshot([{ ...waiting, asks }])).requests[0]?.asks[0];
  expect(result).toMatchObject({ choices: ["deny"], options: [], exact: null, facts: [] });
});

it("preserves empty operands, exact labels and valid native media routes on both platforms", () => {
  const paths = [
    "zephium-media://localhost/desk/profile/desk/name?v=1",
    "http://zephium-media.localhost/frame/attempt/step/4",
    "http://zephium-media.localhost@outside.example/frame/attempt/step/4",
  ];
  const visits = paths.map((picture, at) => ({
    ...standingDesks().parts[0]!.visits[0]!,
    id: `v-${at}`,
    picture,
  }));
  const previews = [
    "zephium-media://localhost/link/profile/desk/1",
    "http://zephium-media.localhost/link/profile/desk/2",
    "http://zephium-media.localhost@outside.example/link/profile/desk/3",
  ];
  const result = admit(
    snapshot([
      {
        ...waiting,
        asks: [{ ...file, exact: "" }],
        visits: [
          ...visits.map((visit, index) => ({ ...visit, preview: previews[index] })),
          { ...visits[0]!, id: "old" },
        ],
      },
    ]),
  );
  expect(result.requests[0]?.asks[0]?.exact).toBe("");
  expect(result.requests[0]?.visits.map(({ picture }) => picture)).toEqual([
    paths[0],
    paths[1],
    null,
    paths[0],
  ]);
  const shown = result.requests[0]?.visits ?? [];
  expect(shown.slice(0, 3).map(({ preview }) => preview)).toEqual([previews[0], previews[1], null]);
  expect(shown[3]).not.toHaveProperty("preview");
});

it("keeps an oversized artifact face while bounding loose visits, names, time and desk counts", () => {
  const request = standingDesks();
  const made = request.made[0]!;
  const visit = request.parts[0]!.visits[0]!;
  const title = "t".repeat(121);
  const admitted = admit(
    snapshot(
      [
        {
          ...request,
          at: 8.64e15 + 1,
          made: [
            {
              ...made,
              title,
              summary: "s".repeat(481),
              data: { kind: "document", paragraphs: ["x".repeat(16 * 1024)] },
            },
          ],
          parts: [],
          visits: [
            {
              ...visit,
              title,
              picture: `zephium-media://localhost/desk/a/b/${"x".repeat(512)}?v=1`,
            },
            { ...visit, id: "x".repeat(65) },
            { ...visit, id: "nameless", title: "", host: "" },
          ],
          detail: { ...request.detail, model: "m".repeat(61), cost: "1".repeat(41) },
        },
      ],
      {
        elsewhere: Array.from({ length: 33 }, (_, i) => ({
          desk: `desk-${i}`,
          name: title,
          working: 1,
          waiting: 0,
        })),
      },
    ),
  );
  const first = admitted.requests[0]!;
  expect(first.at).toBeNull();
  expect(first.made[0]).toMatchObject({ withheld: "unavailable", data: null });
  expect(first.made[0]?.title).toBe(`${"t".repeat(119)}…`);
  expect(first.made[0]?.summary).toBe(`${"s".repeat(479)}…`);
  expect(first.visits).toHaveLength(1);
  expect(first.visits[0]?.picture).toBeNull();
  expect(first.detail.model).toBe(`${"m".repeat(59)}…`);
  expect(first.detail.cost).toBe(`${"1".repeat(39)}…`);
  expect(admitted.elsewhere).toHaveLength(32);
});
