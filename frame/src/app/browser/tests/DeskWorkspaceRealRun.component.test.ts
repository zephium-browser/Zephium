import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { workSession } from "$domain/work";
import { blankObject } from "$domain/resources";
import { overlaps } from "$shared/canvas";
import { forgetDrafts } from "$shared/lib/drafts";
import { emitNativeEvent } from "$shared/testing/native-events";
import { frameResource } from "$shared/testing/resources/server";
import { also, ended, failedAt, first, wireSearch } from "$shared/testing/home-wire";
import type {
  commands,
  WorkArtifactDataV1_Deserialize as ObjectData,
  WorkArtifactV1_Serialize,
  WorkEnvironmentSnapshot,
  WorkExecutionFact_Serialize,
  WorkRuntimeProjection_Serialize,
} from "$shared/ipc/bindings";
import {
  disposeDeskShell,
  mountDesk,
  objectiveProjection,
  switchToAgent,
} from "./desk-workspace-fixtures";
import { mockDeskEnvironment } from "./desk-workspace-mocks";
import storedDesk from "./fixtures/legacy-desk.json";

const desk = storedDesk as WorkEnvironmentSnapshot;
const { profile } = desk;
const search = "sample-search";
const earlier = "01M00000000000000000000001";
const earlierRequest = "List the supplies for the sample desk";
const schedule = "01M00000000000000000000002";
const scheduleRequest = "Compare the afternoon hours for the two sample rooms";
const savedAnswer = "Schedule hours";
const newestAnswer = "Earlier reply";
const followUp = "Find an alternate time";
const reopen = (request: string) => `${request}. Reopen this thread here.`;
const foldedRun = new Set(["schedule-answer", "schedule-plan", "schedule-checklist"]);
const answer = "Both sample rooms are available.";
const checklistItem = "Review the sample checklist";
const noteTitle = "Sample room notes";
const native = vi.hoisted(() => ({
  call: vi.fn<typeof commands.workCall>(),
  home: vi.fn<typeof commands.homeSnapshot>(),
  resource: vi.fn<typeof commands.resourceCall>(),
  note: vi.fn<typeof commands.noteCall>(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockDeskBindings } = await import("./desk-workspace-mocks");
  return mockDeskBindings({
    workCall: native.call,
    homeSnapshot: native.home,
    resourceCall: native.resource,
    noteCall: native.note,
  });
});

afterEach(() => {
  disposeDeskShell();
  forgetDrafts(profile, desk.space);
  workSession(profile).dispose();
  vi.restoreAllMocks();
  vi.resetAllMocks();
});

const limits = {
  model_tokens: 100,
  cost_micro_usd: 0,
  operations: 1,
  timeout_seconds: 60,
  max_workers: 1,
};

function workProjection(id: string, words: string): WorkRuntimeProjection_Serialize {
  const state = objectiveProjection(profile, words);
  return { ...state, work: { ...state.work, id, schema_version: 2 }, executions: [], owners: [] };
}

function execution(
  id: string,
  status: "running" | "completed",
  artifacts: WorkArtifactV1_Serialize[] = [],
): WorkExecutionFact_Serialize {
  return {
    id,
    status,
    artifacts,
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

function artifact(
  id: string,
  run: string,
  title: string,
  data: WorkArtifactV1_Serialize["data"],
): WorkArtifactV1_Serialize {
  return {
    version: 1,
    id,
    execution: run,
    node: "node",
    attempt: "attempt",
    output: title,
    title,
    data,
    evidence: [],
    review: "mechanical",
    presentation: "automatic",
  };
}

async function setup(initial = desk) {
  const reads = new Map<string, WorkRuntimeProjection_Serialize>();
  reads.set(earlier, workProjection(earlier, earlierRequest));
  const scheduleFirst = "schedule-run-1";
  const scheduleSecond = "schedule-run-2";
  reads.set(schedule, {
    ...workProjection(schedule, scheduleRequest),
    executions: [
      execution(scheduleFirst, "completed", [
        artifact("schedule-answer-artifact", scheduleFirst, savedAnswer, {
          kind: "reply",
          headline: savedAnswer,
          text: "The rooms have different hours.",
          points: [],
          figures: [],
        }),
        artifact("schedule-plan-artifact", scheduleFirst, "Opening order", {
          kind: "plan",
          steps: [{ title: "Check the first room", kind: "event" }],
          checkable: false,
        }),
        artifact("schedule-checklist-artifact", scheduleFirst, "What to check", {
          kind: "list",
          style: "todo",
          items: [{ title: "Review the schedule" }],
        }),
        artifact("schedule-table-artifact", scheduleFirst, "Room hours", {
          kind: "sheet",
          columns: [
            { label: "Room", kind: "text" },
            { label: "Opens", kind: "text" },
            { label: "Closes", kind: "text" },
          ],
          rows: [
            { cells: ["North room", "9:00", "17:00"] },
            { cells: ["South room", "10:00", "19:00"] },
          ],
        }),
      ]),
      {
        ...execution(scheduleSecond, "completed", [
          artifact("old-follow-up-answer-artifact", scheduleSecond, newestAnswer, {
            kind: "reply",
            headline: newestAnswer,
            text: "The previous request already ran.",
            points: [],
            figures: [],
          }),
        ]),
        spec: {
          ...execution(scheduleSecond, "completed").spec,
          request: followUp,
        },
      },
    ],
  });
  native.home.mockResolvedValue({
    profile,
    space: desk.space,
    desk: {
      id: desk.id,
      pages: [],
      pictures_dropped: false,
      held: 0,
      unreadable: 0,
      assets: [],
      summary: {
        id: desk.id,
        space: desk.space,
        title: desk.title,
        lifecycle: "active",
        revision: desk.revision,
        name: null,
        requests: [],
        touched_ms: "0",
        opened_ms: "0",
        searches: 1,
        pages: 0,
        pictures: 0,
        empty: false,
      },
    },
    searches: [
      {
        ...wireSearch({
          id: search,
          text: "Sample references",
          // Asked before the desk's agent runs: the newest run is the agent's follow-up.
          at: Date.UTC(2026, 0, 5),
          changes: [
            first(1, null, [
              also("Sample A", "a.example.test"),
              also("Sample B", "b.example.test"),
              also("Sample C", "c.example.test"),
              also("Sample D", "d.example.test"),
            ]),
            failedAt(2, "unavailable"),
            ended(3),
          ],
        }),
        failed: true,
      },
    ],
  });
  native.note.mockImplementation(async (owner, call) => {
    if (call.kind !== "get" || !call.id.endsWith("-note-resource"))
      return { profile: owner, response: { kind: "error", error: "not_found" } };
    return {
      profile: owner,
      response: {
        kind: "record",
        record: {
          markdown: "Keep a copy of the sample schedule.",
          summary: {
            id: call.id,
            revision: "1",
            title: call.id === "first-note-resource" ? noteTitle : "Other sample notes",
            preview: "Keep a copy of the sample schedule.",
            path: `${call.id}.md`,
            pinned: false,
            trashed: false,
            editable: true,
            created_at: "1",
            modified_at: "1",
          },
        },
      },
    };
  });
  const created = new Map<string, { title: string; data: ObjectData }>();
  native.resource.mockImplementation(
    frameResource(async (owner, call) => {
      if (call.kind === "acknowledge")
        return { profile: owner, response: { kind: "acknowledged" } };
      if (call.kind === "mutate" && call.command.intent.kind === "create") {
        const id = `made-${created.size + 1}`;
        const { draft } = call.command.intent;
        if (draft.content.kind !== "object")
          return { profile: owner, response: { kind: "error", error: "not_found" } };
        created.set(id, { title: draft.title, data: draft.content.object.data });
        return {
          profile: owner,
          response: {
            kind: "applied",
            request_id: call.command.request_id,
            applied_revision: "1",
            record: {
              id,
              revision: "1",
              created_at: "1",
              updated_at: "1",
              trashed: false,
              draft: {
                ...draft,
                content: {
                  kind: "object",
                  object: { version: 1, data: draft.content.object.data },
                },
              },
            },
          },
        };
      }
      const reference =
        call.kind === "get" &&
        desk.elements.find(
          ({ reference }) => reference.kind === "desk_resource" && reference.resource === call.id,
        )?.reference;
      if (!reference || reference.kind !== "desk_resource" || reference.resource_kind === "note")
        return { profile: owner, response: { kind: "error", error: "not_found" } };
      const object = blankObject(reference.resource_kind);
      if (object.data.kind === "list") object.data.items.push({ title: checklistItem });
      return {
        profile: owner,
        response: {
          kind: "record",
          record: {
            id: reference.resource,
            revision: "1",
            created_at: "1",
            updated_at: "1",
            trashed: false,
            draft: {
              title: object.title,
              pinned: false,
              related: [],
              content: {
                kind: "object",
                object: { version: 1, data: object.data },
              },
            },
          },
        },
      };
    }),
  );
  const additions = vi.fn();
  let elements = initial.elements;
  const environment = mockDeskEnvironment(initial, (edit) => {
    if (edit.kind !== "add") return {};
    additions(edit.reference);
    const id =
      edit.reference.kind === "objective"
        ? "new-request"
        : edit.reference.kind === "resource"
          ? `placed-${edit.reference.resource}`
          : "new-answer";
    elements = [...elements, { id, reference: edit.reference, area: edit.area }];
    return { elements };
  });
  native.call.mockImplementation(async (owner, call) => {
    if (call.kind === "query" && call.request.query.kind === "projection") {
      const projection = reads.get(call.request.query.work);
      if (projection)
        return { version: 1, profile: owner, reply: { kind: "projection", projection } };
    }
    return environment(owner, call);
  });
  return { screen: await mountDesk(initial), reads, additions };
}

/** Opens a folded run from its stack, wherever it stands on the canvas. */
function reopenRun(screen: { getByRole: typeof page.getByRole }, name: string) {
  (screen.getByRole("button", { name, exact: true }).element() as HTMLElement).click();
}

function card(container: HTMLElement, id: string) {
  return container.querySelector<HTMLElement>(
    `.work-canvas .svelte-flow__node[data-id="${CSS.escape(id)}"]`,
  );
}

function inside(element: HTMLElement | null, canvas: DOMRect | undefined) {
  const rect = element?.getBoundingClientRect();
  return (
    !!rect &&
    !!canvas &&
    rect.width > 0 &&
    rect.height > 0 &&
    rect.left >= canvas.left &&
    rect.right <= canvas.right &&
    rect.top >= canvas.top &&
    rect.bottom <= canvas.bottom
  );
}

function canvasBounds(container: HTMLElement) {
  return container.querySelector(".work-canvas")?.getBoundingClientRect();
}

test("the desk field starts a fresh objective and follows the request and settled answer", async () => {
  await page.viewport(1440, 900);
  const { screen, reads, additions } = await setup({
    ...desk,
    view: { ...desk.view, x: -1300, y: -1000, zoom_milli: 1000 },
  });
  const session = workSession(profile);
  await expect.poll(() => session.projection?.work.id, { timeout: 5000 }).toBe(schedule);
  const objective = "01M00000000000000000000003";
  const projection = (words: string, runs: WorkExecutionFact_Serialize[] = [], revision = "1") => {
    const state = workProjection(objective, words);
    return { ...state, work: { ...state.work, revision }, executions: runs };
  };
  const create = vi.spyOn(session, "create").mockImplementation(async (words) => {
    const state = projection(words);
    reads.set(objective, state);
    session.selected = objective;
    session.projection = state;
    return true;
  });
  const continued = vi.spyOn(session, "continueWith").mockResolvedValue(false);
  const run = "new-run";
  const words = "Check whether the two sample rooms are available";
  const start = vi.spyOn(session, "run").mockImplementation(async () => {
    reads.set(objective, projection(words, [execution(run, "running")], "2"));
    emitNativeEvent("workChanged", { profile, work: objective });
    return true;
  });
  const field = await switchToAgent(screen);
  await expect.element(field).toHaveAttribute("placeholder", "Ask Zephium…");
  await field.fill(words);
  await userEvent.keyboard("{Enter}");
  await expect.element(screen.getByText(words, { exact: true })).toBeVisible();
  await expect
    .element(screen.getByText("The answer is on its way…", { exact: true }).first())
    .toBeVisible();
  expect(start).toHaveBeenCalledOnce();
  expect(create).toHaveBeenCalledWith(words, expect.any(String));
  expect(continued).not.toHaveBeenCalled();
  expect(additions).toHaveBeenCalledWith({ kind: "objective", objective });
  await expect
    .poll(() => inside(card(screen.container, "new-request"), canvasBounds(screen.container)), {
      timeout: 5000,
    })
    .toBe(true);
  reads.set(
    objective,
    projection(
      words,
      [
        execution(run, "completed", [
          artifact("status-reply", run, "Room availability", {
            kind: "reply",
            headline: answer,
            text: "",
            figures: [],
            points: [],
          }),
        ]),
      ],
      "3",
    ),
  );
  emitNativeEvent("workChanged", { profile, work: objective });
  await expect.element(screen.getByRole("heading", { name: answer, exact: true })).toBeVisible();
  await expect.element(field).toHaveValue("");
  await expect
    .poll(() => {
      const canvas = canvasBounds(screen.container);
      return (
        inside(card(screen.container, "new-answer"), canvas) &&
        inside(card(screen.container, "new-request"), canvas)
      );
    })
    .toBe(true);
  await screen.unmount();
});

test("selecting a request or answer deliberately targets its objective", async () => {
  await page.viewport(1440, 900);
  const { screen } = await setup();
  const session = workSession(profile);
  const continued = vi.fn<(id: string | null, words: string) => void>();
  vi.spyOn(session, "continueWith").mockImplementation(async (words) => {
    continued(session.selected, words);
    return true;
  });
  const create = vi.spyOn(session, "create").mockResolvedValue(false);
  // A reopened desk keeps its newest run open and folds every other to its stack.
  await expect
    .element(screen.getByRole("heading", { name: newestAnswer, exact: true }))
    .toBeVisible();
  expect(screen.getByRole("heading", { name: savedAnswer, exact: true }).query()).toBeNull();
  // An earlier request opens from its stack, wherever it stands; picked, it is the one the field asks.
  reopenRun(screen, reopen(earlierRequest));
  await screen.getByText(earlierRequest, { exact: true }).click();
  const field = await switchToAgent(screen);
  await expect.element(field).toHaveAttribute("placeholder", "Message Zephium…");
  const words = "Include the last opening time.";
  await field.fill(words);
  await expect.element(field).toHaveFocus();
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => continued.mock.calls).toEqual([[earlier, words]]);
  await expect.element(field).toHaveValue("");

  reopenRun(screen, reopen(followUp));
  await screen.getByRole("heading", { name: newestAnswer, exact: true }).click();
  await expect.element(field).toHaveAttribute("placeholder", "Message Zephium…");
  const next = "Show the schedule for both rooms.";
  await field.fill(next);
  await userEvent.keyboard("{Enter}");
  await expect.element(field).toHaveValue("");
  expect(continued.mock.calls).toEqual([
    [earlier, words],
    [schedule, next],
  ]);
  expect(create).not.toHaveBeenCalled();
  await screen.unmount();
});

test("legacy desks open on their newest run, not the far camera they saved, and Fit keeps every card in view", async () => {
  await page.viewport(1440, 900);
  const { screen } = await setup();
  const level = () => screen.container.querySelector("[data-work-zoom-slot] button")?.textContent;
  expect(desk.view.zoom_milli).toBeLessThan(600);
  await expect.poll(() => parseInt(level() ?? "0", 10)).toBeGreaterThanOrEqual(80);
  await expect.element(screen.getByText(noteTitle, { exact: true })).toBeVisible();
  // Reopened, the newest run stays open; the search and the earlier runs stand as their stacks.
  await expect
    .element(screen.getByRole("heading", { name: newestAnswer, exact: true }))
    .toBeVisible();
  expect(screen.getByRole("heading", { name: savedAnswer, exact: true }).query()).toBeNull();
  for (const request of ["Sample references", earlierRequest, scheduleRequest])
    await expect
      .element(screen.getByRole("button", { name: reopen(request), exact: true }))
      .toBeVisible();
  expect(screen.getByRole("button", { name: "Sample A", exact: true }).query()).toBeNull();
  const folded = new Set([...foldedRun, "saved-search", "old-request", "schedule-request"]);
  const drawn = desk.elements.filter(({ id }) => !folded.has(id)).map(({ id }) => id);
  await expect
    .poll(() => {
      const boxes = drawn.map((id) => card(screen.container, id)?.getBoundingClientRect());
      return drawn.filter((_, index) => {
        const box = boxes[index];
        return (
          !box?.width ||
          !box.height ||
          boxes.slice(0, index).some((other) => other && overlaps(box, other, -0.5))
        );
      });
    })
    .toEqual([]);
  await expect
    .poll(
      () => {
        const saved = native.call.mock.calls
          .flatMap(([, call]) =>
            call.kind === "environment" && call.request.kind === "checkpoint"
              ? [call.request.view]
              : [],
          )
          .at(-1)?.placements;
        return (
          !!saved &&
          drawn.every((id) => saved.some((place) => place.element === id)) &&
          saved.some((place) => place.element === "sample-checklist" && place.width >= 320) &&
          // Folded runs keep the places they had; only what is drawn must stand apart.
          saved
            .filter((place) => drawn.includes(place.element))
            .every((place, index, shown) =>
              shown.slice(0, index).every((other) => !overlaps(place, other, -1)),
            )
        );
      },
      { timeout: 5000 },
    )
    .toBe(true);
  const allInside = () => {
    const canvas = canvasBounds(screen.container);
    return drawn.filter((id) => !inside(card(screen.container, id), canvas));
  };
  emitNativeEvent("uiCommand", "desk.fit");
  await expect.poll(allInside).toEqual([]);
  const checklist = card(screen.container, "sample-checklist");
  const item = checklist?.querySelector<HTMLInputElement>("input[data-item]");
  const add = checklist?.querySelector<HTMLInputElement>("input[placeholder]");
  expect(item?.value).toBe(checklistItem);
  expect(item?.clientWidth).toBeGreaterThanOrEqual(item?.scrollWidth ?? Infinity);
  expect(add?.clientWidth).toBeGreaterThanOrEqual(add?.scrollWidth ?? Infinity);
  expect(card(screen.container, "first-note")?.offsetWidth).toBeGreaterThanOrEqual(300);
  for (const width of [780, 1440]) {
    await page.viewport(width, 900);
    emitNativeEvent("uiCommand", "desk.fit");
    await expect.poll(allInside).toEqual([]);
    for (const theme of ["light", "dark"]) {
      document.documentElement.dataset.theme = theme;
      await page.screenshot({
        path: `../../../../../target/desk-look/legacy-desk-${theme}-${width}.png`,
      });
    }
  }
  await screen.unmount();
});

test("blocks from the island land in free room beside an answer, never on it", async () => {
  await page.viewport(1440, 900);
  const kept = new Set([
    "schedule-request",
    "schedule-answer",
    "schedule-plan",
    "schedule-checklist",
  ]);
  const answerDesk: WorkEnvironmentSnapshot = {
    ...desk,
    elements: [
      ...desk.elements.filter(({ id }) => kept.has(id)),
      {
        id: "schedule-table",
        reference: {
          kind: "artifact",
          objective: schedule,
          execution: "schedule-run-1",
          artifact: "schedule-table-artifact",
        },
        area: null,
      },
    ],
    view: {
      ...desk.view,
      x: -120,
      y: 140,
      zoom_milli: 700,
      placements: desk.view.placements.filter(({ element }) => element === "schedule-request"),
    },
  };
  const { screen } = await setup(answerDesk);
  // The run before the newest stands as its stack; reopened, its answer draws again.
  const earlierRun = screen.getByRole("button", { name: reopen(scheduleRequest), exact: true });
  await expect.element(earlierRun, { timeout: 10_000 }).toBeInTheDocument();
  (earlierRun.element() as HTMLElement).click();
  await expect
    .element(screen.getByRole("heading", { name: savedAnswer, exact: true }))
    .toBeVisible();
  const blocks = ["Checklist", "Table", "Checklist"];
  for (const [index, name] of blocks.entries()) {
    await screen.getByRole("button", { name: "Add", exact: true }).click();
    await page.getByRole("menu").getByRole("menuitem", { name, exact: true }).click();
    await expect
      .poll(() => card(screen.container, `placed-made-${index + 1}`), { timeout: 5000 })
      .not.toBeNull();
  }
  const ids = () =>
    [...screen.container.querySelectorAll<HTMLElement>(".work-canvas .svelte-flow__node")]
      .filter((node) => node.offsetWidth > 40 && node.offsetHeight > 40)
      .map((node) => node.dataset.id!);
  await expect.poll(() => ids().filter((id) => id.startsWith("placed-")).length).toBe(3);
  const overlapping = () => {
    const nodes = ids().map((id) => ({
      id,
      box: card(screen.container, id)!.getBoundingClientRect(),
    }));
    return nodes.flatMap((a, index) =>
      nodes
        .slice(index + 1)
        .filter((b) => overlaps(a.box, b.box, -1))
        .map((b) => `${a.id} ${b.id}`),
    );
  };
  await expect.poll(overlapping, { timeout: 5000 }).toEqual([]);
  for (const theme of ["light", "dark"]) {
    document.documentElement.dataset.theme = theme;
    await page.screenshot({ path: `../../../../../target/desk-look/answer-blocks-${theme}.png` });
  }
  expect(card(screen.container, "placed-made-1")?.offsetWidth).toBeLessThanOrEqual(560);
  expect(card(screen.container, "placed-made-2")?.offsetWidth).toBeGreaterThanOrEqual(320);
  await screen.unmount();
});
