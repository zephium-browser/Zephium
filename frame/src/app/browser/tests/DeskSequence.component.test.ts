import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type {
  HomeDeskV1,
  WorkEnvironmentSnapshot,
  WorkExecutionFact_Serialize,
  WorkRuntimeProjection_Serialize,
} from "$shared/ipc/bindings";
import { workSession } from "$domain/work";
import { favicons } from "$domain/favicons";
import { overlaps } from "$shared/canvas";
import { forgetDrafts } from "$shared/lib/drafts";
import { emitNativeEvent } from "$shared/testing/native-events";
import { dest, mapSearchWire, TIDES } from "$shared/testing/map-wire";
import { picturedWire } from "$shared/testing/home-pictures";
import type { Wire } from "$shared/testing/home-wire";
import Shell from "../Shell.svelte";
import {
  disposeDeskShell,
  initDeskShell,
  objectiveProjection,
  projectDesk,
  switchToAgent,
} from "./desk-workspace-fixtures";
import { mockDeskEnvironment } from "./desk-workspace-mocks";

const profile = "profile-a";
const space = "space-a";
const native = vi.hoisted(() => ({
  home: null as HomeDeskV1 | null,
  searches: [] as Wire[],
  call: null as null | ((...args: never[]) => unknown),
  lead: "anthropic/claude-opus-5-5" as string | null,
  command: [] as string[],
}));

vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockDeskBindings } = await import("./desk-workspace-mocks");
  const { snapshot } = await import("$shared/testing/home-wire");
  const { models } = await import("$shared/testing/work-models");
  return mockDeskBindings({
    workModels: async (owner) => ({
      ...models({ lead: native.lead, keys: native.lead ? { anthropic: "valid" } : {} }),
      profile: owner,
    }),
    runCommand: (async (command: string) => {
      native.command.push(command);
    }) as never,
    chromeModal: async () => {},
    homeSnapshot: async () => ({ ...snapshot(native.searches), desk: native.home }),
    workCall: (async (...args: never[]) => native.call!(...args)) as never,
    workPaneShow: async () => ({ accepted: true, operation_id: null }),
    workPaneSetRect: async () => {},
    workPaneHide: async () => ({ accepted: true, operation_id: null }),
  });
});

afterEach(() => {
  disposeDeskShell();
  favicons.dispose();
  forgetDrafts(profile, space);
  workSession(profile).dispose();
  vi.restoreAllMocks();
  native.home = null;
  native.searches = [];
  native.lead = "anthropic/claude-opus-5-5";
  native.command = [];
});

const desk: WorkEnvironmentSnapshot = {
  version: 1,
  id: "desk",
  profile,
  space,
  title: "Research",
  lifecycle: "active",
  revision: "1",
  areas: [],
  elements: [],
  view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
};

const shots = "../../../../../target/look/desk-sequence";
const minute = 60_000;
const CROCKFORD = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
let serial = 0;
/** A ULID made now, as native names work. */
function ulid() {
  let time = Date.now();
  let head = "";
  for (let index = 0; index < 10; index++) {
    head = CROCKFORD[time % 32]! + head;
    time = Math.floor(time / 32);
  }
  return `${head}${String(++serial).padStart(16, "0")}`;
}

const QUERIES = [
  "rtx 4090 vs 5090 for local llms",
  "best espresso grinder",
  "how tides work",
  "linear changelog",
  "rust vs c++ performance",
];
function search(index: number, at: number): Wire {
  const text = QUERIES[index]!;
  return mapSearchWire({
    id: `q-${index}`,
    text,
    at,
    list:
      index === 2
        ? TIDES
        : Array.from({ length: 6 }, (_, k) =>
            dest(`d${index}${k}`, k, { title: `${text}, result ${k + 1}` }),
          ),
  });
}
const asked: Wire[] = [];
function hold() {
  const held = picturedWire(asked.toReversed());
  native.searches = held.wires;
  emitNativeEvent("favicons", { surface: "chrome", profile_id: profile, entries: held.icons });
}
async function searchArrives(index: number) {
  asked.push(search(index, Date.now()));
  hold();
  emitNativeEvent("homeChanged", { profile, space });
}

function run(id: string, words: string): WorkExecutionFact_Serialize {
  const limits = {
    model_tokens: 100,
    cost_micro_usd: 0,
    operations: 1,
    timeout_seconds: 60,
    max_workers: 1,
  };
  return {
    id,
    status: "completed",
    artifacts: [
      {
        version: 1,
        id: `${id}-reply`,
        execution: id,
        node: "node",
        attempt: "attempt",
        output: words,
        title: words,
        data: { kind: "reply", headline: words, text: "", points: [], figures: [] },
        evidence: [],
        review: "mechanical",
        presentation: "automatic",
      },
    ],
    approved_revision: "1",
    authorization: "user_directed_agent",
    attempts: [],
    provider_evidence: [],
    user_artifacts: [],
    spec: {
      plan_revision: "1",
      limits,
      nodes: [
        {
          node: "node",
          parent: null,
          limits,
          capability: {
            kind: "agent",
            grant: {
              provider: "open_ai",
              model: "gpt-6-luna",
              max_turns: 4,
              max_steps: 8,
              browse_hops: 2,
            },
          },
        },
      ],
    },
  };
}

async function openDesk() {
  native.home = {
    id: desk.id,
    pages: [],
    pictures_dropped: false,
    held: 0,
    unreadable: 0,
    assets: [],
  };
  const reads = new Map<string, WorkRuntimeProjection_Serialize>();
  let made = 0;
  let elements = desk.elements;
  const environment = mockDeskEnvironment(desk, (edit) => {
    if (edit.kind !== "add") return {};
    made += 1;
    const id = edit.reference.kind === "objective" ? `request-${made}` : `answer-${made}`;
    elements = [...elements, { id, reference: edit.reference, area: edit.area }];
    return { elements };
  });
  native.call = (async (owner: string, call: Parameters<typeof environment>[1]) => {
    if (call.kind === "query" && call.request.query.kind === "projection") {
      const projection = reads.get(call.request.query.work);
      if (projection)
        return { version: 1, profile: owner, reply: { kind: "projection", projection } };
    }
    return environment(owner, call);
  }) as never;
  await initDeskShell();
  await favicons.init();
  hold();
  projectDesk(1400, desk.id, profile, space);
  const screen = render(Shell);
  const session = workSession(profile);
  const projection = (id: string, words: string, runs: WorkExecutionFact_Serialize[] = []) => {
    const state = objectiveProjection(profile, words);
    return {
      ...state,
      work: { ...state.work, id, schema_version: 2, revision: String(runs.length + 1) },
      executions: runs,
      owners: [],
    };
  };
  vi.spyOn(session, "create").mockImplementation(async (words) => {
    const id = ulid();
    reads.set(id, projection(id, words));
    session.selected = id;
    session.projection = reads.get(id)!;
    return true;
  });
  vi.spyOn(session, "continueWith").mockResolvedValue(false);
  vi.spyOn(session, "run").mockImplementation(async () => {
    const id = session.selected!;
    const words = reads.get(id)!.work.objective;
    reads.set(id, projection(id, words, [run(ulid(), `Answer: ${words}`)]));
    emitNativeEvent("workChanged", { profile, work: id });
    return true;
  });
  return screen;
}

const settle = (ms: number) => new Promise((done) => setTimeout(done, ms));
const rect = (element: Element) => element.getBoundingClientRect();
const drawn = (element: Element) => {
  const box = rect(element);
  return box.width > 1 && box.height > 1;
};
const nodes = (searches: boolean) =>
  [...document.querySelectorAll<HTMLElement>(".work-canvas .svelte-flow__node")].filter(
    (node) =>
      drawn(node) &&
      (node.dataset.id?.startsWith("desk-search:") ?? false) === searches &&
      !node.classList.contains("svelte-flow__node-lines"),
  );
/** The zoom the desk's canvas reads at. */
const zoomOf = () =>
  Number(
    /scale\(([\d.]+)\)/u.exec(
      document.querySelector<HTMLElement>(".work-canvas .svelte-flow__viewport")?.style.transform ??
        "",
    )?.[1],
  );
const mapPieces = () => document.querySelectorAll(".work-canvas .map-piece").length;
const trailCards = () => document.querySelectorAll('.work-canvas [data-canvas-stop^="tr:"]').length;
const requestCards = () =>
  nodes(false).filter((node) => /^request-\d+$/u.test(node.dataset.id ?? ""));

/** What the desk draws for its searches and what its agents drew never cover each other. */
function expectApart() {
  const work = nodes(false).map((node) => [node.dataset.id, rect(node)] as const);
  for (const searchNode of nodes(true)) {
    const box = rect(searchNode);
    for (const [id, other] of work)
      expect(
        overlaps(
          { x: box.left + 1, y: box.top + 1, width: box.width - 2, height: box.height - 2 },
          { x: other.left, y: other.top, width: other.width, height: other.height },
        ),
        `${searchNode.dataset.id} over ${id}`,
      ).toBe(false);
  }
}

/** The thing stands whole between the field and the island. */
function expectClear(element: Element | null, what: string) {
  expect(element, what).not.toBeNull();
  const box = rect(element!);
  const canvas = rect(document.querySelector(".work-canvas")!);
  const top = Math.max(
    canvas.top,
    ...[...document.querySelectorAll("[data-desk-chrome]")].map((one) => rect(one).bottom),
  );
  const foot = document.querySelector("[data-desk-foot]");
  const bottom = foot ? rect(foot).top : canvas.bottom;
  expect(box.top, `${what} under the field`).toBeGreaterThanOrEqual(top - 1);
  expect(box.bottom, `${what} under the island`).toBeLessThanOrEqual(bottom + 1);
  expect(box.left, `${what} off the left`).toBeGreaterThanOrEqual(canvas.left - 1);
  expect(box.right, `${what} off the right`).toBeLessThanOrEqual(canvas.right + 1);
}

/**
 * The folded stacks stand in one column wholly left of the open run, level
 * with it; in view when the run read at its zoom leaves room for them.
 */
function expectStacks(run: Element) {
  const canvas = rect(document.querySelector(".work-canvas")!);
  const start = rect(run).left;
  const stacks = [...document.querySelectorAll('.work-canvas [data-canvas-stop^="tr:"]')];
  expect(new Set(stacks.map((card) => Math.round(rect(card).left))).size).toBe(1);
  for (const card of stacks) {
    const what = `the folded ${card.getAttribute("data-canvas-stop")}`;
    expect(rect(card).right, `${what} left of the open run`).toBeLessThan(start);
    if (start - canvas.left >= rect(card).width + 48) expectClear(card, what);
  }
}

async function askAgent(screen: Awaited<ReturnType<typeof openDesk>>, words: string) {
  const field = await switchToAgent(screen);
  await field.fill(words);
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() => screen.container.querySelector(`.work-canvas`)?.textContent?.includes(words), {
      timeout: 10_000,
    })
    .toBe(true);
  // Back to Search the way the field offers it: ⌘/ from the field.
  await field.click();
  await userEvent.keyboard("{Meta>}/{/Meta}");
  await expect
    .poll(() => document.querySelector<HTMLElement>(".desk .field")?.dataset.mode)
    .toBe("search");
}

test("five searches and two agent runs in, one run stands open at a time, read at 100%", async () => {
  await page.viewport(1280, 803);
  const start = Date.now() - 40 * minute;
  asked.length = 0;
  asked.push(search(0, start), search(1, start + 10 * minute), search(2, start + 20 * minute));
  const screen = await openDesk();
  await expect.poll(() => mapPieces(), { timeout: 10_000 }).toBeGreaterThan(4);
  await settle(1500);

  // The first agent request: every map folds to its card, the request takes clear room.
  await askAgent(screen, "Compare the RTX 4090 and 5090 for running local models");
  await expect.poll(() => mapPieces(), { timeout: 10_000 }).toBe(0);
  await expect.poll(() => trailCards()).toBe(3);
  await expect.poll(() => requestCards().length, { timeout: 10_000 }).toBe(1);
  await settle(1500);
  expectApart();
  expectClear(requestCards()[0]!, "the first request");
  expectClear(document.querySelector('.svelte-flow__node[data-id="answer-2"]'), "the first answer");
  expectStacks(requestCards()[0]!);
  await page.screenshot({ path: `${shots}/first-run.png` });

  // Two searches: each opens where the run stood, the run folding to its stack.
  for (const index of [3, 4]) {
    await searchArrives(index);
    const map = () =>
      document.querySelector(`.work-canvas [aria-label="Map for ${QUERIES[index]}"]`);
    await expect
      .poll(() => map()?.querySelectorAll(".map-piece").length ?? 0, { timeout: 10_000 })
      .toBeGreaterThan(3);
    await settle(2200);
    expectApart();
    expect(requestCards()).toHaveLength(0);
    expect(trailCards()).toBe(index + 1);
    expect(zoomOf()).toBeGreaterThanOrEqual(0.8);
    expectClear(document.querySelector(`[data-canvas-stop="s:q-${index}"]`), `search ${index}`);
    expectStacks(document.querySelector(`[data-canvas-stop="s:q-${index}"]`)!);
    // The spine's cards stand clear of the open map's branch names.
    for (const label of map()!.querySelectorAll(".branch .label"))
      for (const card of document.querySelectorAll('.work-canvas [data-canvas-stop^="tr:"]')) {
        const [a, b] = [rect(label), rect(card)];
        expect(
          overlaps(
            { x: a.left, y: a.top, width: a.width, height: a.height },
            { x: b.left, y: b.top, width: b.width, height: b.height },
          ),
          `a branch name under ${card.getAttribute("data-canvas-stop")}`,
        ).toBe(false);
      }
    await page.screenshot({ path: `${shots}/search-${index + 1}.png` });
  }
  expect(trailCards()).toBe(5);

  // The second agent request: the open map folds, the new request opens where it stood.
  await askAgent(screen, "Which grinder suits a small flat");
  await expect.poll(() => mapPieces(), { timeout: 10_000 }).toBe(0);
  await expect.poll(() => trailCards()).toBe(6);
  await expect.poll(() => requestCards().length, { timeout: 10_000 }).toBe(1);
  await settle(1800);
  expectApart();
  expect(requestCards()[0]!.dataset.id).toBe("request-3");
  expect(zoomOf()).toBeGreaterThanOrEqual(0.8);
  expectClear(requestCards()[0]!, "the second request");
  expectClear(
    document.querySelector('.svelte-flow__node[data-id="answer-4"]'),
    "the second answer, though it came before its request was centred",
  );
  expectStacks(requestCards()[0]!);
  await page.screenshot({ path: `${shots}/after-two-runs.png` });
  screen.unmount();
}, 90_000);

test("a search arriving after the person picked a zoom is panned to at that zoom, never re-zoomed", async () => {
  await page.viewport(1280, 803);
  const start = Date.now() - 40 * minute;
  asked.length = 0;
  asked.push(search(0, start), search(1, start + 10 * minute));
  const screen = await openDesk();
  await expect.poll(() => mapPieces(), { timeout: 10_000 }).toBeGreaterThan(4);
  await settle(1500);
  const canvas = document.querySelector<HTMLElement>(".work-canvas")!;
  const box = rect(canvas);
  for (let step = 0; step < 8; step++) {
    canvas.dispatchEvent(
      new WheelEvent("wheel", {
        clientX: box.left + box.width / 2,
        clientY: box.top + box.height / 2,
        deltaY: 6,
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await new Promise((done) => requestAnimationFrame(done));
  }
  await settle(600);
  const chosen = zoomOf();
  await searchArrives(2);
  await expect
    .poll(() => document.querySelector('[data-canvas-stop="s:q-2"]'), { timeout: 10_000 })
    .not.toBeNull();
  await settle(2400);
  expect(Math.abs(zoomOf() - chosen)).toBeLessThan(0.001);
  const root = rect(document.querySelector('[data-canvas-stop="s:q-2"]')!);
  expect(root.left).toBeGreaterThanOrEqual(box.left);
  expect(root.right).toBeLessThanOrEqual(box.right);
  screen.unmount();
}, 60_000);

test("with no model, Agent and Enter start nothing: the field says so in place and Set up opens Settings", async () => {
  await page.viewport(1280, 803);
  native.lead = null;
  asked.length = 0;
  asked.push(search(0, Date.now() - 5 * minute));
  const screen = await openDesk();
  const session = workSession(profile);
  const field = await switchToAgent(screen);
  await field.fill("Compare the RTX 4090 and 5090 for running local models");
  await userEvent.keyboard("{Enter}");
  const needs = screen.getByText("The agent needs a model before it can start.");
  await expect.element(needs).toBeVisible();
  await settle(600);
  expect(session.create).not.toHaveBeenCalled();
  expect(requestCards()).toHaveLength(0);
  expect(document.body.textContent).not.toContain("The model or the browser is not available");
  await page.screenshot({ path: `${shots}/needs-model.png` });
  await screen.getByRole("button", { name: "Set up", exact: true }).click();
  expect(native.command).toContain("settings.ai");
  screen.unmount();
}, 30_000);
