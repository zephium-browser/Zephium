import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import type { ResourceCall_Deserialize } from "$shared/ipc/bindings";
import { resourceTestServer, taskRecord } from "$shared/testing/resources/server";
import type { TasksModel } from "../lib/model.svelte";
import ToolHost from "./ToolHost.svelte";

const native = vi.hoisted(() => ({
  resource: null as null | ((profile: string, call: ResourceCall_Deserialize) => Promise<unknown>),
  profile: "00000000000000000000000077",
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    resourceCall: (profile, call) => native.resource!(profile, call) as never,
    areaCall: async () => ({ kind: "areas", items: [] }) as never,
    browserOpenUrl: vi.fn() as never,
  });
});

const day = () => {
  const at = new Date();
  return `${at.getFullYear()}-${String(at.getMonth() + 1).padStart(2, "0")}-${String(at.getDate()).padStart(2, "0")}`;
};

function serve(
  seed: ReturnType<typeof taskRecord>[],
  refuse?: (call: ResourceCall_Deserialize) => unknown,
) {
  native.profile = String(BigInt(native.profile) + 1n).padStart(26, "0");
  const server = resourceTestServer(native.profile);
  for (const record of seed) server.records.set(record.id, record);
  native.resource = async (owner, call) => refuse?.(call) ?? server.call(owner, call);
  return server;
}

async function mount(props: { sheet?: boolean; privateWindow?: boolean } = {}) {
  let model: TasksModel | null = null;
  const screen = await render(ToolHost, {
    profile: native.profile,
    ...props,
    onready: (ready: TasksModel) => (model = ready),
  });
  await expect.poll(() => model).not.toBeNull();
  return { screen, model: model! };
}

test("Today lists what is due and says so plainly when nothing is", async () => {
  serve([taskRecord("a", "Call Ada", { area: null, due_date: day() })]);
  const { screen } = await mount();
  await expect.element(screen.getByText("Call Ada", { exact: true })).toBeVisible();
  await screen.unmount();

  serve([]);
  const empty = await mount();
  await expect.element(empty.screen.getByText("Nothing due today.")).toBeVisible();
  await empty.screen.unmount();
});

test("completing a task an agent is running asks first and claims nothing until native answers", async () => {
  const server = serve([
    taskRecord("a", "Fix the build", {
      area: null,
      due_date: day(),
      status: "running",
      owner: "agent",
    }),
  ]);
  const { screen, model } = await mount();
  model.go({ kind: "agents" });
  await expect.element(screen.getByText("Fix the build", { exact: true })).toBeVisible();
  model.toggle(model.row("a")!);
  const prompt = screen.getByRole("alertdialog");
  await expect.element(prompt).toBeVisible();
  await prompt.getByRole("button", { name: "Cancel" }).click();
  await expect.element(prompt).not.toBeInTheDocument();
  expect(server.records.get("a")!.draft.content).toMatchObject({ status: "running" });
  await screen.unmount();
});

test("a title the detail could not save keeps the reason beside the field", async () => {
  serve([taskRecord("a", "Call Ada", { area: null, due_date: day() })], (call) =>
    call.kind === "mutate"
      ? { profile: native.profile, response: { kind: "error", error: "unavailable" } }
      : null,
  );
  const { screen } = await mount();
  await screen.getByText("Call Ada", { exact: true }).click();
  const title = screen.getByRole("textbox", { name: "Title", exact: true });
  await expect.element(title).toBeVisible();
  await title.fill("Call Ada back");
  await userEvent.keyboard("{Enter}");
  await expect.element(screen.getByText(/Couldn't save/u)).toBeVisible();
  await screen.unmount();
});

test("a private window shows why there are no tasks rather than an empty list", async () => {
  serve([taskRecord("a", "Call Ada", { area: null, due_date: day() })]);
  const { screen } = await mount({ privateWindow: true });
  await expect
    .element(screen.getByText("Tasks aren't available in a private window."))
    .toBeVisible();
  await expect.element(screen.getByText("Call Ada", { exact: true })).not.toBeInTheDocument();
  await screen.unmount();
});

test("on the board a card moves only between the columns a person may set", async () => {
  const server = serve([]);
  const { screen, model } = await mount({ sheet: true });
  expect((await model.createProject("area-1", "Launch")).kind).toBe("project");
  const project = [...server.projects.keys()][0]!;
  server.records.set("a", taskRecord("a", "Write the notes", { project }));
  model.go({ kind: "project", project });
  model.layout = "board";
  const board = screen.getByRole("grid");
  await expect.element(board.getByText("Write the notes", { exact: true })).toBeVisible();
  model.selection.set("a");
  (board.element() as HTMLElement).focus();
  await userEvent.keyboard("{ArrowRight}");
  // Running is the agent's to set, so the card skips it.
  await expect
    .poll(() => server.records.get("a")!.draft.content)
    .toMatchObject({ status: "waiting" });
  await screen.unmount();
});
