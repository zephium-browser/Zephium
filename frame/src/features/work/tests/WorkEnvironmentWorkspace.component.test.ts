import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { IS_MAC } from "$shared/platform";
import { page, userEvent } from "vitest/browser";
import { WorkEnvironmentSession, type DeskComposer } from "$domain/work-environment";
import { AGENT_GRANT, AGENT_LIMITS } from "$domain/work";
import type { WorkCallV1, WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import { tabFixture } from "$shared/testing/fixtures";
import WorkEnvironmentWorkspace from "../components/WorkEnvironmentWorkspace.svelte";
import ComposerLeadStage from "./ComposerLeadStage.svelte";
const native = vi.hoisted(() => ({
  call: vi.fn(),
  paneShow: vi.fn(),
  paneHide: vi.fn(),
  paneRect: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockComposerBindings } = await import("./composer-fixtures");
  return mockComposerBindings({
    faviconProbe: async () => true,
    workCall: native.call,
    workPaneShow: native.paneShow,
    workPaneHide: native.paneHide,
    workPaneSetRect: native.paneRect,
  });
});

test("the field's + attaches a real tab, opens it in the pane, and hands off to Browse only explicitly", async () => {
  const { emitNativeEvent } = await import("$shared/testing/native-events");
  await page.viewport(1200, 800);
  native.paneShow.mockResolvedValue({ accepted: true, operation_id: null });
  const profile = "00000000000000000000000001";
  const space = "00000000000000000000000002";
  const id = "00000000000000000000000003";
  let snapshot: WorkEnvironmentSnapshot = {
    version: 1,
    id,
    profile,
    space,
    title: "Manual research",
    lifecycle: "active",
    revision: "1",
    elements: [],
    areas: [],
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
  };
  native.call.mockImplementation(async (_profile: string, call: WorkCallV1) => {
    if (call.kind !== "environment")
      throw new Error("Manual Work must not initialize objective execution");
    const request = call.request;
    if (request.kind === "checkpoint") {
      snapshot = {
        ...snapshot,
        view: { ...request.view, revision: String(BigInt(request.expected) + 1n) },
      };
      return {
        version: 1,
        profile,
        reply: {
          kind: "environment",
          reply: {
            kind: "checkpointed",
            expected: request.expected,
            applied_view_revision: snapshot.view.revision,
            replayed: false,
            snapshot,
          },
        },
      };
    }
    if (request.kind === "command") {
      if (request.intent.kind === "edit" && request.intent.edit.kind === "add") {
        snapshot = {
          ...snapshot,
          revision: "2",
          elements: [
            {
              id: "00000000000000000000000004",
              area: null,
              reference: request.intent.edit.reference,
            },
          ],
        };
      }
      return {
        version: 1,
        profile,
        reply: {
          kind: "environment",
          reply: {
            kind: "applied",
            command: request.command,
            applied_revision: snapshot.revision,
            applied_view_revision: snapshot.view.revision,
            replayed: false,
            snapshot,
          },
        },
      };
    }
    return {
      version: 1,
      profile,
      reply: { kind: "environment", reply: { kind: "snapshot", snapshot } },
    };
  });
  const session = new WorkEnvironmentSession(profile, space);
  session.snapshot = snapshot;
  session.selected = id;
  const onopen = vi.fn();
  const screen = await render(ComposerLeadStage, {
    session,
    tabs: [tabFixture({ id: "retained-tab", title: "Research tab" })],
    spaceName: "Personal",
    aiEnabled: true,
    onopen,
    onnewtab: vi.fn(),
  });
  const root = screen.container.querySelector(".environment") as HTMLElement;
  root.style.height = "720px";
  root.style.width = "1100px";
  // Since f217b4470 Add is the shared menu of cards and single imports; open tabs come
  // through the field's +, the composer's lead.
  await screen.getByRole("button", { name: "Add to canvas", exact: true }).click();
  await screen.getByRole("button", { name: "Tabs", exact: true }).click();
  await screen.getByRole("checkbox", { name: /Research tab/ }).click();
  await screen.getByRole("button", { name: "Add to desk (1)" }).click();
  await expect
    .poll(() => session.snapshot?.elements[0]?.reference)
    .toEqual({ kind: "browser", tab: "retained-tab" });
  expect(onopen).not.toHaveBeenCalled();
  await expect.poll(() => screen.container.querySelectorAll(".work-drag-handle").length).toBe(1);
  await screen.container.querySelector<HTMLElement>(".work-drag-handle")!.click();
  await screen.getByRole("button", { name: "Open", exact: true }).click();
  await expect.poll(() => native.paneShow.mock.calls.length).toBe(1);
  expect(native.paneShow.mock.lastCall?.slice(0, 2)).toEqual([
    id,
    { kind: "tab", id: "retained-tab" },
  ]);
  const hole = native.paneShow.mock.lastCall?.[2];
  expect(hole.width).toBeGreaterThanOrEqual(480);
  expect(onopen).not.toHaveBeenCalled();
  const row = screen.container.querySelector<HTMLElement>("[data-zephium-tab-id]")!;
  expect(row.dataset.zephiumTabId).toBe("retained-tab");
  emitNativeEvent("layoutChanged", {
    dividers: [],
    work_pane: { tab: "retained-tab", ...hole, presented: true, generation: 1 },
  });
  await expect.element(screen.getByRole("toolbar", { name: "Move pane" })).toBeVisible();
  const handoff = screen
    .getByRole("region", { name: "Browser pane", exact: true })
    .getByRole("button", { name: "Open in Browse", exact: true });
  await expect.element(handoff).toBeEnabled();
  await handoff.click();
  await expect.poll(() => onopen.mock.calls).toEqual([["retained-tab"]]);
  emitNativeEvent("layoutChanged", { dividers: [], work_pane: null });
  await expect
    .element(screen.getByRole("region", { name: "Browser pane", exact: true }))
    .not.toBeInTheDocument();
  await expect
    .element(screen.getByRole("textbox", { name: "What do you want to do?" }))
    .not.toBeInTheDocument();
  await screen.unmount();
  session.dispose();
});

test("opening an objective lifts it over the canvas and returns on close", async () => {
  const { workSession } = await import("$domain/work");
  const { projection, snapshot } = await import("./environment-fixtures");
  const environment = new WorkEnvironmentSession(snapshot.profile, snapshot.space);
  environment.snapshot = structuredClone(snapshot);
  environment.selected = snapshot.id;
  const objective = workSession(snapshot.profile)!;
  vi.spyOn(objective, "start").mockResolvedValue();
  vi.spyOn(objective, "open").mockImplementation(async () => {
    objective.projection = structuredClone(projection);
    return true;
  });
  native.call.mockResolvedValue({
    version: 1,
    profile: snapshot.profile,
    reply: { kind: "error", error: "not_found" },
  });
  const screen = await render(WorkEnvironmentWorkspace, {
    session: environment,
    tabs: [],
    spaceName: "Personal",
    aiEnabled: false,
    onopen: vi.fn(),
    onnewtab: vi.fn(),
  });
  const root = screen.container.querySelector(".environment") as HTMLElement;
  root.style.height = "720px";
  root.style.width = "1100px";
  await expect.poll(() => screen.container.querySelectorAll(".work-drag-handle").length).toBe(1);
  await screen.container.querySelector<HTMLElement>(".work-drag-handle")!.click();
  await screen.getByRole("button", { name: "Open", exact: true }).click();
  const panel = screen.getByRole("dialog", { name: "Request", exact: true });
  await expect.element(panel).toBeVisible();
  await expect.poll(() => panel.element().contains(document.activeElement)).toBe(true);
  expect(screen.container.querySelector(".inspector")).toBeNull();
  await userEvent.keyboard("{Escape}");
  await expect.element(panel).not.toBeInTheDocument();
  expect(screen.container.querySelector(".inspector")).toBeNull();
  await screen.unmount();
  environment.dispose();
  objective.dispose();
});

test("desk composer submits a scoped Work run and shows clarification in the bottom bar", async () => {
  await page.viewport(1100, 750);
  const { workSession } = await import("$domain/work");
  const { projection, snapshot } = await import("./environment-fixtures");
  const environment = new WorkEnvironmentSession("interaction-profile", "space", snapshot.id);
  vi.spyOn(environment, "observing", "get").mockReturnValue(true);
  vi.spyOn(environment, "prepareComposer").mockImplementation(async () => ({
    text: environment.composer,
    revision: "1",
    generation: 1,
  }));
  environment.snapshot = { ...snapshot, profile: "interaction-profile", elements: [] };
  const objective = workSession("interaction-profile")!;
  vi.spyOn(objective, "start").mockResolvedValue();
  vi.spyOn(objective, "open").mockResolvedValue(true);
  const create = vi.spyOn(objective, "create").mockImplementation(async (text) => {
    objective.selected = "objective";
    objective.projection = {
      ...projection,
      executions: [],
      work: {
        ...projection.work,
        profile: "interaction-profile",
        status: "draft",
        objective: text,
      },
    };
    return true;
  });
  const planning = vi.spyOn(objective.operations, "begin").mockImplementation(async (input) => ({
    id: "operation",
    input,
    state: { kind: "pending", work: "objective" },
  }));
  const editEnvironment = vi.spyOn(environment, "edit").mockImplementation(async (edit) => {
    if (edit.kind === "add" && edit.reference.kind === "artifact")
      throw new Error("Result placement interrupted");
    expect(edit).toMatchObject({
      kind: "add",
      reference: { kind: "objective", objective: "objective" },
    });
    environment.snapshot = { ...environment.snapshot!, elements: [snapshot.elements[0]!] };
    return true;
  });
  native.call.mockResolvedValue({
    version: 1,
    profile: "interaction-profile",
    reply: { kind: "error", error: "not_found" },
  });
  let composer: DeskComposer | null = null;
  const screen = await render(WorkEnvironmentWorkspace, {
    session: environment,
    tabs: [],
    spaceName: "Personal",
    aiEnabled: true,
    oncomposer: (owner) => (composer = owner),
    onopen: vi.fn(),
    onnewtab: vi.fn(),
  });
  const root = screen.container.querySelector(".environment") as HTMLElement;
  root.style.height = "600px";
  root.style.width = "1100px";
  await expect.poll(() => composer).not.toBeNull();
  const level = root.querySelector<HTMLElement>("[data-island] [data-work-zoom-slot]")!;
  expect(level.inert).toBe(false);
  await expect.poll(() => level.querySelector("button")).not.toBeNull();
  const percent = () => level.querySelector("button")!.textContent!.trim();
  const before = percent();
  // The steps rise over the level only while the pointer or the keyboard is there.
  const zoomIn = screen.getByRole("button", { name: "Zoom in", exact: true });
  const zoomOut = screen.getByRole("button", { name: "Zoom out", exact: true });
  const pad = level.nextElementSibling as HTMLElement;
  expect(getComputedStyle(pad).pointerEvents).toBe("none");
  await userEvent.hover(level);
  await zoomIn.click();
  await expect.poll(percent).not.toBe(before);
  await zoomOut.click();
  await expect.poll(percent).toBe(before);
  await userEvent.unhover(level);
  await expect.poll(() => getComputedStyle(pad).pointerEvents).toBe("none");
  // WebKit does not Tab to buttons by default; a keyboard focus still opens the steps.
  await userEvent.tab();
  zoomIn.element().focus();
  await expect.element(zoomIn).toHaveFocus();
  await expect.poll(() => getComputedStyle(pad).pointerEvents).toBe("auto");
  await userEvent.keyboard("{Enter}");
  await expect.poll(percent).not.toBe(before);
  zoomOut.element().focus();
  await userEvent.keyboard("{Enter}");
  await expect.poll(percent).toBe(before);
  const longObjective =
    "Find a keyboard with quiet switches and compare available options, delivery dates, prices, and compatibility for my workspace.";
  const field = () => composer!;
  field().change(longObjective);
  expect(await field().submit()).toBeNull();
  await expect.poll(() => create.mock.calls).toEqual([[longObjective, expect.any(String)]]);
  await expect
    .poll(() => planning.mock.calls)
    .toEqual([
      [
        {
          kind: "run",
          command: {
            version: 1,
            work: "objective",
            expected_revision: "4",
            command: expect.any(String),
            intent: { kind: "begin_agent", grant: AGENT_GRANT, limits: AGENT_LIMITS },
          },
        },
        snapshot.id,
      ],
    ]);
  expect(screen.container.querySelector(".detail")).toBeNull();
  expect(screen.container.querySelector(".approval")).toBeNull();
  const asking = structuredClone(projection.executions[0]!);
  asking.status = "running";
  asking.artifacts = [];
  asking.user_artifacts = [];
  asking.authorization = "user_directed_agent";
  asking.attempts = [{ id: "attempt", node: "node", status: "running", usage: null }];
  asking.spec.nodes[0]!.capability = {
    kind: "agent",
    grant: {
      provider: "open_ai",
      model: "gpt-5.6-luna",
      max_turns: 10,
      max_steps: 32,
      browse_hops: 4,
    },
  };
  asking.steps = [
    {
      id: "ask-1",
      turn: 1,
      kind: { kind: "ask", prompt: "Choose a budget", options: ["Under 150", "Under 300"] },
      status: "running",
    },
  ];
  objective.projection = { ...objective.projection!, executions: [asking] };
  // The question stands in the island as its card, above the bar.
  await expect
    .element(screen.getByRole("button", { name: "Under 150", exact: true }))
    .toBeVisible();
  await expect.poll(() => composer?.placeholder).toBe("What do you want to do?");
  expect(screen.container.querySelector(".bar-dock .agent-line .ask")).not.toBeNull();
  expect(screen.container.querySelector(".bar-dock textarea")).toBeNull();
  const answerStep = vi.spyOn(objective, "answerStep").mockResolvedValue(true);
  await screen.getByRole("button", { name: "Under 150", exact: true }).click();
  await expect.poll(() => answerStep.mock.calls.length).toBe(1);
  expect(answerStep).toHaveBeenCalledExactlyOnceWith("execution", "ask-1", "Under 150");
  expect(planning).toHaveBeenCalledTimes(1);
  const link = { extraction_id: "provider-record", source_id: 1 };
  const completed = structuredClone(projection.executions[0]!);
  completed.user_artifacts![0]!.evidence = [link];
  completed.spec.nodes.push({ ...completed.spec.nodes[0]!, node: "child-node", parent: "node" });
  completed.artifacts.push({
    ...completed.artifacts[0]!,
    id: "supporting-result",
    node: "child-node",
    title: "Supporting research",
  });
  objective.projection = {
    ...objective.projection!,
    work: { ...objective.projection!.work, questions: [], status: "plan_ready" },
    executions: [completed],
  };
  root.style.height = "750px";
  const readEvidence = vi.spyOn(objective, "evidence").mockResolvedValue({
    version: 1,
    link,
    origin: "example.com",
    role: "citation",
    text: "Retained source",
    truncated: false,
    source_bytes: "15",
    source: {
      kind: "provider_search",
      provider: "open_ai",
      model: "search-model",
      url: "https://example.com/source",
      title: "Exact cited source",
      response_id: "response",
      search_call_id: "search-call",
    },
  });
  // The zoom reads at the canvas's bottom edge; the canvas draws no top toolbar.
  expect(screen.container.querySelector("[data-work-zoom-slot] [role='group']")).not.toBeNull();
  expect(screen.container.querySelector("[data-zephium-work-chrome]")).toBeNull();
  root.dispatchEvent(
    new KeyboardEvent("keydown", {
      bubbles: true,
      cancelable: true,
      key: "0",
      code: "Digit0",
      metaKey: IS_MAC,
      ctrlKey: !IS_MAC,
    }),
  );
  await screen.getByRole("button", { name: /^Actual size, \d+%$/u }).click();
  await expect.element(screen.getByText("Reviewed findings", { exact: true })).toBeVisible();
  expect(screen.container.querySelector(".detail")).toBeNull();
  // The card carries the answer; its citations live in the lift, named by kind, never numbered.
  expect(screen.container.querySelector(".work-canvas .chip")).toBeNull();
  // A reviewed plan's result opens in the lift, where it can be reviewed.
  await screen.getByText("Reviewed findings", { exact: true }).dblClick();
  // The lift names its sources in one collapsed rail, not chips under the text.
  await screen.getByRole("button", { name: "Based on 1 source" }).click();
  await screen.getByRole("button", { name: "Page", exact: true }).first().click();
  await expect.element(screen.getByText("Exact cited source", { exact: true })).toBeVisible();
  expect(readEvidence).toHaveBeenCalledExactlyOnceWith(link);
  // A result reads as finished: no review strip beside it, no second panel.
  await expect
    .element(screen.getByRole("button", { name: "Edit result", exact: true }))
    .not.toBeInTheDocument();
  expect(screen.container.querySelector(".detail")).toBeNull();
  await screen.getByRole("button", { name: "Close", exact: true }).click();
  await expect
    .poll(() => screen.container.querySelector(".agent-line.settled") !== null)
    .toBe(true);
  // The settled line is one cell of the single island, beside its tools.
  expect(screen.container.querySelectorAll("[data-island]")).toHaveLength(1);
  await expect
    .poll(() => screen.container.querySelector("[data-island]")!.getBoundingClientRect().height)
    .toBeLessThan(60);
  expect(editEnvironment.mock.calls).toEqual([
    [{ kind: "add", reference: { kind: "objective", objective: "objective" }, area: null }],
    [
      {
        kind: "add",
        reference: {
          kind: "artifact",
          objective: "objective",
          execution: "execution",
          artifact: "artifact",
        },
        area: null,
      },
    ],
  ]);
  await screen.unmount();
  environment.dispose();
  objective.dispose();
});

test("a desk review opens only the requested approval on the Work surface", async () => {
  await page.viewport(1200, 800);
  const { workSession } = await import("$domain/work");
  const { projection, snapshot } = await import("./environment-fixtures");
  const profile = "desk-approval-profile";
  const environment = new WorkEnvironmentSession(profile, snapshot.space);
  environment.snapshot = { ...snapshot, profile };
  environment.selected = snapshot.id;
  const objective = workSession(profile);
  const base = structuredClone(projection.executions[0]!);
  const execution = {
    ...base,
    status: "running" as const,
    steps: [
      {
        id: "unrelated-ask",
        turn: 1,
        status: "running" as const,
        kind: { kind: "ask" as const, prompt: "Another question", options: ["Other option"] },
      },
      {
        id: "desk-ask",
        turn: 2,
        status: "running" as const,
        kind: {
          kind: "ask" as const,
          prompt: "The request from the desk",
          options: ["Choose this"],
        },
      },
    ],
  };
  vi.spyOn(objective, "start").mockResolvedValue();
  const open = vi.spyOn(objective, "open").mockImplementation(async (work) => {
    expect(work).toBe(projection.work.id);
    objective.projection = {
      ...projection,
      work: { ...projection.work, profile },
      executions: [execution],
    };
    return true;
  });
  const answer = vi.spyOn(objective, "answerStep").mockResolvedValue(true);
  native.call.mockResolvedValue({
    version: 1,
    profile,
    reply: { kind: "error", error: "not_found" },
  });
  const screen = await render(WorkEnvironmentWorkspace, {
    session: environment,
    tabs: [],
    spaceName: "Personal",
    onopen: vi.fn(),
    onnewtab: vi.fn(),
    review: {
      desk: snapshot.id,
      target: { work: projection.work.id, execution: execution.id, step: "desk-ask" },
    },
  });
  const root = screen.container.querySelector<HTMLElement>(".environment")!;
  root.style.height = "720px";
  root.style.width = "1100px";
  const choice = screen.getByRole("dialog").getByRole("button", { name: "Choose this" });
  await expect.element(choice).toBeVisible();
  await expect
    .element(screen.getByRole("dialog").getByRole("button", { name: "Other option" }))
    .not.toBeInTheDocument();
  await choice.click();
  expect(open).toHaveBeenCalledOnce();
  expect(answer).toHaveBeenCalledExactlyOnceWith(execution.id, "desk-ask", "Choose this");
  await screen.unmount();
  environment.dispose();
  objective.dispose();
});
